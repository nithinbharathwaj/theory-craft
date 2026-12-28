//! Seeded L6 generators (docs/design/crosscheck.md §12.1): each variant is a base and an op list
//! drawn from data, every op valid for the build the earlier ops leave, and sometimes a last op
//! that build refuses, which PoB must refuse too.

use anyhow::{Context, Result};
use tc_build::{Build, BuildError, ConfigValue, Level, NodeId, Op, OpFault, Tree};
use tc_core::RequestBudget;
use tc_data::GameData;

use super::state;

/// The most mixed ops a variant has after its allocs.
pub(crate) const MAX_OPS: usize = 8;

/// The most allocs a variant starts with, so that later deallocs meet branches and loops.
pub(crate) const MAX_GROW: usize = 6;

/// One variant in every this many ends with a refused op.
const REFUSED_EVERY: usize = 3;

/// The item slots a refused `remove_item` names.
const SLOTS: [&str; 10] = [
    "Weapon 1",
    "Weapon 2",
    "Helmet",
    "Body Armour",
    "Gloves",
    "Boots",
    "Amulet",
    "Ring 1",
    "Ring 2",
    "Belt",
];

/// A variant's ops: those that apply, in order, and possibly a last one the build they leave
/// refuses.
#[derive(Debug, PartialEq)]
pub(crate) struct Variant {
    pub(crate) ops: Vec<Op>,
    pub(crate) refused: Option<Op>,
}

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Alloc,
    Dealloc,
    AddMod,
    SetConfig,
    SetLevel,
    RemoveItem,
}

impl Kind {
    pub(crate) fn lead(index: u64) -> Self {
        let at = u64::try_from(KINDS.len())
            .ok()
            .and_then(|len| usize::try_from(index % len).ok())
            .unwrap_or(0);
        KINDS[at].0
    }

    pub(crate) fn fits(self, base: &Build) -> bool {
        match self {
            Self::RemoveItem => !state::equipped(base.items.as_ref()).is_empty(),
            Self::Alloc | Self::Dealloc | Self::AddMod | Self::SetConfig | Self::SetLevel => true,
        }
    }
}

/// Up to [`MAX_GROW`] allocs, then 1 to [`MAX_OPS`] mixed ops for `base`, each applied before
/// the next is drawn, and in one variant of [`REFUSED_EVERY`] a refused last op. A kind with no op
/// valid for the build gives way to the next kind; the list ends early when none has one.
pub(crate) fn variant(
    base: &Build,
    pools: &Pools<'_>,
    lead: Kind,
    rng: &mut Rng,
) -> Result<Variant> {
    let grow = rng.below(MAX_GROW + 1).unwrap_or(0);
    let mixed = rng.below(MAX_OPS).unwrap_or(0) + 1;
    let total: usize = KINDS.iter().map(|(_, weight)| weight).sum();
    let mut build = base.clone();
    let mut ops = Vec::with_capacity(grow + mixed);
    for _ in 0..grow {
        let Some(op) = op(Kind::Alloc, &build, pools, rng) else {
            break;
        };
        apply(&mut build, &op, pools)?;
        ops.push(op);
    }
    let len = ops.len() + mixed;
    let mut lead = Some(lead);
    while ops.len() < len {
        let first = if let Some(kind) = lead.take() {
            KINDS.iter().position(|&(k, _)| k == kind).unwrap_or(0)
        } else {
            let mut draw = rng.below(total).unwrap_or(0);
            KINDS
                .iter()
                .position(|&(_, weight)| {
                    let hit = draw < weight;
                    draw = draw.saturating_sub(weight);
                    hit
                })
                .unwrap_or(0)
        };
        let mut chosen = None;
        for step in 0..KINDS.len() {
            let (kind, _) = KINDS[(first + step) % KINDS.len()];
            chosen = op(kind, &build, pools, rng);
            if chosen.is_some() {
                break;
            }
        }
        let Some(op) = chosen else { break };
        apply(&mut build, &op, pools)?;
        ops.push(op);
    }
    let refused = if rng.below(REFUSED_EVERY) == Some(0) {
        refused(&build, pools, rng)
    } else {
        None
    };
    Ok(Variant { ops, refused })
}

fn apply(build: &mut Build, op: &Op, pools: &Pools<'_>) -> Result<()> {
    build
        .apply(op, &pools.tree, &mut RequestBudget::default())
        .with_context(|| format!("a generated op does not apply: {op:?}"))
}

/// Why `op` is refused for `build`, if it is.
pub(crate) fn refusal(build: &Build, op: &Op, tree: &Tree) -> Option<OpFault> {
    match build.clone().apply(op, tree, &mut RequestBudget::default()) {
        Err(BuildError::InvalidOp(fault)) => Some(fault),
        _ => None,
    }
}

/// Whether PoB refuses an op `tc_build::ops` refuses with `fault`: the op names something PoB has
/// but cannot do in one step, or there is nothing to do. The other faults are kinds of node or
/// input `tc_build::ops` does not model, which PoB may well accept.
pub(crate) fn pob_refuses(fault: OpFault) -> bool {
    matches!(
        fault,
        OpFault::AlreadyAllocated
            | OpFault::NotAdjacent
            | OpFault::NotAllocated
            | OpFault::HasDependents
            | OpFault::NoItemSet
            | OpFault::UnknownSlot
            | OpFault::EmptySlot
    )
}

/// An op `build` refuses with a fault PoB refuses too ([`pob_refuses`]): an alloc of an allocated
/// node or one up to two links away, a dealloc of a node others depend on or of an unallocated
/// neighbour, or a `remove_item` of an empty slot. Half the time one next to a weapon-set node is chosen, if there is one.
fn refused(build: &Build, pools: &Pools<'_>, rng: &mut Rng) -> Option<Op> {
    let allocated: Vec<NodeId> = build.passive_spec.nodes.clone();
    let near = |from: &[NodeId]| -> Vec<NodeId> {
        let mut out: Vec<NodeId> = from
            .iter()
            .filter_map(|node| pools.data.node(tc_data::NodeId::new(node.0)))
            .flat_map(|node| node.linked.iter().map(|link| NodeId(link.get())))
            .chain(from.iter().copied())
            .collect();
        out.sort_unstable();
        out.dedup();
        out
    };
    let one = near(&allocated);
    let two = near(&one);
    let groups: [Vec<Op>; 3] = [
        two.iter().copied().map(Op::Alloc).collect(),
        one.iter().copied().map(Op::Dealloc).collect(),
        SLOTS
            .iter()
            .map(|slot| Op::RemoveItem((*slot).to_owned()))
            .collect(),
    ];
    let groups: Vec<Vec<Op>> = groups
        .into_iter()
        .map(|ops| {
            ops.into_iter()
                .filter(|op| refusal(build, op, &pools.tree).is_some_and(pob_refuses))
                .collect::<Vec<_>>()
        })
        .filter(|ops| !ops.is_empty())
        .collect();
    let sets = &build.passive_spec.weapon_sets;
    let near_set: Vec<&Op> = groups
        .iter()
        .flatten()
        .filter(|op| match op {
            Op::Alloc(node) | Op::Dealloc(node) => {
                near(&[*node]).iter().any(|id| sets.contains_key(id))
            }
            _ => false,
        })
        .collect();
    if !near_set.is_empty() && rng.below(2) == Some(0) {
        return rng.pick(&near_set).map(|op| (*op).clone());
    }
    let group = rng.pick(&groups)?;
    rng.pick(group).cloned()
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
