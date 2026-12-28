//! The JavaScript API, on `wasm32` only: the `Engine` class a web worker loads (design note 0005
//! §2).

use std::collections::BTreeMap;

use js_sys::{Array, JSON, Map, Reflect, Uint8Array};
use tc_build::Tree;
use tc_core::RequestBudget;
use tc_data::{GameData, Manifest};
use wasm_bindgen::prelude::*;

use crate::{
    BaseCache, BuildInput, Error, TreeEdit, calculate, calculation_json, comparison_json,
    edit_json, edit_xml, explain, explanation_json, path_json, spec_json, tree_geometry_json,
    tree_json, variant_json,
};

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = console, js_name = error)]
    fn console_error(message: &str);
}

/// Runs when the module is instantiated: a panic writes its message to `console.error` before
/// the module traps, so the worker that respawns after it can say why.
#[wasm_bindgen(start)]
fn start() {
    std::panic::set_hook(Box::new(|info| {
        console_error(&format!("tc-wasm panicked: {info}"));
    }));
}

/// The game data of one data directory, which builds are calculated on.
#[wasm_bindgen]
pub struct Engine {
    data: GameData,
    tree: Tree,
    base: BaseCache,
}

#[wasm_bindgen]
impl Engine {
    /// Loads a data directory: `manifest` holds the bytes of its `manifest.json`, and `files`
    /// maps each path the manifest lists to that file's bytes as a `Uint8Array`.
    ///
    /// # Errors
    ///
    /// Throws `{source: "data", error: {kind, …}}`, as [`Error::to_json`] writes it: `NotBytes`
    /// when a listed path maps to something other than a `Uint8Array`, `MissingFile` when it is
    /// not in `files`, and the other data errors when the data does not load.
    pub fn load(
        manifest: &[u8],
        #[wasm_bindgen(unchecked_param_type = "Map<string, Uint8Array>")] files: &Map,
    ) -> Result<Engine, JsValue> {
        let listed = Manifest::parse(manifest).map_err(|error| payload(&Error::Data(error)))?;
        let mut bytes = BTreeMap::new();
        for entry in listed.files {
            let file = files.get(&JsValue::from_str(&entry.path));
            if file.is_undefined() {
                continue;
            }
            let Ok(file) = file.dyn_into::<Uint8Array>() else {
                return Err(payload(&Error::NotBytes { path: entry.path }));
            };
            bytes.insert(entry.path, file.to_vec());
        }
        GameData::load(manifest, |path| bytes.get(path).map(Vec::as_slice))
            .map(|data| Self {
                tree: Tree::new(&data),
                data,
                base: BaseCache::default(),
            })
            .map_err(|error| payload(&Error::Data(error)))
    }

    /// The full PoB commit the data was generated from.
    #[wasm_bindgen(getter, js_name = pobCommit)]
    pub fn pob_commit(&self) -> String {
        self.data.manifest().pob_commit.clone()
    }

    /// The passive tree version of the data, such as `0_5`.
    #[wasm_bindgen(getter, js_name = treeVersion)]
    pub fn tree_version(&self) -> String {
        self.data.manifest().tree_version.clone()
    }

    /// The passive tree's node positions and edges, as [`tree_geometry_json`] writes them.
    ///
    /// # Errors
    ///
    /// Throws the `SyntaxError` of `JSON.parse` should the JSON not parse, which it always does.
    #[wasm_bindgen(js_name = treeGeometry)]
    pub fn tree_geometry(&self) -> Result<JsValue, JsValue> {
        JSON::parse(&tree_geometry_json(self.data.tree_geometry()))
    }

    /// The passive tree the renderer draws, as [`tree_json`] writes it.
    ///
    /// # Errors
    ///
    /// Throws the `SyntaxError` of `JSON.parse` should the JSON not parse, which it always does.
    #[wasm_bindgen]
    pub fn tree(&self) -> Result<JsValue, JsValue> {
        JSON::parse(&tree_json(&self.data))
    }

    /// Calculates build XML: `{output, diagnostics, skillFlags, allocatedNodes}` as [`calculation_json`] writes it.
    ///
    /// # Errors
    ///
    /// Throws `{source: "build" | "calc", error: {kind, …}}`, as [`Error::to_json`] writes it.
    #[wasm_bindgen(js_name = calculateXml)]
    pub fn calculate_xml(&self, xml: &str) -> Result<JsValue, JsValue> {
        self.calculate(BuildInput::Xml(xml))
    }

    /// Calculates a build code, as [`calculate_xml`](Self::calculate_xml) does build XML.
    ///
    /// # Errors
    ///
    /// As [`calculate_xml`](Self::calculate_xml).
    #[wasm_bindgen(js_name = calculateCode)]
    pub fn calculate_code(&self, code: &str) -> Result<JsValue, JsValue> {
        self.calculate(BuildInput::Code(code))
    }

    /// Calculates build XML and explains the player's output stat `stat`, as
    /// [`explanation_json`] writes it: `null`, or an array of contributions.
    ///
    /// # Errors
    ///
    /// As [`calculate_xml`](Self::calculate_xml).
    #[wasm_bindgen(js_name = explainXml)]
    pub fn explain_xml(&self, xml: &str, stat: &str) -> Result<JsValue, JsValue> {
        self.explain(BuildInput::Xml(xml), stat)
    }

    /// Explains a stat of a build code, as [`explain_xml`](Self::explain_xml) does of build XML.
    ///
    /// # Errors
    ///
    /// As [`calculate_xml`](Self::calculate_xml).
    #[wasm_bindgen(js_name = explainCode)]
    pub fn explain_code(&self, code: &str, stat: &str) -> Result<JsValue, JsValue> {
        self.explain(BuildInput::Code(code), stat)
    }

    /// Calculates the build XML `candidate` and compares it with the build XML `base`, which is
    /// recalculated only when it differs from the last base: `{deltas, output, …}`, as
    /// [`comparison_json`] writes it.
    ///
    /// # Errors
    ///
    /// As [`calculate_xml`](Self::calculate_xml), for the base or the candidate.
    #[wasm_bindgen(js_name = diffXml)]
    pub fn diff_xml(&mut self, base: &str, candidate: &str) -> Result<JsValue, JsValue> {
        match self
            .base
            .diff(&self.data, self.data.oracle(), base, candidate)
        {
            Ok(comparison) => JSON::parse(&comparison_json(&comparison)),
            Err(error) => Err(payload(&error)),
        }
    }
}

#[wasm_bindgen]
impl Engine {
    /// The ops that allocate `node` on build XML along its path, nearest the tree first, after
    /// any ops for the changes PoB makes when loading the XML: `{ops}` (`l6-ops.v1`). Apply them
    /// in order; `xml` is unchanged.
    ///
    /// # Errors
    ///
    /// Throws `{source: "build", error: {kind, …}}`; a refused edit is `InvalidOp` with its
    /// `fault`.
    #[wasm_bindgen(js_name = allocPath)]
    pub fn alloc_path(&self, xml: &str, node: u32) -> Result<JsValue, JsValue> {
        self.edit(xml, TreeEdit::Alloc(node))
    }

    /// The ops that deallocate `node` on build XML with every node that goes with it:
    /// `{ops: [{op: "dealloc", node_id}]}`, to apply in order.
    ///
    /// # Errors
    ///
    /// As `allocPath`.
    #[wasm_bindgen(js_name = deallocPath)]
    pub fn dealloc_path(&self, xml: &str, node: u32) -> Result<JsValue, JsValue> {
        self.edit(xml, TreeEdit::Dealloc(node))
    }

    /// The ops that give the variant node `node` the variant `effect` on build XML: any
    /// `dealloc` ops, then `{op: "set_variant", node_id, effect_id}`, as `{ops}`.
    ///
    /// # Errors
    ///
    /// As `allocPath`.
    #[wasm_bindgen(js_name = setVariant)]
    pub fn set_variant(&self, xml: &str, node: u32, effect: u32) -> Result<JsValue, JsValue> {
        self.edit(xml, TreeEdit::SetVariant { node, effect })
    }

    /// The nodes allocating `node` would allocate, for a hover preview: `{path}`, `node` first;
    /// `[]` if allocated, `null` if unreachable. A path does not mean `allocPath` accepts it.
    ///
    /// # Errors
    ///
    /// As `allocPath`.
    pub fn path(&self, xml: &str, node: u32) -> Result<JsValue, JsValue> {
        let budget = &mut RequestBudget::default();
        match path_json(&self.tree, BuildInput::Xml(xml), node, budget) {
            Ok(json) => JSON::parse(&json),
            Err(error) => Err(payload(&error)),
        }
    }

    /// The class and ascendancy of build XML's active spec: `{classId, ascendancy}`, the
    /// ascendancy an internal id or `null`.
    ///
    /// # Errors
    ///
    /// As `allocPath`.
    pub fn spec(&self, xml: &str) -> Result<JsValue, JsValue> {
        let budget = &mut RequestBudget::default();
        match spec_json(BuildInput::Xml(xml), budget) {
            Ok(json) => JSON::parse(&json),
            Err(error) => Err(payload(&error)),
        }
    }

    /// The variant `node` holds on build XML after PoB's load, chosen or inferred, for the
    /// variant picker: `{variant}`, an effect id or `null`.
    ///
    /// # Errors
    ///
    /// As `allocPath`.
    pub fn variant(&self, xml: &str, node: u32) -> Result<JsValue, JsValue> {
        let budget = &mut RequestBudget::default();
        match variant_json(&self.tree, BuildInput::Xml(xml), node, budget) {
            Ok(json) => JSON::parse(&json),
            Err(error) => Err(payload(&error)),
        }
    }

    /// Build XML with tree edits made in order: `{xml}`, where only the active spec and the
    /// `Build` element's `ascendClassName` differ. Each edit is `{kind: "alloc" | "dealloc",
    /// node}`, `{kind: "setVariant", node, effect}` or `{kind: "setAscendancy", ascendancy}`
    /// (an internal id, or `null` for none).
    ///
    /// # Errors
    ///
    /// As `allocPath`; an edit of another shape throws `{source: "build", error: {kind:
    /// "InvalidOp", fault: "Unmodelled"}}`.
    #[wasm_bindgen(js_name = editXml)]
    pub fn edit_xml(
        &self,
        xml: &str,
        #[wasm_bindgen(unchecked_param_type = "unknown[]")] edits: &JsValue,
    ) -> Result<JsValue, JsValue> {
        let budget = &mut RequestBudget::default();
        let edits = tree_edits(edits).ok_or_else(|| {
            payload(&Error::Build(tc_build::BuildError::InvalidOp(
                tc_build::OpFault::Unmodelled,
            )))
        })?;
        match edit_xml(&self.tree, xml, &edits, budget) {
            Ok(json) => JSON::parse(&json),
            Err(error) => Err(payload(&error)),
        }
    }
}

/// The tree edits of a JavaScript array, or `None` when one is of another shape.
fn tree_edits(edits: &JsValue) -> Option<Vec<TreeEdit>> {
    let field = |edit: &JsValue, name: &str| Reflect::get(edit, &JsValue::from_str(name)).ok();
    let id = |edit: &JsValue, name: &str| {
        let value = field(edit, name)?.as_f64()?;
        (value.fract() == 0.0 && (0.0..=f64::from(u32::MAX)).contains(&value))
            .then(|| format!("{value}").parse().ok())
            .flatten()
    };
    if !Array::is_array(edits) {
        return None;
    }
    Array::from(edits)
        .iter()
        .map(|edit| match field(&edit, "kind")?.as_string()?.as_str() {
            "alloc" => Some(TreeEdit::Alloc(id(&edit, "node")?)),
            "dealloc" => Some(TreeEdit::Dealloc(id(&edit, "node")?)),
            "setVariant" => Some(TreeEdit::SetVariant {
                node: id(&edit, "node")?,
                effect: id(&edit, "effect")?,
            }),
            "setAscendancy" => {
                let ascendancy = field(&edit, "ascendancy")?;
                if ascendancy.is_null() {
                    Some(TreeEdit::SetAscendancy(None))
                } else {
                    Some(TreeEdit::SetAscendancy(Some(ascendancy.as_string()?)))
                }
            }
            _ => None,
        })
        .collect()
}

impl Engine {
    fn edit(&self, xml: &str, edit: TreeEdit) -> Result<JsValue, JsValue> {
        let budget = &mut RequestBudget::default();
        match edit_json(&self.tree, BuildInput::Xml(xml), &edit, budget) {
            Ok(json) => JSON::parse(&json),
            Err(error) => Err(payload(&error)),
        }
    }

    fn calculate(&self, input: BuildInput<'_>) -> Result<JsValue, JsValue> {
        let budget = &mut RequestBudget::default();
        match calculate(&self.data, self.data.oracle(), input, budget) {
            Ok(calculation) => JSON::parse(&calculation_json(&calculation)),
            Err(error) => Err(payload(&error)),
        }
    }

    fn explain(&self, input: BuildInput<'_>, stat: &str) -> Result<JsValue, JsValue> {
        let budget = &mut RequestBudget::default();
        match explain(&self.data, self.data.oracle(), input, stat, budget) {
            Ok(contributions) => {
                JSON::parse(&explanation_json(contributions.as_deref(), &self.data))
            }
            Err(error) => Err(payload(&error)),
        }
    }
}

/// `error`'s payload as a plain object. The JSON is this crate's own, so it always parses; were it
/// not to, the parser's `SyntaxError` is thrown in its place.
fn payload(error: &Error) -> JsValue {
    JSON::parse(&error.to_json()).unwrap_or_else(|syntax_error| syntax_error)
}
