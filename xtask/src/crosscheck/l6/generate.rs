//! Seeded L6 generators (docs/design/crosscheck.md §12.1): each variant is a base and an op list
//! drawn from data, every op valid for the build the earlier ops leave.

use anyhow::{Context, Result};
use tc_build::{Build, ConfigValue, Level, NodeId, Op, Tree};
use tc_core::RequestBudget;
use tc_data::GameData;

use super::state;

/// The most ops a variant has.
pub(crate) const MAX_OPS: usize = 8;

/// A SplitMix64 generator: small, seedable and the same on every platform.
#[derive(Debug, Clone)]
pub(crate) struct Rng(u64);

impl Rng {
    /// The generator of variant `index` of the run seeded with `seed`.
    pub(crate) fn new(seed: u64, index: u64) -> Self {
        let mut rng = Self(seed);
        Self(rng.next().wrapping_add(index))
    }

    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// An index below `len`, or `None` when `len` is 0.
    pub(crate) fn below(&mut self, len: usize) -> Option<usize> {
        let len_u64 = u64::try_from(len).ok().filter(|&n| n > 0)?;
        usize::try_from(self.next() % len_u64).ok()
    }

    fn pick<'a, T>(&mut self, items: &'a [T]) -> Option<&'a T> {
        items.get(self.below(items.len())?)
    }
}

/// What the generators draw from: the mod lines PoB parses in full, the config inputs the
/// fixtures set, and the passive tree.
#[derive(Debug)]
pub(crate) struct Pools<'d> {
    data: &'d GameData,
    tree: Tree,
    mod_lines: Vec<String>,
    config: Vec<(String, ConfigValue)>,
}

impl<'d> Pools<'d> {
    /// The pools of `data`, with `config`, the inputs the fixtures set, sorted and without
    /// repeats.
    pub(crate) fn new(data: &'d GameData, mut config: Vec<(String, ConfigValue)>) -> Self {
        let oracle = data.oracle();
        let mod_lines = oracle
            .origins()
            .map(|(line, _)| line)
            .filter(|line| !line.contains(['\n', '\r']) && !line.trim().is_empty())
            .filter(|line| {
                oracle.lookup(line).is_ok_and(|answer| {
                    answer.extra.is_none() && answer.mods.as_ref().is_some_and(|m| !m.is_empty())
                })
            })
            .map(str::to_owned)
            .collect();
        config.sort_by(|a, b| {
            a.0.cmp(&b.0)
                .then(format!("{:?}", a.1).cmp(&format!("{:?}", b.1)))
        });
        config.dedup();
        Self {
            data,
            tree: Tree::new(data),
            mod_lines,
            config,
        }
    }

    pub(crate) fn tree(&self) -> &Tree {
        &self.tree
    }
}

/// The kinds of op, each with its weight in the draw.
const KINDS: [(Kind, usize); 6] = [
    (Kind::Alloc, 4),
    (Kind::Dealloc, 2),
    (Kind::AddMod, 2),
    (Kind::SetConfig, 2),
    (Kind::SetLevel, 1),
    (Kind::RemoveItem, 1),
];

#[derive(Debug, Clone, Copy)]
enum Kind {
    Alloc,
    Dealloc,
    AddMod,
    SetConfig,
    SetLevel,
    RemoveItem,
}

/// A list of 1 to [`MAX_OPS`] ops for `base`, each applied before the next is drawn. A kind with
/// no op valid for the build gives way to the next kind; the list ends early when none has one.
pub(crate) fn variant(base: &Build, pools: &Pools<'_>, rng: &mut Rng) -> Result<Vec<Op>> {
    let len = rng.below(MAX_OPS).unwrap_or(0) + 1;
    let total: usize = KINDS.iter().map(|(_, weight)| weight).sum();
    let mut build = base.clone();
    let mut ops = Vec::with_capacity(len);
    while ops.len() < len {
        let mut draw = rng.below(total).unwrap_or(0);
        let first = KINDS
            .iter()
            .position(|&(_, weight)| {
                let hit = draw < weight;
                draw = draw.saturating_sub(weight);
                hit
            })
            .unwrap_or(0);
        let mut chosen = None;
        for step in 0..KINDS.len() {
            let (kind, _) = KINDS[(first + step) % KINDS.len()];
            chosen = op(kind, &build, pools, rng);
            if chosen.is_some() {
                break;
            }
        }
        let Some(op) = chosen else { break };
        build
            .apply(&op, &pools.tree, &mut RequestBudget::default())
            .with_context(|| format!("a generated op does not apply: {op:?}"))?;
        ops.push(op);
    }
    Ok(ops)
}

/// An op of `kind` valid for `build`, if there is one.
fn op(kind: Kind, build: &Build, pools: &Pools<'_>, rng: &mut Rng) -> Option<Op> {
    match kind {
        Kind::Alloc => {
            let allocated = &build.passive_spec.nodes;
            let mut linked: Vec<NodeId> = allocated
                .iter()
                .filter_map(|node| pools.data.node(tc_data::NodeId::new(node.0)))
                .flat_map(|node| node.linked.iter().map(|link| NodeId(link.get())))
                .collect();
            linked.sort_unstable();
            linked.dedup();
            valid(build, pools, linked.into_iter().map(Op::Alloc), rng)
        }
        Kind::Dealloc => {
            let mut nodes = build.passive_spec.nodes.clone();
            nodes.sort_unstable();
            nodes.dedup();
            valid(build, pools, nodes.into_iter().map(Op::Dealloc), rng)
        }
        Kind::AddMod => rng.pick(&pools.mod_lines).cloned().map(Op::AddMod),
        Kind::SetConfig => rng.pick(&pools.config).map(|(key, value)| Op::SetConfig {
            key: key.clone(),
            value: value.clone(),
        }),
        Kind::SetLevel => {
            let levels: Vec<Level> = (1..=100)
                .filter_map(Level::new)
                .filter(|&level| level != build.level)
                .collect();
            rng.pick(&levels).copied().map(Op::SetLevel)
        }
        Kind::RemoveItem => {
            let slots = state::equipped(build.items.as_ref()).into_keys();
            valid(build, pools, slots.map(Op::RemoveItem), rng)
        }
    }
}

/// One of `candidates` that applies to `build`.
fn valid(
    build: &Build,
    pools: &Pools<'_>,
    candidates: impl Iterator<Item = Op>,
    rng: &mut Rng,
) -> Option<Op> {
    let applies: Vec<Op> = candidates
        .filter(|op| {
            build
                .clone()
                .apply(op, &pools.tree, &mut RequestBudget::default())
                .is_ok()
        })
        .collect();
    rng.pick(&applies).cloned()
}
