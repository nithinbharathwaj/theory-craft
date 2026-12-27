//! The JavaScript API, on `wasm32` only: the `Engine` class a web worker loads (design note 0005
//! §2).

use std::cell::OnceCell;
use std::collections::BTreeMap;

use js_sys::{JSON, Map, Uint8Array};
use tc_core::RequestBudget;
use tc_data::{GameData, Manifest};
use wasm_bindgen::prelude::*;

use crate::{
    BuildInput, Error, SupportGems, calculate, calculation_json, explain, explanation_json,
    gems_json, tree_geometry_json,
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
    support_gems: OnceCell<SupportGems>,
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
                data,
                support_gems: OnceCell::new(),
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

    /// Every gem, as [`gems_json`] writes it.
    ///
    /// # Errors
    ///
    /// Throws `{source: "data", error: {kind, …}}` when a granted skill's record does not hold a
    /// skill.
    pub fn gems(&self) -> Result<JsValue, JsValue> {
        parse(gems_json(&self.data))
    }

    /// The support gems that can support the skill `skill_id` beside the supports `linked`, as
    /// [`SupportGems::supports_json`] writes them: an array of gem ids, or `null` for an unknown
    /// skill.
    ///
    /// # Errors
    ///
    /// Throws `{source: "data" | "calc", error: {kind, …}}`, as [`Error::to_json`] writes it.
    #[wasm_bindgen(js_name = supportsFor)]
    #[expect(
        clippy::needless_pass_by_value,
        reason = "wasm-bindgen passes a JavaScript string array only by value"
    )]
    pub fn supports_for(&self, skill_id: &str, linked: Vec<String>) -> Result<JsValue, JsValue> {
        let linked: Vec<&str> = linked.iter().map(String::as_str).collect();
        let budget = &mut RequestBudget::default();
        parse(
            self.support_gems()
                .and_then(|gems| gems.supports_json(&self.data, skill_id, &linked, budget)),
        )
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
}

impl Engine {
    fn support_gems(&self) -> Result<&SupportGems, Error> {
        if let Some(gems) = self.support_gems.get() {
            return Ok(gems);
        }
        let gems = SupportGems::new(&self.data)?;
        Ok(self.support_gems.get_or_init(|| gems))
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

fn parse(json: Result<String, Error>) -> Result<JsValue, JsValue> {
    match json {
        Ok(json) => JSON::parse(&json),
        Err(error) => Err(payload(&error)),
    }
}

/// `error`'s payload as a plain object. The JSON is this crate's own, so it always parses; were it
/// not to, the parser's `SyntaxError` is thrown in its place.
fn payload(error: &Error) -> JsValue {
    JSON::parse(&error.to_json()).unwrap_or_else(|syntax_error| syntax_error)
}
