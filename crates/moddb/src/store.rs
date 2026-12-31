//! One mod store, PoB's ModDB or ModList, with its parent link, conditions and multipliers.
//!
//! The two classes keep their mods differently, and the differences that reach results live in
//! [`Mods`]: a ModDB keeps one bucket per name and a `converted` mark per entry, a ModList one
//! flat list whose entries are never marked.

// Behaviour reference: Classes/ModDB.lua AddMod, ReplaceModInternal, ConvertModInternal, AddDB;
// Classes/ModList.lua AddMod, ReplaceModInternal, ConvertModInternal @ 0ed218c5

use std::collections::HashMap;
use std::hash::{BuildHasherDefault, DefaultHasher};

use tc_core::budget::{BudgetExceeded, RequestBudget, reserve_map, reserve_vec};
use tc_core::model::{ModName, Modifier, VarId};

use crate::{ActorId, StoreId};

/// A hash map with a fixed hasher, so nothing about it varies between runs. Its iteration order
/// never reaches a result, and code must only look keys up, never iterate in an order that
/// matters: `StatId`, `VarId` and `OutputName` hash their interned ids, and those follow the
/// order names are first seen in the process.
pub(crate) type Map<K, V> = HashMap<K, V, BuildHasherDefault<DefaultHasher>>;

/// PoB's two store classes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StoreClass {
    /// `ModDB`: mods bucketed by name.
    ModDb,
    /// `ModList`: mods in one flat list.
    ModList,
}

/// A ModDB entry: the mod, and whether `ConvertMod` put it there.
#[derive(Clone, Debug)]
pub(crate) struct Entry {
    pub(crate) modifier: Modifier,
    pub(crate) converted: bool,
}

/// A stored mod as a query sees it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct EntryRef<'a> {
    pub(crate) modifier: &'a Modifier,
    pub(crate) converted: bool,
}

/// A store's mods, in the class's own layout.
#[derive(Debug)]
pub(crate) enum Mods {
    /// ModDB: one bucket per name, each in insertion order.
    ByName(Map<ModName, Vec<Entry>>),
    /// ModList: every mod in insertion order.
    Flat(Vec<Modifier>),
}

impl Mods {
    pub(crate) fn new(class: StoreClass) -> Self {
        match class {
            StoreClass::ModDb => Self::ByName(Map::default()),
            StoreClass::ModList => Self::Flat(Vec::new()),
        }
    }

    pub(crate) fn class(&self) -> StoreClass {
        match self {
            Self::ByName(_) => StoreClass::ModDb,
            Self::Flat(_) => StoreClass::ModList,
        }
    }

    /// Appends `modifier`: to its name's bucket, or to the list. Returns the stored mod.
    pub(crate) fn add(
        &mut self,
        modifier: Modifier,
        budget: &mut RequestBudget,
    ) -> Result<&Modifier, BudgetExceeded> {
        match self {
            Self::ByName(buckets) => {
                let bucket = bucket_for(buckets, &modifier.name, 1, budget)?;
                let entry = Entry {
                    modifier,
                    converted: false,
                };
                Ok(&bucket.push_mut(entry).modifier)
            }
            Self::Flat(list) => {
                reserve_vec(list, 1, budget)?;
                Ok(list.push_mut(modifier))
            }
        }
    }

    /// How many mods a query of `name` scans: the name's bucket, or the whole list.
    pub(crate) fn scan_len(&self, name: &ModName) -> usize {
        match self {
            Self::ByName(buckets) => buckets.get(name).map_or(0, Vec::len),
            Self::Flat(list) => list.len(),
        }
    }

    /// The entries named `name`, in the order every query visits them.
    pub(crate) fn named<'a>(&'a self, name: &ModName) -> impl Iterator<Item = EntryRef<'a>> {
        let (bucket, list): (&[Entry], &[Modifier]) = match self {
            Self::ByName(buckets) => (buckets.get(name).map_or(&[], Vec::as_slice), &[]),
            Self::Flat(list) => (&[], list),
        };
        let bucket = bucket.iter().map(|entry| EntryRef {
            modifier: &entry.modifier,
            converted: entry.converted,
        });
        let list = list
            .iter()
            .filter(move |modifier| modifier.name == *name)
            .map(|modifier| EntryRef {
                modifier,
                converted: false,
            });
        bucket.chain(list)
    }

    /// Puts `modifier` in place of the first mod with the same name, type, flags, keyword flags
    /// and source. Gives the mod back when there is none.
    pub(crate) fn replace(&mut self, modifier: Modifier) -> Option<Modifier> {
        let slot = match self {
            Self::ByName(buckets) => buckets
                .get_mut(&modifier.name)
                .and_then(|bucket| {
                    bucket
                        .iter_mut()
                        .find(|entry| same_slot(&entry.modifier, &modifier))
                })
                .map(|entry| {
                    entry.converted = false;
                    &mut entry.modifier
                }),
            Self::Flat(list) => list
                .iter_mut()
                .find(|stored| stored.name == modifier.name && same_slot(stored, &modifier)),
        };
        match slot {
            Some(slot) => {
                *slot = modifier;
                None
            }
            None => Some(modifier),
        }
    }

    /// Converts the first mod named `old` with the same type, flags, keyword flags and source
    /// into `modifier`. Gives the mod back when there is none.
    ///
    /// A ModDB skips mods it converted before, and moves the conversion to the end of the new
    /// name's bucket, marked converted. A ModList replaces the mod in place, unmarked.
    pub(crate) fn convert(
        &mut self,
        old: &ModName,
        modifier: Modifier,
        budget: &mut RequestBudget,
    ) -> Result<Option<Modifier>, BudgetExceeded> {
        match self {
            Self::ByName(buckets) => {
                let found = buckets.get(old).and_then(|bucket| {
                    bucket
                        .iter()
                        .position(|entry| !entry.converted && same_slot(&entry.modifier, &modifier))
                });
                let Some(at) = found else {
                    return Ok(Some(modifier));
                };
                bucket_for(buckets, &modifier.name, 1, budget)?;
                if let Some(bucket) = buckets.get_mut(old) {
                    bucket.remove(at);
                }
                if let Some(bucket) = buckets.get_mut(&modifier.name) {
                    bucket.push(Entry {
                        modifier,
                        converted: true,
                    });
                }
                Ok(None)
            }
            Self::Flat(list) => {
                match list
                    .iter_mut()
                    .find(|stored| stored.name == *old && same_slot(stored, &modifier))
                {
                    Some(slot) => {
                        *slot = modifier;
                        Ok(None)
                    }
                    None => Ok(Some(modifier)),
                }
            }
        }
    }
}

/// The bucket of `name`, with room for `additional` more entries reserved first: a new name
/// reserves its slot in the map and its bucket before either is added.
pub(crate) fn bucket_for<'b>(
    buckets: &'b mut Map<ModName, Vec<Entry>>,
    name: &ModName,
    additional: usize,
    budget: &mut RequestBudget,
) -> Result<&'b mut Vec<Entry>, BudgetExceeded> {
    if !buckets.contains_key(name) {
        reserve_map(buckets, 1, budget)?;
        let mut bucket = Vec::new();
        reserve_vec(&mut bucket, additional, budget)?;
        buckets.insert(name.clone(), bucket);
    }
    let bucket = buckets.entry(name.clone()).or_default();
    reserve_vec(bucket, additional, budget)?;
    Ok(bucket)
}

/// Sets `key` to `value` in `map`, reserving room first for a new key only.
pub(crate) fn set<K: Eq + std::hash::Hash, V>(
    map: &mut Map<K, V>,
    key: K,
    value: V,
    budget: &mut RequestBudget,
) -> Result<(), BudgetExceeded> {
    if let Some(slot) = map.get_mut(&key) {
        *slot = value;
        return Ok(());
    }
    reserve_map(map, 1, budget)?;
    map.insert(key, value);
    Ok(())
}

/// PoB's identity for `ReplaceMod` and `ConvertMod`, names aside: type, flags, keyword flags and
/// source. The value is not compared.
fn same_slot(stored: &Modifier, new: &Modifier) -> bool {
    stored.kind == new.kind
        && stored.flags.bits() == new.flags.bits()
        && stored.keyword_flags.bits() == new.keyword_flags.bits()
        && stored.source == new.source
}

/// One store: its mods, its parent, its actor and its own conditions and multipliers.
#[derive(Debug)]
pub(crate) struct Store {
    pub(crate) mods: Mods,
    pub(crate) parent: Option<StoreId>,
    pub(crate) actor: ActorId,
    pub(crate) conditions: Map<VarId, bool>,
    pub(crate) multipliers: Map<VarId, f64>,
}

impl Store {
    pub(crate) fn new(class: StoreClass, actor: ActorId, parent: Option<StoreId>) -> Self {
        Self {
            mods: Mods::new(class),
            parent,
            actor,
            conditions: Map::default(),
            multipliers: Map::default(),
        }
    }
}
