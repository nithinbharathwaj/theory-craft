//! The inventory, its changes between BASE and a pull request, and the selection of the two
//! named runs (docs/design/crosscheck.md §9.6).

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::str::FromStr;

use sha2::Digest as _;

use crate::Error;
use crate::driver::kinds::Kinds;
use crate::driver::{check_hex, check_id};
use crate::records::{ItemId, Level};

/// A sha256 digest, written as 64 lowercase hex digits.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Sha256([u8; 32]);

impl Sha256 {
    /// The digest of `bytes`.
    #[must_use]
    pub fn of(bytes: &[u8]) -> Self {
        Self(sha2::Sha256::digest(bytes).into())
    }
}

impl FromStr for Sha256 {
    type Err = Error;

    /// Fails with [`Error::Invalid`] for anything but 64 lowercase hex digits.
    fn from_str(text: &str) -> Result<Self, Error> {
        check_hex("sha256", text, 64)?;
        let mut digest = [0; 32];
        for (byte, pair) in digest.iter_mut().zip(text.as_bytes().as_chunks::<2>().0) {
            let pair =
                std::str::from_utf8(pair.as_slice()).map_err(|_| Error::invalid("sha256", text))?;
            *byte = u8::from_str_radix(pair, 16).map_err(|_| Error::invalid("sha256", text))?;
        }
        Ok(Self(digest))
    }
}

impl fmt::Display for Sha256 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|byte| write!(f, "{byte:02x}"))
    }
}

impl fmt::Debug for Sha256 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Sha256({self})")
    }
}

/// An inventory item: its level and id. Orders by level, then id.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ItemRef {
    /// The item's level.
    pub level: Level,
    /// The fixture id, or the L0 to L3 golden id.
    pub id: ItemId,
}

impl Ord for ItemRef {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.level.as_str(), self.id.as_str()).cmp(&(other.level.as_str(), other.id.as_str()))
    }
}

impl PartialOrd for ItemRef {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// An eval kind (crosscheck §14.5), an id as `kinds.toml` lists them.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EvalKind(String);

impl EvalKind {
    /// The kind as written.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl FromStr for EvalKind {
    type Err = Error;

    /// Fails with [`Error::Invalid`] for anything but `[a-z0-9][a-z0-9._-]{0,63}`.
    fn from_str(text: &str) -> Result<Self, Error> {
        check_id("eval kind", text)?;
        Ok(Self(text.to_owned()))
    }
}

/// What one inventory item is evaluated with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    /// The eval kind that answers it.
    pub kind: EvalKind,
    /// The sha256 of its input.
    pub input: Sha256,
    /// The sha256 of its expected results, its goldens.
    pub golden: Sha256,
}

/// A slice name, `[A-Za-z0-9][A-Za-z0-9._-]*` (crosscheck §6).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SliceName(String);

impl SliceName {
    /// The name as written.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl FromStr for SliceName {
    type Err = Error;

    /// Fails with [`Error::Invalid`] for a name outside `[A-Za-z0-9][A-Za-z0-9._-]*`.
    fn from_str(text: &str) -> Result<Self, Error> {
        let mut bytes = text.bytes();
        let ok = bytes.next().is_some_and(|b| b.is_ascii_alphanumeric())
            && bytes.all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'));
        if !ok {
            return Err(Error::invalid("slice name", text));
        }
        Ok(Self(text.to_owned()))
    }
}

/// A file of the scoring policy: a file the scoring of records reads (crosscheck §9.6). The list
/// is closed; a file scoring starts to read joins it in the same change.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PolicyFile {
    /// Tolerances and exclusions (§9.4).
    Tolerance,
    /// Approved numerics exceptions (§8.1).
    NumericsExceptions,
    /// Known divergences (§8.4).
    KnownDivergences,
    /// Collection closure, the closed prefixes (§5.1).
    Outputs,
    /// PoB's dispatch contract, which `dispatch` records are scored against (§7.3).
    Dispatch,
}

impl PolicyFile {
    /// Every policy file.
    pub const ALL: [Self; 5] = [
        Self::Tolerance,
        Self::NumericsExceptions,
        Self::KnownDivergences,
        Self::Outputs,
        Self::Dispatch,
    ];

    /// The file's path from the repository root.
    #[must_use]
    pub fn path(self) -> &'static str {
        match self {
            Self::Tolerance => "tests/crosscheck/tolerance.toml",
            Self::NumericsExceptions => "tests/crosscheck/numerics-exceptions.toml",
            Self::KnownDivergences => "tests/crosscheck/known-divergences.toml",
            Self::Outputs => "crates/core/stats/outputs.toml",
            Self::Dispatch => "tests/crosscheck/meta/dispatch.toml",
        }
    }
}

/// The inventory of one side of a pull request (crosscheck §9.6): every fixture and L0 to L3
/// golden id, every slice, and the scoring policy.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Inventory {
    /// The items.
    pub items: BTreeMap<ItemRef, Item>,
    /// The sha256 of each slice file, by slice name.
    pub slices: BTreeMap<SliceName, Sha256>,
    /// The sha256 of each policy file the side has, whole.
    pub policy: BTreeMap<PolicyFile, Sha256>,
}

/// How an entry differs between BASE and the pull request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// Only the pull request has it.
    Added,
    /// Only BASE has it.
    Retired,
    /// Both have it, with different content.
    Changed,
}

/// The part of an item that changed under an unchanged id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Aspect {
    /// Its eval kind.
    Kind,
    /// Its input: a same-id input change.
    Input,
    /// Its goldens.
    Golden,
}

/// How an item differs between BASE and the pull request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ItemChange {
    /// Only the pull request has it.
    Added,
    /// Only BASE has it.
    Retired,
    /// Both have it, with these parts changed.
    Changed(BTreeSet<Aspect>),
}

/// The inventory changes of a pull request (crosscheck §9.6). Each needs an inventory approval.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InventoryDiff {
    /// The added, retired and changed items.
    pub items: BTreeMap<ItemRef, ItemChange>,
    /// The added, retired and changed slices.
    pub slices: BTreeMap<SliceName, Change>,
    /// The added, retired and changed policy files.
    pub policy: BTreeMap<PolicyFile, Change>,
    /// The game data identities of BASE and the pull request, when they differ.
    pub data: Option<(Sha256, Sha256)>,
}

impl InventoryDiff {
    /// Whether the pull request changes nothing in the inventory.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
            && self.slices.is_empty()
            && self.policy.is_empty()
            && self.data.is_none()
    }
}

impl Inventory {
    /// The changes from `base` to `pr`.
    ///
    /// Spec: crosscheck.md §9.6.
    #[must_use]
    pub fn diff(base: &Self, pr: &Self) -> InventoryDiff {
        let items = changes(
            &base.items,
            &pr.items,
            ItemChange::Added,
            ItemChange::Retired,
            |old, new| {
                let aspects: BTreeSet<Aspect> = [
                    (Aspect::Kind, old.kind != new.kind),
                    (Aspect::Input, old.input != new.input),
                    (Aspect::Golden, old.golden != new.golden),
                ]
                .into_iter()
                .filter_map(|(aspect, changed)| changed.then_some(aspect))
                .collect();
                (!aspects.is_empty()).then_some(ItemChange::Changed(aspects))
            },
        );
        let slices = changes(
            &base.slices,
            &pr.slices,
            Change::Added,
            Change::Retired,
            |old, new| (old != new).then_some(Change::Changed),
        );
        let policy = changes(
            &base.policy,
            &pr.policy,
            Change::Added,
            Change::Retired,
            |old, new| (old != new).then_some(Change::Changed),
        );
        InventoryDiff {
            items,
            slices,
            policy,
            data: None,
        }
    }
}

impl RunInputs {
    /// The changes from `base` to `pr`: their inventories', and their game data's.
    ///
    /// Spec: crosscheck.md §9.6.
    #[must_use]
    pub fn diff(base: &Self, pr: &Self) -> InventoryDiff {
        InventoryDiff {
            data: (base.data != pr.data).then_some((base.data, pr.data)),
            ..Inventory::diff(&base.inventory, &pr.inventory)
        }
    }
}

/// The entries only `pr` has (`added`), only `base` has (`retired`), and the change `changed`
/// finds between two entries with one key, if any.
fn changes<K: Ord + Clone, V, C: Clone>(
    base: &BTreeMap<K, V>,
    pr: &BTreeMap<K, V>,
    added: C,
    retired: C,
    changed: impl Fn(&V, &V) -> Option<C>,
) -> BTreeMap<K, C> {
    let keys: BTreeSet<&K> = base.keys().chain(pr.keys()).collect();
    keys.into_iter()
        .filter_map(|key| {
            let change = match (base.get(key), pr.get(key)) {
                (None, Some(_)) => added.clone(),
                (Some(_), None) => retired.clone(),
                (Some(old), Some(new)) => changed(old, new)?,
                (None, None) => return None,
            };
            Some((key.clone(), change))
        })
        .collect()
}

/// Everything one side's run evaluates with: its inventory and its game data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunInputs {
    /// The inventory.
    pub inventory: Inventory,
    /// The sha256 of the game data the run mounts.
    pub data: Sha256,
}

/// The items each named run evaluates (crosscheck §9.6), in item order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Selection {
    /// The pull request changes no inputs, data, goldens or inventory: the two runs are
    /// identical and run once.
    Once(Vec<ItemRef>),
    /// The `regression` run over BASE's items and the `proposed` run over the pull request's.
    Twice {
        /// BASE's items.
        regression: Vec<ItemRef>,
        /// The pull request's items.
        proposed: Vec<ItemRef>,
    },
}

impl Selection {
    /// The items of the `regression` run.
    #[must_use]
    pub fn regression(&self) -> &[ItemRef] {
        match self {
            Self::Once(items)
            | Self::Twice {
                regression: items, ..
            } => items,
        }
    }
}

/// Selects the items of both named runs: on each side, the items whose eval kind BASE's driver
/// supports (crosscheck §14.5).
///
/// Spec: crosscheck.md §9.6.
#[must_use]
pub fn select(kinds: &Kinds, base: &RunInputs, pr: &RunInputs) -> Selection {
    let supported = |side: &RunInputs| {
        side.inventory
            .items
            .iter()
            .filter(|(_, item)| kinds.supports(item.kind.as_str()))
            .map(|(item, _)| item.clone())
            .collect()
    };
    if base == pr {
        Selection::Once(supported(base))
    } else {
        Selection::Twice {
            regression: supported(base),
            proposed: supported(pr),
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn item_ref(level: &str, id: &str) -> ItemRef {
        ItemRef {
            level: level.parse().unwrap(),
            id: id.parse().unwrap(),
        }
    }

    fn item(kind: &str, input: &str, golden: &str) -> Item {
        Item {
            kind: kind.parse().unwrap(),
            input: Sha256::of(input.as_bytes()),
            golden: Sha256::of(golden.as_bytes()),
        }
    }

    /// BASE's inventory: two L4 fixtures, an L0 golden id, one slice and one policy file.
    fn base() -> Inventory {
        Inventory {
            items: BTreeMap::from([
                (item_ref("L4", "a"), item("selftest", "a", "ga")),
                (item_ref("L4", "b"), item("selftest", "b", "gb")),
                (item_ref("L0", "moddb#1"), item("l0-moddb", "m", "m")),
            ]),
            slices: BTreeMap::from([("M1-19".parse().unwrap(), Sha256::of(b"s"))]),
            policy: BTreeMap::from([(PolicyFile::Tolerance, Sha256::of(b"tol"))]),
        }
    }

    fn kinds() -> Kinds {
        toml::from_str("schema = \"kinds.v1\"\nkinds = [\"selftest\"]").unwrap()
    }

    fn inputs(inventory: Inventory, data: &str) -> RunInputs {
        RunInputs {
            inventory,
            data: Sha256::of(data.as_bytes()),
        }
    }

    #[test]
    fn sha256_round_trips_as_lowercase_hex() {
        let empty = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
        assert_eq!(Sha256::of(b"").to_string(), empty);
        assert_eq!(empty.parse::<Sha256>().unwrap(), Sha256::of(b""));
        assert_eq!(format!("{:?}", Sha256::of(b"")), format!("Sha256({empty})"));
        for bad in [&empty.to_uppercase(), &empty[1..], "g".repeat(64).as_str()] {
            assert!(bad.parse::<Sha256>().is_err(), "{bad}");
        }
    }

    #[test]
    fn names_and_kinds_are_validated() {
        for good in ["M1-19", "L0-M1", "a.b_c"] {
            assert_eq!(good.parse::<SliceName>().unwrap().as_str(), good);
        }
        for bad in ["", "-a", ".a", "a/b", "a b"] {
            assert!(bad.parse::<SliceName>().is_err(), "{bad:?}");
        }
        assert_eq!(
            "l4-oracle".parse::<EvalKind>().unwrap().as_str(),
            "l4-oracle"
        );
        assert!("L4 Oracle".parse::<EvalKind>().is_err());
    }

    #[test]
    fn item_refs_order_by_level_then_id() {
        let mut refs = vec![
            item_ref("L4", "a"),
            item_ref("L0", "z"),
            item_ref("L4", "A"),
        ];
        refs.sort();
        assert_eq!(
            refs,
            [
                item_ref("L0", "z"),
                item_ref("L4", "A"),
                item_ref("L4", "a")
            ]
        );
    }

    #[test]
    fn inventory_changes_are_classified() {
        type Edit = fn(&mut Inventory);
        let changed = |aspects: &[Aspect]| ItemChange::Changed(aspects.iter().copied().collect());
        let a = item_ref("L4", "a");
        let cases: Vec<(&str, Edit, InventoryDiff)> = vec![
            ("unchanged", |_| (), InventoryDiff::default()),
            (
                "added fixture",
                |inv| {
                    drop(
                        inv.items
                            .insert(item_ref("L4", "c"), item("selftest", "c", "gc")),
                    )
                },
                InventoryDiff {
                    items: BTreeMap::from([(item_ref("L4", "c"), ItemChange::Added)]),
                    ..InventoryDiff::default()
                },
            ),
            (
                "retired golden id",
                |inv| drop(inv.items.remove(&item_ref("L0", "moddb#1"))),
                InventoryDiff {
                    items: BTreeMap::from([(item_ref("L0", "moddb#1"), ItemChange::Retired)]),
                    ..InventoryDiff::default()
                },
            ),
            (
                "same-id input change",
                |inv| inv.items.get_mut(&item_ref("L4", "a")).unwrap().input = Sha256::of(b"a2"),
                InventoryDiff {
                    items: BTreeMap::from([(a.clone(), changed(&[Aspect::Input]))]),
                    ..InventoryDiff::default()
                },
            ),
            (
                "golden and kind change",
                |inv| {
                    let item = inv.items.get_mut(&item_ref("L4", "a")).unwrap();
                    item.golden = Sha256::of(b"ga2");
                    item.kind = "l4-oracle".parse().unwrap();
                },
                InventoryDiff {
                    items: BTreeMap::from([(a, changed(&[Aspect::Kind, Aspect::Golden]))]),
                    ..InventoryDiff::default()
                },
            ),
            (
                "slices",
                |inv| {
                    inv.slices
                        .insert("M1-19".parse().unwrap(), Sha256::of(b"s2"));
                    inv.slices
                        .insert("M1-20".parse().unwrap(), Sha256::of(b"t"));
                },
                InventoryDiff {
                    slices: BTreeMap::from([
                        ("M1-19".parse().unwrap(), Change::Changed),
                        ("M1-20".parse().unwrap(), Change::Added),
                    ]),
                    ..InventoryDiff::default()
                },
            ),
        ];
        for (name, edit, expected) in cases {
            let mut pr = base();
            edit(&mut pr);
            let diff = Inventory::diff(&base(), &pr);
            assert_eq!(diff, expected, "{name}");
            assert_eq!(diff.is_empty(), name == "unchanged", "{name}");
        }
        let retired_slice = Inventory {
            slices: BTreeMap::new(),
            ..base()
        };
        let diff = Inventory::diff(&base(), &retired_slice);
        assert_eq!(
            diff.slices,
            BTreeMap::from([("M1-19".parse().unwrap(), Change::Retired)])
        );
    }

    #[test]
    fn run_inputs_diff_counts_a_game_data_change_as_an_inventory_change() {
        let same = RunInputs::diff(&inputs(base(), "d"), &inputs(base(), "d"));
        assert!(same.is_empty());
        let moved = RunInputs::diff(&inputs(base(), "d"), &inputs(base(), "d2"));
        assert_eq!(moved.data, Some((Sha256::of(b"d"), Sha256::of(b"d2"))));
        assert!(!moved.is_empty());
        assert_eq!(moved.items, BTreeMap::new());
    }

    #[test]
    fn nothing_changed_runs_once_over_supported_items() {
        let selection = select(&kinds(), &inputs(base(), "d"), &inputs(base(), "d"));
        assert_eq!(
            selection,
            Selection::Once(vec![item_ref("L4", "a"), item_ref("L4", "b")])
        );
        assert_eq!(
            selection.regression(),
            [item_ref("L4", "a"), item_ref("L4", "b")]
        );
    }

    #[test]
    fn any_input_data_or_inventory_change_runs_twice() {
        let supported = vec![item_ref("L4", "a"), item_ref("L4", "b")];
        let data_only = select(&kinds(), &inputs(base(), "d"), &inputs(base(), "d2"));
        assert_eq!(
            data_only,
            Selection::Twice {
                regression: supported.clone(),
                proposed: supported.clone(),
            }
        );
        let mut pr = base();
        pr.items.remove(&item_ref("L4", "b"));
        pr.items.get_mut(&item_ref("L4", "a")).unwrap().input = Sha256::of(b"a2");
        pr.items
            .insert(item_ref("L4", "c"), item("selftest", "c", "gc"));
        let selection = select(&kinds(), &inputs(base(), "d"), &inputs(pr, "d"));
        assert_eq!(
            selection,
            Selection::Twice {
                regression: supported,
                proposed: vec![item_ref("L4", "a"), item_ref("L4", "c")],
            }
        );
    }

    #[test]
    fn a_policy_only_change_runs_twice_with_a_non_empty_diff() {
        let mut pr = base();
        pr.policy
            .insert(PolicyFile::Tolerance, Sha256::of(b"looser"));
        pr.policy.insert(PolicyFile::Outputs, Sha256::of(b"o"));
        let diff = Inventory::diff(&base(), &pr);
        assert_eq!(
            diff,
            InventoryDiff {
                policy: BTreeMap::from([
                    (PolicyFile::Tolerance, Change::Changed),
                    (PolicyFile::Outputs, Change::Added),
                ]),
                ..InventoryDiff::default()
            }
        );
        let supported = vec![item_ref("L4", "a"), item_ref("L4", "b")];
        let selection = select(&kinds(), &inputs(base(), "d"), &inputs(pr, "d"));
        assert_eq!(
            selection,
            Selection::Twice {
                regression: supported.clone(),
                proposed: supported,
            }
        );
        let mut retired = base();
        retired.policy.clear();
        let diff = Inventory::diff(&base(), &retired);
        assert_eq!(
            diff.policy,
            BTreeMap::from([(PolicyFile::Tolerance, Change::Retired)])
        );
    }

    #[test]
    fn policy_files_name_their_paths() {
        let paths: BTreeSet<&str> = PolicyFile::ALL.iter().map(|file| file.path()).collect();
        assert_eq!(paths.len(), PolicyFile::ALL.len());
        assert!(paths.contains("tests/crosscheck/tolerance.toml"));
        assert!(paths.iter().all(|path| path.ends_with(".toml")));
    }
}
