//! `cargo xtask crosscheck l6`: L6 variants (docs/design/crosscheck.md §12), each an active L4
//! fixture's build plus a seeded op list. Both engines apply the ops, `tc_build::ops` here and PoB
//! through the live oracle, and the build states they leave must be equal. Also holds the op
//! lists' JSON form, `l6-ops.v1`, which the live oracle takes.

pub(crate) mod generate;
mod state;

use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::fmt;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tc_build::{Build, ConfigValue, EffectId, Level, Limits, NodeId, Op, OpFault, Tree};
use tc_core::RequestBudget;
use tc_crosscheck::data::load_dir;
use tc_data::GameData;

use self::generate::{Pools, Rng};
use self::state::State;
use super::{GOLDEN_DIR, Inventory};
use crate::harness::INPUT_ROOT;
use crate::harness::oracle::{Answer, Oracle};

const USAGE: &str = "usage: cargo xtask crosscheck l6 [--seed <u64>] [--variants <n>]";

/// How many variants a run checks unless `--variants` says otherwise (PLAN M3 exit criterion 4).
const DEFAULT_VARIANTS: u64 = 200;

/// A base of the variants: an active L4 fixture's committed build.
pub(crate) struct Base {
    pub(crate) id: String,
    pub(crate) xml: String,
    pub(crate) build: Build,
}

/// How the engines' states after a variant's ops compare.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Verdict {
    /// The states are equal.
    Match,
    /// The states differ in the named parts.
    Differ(Vec<&'static str>),
    /// The oracle refused the ops, or answered a build that does not load.
    Refused(String),
    /// The oracle applied a last op `tc_build::ops` refuses.
    Accepted,
    /// The oracle failed the request on every container it was tried on.
    Failed(String),
}

impl fmt::Display for Verdict {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Match => f.write_str("match"),
            Self::Differ(parts) => write!(f, "states differ in {}", parts.join(", ")),
            Self::Refused(err) => write!(f, "refused: {err}"),
            Self::Accepted => f.write_str("PoB applied the op tc_build::ops refuses"),
            Self::Failed(err) => write!(f, "failed: {err}"),
        }
    }
}

/// Runs `cargo xtask crosscheck l6` on the repository at `root`: prints each variant's verdict,
/// and its ops unless the states match, and fails unless every variant matches. Each base is
/// first loaded and saved by PoB, once.
pub fn run(root: &Path, args: &[&str]) -> Result<()> {
    let (seed, variants) = parse_args(args)?;
    let data = load_data(root)?;
    let committed = bases(root, &data)?;
    let pools = Pools::new(&data, fixture_config(root, &committed)?);
    let mut oracle = Oracle::start(root)?;
    let mut loaded = BTreeMap::new();
    let mut coverage = Coverage::default();
    let mut differing = 0;
    for index in 0..variants {
        let mut rng = Rng::new(seed, index);
        let at = pick_base(&committed, &mut rng).context("there is no active L4 fixture")?;
        let id = committed.get(at).map_or("", |base| base.id.as_str());
        let base = match loaded.entry(at) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => match resave(&mut oracle, &committed[at], &data) {
                Ok(base) => entry.insert(base),
                Err(verdict) => {
                    println!("variant {index} ({id}, base): {}", printable(&verdict));
                    differing += 1;
                    continue;
                }
            },
        };
        let variant = generate::variant(&base.build, &pools, &mut rng)?;
        coverage.record(&base.build, &variant, &data, pools.tree());
        let verdict = check(&mut oracle, &data, &pools, base, &variant)?;
        let refused = if variant.refused.is_some() {
            ", 1 refused"
        } else {
            ""
        };
        let count = variant.ops.len();
        println!(
            "variant {index} ({id}, {count} ops{refused}): {}",
            printable(&verdict)
        );
        if verdict != Verdict::Match {
            let mut ops = variant.ops.clone();
            ops.extend(variant.refused.clone());
            println!("  ops: {}", ops_to_json(&ops)?);
            differing += 1;
        }
    }
    println!("coverage: {coverage}");
    ensure!(
        differing == 0,
        "{differing} of {variants} variants (seed {seed}) leave different states"
    );
    Ok(())
}

/// The least nodes a base's saved tree lists for it to count as grown.
const GROWN_TREE: usize = 8;

/// The index of a base in `bases`: one time in six one whose tree has weapon-set nodes, four
/// times in six one whose tree has at least [`GROWN_TREE`] nodes, if any has, else any base.
fn pick_base(bases: &[Base], rng: &mut Rng) -> Option<usize> {
    let spec = |at: usize| &bases[at].build.passive_spec;
    let (weapon_sets, grown): (Vec<usize>, Vec<usize>) = (
        (0..bases.len())
            .filter(|&at| !spec(at).weapon_sets.is_empty())
            .collect(),
        (0..bases.len())
            .filter(|&at| spec(at).nodes.len() >= GROWN_TREE)
            .collect(),
    );
    let pool = match rng.below(6)? {
        0 if !weapon_sets.is_empty() => weapon_sets,
        2.. if !grown.is_empty() => grown,
        _ => (0..bases.len()).collect(),
    };
    pool.get(rng.below(pool.len())?).copied()
}

/// What a run's ops exercised.
#[derive(Debug, Default, PartialEq, Eq)]
struct Coverage {
    allocs: usize,
    deallocs: usize,
    refused_allocs: usize,
    refused_deallocs_with_dependents: usize,
    refused_other: usize,
    weapon_set_nodes: usize,
    unlock_nodes: usize,
}

impl Coverage {
    /// Counts the ops of `variant`, each on the build the earlier ones leave from `base`.
    fn record(&mut self, base: &Build, variant: &generate::Variant, data: &GameData, tree: &Tree) {
        let mut build = base.clone();
        for op in variant.ops.iter().chain(&variant.refused) {
            let fault = generate::refusal(&build, op, tree);
            let node = match (op, fault) {
                (Op::Alloc(node), None) => {
                    self.allocs += 1;
                    Some(node)
                }
                (Op::Dealloc(node), None) => {
                    self.deallocs += 1;
                    Some(node)
                }
                (Op::Alloc(node), Some(_)) => {
                    self.refused_allocs += 1;
                    Some(node)
                }
                (Op::Dealloc(node), Some(OpFault::HasDependents)) => {
                    self.refused_deallocs_with_dependents += 1;
                    Some(node)
                }
                (_, Some(_)) => {
                    self.refused_other += 1;
                    None
                }
                _ => None,
            };
            if let Some(node) = node {
                self.touch(&build, *node, data);
            }
            if fault.is_none() {
                let _applied = build.apply(op, tree, &mut RequestBudget::default());
            }
        }
    }

    /// Counts `node` as touching a weapon set when it or a linked node is a weapon-set node of
    /// `build`, and as touching an unlock constraint when it or a linked node has one.
    fn touch(&mut self, build: &Build, node: NodeId, data: &GameData) {
        let sets = &build.passive_spec.weapon_sets;
        let tree_node = |id: u32| data.node(tc_data::NodeId::new(id));
        let linked: Vec<u32> = tree_node(node.0)
            .map(|n| n.linked.iter().map(|link| link.get()).collect())
            .unwrap_or_default();
        let around = || std::iter::once(node.0).chain(linked.iter().copied());
        if around().any(|id| sets.contains_key(&NodeId(id))) {
            self.weapon_set_nodes += 1;
        }
        if around().any(|id| tree_node(id).is_some_and(|n| !n.unlock_constraint.is_empty())) {
            self.unlock_nodes += 1;
        }
    }
}

impl fmt::Display for Coverage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} allocs and {} deallocs applied; refused {} allocs, {} deallocs with dependents \
             and {} other ops; {} ops near weapon-set nodes, {} near unlock-constrained nodes",
            self.allocs,
            self.deallocs,
            self.refused_allocs,
            self.refused_deallocs_with_dependents,
            self.refused_other,
            self.weapon_set_nodes,
            self.unlock_nodes
        )
    }
}

pub(crate) fn printable(verdict: &Verdict) -> String {
    crate::harness::printable(verdict.to_string().as_bytes())
}

/// `base` as PoB loads and saves it again. A saved build can hold what the load drops, such as
/// nodes it prunes (crosscheck.md §4), so the variants start from the build PoB holds.
pub(crate) fn resave(oracle: &mut Oracle, base: &Base, data: &GameData) -> Result<Base, Verdict> {
    let xml = match oracle.build(&base.xml, &Value::Array(Vec::new())) {
        Ok(Answer::Served(saved)) => saved.build_xml,
        Ok(Answer::Refused(err)) => return Err(Verdict::Refused(err)),
        Err(err) => return Err(Verdict::Failed(format!("{err:#}"))),
    };
    let build = read_base(&xml, data)
        .map_err(|err| Verdict::Refused(format!("the saved build: {err:#}")))?;
    Ok(Base {
        id: base.id.clone(),
        xml,
        build,
    })
}

fn parse_args(args: &[&str]) -> Result<(u64, u64)> {
    let (mut seed, mut variants) = (0, DEFAULT_VARIANTS);
    let mut rest = args;
    while let [flag, value, tail @ ..] = rest {
        let value: u64 = value.parse().with_context(|| USAGE.to_owned())?;
        match *flag {
            "--seed" => seed = value,
            "--variants" => variants = value,
            _ => bail!("{USAGE}"),
        }
        rest = tail;
    }
    ensure!(rest.is_empty(), "{USAGE}");
    Ok((seed, variants))
}

/// The repository's one generated game data directory.
pub(crate) fn load_data(root: &Path) -> Result<GameData> {
    let dirs = crate::data::generated_dirs(&root.join("data"))?;
    let [dir] = dirs.as_slice() else {
        bail!("data/ holds {} generated directories, not one", dirs.len());
    };
    load_dir(&root.join("data").join(dir)).with_context(|| format!("loading data/{dir}"))
}

/// Every active L4 fixture's committed build, in id order.
pub(crate) fn bases(root: &Path, data: &GameData) -> Result<Vec<Base>> {
    let inventory = Inventory::load(root)?;
    inventory
        .active_l4()
        .into_iter()
        .map(|id| {
            let path = root.join(GOLDEN_DIR).join("L4").join(id).join("build.xml");
            let xml =
                fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
            let build =
                read_base(&xml, data).with_context(|| format!("reading {}", path.display()))?;
            Ok(Base {
                id: id.to_owned(),
                xml,
                build,
            })
        })
        .collect()
}

/// The build of `xml` with its items read through `data`'s oracle, so tree ops apply to it.
fn read_base(xml: &str, data: &GameData) -> Result<Build> {
    let mut build = read_build(xml)?;
    build.read_items(data, data.oracle(), &mut RequestBudget::default())?;
    Ok(build)
}

pub(crate) fn read_build(xml: &str) -> Result<Build> {
    Ok(Build::from_xml(
        xml.as_bytes(),
        &Limits::default(),
        &mut RequestBudget::default(),
    )?)
}

/// Every config input the fixtures of `bases` set, as `[config.input]` of their scenario files.
fn fixture_config(root: &Path, bases: &[Base]) -> Result<Vec<(String, ConfigValue)>> {
    let mut out = Vec::new();
    for base in bases {
        let path = root
            .join(INPUT_ROOT)
            .join("L4")
            .join(format!("{}.toml", base.id));
        let text =
            fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
        let fixture: toml::Table =
            toml::from_str(&text).with_context(|| format!("reading {}", path.display()))?;
        let input = fixture
            .get("config")
            .and_then(|config| config.get("input"))
            .and_then(toml::Value::as_table);
        for (key, value) in input.into_iter().flatten() {
            let value = match value {
                toml::Value::String(text) => ConfigValue::Text(text.clone()),
                toml::Value::Integer(n) => {
                    ConfigValue::Number(i32::try_from(*n).map(f64::from).with_context(|| {
                        format!("{}: config input {key} is out of range", path.display())
                    })?)
                }
                toml::Value::Float(n) => ConfigValue::Number(*n),
                toml::Value::Boolean(b) => ConfigValue::Boolean(*b),
                _ => bail!("{}: config input {key} is not a value", path.display()),
            };
            out.push((key.clone(), value));
        }
    }
    Ok(out)
}

/// Applies `variant` to `base` in both engines. Without a refused op, the states they leave must
/// be equal; with one, PoB must refuse exactly that op. An op the Rust side refuses other than
/// the refused one is an error: the generator only draws ops that apply.
fn check(
    oracle: &mut Oracle,
    data: &GameData,
    pools: &Pools<'_>,
    base: &Base,
    variant: &generate::Variant,
) -> Result<Verdict> {
    let mut ours = base.build.clone();
    for op in &variant.ops {
        ours.apply(op, pools.tree(), &mut RequestBudget::default())
            .with_context(|| format!("{}: applying {op:?}", base.id))?;
    }
    let mut ops = variant.ops.clone();
    ops.extend(variant.refused.clone());
    let answer = match oracle.build(&base.xml, &ops_to_json(&ops)?) {
        Ok(answer) => answer,
        Err(err) => return Ok(Verdict::Failed(format!("{err:#}"))),
    };
    if variant.refused.is_some() {
        let at = format!("op {} (", ops.len());
        return Ok(match answer {
            Answer::Refused(err) if err.starts_with(&at) => Verdict::Match,
            Answer::Refused(err) => Verdict::Refused(err),
            Answer::Served(_) => Verdict::Accepted,
        });
    }
    let saved = match answer {
        Answer::Served(saved) => saved,
        Answer::Refused(err) => return Ok(Verdict::Refused(err)),
    };
    let theirs = match read_build(&saved.build_xml) {
        Ok(build) => build,
        Err(err) => return Ok(Verdict::Refused(format!("the saved build: {err:#}"))),
    };
    Ok(compare(&ours, &theirs, data))
}

/// How `ours` compares with `theirs`, the build PoB saved; inputs equal to a placeholder of PoB's
/// count as left out on both sides.
pub(crate) fn compare(ours: &Build, theirs: &Build, data: &GameData) -> Verdict {
    let (defaults, placeholders) = (data.config_defaults(), &theirs.config.placeholders);
    let state = |build| State::of(build, defaults, placeholders);
    let parts = state(ours).diff(&state(theirs));
    if parts.is_empty() {
        Verdict::Match
    } else {
        Verdict::Differ(parts)
    }
}

/// One op of `l6-ops.v1`.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum OpRecord {
    Alloc { node_id: u32 },
    Dealloc { node_id: u32 },
    AddMod { line: String },
    SetConfig { key: String, value: ConfigRecord },
    SetLevel { level: u8 },
    RemoveItem { slot: String },
    SetVariant { node_id: u32, effect_id: u32 },
}

/// A config value as JSON holds it.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
enum ConfigRecord {
    Boolean(bool),
    Number(f64),
    Text(String),
}

/// Reads an `l6-ops.v1` list.
pub fn ops_from_json(doc: &Value) -> Result<Vec<Op>> {
    let records: Vec<OpRecord> =
        serde_json::from_value(doc.clone()).context("reading an l6-ops.v1 list")?;
    records.into_iter().map(op).collect()
}

/// Writes `ops` as an `l6-ops.v1` list.
pub fn ops_to_json(ops: &[Op]) -> Result<Value> {
    let records = ops.iter().map(record).collect::<Result<Vec<_>>>()?;
    Ok(serde_json::to_value(records)?)
}

fn op(record: OpRecord) -> Result<Op> {
    Ok(match record {
        OpRecord::Alloc { node_id } => Op::Alloc(NodeId(node_id)),
        OpRecord::Dealloc { node_id } => Op::Dealloc(NodeId(node_id)),
        OpRecord::AddMod { line } => Op::AddMod(line),
        OpRecord::SetConfig { key, value } => Op::SetConfig {
            key,
            value: match value {
                ConfigRecord::Boolean(b) => ConfigValue::Boolean(b),
                ConfigRecord::Number(n) => ConfigValue::Number(n),
                ConfigRecord::Text(text) => ConfigValue::Text(text),
            },
        },
        OpRecord::SetLevel { level } => Op::SetLevel(
            Level::new(level).with_context(|| format!("level {level} is not 1 to 100"))?,
        ),
        OpRecord::RemoveItem { slot } => Op::RemoveItem(slot),
        OpRecord::SetVariant { node_id, effect_id } => Op::SetVariant {
            node: NodeId(node_id),
            effect: EffectId(effect_id),
        },
    })
}

fn record(op: &Op) -> Result<OpRecord> {
    Ok(match op {
        Op::Alloc(node) => OpRecord::Alloc { node_id: node.0 },
        Op::Dealloc(node) => OpRecord::Dealloc { node_id: node.0 },
        Op::AddMod(line) => OpRecord::AddMod { line: line.clone() },
        Op::SetConfig { key, value } => OpRecord::SetConfig {
            key: key.clone(),
            value: match value {
                ConfigValue::Boolean(b) => ConfigRecord::Boolean(*b),
                ConfigValue::Number(n) => ConfigRecord::Number(*n),
                ConfigValue::Text(text) => ConfigRecord::Text(text.clone()),
            },
        },
        Op::SetLevel(level) => OpRecord::SetLevel { level: level.get() },
        Op::RemoveItem(slot) => OpRecord::RemoveItem { slot: slot.clone() },
        Op::SetVariant { node, effect } => OpRecord::SetVariant {
            node_id: node.0,
            effect_id: effect.0,
        },
        other => bail!("{other:?} has no l6-ops.v1 form"),
    })
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use std::collections::BTreeSet;

    use serde_json::json;

    use super::*;
    use crate::schema::Schema;

    fn schema() -> Schema {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        Schema::load(&root, "l6-ops.v1").unwrap()
    }

    /// The example of docs/design/crosscheck.md §12.1.
    fn example() -> Value {
        json!([{"op": "alloc", "node_id": 123}, {"op": "dealloc", "node_id": 456},
               {"op": "add_mod", "line": "+20 to Strength"},
               {"op": "set_config", "key": "enemyIsBoss", "value": "Pinnacle"},
               {"op": "set_level", "level": 72}, {"op": "remove_item", "slot": "Helmet"}])
    }

    fn root() -> &'static Path {
        Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/.."))
    }

    fn kinds(ops: &[Op]) -> Vec<String> {
        let doc = ops_to_json(ops).unwrap();
        let ops = doc.as_array().unwrap().iter();
        ops.map(|op| op["op"].as_str().unwrap().to_owned())
            .collect()
    }

    #[test]
    fn variants_are_reproducible_apply_to_their_base_and_use_every_kind_of_op() {
        let data = load_data(root()).unwrap();
        let bases = bases(root(), &data).unwrap();
        let pools = Pools::new(&data, fixture_config(root(), &bases).unwrap());
        let (mut seen, mut refused_faults) = (BTreeSet::new(), BTreeSet::new());
        let mut coverage = Coverage::default();
        let (mut grown, mut detached) = (0, 0);
        for index in 0..DEFAULT_VARIANTS {
            let draw = || {
                let mut rng = Rng::new(7, index);
                let at = pick_base(&bases, &mut rng).unwrap();
                (
                    at,
                    generate::variant(&bases[at].build, &pools, &mut rng).unwrap(),
                )
            };
            let (at, variant) = draw();
            assert_eq!((at, &variant), (draw().0, &draw().1), "variant {index}");
            let base = &bases[at];
            grown += usize::from(base.build.passive_spec.nodes.len() >= GROWN_TREE);
            let max = generate::MAX_GROW + generate::MAX_OPS;
            assert!(
                (1..=max).contains(&variant.ops.len()),
                "{}: {variant:?}",
                base.id
            );
            let mut build = base.build.clone();
            for op in &variant.ops {
                build
                    .apply(op, pools.tree(), &mut RequestBudget::default())
                    .unwrap();
            }
            if let Some(op) = &variant.refused {
                let fault = generate::refusal(&build, op, pools.tree()).unwrap();
                assert!(generate::pob_refuses(fault), "{op:?}: {fault:?}");
                refused_faults.insert(format!("{fault:?}"));
            }
            coverage.record(&base.build, &variant, &data, pools.tree());
            seen.extend(kinds(&variant.ops));
            detached += (variant.ops.iter())
                .filter(|op| match op {
                    Op::Alloc(node) => data
                        .node(tc_data::NodeId::new(node.0))
                        .is_some_and(|node| node.free_allocate && node.linked.is_empty()),
                    _ => false,
                })
                .count();
        }
        let all = [
            "add_mod",
            "alloc",
            "dealloc",
            "remove_item",
            "set_config",
            "set_level",
        ];
        assert_eq!(seen.into_iter().collect::<Vec<_>>(), all);
        assert!(
            u64::try_from(grown).unwrap() * 2 > DEFAULT_VARIANTS,
            "{grown} of {DEFAULT_VARIANTS} variants on a grown tree"
        );
        assert!(detached > 0, "no alloc of a detached node");
        assert!(refused_faults.len() >= 3, "{refused_faults:?}");
        assert!(coverage.refused_deallocs_with_dependents > 0, "{coverage}");
        assert!(
            coverage.deallocs > 0 && coverage.refused_allocs > 0,
            "{coverage}"
        );
    }

    #[test]
    fn alloc_of_a_weapon_mastery_outside_weapon_sets_is_a_refusal_pob_shares() {
        let data = load_data(root()).unwrap();
        let tree = Tree::new(&data);
        let base = bases(root(), &data).unwrap().into_iter();
        let mut build = base
            .map(|base| base.build)
            .find(|build| build.passive_spec.nodes.contains(&NodeId(62386)))
            .unwrap();
        let inferred = Op::SetVariant {
            node: NodeId(635),
            effect: EffectId(20051),
        };
        for op in [inferred, Op::Alloc(NodeId(34463)), Op::Alloc(NodeId(50042))] {
            build
                .apply(&op, &tree, &mut RequestBudget::default())
                .unwrap();
        }
        let fault = generate::refusal(&build, &Op::Alloc(NodeId(8478)), &tree).unwrap();
        assert_eq!(fault, OpFault::OnlyWeaponSet);
        assert!(generate::pob_refuses(fault));
    }

    #[test]
    fn seeds_and_indices_give_different_variants() {
        let draws: std::collections::BTreeSet<u64> = [(0, 0), (0, 1), (1, 0), (1, 1)]
            .into_iter()
            .map(|(seed, index)| {
                let mut rng = Rng::new(seed, index);
                (0..4)
                    .map(|_| u64::try_from(rng.below(1 << 16).unwrap()).unwrap())
                    .sum()
            })
            .collect();
        assert_eq!(draws.len(), 4);
        assert_eq!(Rng::new(0, 0).below(0), None);
    }

    #[test]
    fn states_compare_equal_until_an_op_changes_a_part() {
        let data = load_data(root()).unwrap();
        let bases = bases(root(), &data).unwrap();
        let base = &bases
            .iter()
            .find(|b| b.id == "armour-warrior-l90")
            .unwrap()
            .build;
        assert_eq!(compare(base, base, &data), Verdict::Match);
        let tree = tc_build::Tree::new(&data);
        let changed = |op: Op| {
            let mut build = base.clone();
            build
                .apply(&op, &tree, &mut RequestBudget::default())
                .unwrap();
            compare(base, &build, &data)
        };
        let level = Op::SetLevel(Level::new(3).unwrap());
        assert_eq!(changed(level), Verdict::Differ(vec!["level"]));
        let add = Op::AddMod("+1 to Strength".into());
        assert_eq!(changed(add), Verdict::Differ(vec!["custom mods"]));
    }

    #[test]
    fn config_inputs_equal_to_their_default_state_are_left_out() {
        let data = load_data(root()).unwrap();
        let bases = bases(root(), &data).unwrap();
        let base = &bases
            .iter()
            .find(|b| b.id == "armour-warrior-l90")
            .unwrap()
            .build;
        let set = |key: &str, value: ConfigValue| {
            let mut build = base.clone();
            build.config.inputs.insert(key.to_owned(), value);
            compare(base, &build, &data)
        };
        let differ = Verdict::Differ(vec!["config inputs"]);
        let placeholder = base.config.placeholders["enemyLevel"];
        assert_eq!(
            set("enemyLevel", ConfigValue::Number(placeholder)),
            Verdict::Match
        );
        assert_eq!(
            set("enemyLevel", ConfigValue::Number(placeholder + 1.0)),
            differ
        );
        assert_eq!(set("enemyLevel", ConfigValue::Text("x".into())), differ);
        assert_eq!(
            set("noSuchOption", ConfigValue::Boolean(false)),
            Verdict::Match
        );
        assert_eq!(
            set("noSuchOption", ConfigValue::Text(String::new())),
            Verdict::Match
        );
        assert_eq!(
            set("noSuchOption", ConfigValue::Number(0.0)),
            Verdict::Match
        );
        assert_eq!(set("noSuchOption", ConfigValue::Boolean(true)), differ);
        let (key, default) = data.config_defaults().inputs.iter().next().unwrap();
        let default = match default {
            tc_data::ConfigInput::Number(n) => ConfigValue::Number(*n),
            tc_data::ConfigInput::Text(t) => ConfigValue::Text(t.to_string()),
            tc_data::ConfigInput::Boolean(b) => ConfigValue::Boolean(*b),
        };
        assert_eq!(set(key, default), Verdict::Match);
    }

    #[test]
    fn equipped_slots_are_those_of_the_active_set_with_an_item() {
        let xml = r#"<Items activeItemSet="2"><ItemSet id="1"><Slot name="Helmet" itemId="1"/></ItemSet>
            <ItemSet id="2"><Slot name="Helmet" itemId="0"/><Slot name="Gloves" itemId="3"/></ItemSet></Items>"#;
        let items = tc_build::parse(
            xml.as_bytes(),
            &Limits::default(),
            &mut RequestBudget::default(),
        )
        .unwrap();
        let equipped = state::equipped(Some(&items));
        assert_eq!(
            equipped.into_iter().collect::<Vec<_>>(),
            [("Gloves".to_owned(), "3".to_owned())]
        );
        assert!(state::equipped(None).is_empty());
    }

    #[test]
    fn arguments_set_the_seed_and_variant_count() {
        assert_eq!(parse_args(&[]).unwrap(), (0, DEFAULT_VARIANTS));
        let args = ["--variants", "5", "--seed", "9"];
        assert_eq!(parse_args(&args).unwrap(), (9, 5));
        for bad in [
            &["--seed"][..],
            &["--seed", "x"],
            &["--runs", "1"],
            &["--seed", "1", "2"],
        ] {
            assert!(parse_args(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn ops_round_trip_through_json_that_satisfies_the_schema() {
        let ops = ops_from_json(&example()).unwrap();
        assert_eq!(ops.len(), 6);
        assert_eq!(ops[4], Op::SetLevel(Level::new(72).unwrap()));
        let mut all = ops.clone();
        for value in [ConfigValue::Boolean(true), ConfigValue::Number(1.5)] {
            all.push(Op::SetConfig {
                key: "k".into(),
                value,
            });
        }
        all.push(Op::SetVariant {
            node: NodeId(635),
            effect: EffectId(20051),
        });
        let doc = ops_to_json(&all).unwrap();
        schema().validate(&doc).unwrap();
        assert_eq!(ops_from_json(&doc).unwrap(), all);
        assert_eq!(ops_to_json(&ops).unwrap(), example());
    }

    #[test]
    fn malformed_ops_are_rejected_by_the_reader_and_the_schema() {
        let schema = schema();
        for bad in [
            json!([{"op": "alloc"}]),
            json!([{"op": "alloc", "node_id": -1}]),
            json!([{"op": "alloc", "node_id": 1, "extra": 1}]),
            json!([{"op": "set_level", "level": 0}]),
            json!([{"op": "set_level", "level": 101}]),
            json!([{"op": "set_config", "key": "k", "value": [1]}]),
            json!([{"op": "jump"}]),
            json!([{"op": "set_variant", "node_id": 635}]),
            json!({"op": "alloc", "node_id": 1}),
        ] {
            assert!(ops_from_json(&bad).is_err(), "{bad}");
            assert!(schema.validate(&bad).is_err(), "{bad}");
        }
        for bad in [
            json!([{"op": "add_mod", "line": " "}]),
            json!([{"op": "add_mod", "line": "a\nb"}]),
            json!([{"op": "set_config", "key": "customMods", "value": "x"}]),
        ] {
            assert!(schema.validate(&bad).is_err(), "{bad}");
        }
    }
}
