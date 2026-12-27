//! `cargo xtask crosscheck pathing`: tree pathing against PoB (PLAN M4-04, design note 0019 §7).
//! Seeded walks from the active L4 fixtures' builds make tree edits: an allocation along a path,
//! a deallocation with everything that goes with it, a variant switch, or an ascendancy change. `tc_build::pathing`
//! turns each into ops, which `tc_build::ops` applies; the live oracle makes the same edit as
//! PoB's tree view does, and the states must be equal. An allocation may take another path only
//! when it is as long and PoB applies our ops to the same state.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::Path;

use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use tc_build::pathing::{Paths, dealloc, set_ascendancy, set_variant};
use tc_build::{AscendancyId, Build, EffectId, NodeId, Op, Tree};
use tc_core::RequestBudget;
use tc_data::{GameData, NodeOptions};

use super::l6::generate::Rng;
use super::l6::{Base, Verdict, bases, compare, load_data, ops_to_json, read_build, resave};
use crate::harness::oracle::{Answer, Oracle};

const USAGE: &str = "usage: cargo xtask crosscheck pathing [--seed <u64>] [--steps <n>]";

const DEFAULT_STEPS: u64 = 500;

const WALK: usize = 10;

const SHORT: u32 = 3;

const VARIANT_BASE_EVERY: usize = 4;

const NO_JEWELS: &BTreeSet<NodeId> = &BTreeSet::new();

#[derive(Clone, Debug, PartialEq, Eq)]
enum Edit {
    Alloc(NodeId),
    Dealloc(NodeId),
    SetVariant(NodeId, EffectId),
    SetAscendancy(Option<AscendancyId>),
}

impl Edit {
    fn json(&self) -> Value {
        match self {
            Self::Alloc(node) => json!({"op": "alloc", "node_id": node.0}),
            Self::Dealloc(node) => json!({"op": "dealloc", "node_id": node.0}),
            Self::SetVariant(node, effect) => {
                json!({"op": "set_variant", "node_id": node.0, "effect_id": effect.0})
            }
            Self::SetAscendancy(Some(id)) => json!({"op": "set_ascendancy", "ascendancy": id.0}),
            Self::SetAscendancy(None) => json!({"op": "set_ascendancy"}),
        }
    }
}

impl fmt::Display for Edit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Alloc(node) => write!(f, "alloc {}", node.0),
            Self::Dealloc(node) => write!(f, "dealloc {}", node.0),
            Self::SetVariant(node, effect) => write!(f, "set_variant {} {}", node.0, effect.0),
            Self::SetAscendancy(id) => match id {
                Some(id) => write!(f, "set_ascendancy {}", id.0),
                None => f.write_str("set_ascendancy none"),
            },
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Outcome {
    Match,
    Tie,
    Mismatch(Verdict),
}

impl fmt::Display for Outcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Match => f.write_str("match"),
            Self::Tie => f.write_str("match (another path as long)"),
            Self::Mismatch(verdict) => write!(f, "{}", super::l6::printable(verdict)),
        }
    }
}

#[derive(Debug, Default)]
struct Tally {
    edits: BTreeMap<&'static str, usize>,
    multi_node: BTreeMap<&'static str, usize>,
    ties: usize,
}

impl Tally {
    fn record(&mut self, edit: &Edit, ops: &[Op]) {
        let kind = match edit {
            Edit::Alloc(_) => "alloc",
            Edit::Dealloc(_) => "dealloc",
            Edit::SetVariant(..) => "set_variant",
            Edit::SetAscendancy(_) => "set_ascendancy",
        };
        *self.edits.entry(kind).or_default() += 1;
        let tree_ops = ops
            .iter()
            .filter(|op| matches!(op, Op::Alloc(_) | Op::Dealloc(_)))
            .count();
        if tree_ops > 1 || (tree_ops > 0 && matches!(kind, "set_variant" | "set_ascendancy")) {
            *self.multi_node.entry(kind).or_default() += 1;
        }
    }
}

impl fmt::Display for Tally {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (kind, count) in &self.edits {
            let multi = self.multi_node.get(kind).copied().unwrap_or(0);
            write!(f, "{count} {kind} ({multi} changing more than one node), ")?;
        }
        write!(f, "{} ties", self.ties)
    }
}

/// Runs `cargo xtask crosscheck pathing` on the repository at `root`: prints each edit's outcome,
/// and the walk's ops before a mismatch, and fails unless every edit matches.
pub fn run(root: &Path, args: &[&str]) -> Result<()> {
    let (seed, steps) = parse_args(args)?;
    let data = load_data(root)?;
    let tree = Tree::new(&data);
    let committed = bases(root)?;
    let variant_bases: Vec<usize> = (0..committed.len())
        .filter(|&at| offers_variant(&committed[at].build, &tree, &data))
        .collect();
    let mut oracle = Oracle::start(root)?;
    let mut tally = Tally::default();
    let mut differing = load_states(&mut oracle, &data, &tree, &committed, seed, &mut tally)?;
    let mut loaded = BTreeMap::new();
    let mut done = 0;
    let mut walk = 0;
    while done < steps {
        let mut rng = Rng::new(seed, walk);
        walk += 1;
        let at = pick_base(committed.len(), &variant_bases, &mut rng)
            .context("there is no active L4 fixture")?;
        let base = match loaded.entry(at) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => match resave(&mut oracle, &committed[at]) {
                Ok(base) => entry.insert(base),
                Err(verdict) => {
                    println!("walk {walk} ({}, base): {verdict}", committed[at].id);
                    differing += 1;
                    done += 1;
                    continue;
                }
            },
        };
        let mut build = base.build.clone();
        let mut prior: Vec<Op> = Vec::new();
        for _ in 0..WALK {
            if done >= steps {
                break;
            }
            let Some((edit, ops)) = draw(&build, &tree, &data, &mut rng)? else {
                break;
            };
            done += 1;
            let mut ours = build.clone();
            for op in &ops {
                ours.apply(op, &tree, &mut RequestBudget::default())
                    .with_context(|| format!("{}: {edit}: applying {op:?}", base.id))?;
            }
            let outcome = check(&mut oracle, &data, base, &prior, &edit, &ops, &ours)?;
            println!("edit {done} ({}, walk {walk}, {edit}): {outcome}", base.id);
            tally.record(&edit, &ops);
            match outcome {
                Outcome::Match => {}
                Outcome::Tie => tally.ties += 1,
                Outcome::Mismatch(_) => {
                    println!("  ops before: {}", ops_to_json(&prior)?);
                    println!("  our ops: {}", ops_to_json(&ops)?);
                    differing += 1;
                    break;
                }
            }
            prior.extend(ops);
            build = ours;
        }
    }
    println!("checked: {tally}");
    ensure!(
        differing == 0,
        "{differing} of {done} edits (seed {seed}) leave different states"
    );
    Ok(())
}

/// Makes one allocation and one deallocation on each committed build PoB changes when loading it,
/// as committed, so the ops must first make PoB's load changes. Only the passive spec comes from
/// the committed build: PoB's resave settles the rest. Returns the number that differ.
fn load_states(
    oracle: &mut Oracle,
    data: &GameData,
    tree: &Tree,
    committed: &[Base],
    seed: u64,
    tally: &mut Tally,
) -> Result<usize> {
    let mut differing = 0;
    for (at, base) in committed.iter().enumerate() {
        let mut rng = Rng::new(seed, u64::MAX - u64::try_from(at)?);
        let allocs = allocs(&base.build, tree, data, &mut rng)?;
        let settles = |(_, ops): &(Edit, Vec<Op>)| !matches!(ops.first(), Some(Op::Alloc(_)));
        if !allocs.iter().any(settles) {
            continue;
        }
        let resaved = match resave(oracle, base) {
            Ok(resaved) => resaved,
            Err(verdict) => {
                println!("load state ({}, base): {verdict}", base.id);
                differing += 1;
                continue;
            }
        };
        for candidates in [allocs, deallocs(&base.build, tree)] {
            let Some((edit, ops)) = rng
                .below(candidates.len())
                .and_then(|i| candidates.into_iter().nth(i))
            else {
                continue;
            };
            let mut ours = base.build.clone();
            for op in &ops {
                ours.apply(op, tree, &mut RequestBudget::default())
                    .with_context(|| format!("{}: {edit}: applying {op:?}", base.id))?;
            }
            let mut whole = resaved.build.clone();
            whole.passive_spec = ours.passive_spec;
            let outcome = check(oracle, data, base, &[], &edit, &ops, &whole)?;
            println!("load state ({}, {edit}): {outcome}", base.id);
            tally.record(&edit, &ops);
            if let Outcome::Mismatch(_) = outcome {
                println!("  our ops: {}", ops_to_json(&ops)?);
                differing += 1;
            }
        }
    }
    Ok(differing)
}

fn parse_args(args: &[&str]) -> Result<(u64, u64)> {
    let (mut seed, mut steps) = (0, DEFAULT_STEPS);
    let mut rest = args;
    while let [flag, value, tail @ ..] = rest {
        let value: u64 = value.parse().with_context(|| USAGE.to_owned())?;
        match *flag {
            "--seed" => seed = value,
            "--steps" => steps = value,
            _ => bail!("{USAGE}"),
        }
        rest = tail;
    }
    ensure!(rest.is_empty(), "{USAGE}");
    Ok((seed, steps))
}

fn draw(
    build: &Build,
    tree: &Tree,
    data: &GameData,
    rng: &mut Rng,
) -> Result<Option<(Edit, Vec<Op>)>> {
    let first = match rng.below(10) {
        Some(0..5) => 0,
        Some(5..8) => 1,
        Some(8) => 2,
        _ => 3,
    };
    for step in 0..4 {
        let candidates = match (first + step) % 4 {
            0 => allocs(build, tree, data, rng)?,
            1 => deallocs(build, tree),
            3 => ascendancies(build, tree, data),
            _ => {
                let switches = switches(build, tree, data);
                if switches.is_empty() {
                    let mut variant_allocs = allocs(build, tree, data, rng)?;
                    variant_allocs.retain(|(edit, _)| is_variant_alloc(edit, data));
                    variant_allocs
                } else {
                    switches
                }
            }
        };
        if let Some(at) = rng.below(candidates.len()) {
            return Ok(candidates.into_iter().nth(at));
        }
    }
    Ok(None)
}

fn pick_base(count: usize, variant_bases: &[usize], rng: &mut Rng) -> Option<usize> {
    if rng.below(VARIANT_BASE_EVERY) == Some(0)
        && let Some(at) = rng.below(variant_bases.len())
    {
        return variant_bases.get(at).copied();
    }
    rng.below(count)
}

fn offers_variant(build: &Build, tree: &Tree, data: &GameData) -> bool {
    let Ok(paths) = Paths::new(build, tree, NO_JEWELS, &mut RequestBudget::default()) else {
        return false;
    };
    data.nodes()
        .iter()
        .filter(|node| matches!(node.options, NodeOptions::Variants(_)))
        .any(|node| {
            let id = NodeId(node.id.get());
            build.passive_spec.nodes.contains(&id) || paths.alloc(id).is_ok()
        })
}

fn is_variant_alloc(edit: &Edit, data: &GameData) -> bool {
    let Edit::Alloc(node) = edit else {
        return false;
    };
    data.node(tc_data::NodeId::new(node.0))
        .is_some_and(|node| matches!(node.options, NodeOptions::Variants(_)))
}

fn allocs(
    build: &Build,
    tree: &Tree,
    data: &GameData,
    rng: &mut Rng,
) -> Result<Vec<(Edit, Vec<Op>)>> {
    let paths = match Paths::new(build, tree, NO_JEWELS, &mut RequestBudget::default()) {
        Ok(paths) => paths,
        Err(_) => return Ok(Vec::new()),
    };
    let short = rng.below(2) == Some(0);
    let mut out = Vec::new();
    for node in data.nodes().iter().map(|node| NodeId(node.id.get())) {
        let Ok(ops) = paths.alloc(node) else { continue };
        let distance = paths
            .distance(node)
            .context("an allocated path has a distance")?;
        if !short || distance <= SHORT {
            out.push((Edit::Alloc(node), ops));
        }
    }
    Ok(out)
}

fn deallocs(build: &Build, tree: &Tree) -> Vec<(Edit, Vec<Op>)> {
    let mut nodes = build.passive_spec.nodes.clone();
    nodes.sort_unstable();
    nodes.dedup();
    nodes
        .into_iter()
        .filter_map(|node| {
            let ops = dealloc(build, tree, node, NO_JEWELS, &mut RequestBudget::default()).ok()?;
            Some((Edit::Dealloc(node), ops))
        })
        .collect()
}

fn switches(build: &Build, tree: &Tree, data: &GameData) -> Vec<(Edit, Vec<Op>)> {
    let spec = &build.passive_spec;
    let mut out = Vec::new();
    for &node in &spec.nodes {
        let Some(NodeOptions::Variants(variants)) =
            data.node(tc_data::NodeId::new(node.0)).map(|n| &n.options)
        else {
            continue;
        };
        let current = spec
            .variant_overrides
            .iter()
            .rev()
            .find(|o| o.node == node)
            .map(|o| o.effect);
        for effect in variants.iter().map(|(effect, _)| EffectId(effect.get())) {
            if Some(effect) == current {
                continue;
            }
            let budget = &mut RequestBudget::default();
            if let Ok(ops) = set_variant(build, tree, node, effect, NO_JEWELS, budget) {
                out.push((Edit::SetVariant(node, effect), ops));
            }
        }
    }
    out
}

/// Every change of the build's ascendancy, to another of its class's or to none, that pathing
/// turns into ops.
fn ascendancies(build: &Build, tree: &Tree, data: &GameData) -> Vec<(Edit, Vec<Op>)> {
    let spec = &build.passive_spec;
    let Some(class) = data.classes().iter().find(|c| c.id == spec.class.0) else {
        return Vec::new();
    };
    let choices = (class.ascendancies.iter())
        .map(|a| {
            a.internal_id
                .as_deref()
                .map(|id| AscendancyId(id.to_owned()))
        })
        .filter(|choice| choice != &spec.ascendancy);
    choices
        .filter_map(|choice| {
            let budget = &mut RequestBudget::default();
            let ops = set_ascendancy(build, tree, choice.as_ref(), NO_JEWELS, budget).ok()?;
            Some((Edit::SetAscendancy(choice), ops))
        })
        .collect()
}

fn check(
    oracle: &mut Oracle,
    data: &GameData,
    base: &Base,
    prior: &[Op],
    edit: &Edit,
    ops: &[Op],
    ours: &Build,
) -> Result<Outcome> {
    let theirs = match saved(oracle.edit(&base.xml, &ops_to_json(prior)?, &edit.json())) {
        Ok(theirs) => theirs,
        Err(verdict) => return Ok(Outcome::Mismatch(verdict)),
    };
    let verdict = compare(ours, &theirs, data);
    if verdict == Verdict::Match {
        return Ok(Outcome::Match);
    }
    let same_size = ours.passive_spec.nodes.len() == theirs.passive_spec.nodes.len();
    if !matches!(edit, Edit::Alloc(_)) || !same_size {
        return Ok(Outcome::Mismatch(verdict));
    }
    let mut all = prior.to_vec();
    all.extend_from_slice(ops);
    Ok(match saved(oracle.build(&base.xml, &ops_to_json(&all)?)) {
        Ok(applied) if compare(ours, &applied, data) == Verdict::Match => Outcome::Tie,
        Ok(_) | Err(_) => Outcome::Mismatch(verdict),
    })
}

fn saved(answer: Result<Answer<crate::harness::oracle::SavedBuild>>) -> Result<Build, Verdict> {
    match answer {
        Ok(Answer::Served(saved)) => read_build(&saved.build_xml)
            .map_err(|err| Verdict::Refused(format!("the saved build: {err:#}"))),
        Ok(Answer::Refused(err)) => Err(Verdict::Refused(err)),
        Err(err) => Err(Verdict::Failed(format!("{err:#}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root() -> &'static Path {
        Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/.."))
    }

    #[test]
    fn arguments_set_the_seed_and_step_count() {
        assert_eq!(parse_args(&[]).unwrap(), (0, DEFAULT_STEPS));
        assert_eq!(
            parse_args(&["--steps", "3", "--seed", "9"]).unwrap(),
            (9, 3)
        );
        assert!(parse_args(&["--variants", "3"]).is_err());
        assert!(parse_args(&["--seed"]).is_err());
    }

    #[test]
    fn edits_name_the_oracle_request_fields() {
        let switch = Edit::SetAscendancy(Some(AscendancyId("Duelist2".to_owned())));
        assert_eq!(
            switch.json(),
            json!({"op": "set_ascendancy", "ascendancy": "Duelist2"})
        );
        assert_eq!(switch.to_string(), "set_ascendancy Duelist2");
        assert_eq!(
            Edit::SetAscendancy(None).json(),
            json!({"op": "set_ascendancy"})
        );
        let edit = Edit::SetVariant(NodeId(635), EffectId(20051));
        assert_eq!(
            edit.json(),
            json!({"op": "set_variant", "node_id": 635, "effect_id": 20051})
        );
        assert_eq!(edit.to_string(), "set_variant 635 20051");
        assert_eq!(
            Edit::Dealloc(NodeId(4)).json(),
            json!({"op": "dealloc", "node_id": 4})
        );
    }

    #[test]
    fn walks_draw_every_kind_of_edit_and_their_ops_apply() {
        let data = load_data(root()).unwrap();
        let tree = Tree::new(&data);
        let bases = bases(root()).unwrap();
        let variant_bases: Vec<usize> = (0..bases.len())
            .filter(|&at| offers_variant(&bases[at].build, &tree, &data))
            .collect();
        assert!(!variant_bases.is_empty());
        let mut seen = BTreeMap::new();
        for walk in 0..40 {
            let mut rng = Rng::new(7, walk);
            let base = &bases[pick_base(bases.len(), &variant_bases, &mut rng).unwrap()];
            let mut build = base.build.clone();
            for _ in 0..4 {
                let Some((edit, ops)) = draw(&build, &tree, &data, &mut rng).unwrap() else {
                    break;
                };
                for op in &ops {
                    build
                        .apply(op, &tree, &mut RequestBudget::default())
                        .unwrap();
                }
                let kind = edit.json()["op"].as_str().unwrap().to_owned();
                *seen.entry(kind).or_insert(0) += 1;
            }
        }
        assert_eq!(
            seen.keys().map(String::as_str).collect::<Vec<_>>(),
            ["alloc", "dealloc", "set_ascendancy", "set_variant"],
            "{seen:?}"
        );
    }
}
