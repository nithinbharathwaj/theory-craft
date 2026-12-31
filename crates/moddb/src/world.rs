//! The stores and actors a query can reach, and every mutation of them.

// Behaviour reference: Classes/ModStore.lua ModStoreClass:ModStore, getActor, NewMod, ReplaceMod,
// ConvertMod, ScaleAddMod, ScaleAddList, CopyList; Classes/ModDB.lua AddList, AddDB;
// Classes/ModList.lua AddList, MergeMod, MergeNewMod @ 0ed218c5

use std::mem::size_of;

use tc_core::budget::{BudgetExceeded, Counter, RequestBudget, reserve_vec};
use tc_core::model::{ActorLink, ModKind, ModName, ModValue, Modifier, OutputName, VarId};

use crate::scale::{Precision, Rounding, scaled};
use crate::store::{Entry, Map, Mods, Store, StoreClass, bucket_for, set};
use crate::value::arithmetic;
use crate::{Error, GemIds, ItemList, Operation};

/// A store of a [`World`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct StoreId(usize);

/// An actor of a [`World`]: the player, a minion or an enemy.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ActorId(usize);

/// What [`World::merge_mod`] does with a mod it does not merge (PoB's `skipNonAdditive`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unmerged {
    /// Append it to the store.
    Append,
    /// Drop it.
    Skip,
}

/// An actor's links to other actors, its main store, its output stats, its equipped items and,
/// for a minion, its monster tags.
#[derive(Debug, Default)]
struct Actor {
    links: Map<ActorLink, ActorId>,
    mod_db: Option<StoreId>,
    output: Map<OutputName, f64>,
    items: Option<ItemList>,
    monster_tags: Option<Box<[Box<str>]>>,
}

/// Every store and actor a query can reach, the precision table its arithmetic reads, and the gem
/// ids a transfigured `SkillName` tag matches by.
///
/// Stores and actors are only ever added, so an id stays valid for the world that made it. Ids
/// are plain indices and carry no world identity: an id from another world names this world's
/// store or actor at the same index, if there is one. The engine builds one world per
/// calculation and never mixes ids, and a world tag would need process-wide mutable state.
/// A child store belongs to its parent's actor, as in PoB.
///
/// Every mutation that grows the world reserves the growth from the request budget first, and
/// fails with [`Error::BudgetExceeded`] before changing anything. A mod's own heap
/// ([`Modifier::heap_bytes`]) belongs to whoever built it, who reserves it; a mod this crate
/// copies reserves it here.
#[derive(Debug)]
pub struct World {
    stores: Vec<Store>,
    actors: Vec<Actor>,
    pub(crate) precision: Precision,
    pub(crate) gem_ids: GemIds,
}

impl World {
    /// An empty world whose `More` and `ScaleAddMod` round with `precision`.
    #[must_use]
    pub fn new(precision: Precision) -> Self {
        Self {
            stores: Vec::new(),
            actors: Vec::new(),
            precision,
            gem_ids: GemIds::default(),
        }
    }

    /// The precision `More` and `ScaleAddMod` round with.
    #[must_use]
    pub fn precision(&self) -> &Precision {
        &self.precision
    }

    /// Sets the gem ids a transfigured `SkillName` tag matches by, replacing any earlier ones.
    /// Their heap belongs to whoever built them, who reserves it.
    pub fn set_gem_ids(&mut self, gem_ids: GemIds) {
        self.gem_ids = gem_ids;
    }

    /// Makes room for `actors` more actors and `stores` more stores, so that adding them
    /// reserves nothing and cannot fail on the budget.
    ///
    /// # Errors
    ///
    /// [`Error::BudgetExceeded`].
    pub fn reserve(
        &mut self,
        actors: usize,
        stores: usize,
        budget: &mut RequestBudget,
    ) -> Result<(), Error> {
        reserve_vec(&mut self.actors, actors, budget)?;
        reserve_vec(&mut self.stores, stores, budget)?;
        Ok(())
    }

    /// Adds an actor with no links, no main store and no stats.
    ///
    /// # Errors
    ///
    /// [`Error::BudgetExceeded`].
    pub fn add_actor(&mut self, budget: &mut RequestBudget) -> Result<ActorId, Error> {
        reserve_vec(&mut self.actors, 1, budget)?;
        self.actors.push(Actor::default());
        Ok(ActorId(self.actors.len() - 1))
    }

    /// Points `actor`'s `link` at `target`, replacing any earlier target.
    ///
    /// # Errors
    ///
    /// [`Error::UnknownActor`] when either actor is not in this world;
    /// [`Error::BudgetExceeded`].
    pub fn link(
        &mut self,
        actor: ActorId,
        link: ActorLink,
        target: ActorId,
        budget: &mut RequestBudget,
    ) -> Result<(), Error> {
        self.actor(target)?;
        Ok(set(
            &mut self.actor_mut(actor)?.links,
            link,
            target,
            budget,
        )?)
    }

    /// The actor `link` names from `actor`, as PoB's `getActor` finds it: `player` through the
    /// actor's own link, then its parent's, then its enemy's; any other link directly.
    #[must_use]
    pub fn resolve(&self, actor: ActorId, link: ActorLink) -> Option<ActorId> {
        let links = &self.actors.get(actor.0)?.links;
        let direct = links.get(&link).copied();
        if link != ActorLink::Player {
            return direct;
        }
        let player_of = |via: ActorLink| {
            let other = links.get(&via)?;
            self.actors
                .get(other.0)?
                .links
                .get(&ActorLink::Player)
                .copied()
        };
        direct
            .or_else(|| player_of(ActorLink::Parent))
            .or_else(|| player_of(ActorLink::Enemy))
    }

    /// Adds a root store of `class` for `actor`.
    ///
    /// # Errors
    ///
    /// [`Error::UnknownActor`] when `actor` is not in this world; [`Error::BudgetExceeded`].
    pub fn add_store(
        &mut self,
        actor: ActorId,
        class: StoreClass,
        budget: &mut RequestBudget,
    ) -> Result<StoreId, Error> {
        self.actor(actor)?;
        reserve_vec(&mut self.stores, 1, budget)?;
        self.stores.push(Store::new(class, actor, None));
        Ok(StoreId(self.stores.len() - 1))
    }

    /// Adds a store of `class` under `parent`, for the parent's actor.
    ///
    /// # Errors
    ///
    /// [`Error::UnknownStore`] when `parent` is not in this world; [`Error::BudgetExceeded`].
    pub fn add_child_store(
        &mut self,
        parent: StoreId,
        class: StoreClass,
        budget: &mut RequestBudget,
    ) -> Result<StoreId, Error> {
        let actor = self.store(parent)?.actor;
        reserve_vec(&mut self.stores, 1, budget)?;
        self.stores.push(Store::new(class, actor, Some(parent)));
        Ok(StoreId(self.stores.len() - 1))
    }

    /// Makes `store` the main store of `actor` (PoB's `actor.modDB`).
    ///
    /// # Errors
    ///
    /// [`Error::UnknownActor`] or [`Error::UnknownStore`] when either is not in this world.
    pub fn set_mod_db(&mut self, actor: ActorId, store: StoreId) -> Result<(), Error> {
        self.store(store)?;
        self.actor_mut(actor)?.mod_db = Some(store);
        Ok(())
    }

    /// The main store of `actor`, if it has one.
    #[must_use]
    pub fn mod_db(&self, actor: ActorId) -> Option<StoreId> {
        self.actors.get(actor.0)?.mod_db
    }

    /// The mods of ModDB `store` by name, each name's in insertion order; the names come in no
    /// particular order. Read-only: what a crosscheck compares with PoB's ModDB.
    ///
    /// # Errors
    ///
    /// [`Error::UnknownStore`]; [`Error::NotAModDb`] for a ModList.
    pub fn buckets(
        &self,
        store: StoreId,
    ) -> Result<impl Iterator<Item = (&ModName, impl Iterator<Item = &Modifier>)>, Error> {
        let Mods::ByName(buckets) = &self.store(store)?.mods else {
            return Err(Error::NotAModDb);
        };
        Ok(buckets
            .iter()
            .map(|(name, bucket)| (name, bucket.iter().map(|entry| &entry.modifier))))
    }

    /// The parent of `store`, if it has one. Read-only.
    ///
    /// # Errors
    ///
    /// [`Error::UnknownStore`].
    pub fn parent_of(&self, store: StoreId) -> Result<Option<StoreId>, Error> {
        Ok(self.store(store)?.parent)
    }

    /// The mods of ModList `store`, in insertion order. Read-only: what a crosscheck compares
    /// with PoB's ModList.
    ///
    /// # Errors
    ///
    /// [`Error::UnknownStore`]; [`Error::NotAModList`] for a ModDB.
    pub fn list_mods(&self, store: StoreId) -> Result<&[Modifier], Error> {
        match &self.store(store)?.mods {
            Mods::Flat(mods) => Ok(mods),
            Mods::ByName(_) => Err(Error::NotAModList),
        }
    }

    /// The conditions stored in `store` itself, in no particular order. Read-only.
    ///
    /// # Errors
    ///
    /// [`Error::UnknownStore`].
    pub fn conditions(
        &self,
        store: StoreId,
    ) -> Result<impl Iterator<Item = (&VarId, bool)>, Error> {
        let conditions = &self.store(store)?.conditions;
        Ok(conditions.iter().map(|(var, value)| (var, *value)))
    }

    /// The condition `var` stored in `store` itself, if it holds one. Read-only.
    ///
    /// # Errors
    ///
    /// [`Error::UnknownStore`].
    pub fn own_condition(&self, store: StoreId, var: &VarId) -> Result<Option<bool>, Error> {
        Ok(self.store(store)?.conditions.get(var).copied())
    }

    /// The multipliers stored in `store` itself, in no particular order. Read-only.
    ///
    /// # Errors
    ///
    /// [`Error::UnknownStore`].
    pub fn multipliers(
        &self,
        store: StoreId,
    ) -> Result<impl Iterator<Item = (&VarId, f64)>, Error> {
        let multipliers = &self.store(store)?.multipliers;
        Ok(multipliers.iter().map(|(var, value)| (var, *value)))
    }

    /// The output stats of `actor` that `GetStat` reads, in no particular order. Read-only.
    ///
    /// # Errors
    ///
    /// [`Error::UnknownActor`].
    pub fn stats(&self, actor: ActorId) -> Result<impl Iterator<Item = (&OutputName, f64)>, Error> {
        let output = &self.actor(actor)?.output;
        Ok(output.iter().map(|(name, value)| (name, *value)))
    }

    /// Sets an output stat of `actor`, which `GetStat` reads.
    ///
    /// # Errors
    ///
    /// [`Error::UnknownActor`] when `actor` is not in this world; [`Error::BudgetExceeded`] for a
    /// new stat.
    pub fn set_stat(
        &mut self,
        actor: ActorId,
        stat: OutputName,
        value: f64,
        budget: &mut RequestBudget,
    ) -> Result<(), Error> {
        Ok(set(
            &mut self.actor_mut(actor)?.output,
            stat,
            value,
            budget,
        )?)
    }

    /// Gives `actor` the item list `items` (PoB's `actor.itemList`), replacing any earlier one.
    /// Its heap belongs to whoever built it, who reserves it.
    ///
    /// # Errors
    ///
    /// [`Error::UnknownActor`] when `actor` is not in this world.
    pub fn set_items(&mut self, actor: ActorId, items: ItemList) -> Result<(), Error> {
        self.actor_mut(actor)?.items = Some(items);
        Ok(())
    }

    /// The item list of `actor`, if it has one.
    pub(crate) fn items(&self, actor: ActorId) -> Option<&ItemList> {
        self.actors.get(actor.0)?.items.as_ref()
    }

    /// Gives `actor` the monster tags `tags` (PoB's `actor.minionData.monsterTags`), replacing any
    /// earlier ones. Their heap belongs to whoever built them, who reserves it.
    ///
    /// # Errors
    ///
    /// [`Error::UnknownActor`] when `actor` is not in this world.
    pub fn set_monster_tags(&mut self, actor: ActorId, tags: Box<[Box<str>]>) -> Result<(), Error> {
        self.actor_mut(actor)?.monster_tags = Some(tags);
        Ok(())
    }

    /// The monster tags of `actor`, if it has any.
    pub(crate) fn monster_tags(&self, actor: ActorId) -> Option<&[Box<str>]> {
        self.actors.get(actor.0)?.monster_tags.as_deref()
    }

    /// Sets a condition stored in `store` itself.
    ///
    /// # Errors
    ///
    /// [`Error::UnknownStore`] when `store` is not in this world; [`Error::BudgetExceeded`] for a
    /// new var.
    pub fn set_condition(
        &mut self,
        store: StoreId,
        var: VarId,
        value: bool,
        budget: &mut RequestBudget,
    ) -> Result<(), Error> {
        Ok(set(
            &mut self.store_mut(store)?.conditions,
            var,
            value,
            budget,
        )?)
    }

    /// Sets a multiplier stored in `store` itself.
    ///
    /// # Errors
    ///
    /// [`Error::UnknownStore`] when `store` is not in this world; [`Error::BudgetExceeded`] for a
    /// new var.
    pub fn set_multiplier(
        &mut self,
        store: StoreId,
        var: VarId,
        value: f64,
        budget: &mut RequestBudget,
    ) -> Result<(), Error> {
        Ok(set(
            &mut self.store_mut(store)?.multipliers,
            var,
            value,
            budget,
        )?)
    }

    /// Empties `store` itself of its mods, conditions and multipliers, keeping its parent and
    /// class (PoB's `wipeTable` on `mods`, `conditions` and `multipliers`).
    ///
    /// # Errors
    ///
    /// [`Error::UnknownStore`] when `store` is not in this world.
    pub fn wipe_store(&mut self, store: StoreId) -> Result<(), Error> {
        let store = self.store_mut(store)?;
        store.mods = Mods::new(store.mods.class());
        store.conditions = Map::default();
        store.multipliers = Map::default();
        Ok(())
    }

    /// Clears every output stat of `actor`, which `GetStat` reads.
    ///
    /// # Errors
    ///
    /// [`Error::UnknownActor`] when `actor` is not in this world.
    pub fn clear_stats(&mut self, actor: ActorId) -> Result<(), Error> {
        self.actor_mut(actor)?.output = Map::default();
        Ok(())
    }

    /// Appends `modifier` to `store` (PoB's `AddMod` and `NewMod`).
    ///
    /// # Errors
    ///
    /// [`Error::UnknownStore`] when `store` is not in this world; [`Error::BudgetExceeded`].
    pub fn add_mod(
        &mut self,
        store: StoreId,
        modifier: Modifier,
        budget: &mut RequestBudget,
    ) -> Result<(), Error> {
        self.store_mut(store)?.mods.add(modifier, budget)?;
        Ok(())
    }

    /// Removes from ModList `store` each mod whose `keep` entry is `false`, and returns them in
    /// order (PoB's `t_remove` over a ModList's array part). Mods past the end of `keep` stay.
    ///
    /// # Errors
    ///
    /// [`Error::UnknownStore`]; [`Error::NotAModList`] for a ModDB.
    pub fn remove_mods(&mut self, store: StoreId, keep: &[bool]) -> Result<Vec<Modifier>, Error> {
        let Mods::Flat(mods) = &mut self.store_mut(store)?.mods else {
            return Err(Error::NotAModList);
        };
        let mut index = 0;
        let removed = mods
            .extract_if(.., |_| {
                let drop = !keep.get(index).copied().unwrap_or(true);
                index += 1;
                drop
            })
            .collect();
        Ok(removed)
    }

    /// Appends `mods` to `store` in order (PoB's `AddList`). This is also PoB's `CopyList`: the
    /// mods are moved in, so a copy is the caller's clone.
    ///
    /// # Errors
    ///
    /// [`Error::UnknownStore`] when `store` is not in this world; [`Error::BudgetExceeded`],
    /// which keeps the mods added before it.
    pub fn add_list(
        &mut self,
        store: StoreId,
        mods: impl IntoIterator<Item = Modifier>,
        budget: &mut RequestBudget,
    ) -> Result<(), Error> {
        let target = &mut self.store_mut(store)?.mods;
        for modifier in mods {
            target.add(modifier, budget)?;
        }
        Ok(())
    }

    /// Appends every mod of `from` to `store`, bucket by bucket and keeping each entry's
    /// `converted` mark (PoB's `AddDB`). Adding a store to itself doubles each bucket.
    ///
    /// # Errors
    ///
    /// [`Error::NotAModDb`] unless both stores are ModDBs; [`Error::UnknownStore`] when either
    /// is not in this world; [`Error::BudgetExceeded`] before anything is copied.
    pub fn add_db(
        &mut self,
        store: StoreId,
        from: StoreId,
        budget: &mut RequestBudget,
    ) -> Result<(), Error> {
        if self.store(store)?.mods.class() != StoreClass::ModDb {
            return Err(Error::NotAModDb);
        }
        let Mods::ByName(source) = &self.store(from)?.mods else {
            return Err(Error::NotAModDb);
        };
        let copies = source.values().flatten().fold(0_usize, |bytes, entry| {
            bytes.saturating_add(copy_bytes(&entry.modifier))
        });
        budget.reserve_bytes(copies)?;
        // Buckets are independent, so the order they are visited in reaches no result.
        let mut copied = Vec::new();
        reserve_vec(&mut copied, source.len(), budget)?;
        copied.extend(
            source
                .iter()
                .map(|(name, bucket)| (name.clone(), bucket.clone())),
        );
        if let Mods::ByName(target) = &mut self.store_mut(store)?.mods {
            for (name, entries) in &copied {
                bucket_for(target, name, entries.len(), budget)?;
            }
            for (name, entries) in copied {
                target.entry(name).or_default().extend(entries);
            }
        }
        Ok(())
    }

    /// Replaces the first mod with `modifier`'s name, type, flags, keyword flags and source in
    /// `store` or, failing that, its nearest ancestor that has one. With no such mod anywhere,
    /// appends `modifier` to `store`. Returns whether a mod was replaced.
    ///
    /// # Errors
    ///
    /// [`Error::UnknownStore`] when `store` is not in this world; [`Error::BudgetExceeded`] when
    /// it appends, or when a store's scan exceeds `Iterations`.
    pub fn replace_mod(
        &mut self,
        store: StoreId,
        modifier: Modifier,
        budget: &mut RequestBudget,
    ) -> Result<bool, Error> {
        self.first_in_chain(store, modifier, budget, |mods, modifier, budget| {
            budget.charge_iter(Counter::Iterations, mods.scan_len(&modifier.name))?;
            Ok(mods.replace(modifier))
        })
    }

    /// Converts the first unconverted mod named `old` with `modifier`'s type, flags, keyword
    /// flags and source, in `store` or its nearest ancestor that has one, into `modifier`. Each
    /// store converts as its class does (see [`StoreClass`]). With no such mod anywhere, appends
    /// `modifier` to `store`, unmarked. Returns whether a mod was converted.
    ///
    /// # Errors
    ///
    /// [`Error::UnknownStore`] when `store` is not in this world; [`Error::BudgetExceeded`],
    /// including a store's scan over `Iterations`.
    pub fn convert_mod(
        &mut self,
        store: StoreId,
        old: &ModName,
        modifier: Modifier,
        budget: &mut RequestBudget,
    ) -> Result<bool, Error> {
        self.first_in_chain(store, modifier, budget, |mods, modifier, budget| {
            budget.charge_iter(Counter::Iterations, mods.scan_len(old))?;
            mods.convert(old, modifier, budget)
        })
    }

    /// Appends `modifier` scaled by `scale` to `store`, and returns the mod it stored (PoB's
    /// `ScaleAddMod`).
    ///
    /// # Errors
    ///
    /// [`Error::NotANumber`] or [`Error::ScaledKey`] when a scaled value table does not hold a
    /// number at its scaled key; [`Error::UnknownStore`] when `store` is not in this world;
    /// [`Error::BudgetExceeded`].
    pub fn scale_add_mod(
        &mut self,
        store: StoreId,
        modifier: Modifier,
        scale: f64,
        rounding: Rounding,
        budget: &mut RequestBudget,
    ) -> Result<&Modifier, Error> {
        let modifier = scaled(modifier, scale, rounding, &self.precision)?;
        Ok(self.store_mut(store)?.mods.add(modifier, budget)?)
    }

    /// Appends `mods` to `store` in order, each scaled by `scale` as
    /// [`scale_add_mod`](Self::scale_add_mod) scales it (PoB's `ScaleAddList`). A mod that fails
    /// stops the list; the mods before it stay added, as in PoB.
    ///
    /// # Errors
    ///
    /// As [`scale_add_mod`](Self::scale_add_mod).
    pub fn scale_add_list(
        &mut self,
        store: StoreId,
        mods: impl IntoIterator<Item = Modifier>,
        scale: f64,
        rounding: Rounding,
        budget: &mut RequestBudget,
    ) -> Result<(), Error> {
        self.store(store)?;
        for modifier in mods {
            self.scale_add_mod(store, modifier, scale, rounding, budget)?;
        }
        Ok(())
    }

    /// Adds the value of a BASE, INC or MORE `modifier` to the first mod of `store` with the
    /// same name, type, flags, keyword flags and tags, whatever its source; otherwise appends
    /// `modifier` unless `unmerged` skips it (PoB's `MergeMod`, and `MergeNewMod`). The merged mod
    /// keeps the stored mod's source. Ancestors are not searched.
    ///
    /// # Errors
    ///
    /// [`Error::NotAModList`] for a ModDB; [`Error::NotANumber`] when either value is not a
    /// number or numeral string; [`Error::TaggedMod`] when deciding a match needs both mods' tags
    /// compared; [`Error::GappedTags`] when it needs the tag count of a mod with an empty tag
    /// slot; [`Error::UnknownStore`]; [`Error::BudgetExceeded`] when it appends, or when its
    /// scan exceeds `Iterations`.
    pub fn merge_mod(
        &mut self,
        store: StoreId,
        modifier: Modifier,
        unmerged: Unmerged,
        budget: &mut RequestBudget,
    ) -> Result<(), Error> {
        let Mods::Flat(list) = &mut self.store_mut(store)?.mods else {
            return Err(Error::NotAModList);
        };
        if matches!(modifier.kind, ModKind::Base | ModKind::Inc | ModKind::More) {
            budget.charge_iter(Counter::Iterations, list.len())?;
            for stored in list.iter_mut() {
                if same_params(stored, &modifier)? {
                    let sum = arithmetic(&stored.value, Operation::Merge)?
                        + arithmetic(&modifier.value, Operation::Merge)?;
                    stored.value = ModValue::Number(sum);
                    return Ok(());
                }
            }
        }
        if unmerged == Unmerged::Append {
            reserve_vec(list, 1, budget)?;
            list.push(modifier);
        }
        Ok(())
    }

    /// Offers `modifier` to `store`, then to each ancestor, until `apply` takes it (gives
    /// nothing back); appends it to `store` when none does. Returns whether one took it.
    fn first_in_chain(
        &mut self,
        store: StoreId,
        modifier: Modifier,
        budget: &mut RequestBudget,
        mut apply: impl FnMut(
            &mut Mods,
            Modifier,
            &mut RequestBudget,
        ) -> Result<Option<Modifier>, BudgetExceeded>,
    ) -> Result<bool, Error> {
        let mut modifier = modifier;
        let mut at = Some(store);
        while let Some(id) = at {
            let current = self.store_mut(id)?;
            match apply(&mut current.mods, modifier, budget)? {
                None => return Ok(true),
                Some(back) => modifier = back,
            }
            at = current.parent;
        }
        self.store_mut(store)?.mods.add(modifier, budget)?;
        Ok(false)
    }

    pub(crate) fn store(&self, id: StoreId) -> Result<&Store, Error> {
        self.stores.get(id.0).ok_or(Error::UnknownStore)
    }

    fn store_mut(&mut self, id: StoreId) -> Result<&mut Store, Error> {
        self.stores.get_mut(id.0).ok_or(Error::UnknownStore)
    }

    pub(crate) fn output(&self, actor: ActorId) -> Result<&Map<OutputName, f64>, Error> {
        Ok(&self.actor(actor)?.output)
    }

    fn actor(&self, id: ActorId) -> Result<&Actor, Error> {
        self.actors.get(id.0).ok_or(Error::UnknownActor)
    }

    fn actor_mut(&mut self, id: ActorId) -> Result<&mut Actor, Error> {
        self.actors.get_mut(id.0).ok_or(Error::UnknownActor)
    }
}

/// The bytes a copy of `modifier` allocates, at most: its bucket entry and its own heap.
fn copy_bytes(modifier: &Modifier) -> usize {
    size_of::<Entry>().saturating_add(modifier.heap_bytes())
}

/// PoB's `compareModParams`: name, type, flags, keyword flags and tags, but not the source or
/// value. Tag counts are Lua's `#`, which a gapped mod leaves undetermined. Tags are walked with
/// `ipairs` over `stored`'s visible tags: none means a match; comparing any needs PoB's
/// `formatTag`, so it fails closed.
// Behaviour reference: Modules/ModTools.lua modLib.compareModParams (lines 144-157) @ 868135ae
fn same_params(stored: &Modifier, new: &Modifier) -> Result<bool, Error> {
    if stored.name != new.name
        || stored.kind != new.kind
        || stored.flags.bits() != new.flags.bits()
        || stored.keyword_flags.bits() != new.keyword_flags.bits()
    {
        return Ok(false);
    }
    let (Some(stored_len), Some(new_len)) = (stored.lua_len(), new.lua_len()) else {
        return Err(Error::GappedTags);
    };
    if stored_len != new_len {
        Ok(false)
    } else if stored.visible().is_empty() {
        Ok(true)
    } else {
        Err(Error::TaggedMod)
    }
}

#[cfg(test)]
mod tests {
    use tc_core::canon;
    use tc_core::model::{KeywordFlags, ModFlags, ModValue};

    use super::*;
    use crate::QueryCfg;

    fn budget() -> RequestBudget {
        RequestBudget::default()
    }

    fn modifier(name: &str, value: f64, source: &str) -> Modifier {
        let json = format!(
            r#"{{"flags":0,"keywordFlags":0,"name":"{name}","source":"{source}","type":"BASE","value":{value}}}"#
        );
        Modifier::try_from(&canon::decode(json.as_bytes()).unwrap()).unwrap()
    }

    #[test]
    fn precision_is_the_one_the_world_was_built_with() {
        let mut precision = Precision::new(2).unwrap();
        precision
            .set(ModName::from_pob("Life"), ModKind::Base, 4)
            .unwrap();
        let world = World::new(precision);
        let digits = world
            .precision()
            .of(&ModName::from_pob("Life"), ModKind::Base);
        assert_eq!(digits, Some(4));
    }

    #[test]
    fn wipe_store_empties_only_the_store_itself_and_keeps_its_parent() {
        let mut budget = budget();
        let mut world = World::new(Precision::new(2).unwrap());
        let actor = world.add_actor(&mut budget).unwrap();
        let parent = world
            .add_store(actor, StoreClass::ModDb, &mut budget)
            .unwrap();
        let child = world
            .add_child_store(parent, StoreClass::ModDb, &mut budget)
            .unwrap();
        let var = VarId::from_pob("Var");
        for store in [parent, child] {
            let life = modifier("Life", 1.0, "S");
            world.add_mod(store, life, &mut budget).unwrap();
            world.set_condition(store, var, true, &mut budget).unwrap();
            world.set_multiplier(store, var, 2.0, &mut budget).unwrap();
        }
        world
            .set_stat(actor, OutputName::from_pob("Life"), 1.0, &mut budget)
            .unwrap();
        world.wipe_store(child).unwrap();
        world.clear_stats(actor).unwrap();

        assert_eq!(world.buckets(child).unwrap().count(), 0);
        assert_eq!(world.conditions(child).unwrap().count(), 0);
        assert_eq!(world.own_condition(child, &var), Ok(None));
        assert_eq!(world.own_condition(parent, &var), Ok(Some(true)));
        assert_eq!(world.multipliers(child).unwrap().count(), 0);
        assert_eq!(world.parent_of(child), Ok(Some(parent)));
        assert_eq!(world.buckets(parent).unwrap().count(), 1);
        assert_eq!(world.conditions(parent).unwrap().count(), 1);
        assert_eq!(world.multipliers(parent).unwrap().count(), 1);
        assert_eq!(world.stats(actor).unwrap().count(), 0);
        let life = [ModName::from_pob("Life")];
        let cfg = QueryCfg::default();
        let sum = world.sum(child, ModKind::Base, &cfg, &life, &mut budget);
        assert_eq!(sum, Ok(1.0));
    }

    #[test]
    fn remove_mods_takes_the_unkept_mods_in_order_and_refuses_a_mod_db() {
        let mut budget = budget();
        let mut world = World::new(Precision::new(2).unwrap());
        let actor = world.add_actor(&mut budget).unwrap();
        let list = world
            .add_store(actor, StoreClass::ModList, &mut budget)
            .unwrap();
        let mods = [1.0, 2.0, 3.0, 4.0].map(|value| modifier("Life", value, "S"));
        for m in &mods {
            world.add_mod(list, m.clone(), &mut budget).unwrap();
        }
        let removed = world.remove_mods(list, &[true, false, false]).unwrap();
        assert_eq!(removed, [mods[1].clone(), mods[2].clone()]);
        assert_eq!(
            world.list_mods(list).unwrap(),
            [mods[0].clone(), mods[3].clone()]
        );
        let db = world
            .add_store(actor, StoreClass::ModDb, &mut budget)
            .unwrap();
        assert_eq!(world.remove_mods(db, &[]), Err(Error::NotAModList));
    }

    #[test]
    fn buckets_give_each_names_mods_in_insertion_order_and_refuse_a_mod_list() {
        let mut budget = budget();
        let mut world = World::new(Precision::new(2).unwrap());
        let actor = world.add_actor(&mut budget).unwrap();
        let db = world
            .add_store(actor, StoreClass::ModDb, &mut budget)
            .unwrap();
        let list = world
            .add_store(actor, StoreClass::ModList, &mut budget)
            .unwrap();
        for (name, value) in [("Life", 2.0), ("Mana", 1.0), ("Life", 1.0)] {
            world
                .add_mod(db, modifier(name, value, "Base"), &mut budget)
                .unwrap();
        }
        let mut buckets: Vec<(String, Vec<f64>)> = world
            .buckets(db)
            .unwrap()
            .map(|(name, mods)| {
                let values = mods.map(|modifier| match modifier.value {
                    ModValue::Number(value) => value,
                    _ => f64::NAN,
                });
                (name.to_pob(), values.collect())
            })
            .collect();
        buckets.sort_by(|a, b| a.0.cmp(&b.0));
        let want = [
            ("Life".to_owned(), vec![2.0, 1.0]),
            ("Mana".to_owned(), vec![1.0]),
        ];
        assert_eq!(buckets, want);
        assert!(matches!(world.buckets(list).err(), Some(Error::NotAModDb)));
    }

    #[test]
    fn read_accessors_give_a_stores_own_contents_and_an_actors_stats() {
        let mut budget = budget();
        let mut world = World::new(Precision::new(2).unwrap());
        let actor = world.add_actor(&mut budget).unwrap();
        let db = world
            .add_store(actor, StoreClass::ModDb, &mut budget)
            .unwrap();
        let list = world
            .add_child_store(db, StoreClass::ModList, &mut budget)
            .unwrap();
        for value in [2.0, 1.0] {
            let life = modifier("Life", value, "Skill");
            world.add_mod(list, life, &mut budget).unwrap();
        }
        let var = VarId::from_pob("Moving");
        world.set_condition(list, var, true, &mut budget).unwrap();
        world.set_multiplier(db, var, 3.0, &mut budget).unwrap();
        let life = OutputName::from_pob("Life");
        world.set_stat(actor, life, 82.0, &mut budget).unwrap();
        assert_eq!(world.parent_of(list).unwrap(), Some(db));
        assert_eq!(world.parent_of(db).unwrap(), None);
        let values: Vec<_> = world
            .list_mods(list)
            .unwrap()
            .iter()
            .map(|m| m.value.clone())
            .collect();
        assert_eq!(values, [ModValue::Number(2.0), ModValue::Number(1.0)]);
        assert!(matches!(world.list_mods(db), Err(Error::NotAModList)));
        let conditions: Vec<_> = world.conditions(list).unwrap().collect();
        assert_eq!(conditions, [(&var, true)]);
        assert_eq!(world.multipliers(list).unwrap().count(), 0);
        assert_eq!(world.conditions(db).unwrap().count(), 0);
        let multipliers: Vec<_> = world.multipliers(db).unwrap().collect();
        assert_eq!(multipliers, [(&var, 3.0)]);
        assert_eq!(
            world.stats(actor).unwrap().collect::<Vec<_>>(),
            [(&life, 82.0)]
        );
        assert!(matches!(
            world.stats(ActorId(9)).err(),
            Some(Error::UnknownActor)
        ));
        assert!(matches!(
            world.multipliers(StoreId(9)).err(),
            Some(Error::UnknownStore)
        ));
    }

    /// `Condition` evaluation passes over PoB's `countsAsAll1H` weapon branch because an actor
    /// holds no weapon data. This exhaustive pattern stops compiling when [`Actor`] gains a
    /// field, so a new field must be checked against that branch in `tags/mod.rs` first.
    #[test]
    fn actor_holds_no_weapon_data() {
        let Actor {
            links,
            mod_db,
            output,
            items,
            monster_tags,
        } = Actor::default();
        assert!(links.is_empty() && mod_db.is_none() && output.is_empty());
        assert!(items.is_none() && monster_tags.is_none());
    }

    /// The values and `converted` marks stored under `name`, in order.
    fn stored(world: &World, store: StoreId, name: &str) -> Vec<(f64, bool)> {
        let name = ModName::from_pob(name);
        let number = |modifier: &Modifier| match modifier.value {
            ModValue::Number(x) => x,
            _ => panic!("not a number"),
        };
        match &world.store(store).unwrap().mods {
            Mods::ByName(buckets) => buckets.get(&name).map_or_else(Vec::new, |bucket| {
                let entries = bucket.iter();
                entries
                    .map(|entry| (number(&entry.modifier), entry.converted))
                    .collect()
            }),
            Mods::Flat(list) => list
                .iter()
                .filter(|modifier| modifier.name == name)
                .map(|modifier| (number(modifier), false))
                .collect(),
        }
    }

    fn world_with(class: StoreClass) -> (World, StoreId) {
        let mut world = World::new(Precision::new(1).unwrap());
        let actor = world.add_actor(&mut budget()).unwrap();
        let store = world.add_store(actor, class, &mut budget()).unwrap();
        (world, store)
    }

    #[test]
    fn merge_mod_adds_to_the_first_match_whatever_its_source() {
        let (mut world, list) = world_with(StoreClass::ModList);
        world
            .add_mod(list, modifier("Life", 1.0, "A"), &mut budget())
            .unwrap();
        world
            .add_mod(list, modifier("Life", 2.0, "B"), &mut budget())
            .unwrap();
        let merged = modifier("Life", 5.0, "C");
        world
            .merge_mod(list, merged, Unmerged::Append, &mut budget())
            .unwrap();
        assert_eq!(stored(&world, list, "Life"), [(6.0, false), (2.0, false)]);
        let Mods::Flat(mods) = &world.store(list).unwrap().mods else {
            panic!("not a mod list")
        };
        let first = mods.first().unwrap().source.as_ref().unwrap();
        assert_eq!(first.as_str(), "A");
    }

    #[test]
    fn merge_mod_appends_or_skips_what_it_cannot_merge() {
        let (mut world, list) = world_with(StoreClass::ModList);
        world
            .add_mod(list, modifier("Life", 1.0, "A"), &mut budget())
            .unwrap();
        let mut overriding = modifier("Life", 4.0, "A");
        overriding.kind = ModKind::Override;
        world
            .merge_mod(list, overriding.clone(), Unmerged::Skip, &mut budget())
            .unwrap();
        world
            .merge_mod(
                list,
                modifier("Mana", 3.0, "A"),
                Unmerged::Skip,
                &mut budget(),
            )
            .unwrap();
        assert_eq!(stored(&world, list, "Life"), [(1.0, false)]);
        assert_eq!(stored(&world, list, "Mana"), []);
        world
            .merge_mod(list, overriding, Unmerged::Append, &mut budget())
            .unwrap();
        world
            .merge_mod(
                list,
                modifier("Mana", 3.0, "A"),
                Unmerged::Append,
                &mut budget(),
            )
            .unwrap();
        assert_eq!(stored(&world, list, "Life"), [(1.0, false), (4.0, false)]);
        assert_eq!(stored(&world, list, "Mana"), [(3.0, false)]);
    }

    #[test]
    fn merge_mod_coerces_numerals_and_fails_closed() {
        let (mut world, db) = world_with(StoreClass::ModDb);
        let merge = |world: &mut World, store, modifier| {
            world.merge_mod(store, modifier, Unmerged::Append, &mut budget())
        };
        let not_a_list = merge(&mut world, db, modifier("Life", 1.0, "A"));
        assert_eq!(not_a_list, Err(Error::NotAModList));
        let (mut world, list) = world_with(StoreClass::ModList);
        let mut numeral = modifier("Life", 0.0, "A");
        numeral.value = ModValue::Str("2".into());
        world.add_mod(list, numeral, &mut budget()).unwrap();
        merge(&mut world, list, modifier("Life", 1.0, "B")).unwrap();
        assert_eq!(stored(&world, list, "Life"), [(3.0, false)]);
        let mut word = modifier("Mana", 0.0, "A");
        word.value = ModValue::Str("x".into());
        world.add_mod(list, word, &mut budget()).unwrap();
        let not_a_number = merge(&mut world, list, modifier("Mana", 1.0, "A"));
        let operation = Operation::Merge;
        assert_eq!(not_a_number, Err(Error::NotANumber { operation }));
        let tagged = r##"{"#1":{"type":"Condition","var":"X"},"flags":0,"keywordFlags":0,"name":"Rage","type":"BASE","value":1}"##;
        let tagged = Modifier::try_from(&canon::decode(tagged.as_bytes()).unwrap()).unwrap();
        world.add_mod(list, tagged.clone(), &mut budget()).unwrap();
        assert_eq!(merge(&mut world, list, tagged), Err(Error::TaggedMod));
    }

    fn decode(json: &str) -> Modifier {
        Modifier::try_from(&canon::decode(json.as_bytes()).unwrap()).unwrap()
    }

    #[test]
    fn merge_mod_appends_a_mod_whose_params_differ() {
        let tagged = decode(
            r##"{"#1":{"type":"Condition","var":"X"},"flags":0,"keywordFlags":0,"name":"Life","source":"A","type":"BASE","value":5}"##,
        );
        let incoming = |change: fn(&mut Modifier)| {
            let mut modifier = modifier("Life", 5.0, "A");
            change(&mut modifier);
            modifier
        };
        let cases = [
            ("kind", incoming(|m| m.kind = ModKind::Inc)),
            (
                "flags",
                incoming(|m| m.flags = ModFlags::from_bits_retain(1)),
            ),
            (
                "keyword flags",
                incoming(|m| m.keyword_flags = KeywordFlags::from_bits_retain(1)),
            ),
            ("tag count", tagged),
        ];
        for (case, merged) in cases {
            let (mut world, list) = world_with(StoreClass::ModList);
            world
                .add_mod(list, modifier("Life", 1.0, "A"), &mut budget())
                .unwrap();
            world
                .merge_mod(list, merged, Unmerged::Append, &mut budget())
                .unwrap();
            let want = [(1.0, false), (5.0, false)];
            assert_eq!(stored(&world, list, "Life"), want, "{case}");
        }
    }

    #[test]
    fn merge_mod_needs_lua_length_only_when_the_other_params_match() {
        let gapped = r##"{"#2":{"type":"Condition","var":"X"},"flags":0,"keywordFlags":0,"name":"Life","source":"A","type":"BASE","value":5}"##;
        let (mut world, list) = world_with(StoreClass::ModList);
        world
            .add_mod(list, modifier("Life", 1.0, "A"), &mut budget())
            .unwrap();
        let mut other_name = decode(gapped);
        other_name.name = ModName::from_pob("Mana");
        world
            .merge_mod(list, other_name, Unmerged::Append, &mut budget())
            .unwrap();
        assert_eq!(stored(&world, list, "Mana"), [(5.0, false)]);
        let merged = world.merge_mod(list, decode(gapped), Unmerged::Append, &mut budget());
        assert_eq!(merged, Err(Error::GappedTags));
        let (mut world, list) = world_with(StoreClass::ModList);
        world.add_mod(list, decode(gapped), &mut budget()).unwrap();
        let merged = world.merge_mod(
            list,
            modifier("Life", 1.0, "A"),
            Unmerged::Append,
            &mut budget(),
        );
        assert_eq!(merged, Err(Error::GappedTags));
    }

    #[test]
    fn merge_mod_does_not_search_the_parent() {
        let (mut world, parent) = world_with(StoreClass::ModList);
        let child = world
            .add_child_store(parent, StoreClass::ModList, &mut budget())
            .unwrap();
        world
            .add_mod(parent, modifier("Life", 1.0, "A"), &mut budget())
            .unwrap();
        let merged = modifier("Life", 5.0, "A");
        world
            .merge_mod(child, merged, Unmerged::Append, &mut budget())
            .unwrap();
        assert_eq!(stored(&world, parent, "Life"), [(1.0, false)]);
        assert_eq!(stored(&world, child, "Life"), [(5.0, false)]);
    }

    #[test]
    fn merge_mod_coerces_an_incoming_numeral_string() {
        let (mut world, list) = world_with(StoreClass::ModList);
        world
            .add_mod(list, modifier("Life", 1.0, "A"), &mut budget())
            .unwrap();
        let mut merged = modifier("Life", 0.0, "B");
        merged.value = ModValue::Str("2".into());
        world
            .merge_mod(list, merged, Unmerged::Append, &mut budget())
            .unwrap();
        assert_eq!(stored(&world, list, "Life"), [(3.0, false)]);
    }

    #[test]
    fn scale_add_list_stops_at_a_failing_mod_and_keeps_earlier_ones() {
        let (mut world, db) = world_with(StoreClass::ModDb);
        let failing = decode(
            r#"{"flags":0,"keywordFlags":0,"name":"Life","type":"BASE","value":{"keyOfScaledMod":"value","value":true}}"#,
        );
        let mods = [
            modifier("Life", 3.0, "A"),
            failing,
            modifier("Life", 5.0, "A"),
        ];
        let result = world.scale_add_list(db, mods, 2.0, Rounding::Truncate, &mut budget());
        let operation = Operation::Scale;
        assert_eq!(result, Err(Error::NotANumber { operation }));
        assert_eq!(stored(&world, db, "Life"), [(6.0, false)]);
    }

    #[test]
    fn scale_add_list_scales_each_mod_in_order() {
        let (mut world, db) = world_with(StoreClass::ModDb);
        let mods = [modifier("Life", 3.0, "A"), modifier("Life", 5.0, "A")];
        world
            .scale_add_list(db, mods.clone(), 2.0, Rounding::Truncate, &mut budget())
            .unwrap();
        world
            .scale_add_list(db, mods, 1.0, Rounding::Truncate, &mut budget())
            .unwrap();
        let want = [(6.0, false), (10.0, false), (3.0, false), (5.0, false)];
        assert_eq!(stored(&world, db, "Life"), want);
    }

    #[test]
    fn convert_mod_in_mod_db_moves_match_to_end_of_new_bucket_marked() {
        let (mut world, db) = world_with(StoreClass::ModDb);
        world
            .add_mod(db, modifier("Mana", 1.0, "A"), &mut budget())
            .unwrap();
        world
            .add_mod(db, modifier("Life", 2.0, "A"), &mut budget())
            .unwrap();
        let old = ModName::from_pob("Life");
        assert!(
            world
                .convert_mod(db, &old, modifier("Mana", 3.0, "A"), &mut budget())
                .unwrap()
        );
        assert_eq!(stored(&world, db, "Mana"), [(1.0, false), (3.0, true)]);
        assert_eq!(stored(&world, db, "Life"), []);
    }

    #[test]
    fn convert_mod_in_mod_db_skips_converted_and_appends_unmarked() {
        let (mut world, db) = world_with(StoreClass::ModDb);
        world
            .add_mod(db, modifier("Life", 1.0, "A"), &mut budget())
            .unwrap();
        let old = ModName::from_pob("Life");
        assert!(
            world
                .convert_mod(db, &old, modifier("Life", 2.0, "A"), &mut budget())
                .unwrap()
        );
        assert!(
            !world
                .convert_mod(db, &old, modifier("Life", 3.0, "A"), &mut budget())
                .unwrap()
        );
        assert_eq!(stored(&world, db, "Life"), [(2.0, true), (3.0, false)]);
    }

    #[test]
    fn convert_mod_in_mod_list_replaces_in_place_unmarked() {
        let (mut world, list) = world_with(StoreClass::ModList);
        world
            .add_mod(list, modifier("Life", 1.0, "A"), &mut budget())
            .unwrap();
        world
            .add_mod(list, modifier("Mana", 2.0, "A"), &mut budget())
            .unwrap();
        let old = ModName::from_pob("Life");
        assert!(
            world
                .convert_mod(list, &old, modifier("Mana", 3.0, "A"), &mut budget())
                .unwrap()
        );
        assert_eq!(stored(&world, list, "Mana"), [(3.0, false), (2.0, false)]);
    }

    #[test]
    fn replace_mod_falls_back_to_parent_then_appends_to_queried_store() {
        let (mut world, parent) = world_with(StoreClass::ModDb);
        let child = world
            .add_child_store(parent, StoreClass::ModList, &mut budget())
            .unwrap();
        world
            .add_mod(parent, modifier("Life", 1.0, "A"), &mut budget())
            .unwrap();
        assert!(
            world
                .replace_mod(child, modifier("Life", 2.0, "A"), &mut budget())
                .unwrap()
        );
        assert!(
            !world
                .replace_mod(child, modifier("Life", 3.0, "B"), &mut budget())
                .unwrap()
        );
        assert_eq!(stored(&world, parent, "Life"), [(2.0, false)]);
        assert_eq!(stored(&world, child, "Life"), [(3.0, false)]);
    }

    #[test]
    fn replace_mod_clears_the_converted_mark() {
        let (mut world, db) = world_with(StoreClass::ModDb);
        world
            .add_mod(db, modifier("Life", 1.0, "A"), &mut budget())
            .unwrap();
        let old = ModName::from_pob("Life");
        world
            .convert_mod(db, &old, modifier("Life", 5.0, "A"), &mut budget())
            .unwrap();
        assert_eq!(stored(&world, db, "Life"), [(5.0, true)]);
        world
            .replace_mod(db, modifier("Life", 2.0, "A"), &mut budget())
            .unwrap();
        assert_eq!(stored(&world, db, "Life"), [(2.0, false)]);
    }

    #[test]
    fn add_db_appends_buckets_with_marks_and_doubles_on_itself() {
        let (mut world, from) = world_with(StoreClass::ModDb);
        let to = world
            .add_child_store(from, StoreClass::ModDb, &mut budget())
            .unwrap();
        world
            .add_mod(from, modifier("Life", 1.0, "A"), &mut budget())
            .unwrap();
        world
            .add_mod(from, modifier("Mana", 0.0, "A"), &mut budget())
            .unwrap();
        let old = ModName::from_pob("Mana");
        world
            .convert_mod(from, &old, modifier("Life", 2.0, "A"), &mut budget())
            .unwrap();
        world
            .add_mod(to, modifier("Life", 3.0, "A"), &mut budget())
            .unwrap();
        world.add_db(to, from, &mut budget()).unwrap();
        world.add_db(from, from, &mut budget()).unwrap();
        assert_eq!(
            stored(&world, to, "Life"),
            [(3.0, false), (1.0, false), (2.0, true)]
        );
        let doubled = [(1.0, false), (2.0, true), (1.0, false), (2.0, true)];
        assert_eq!(stored(&world, from, "Life"), doubled);
    }

    #[test]
    fn add_db_with_a_mod_list_on_either_side_is_rejected() {
        let (mut world, db) = world_with(StoreClass::ModDb);
        let list = world
            .add_child_store(db, StoreClass::ModList, &mut budget())
            .unwrap();
        assert_eq!(world.add_db(list, db, &mut budget()), Err(Error::NotAModDb));
        assert_eq!(world.add_db(db, list, &mut budget()), Err(Error::NotAModDb));
    }

    #[test]
    fn scale_add_mod_stores_and_returns_the_scaled_mod() {
        let (mut world, list) = world_with(StoreClass::ModList);
        let stored_mod = world.scale_add_mod(
            list,
            modifier("Life", 9.0, "A"),
            0.5,
            Rounding::Truncate,
            &mut budget(),
        );
        assert_eq!(stored_mod.unwrap().value, ModValue::Number(4.0));
        assert_eq!(stored(&world, list, "Life"), [(4.0, false)]);
    }

    #[test]
    fn resolve_player_tries_own_link_then_parent_then_enemy() {
        let mut world = World::new(Precision::new(1).unwrap());
        let [player, minion, enemy, other] =
            [(); 4].map(|()| world.add_actor(&mut budget()).unwrap());
        world
            .link(enemy, ActorLink::Player, player, &mut budget())
            .unwrap();
        world
            .link(minion, ActorLink::Enemy, enemy, &mut budget())
            .unwrap();
        assert_eq!(world.resolve(minion, ActorLink::Player), Some(player));
        world
            .link(other, ActorLink::Player, other, &mut budget())
            .unwrap();
        world
            .link(minion, ActorLink::Parent, other, &mut budget())
            .unwrap();
        assert_eq!(world.resolve(minion, ActorLink::Player), Some(other));
        world
            .link(minion, ActorLink::Player, minion, &mut budget())
            .unwrap();
        assert_eq!(world.resolve(minion, ActorLink::Player), Some(minion));
        assert_eq!(world.resolve(minion, ActorLink::Minion), None);
    }

    #[test]
    fn ids_from_another_world_are_rejected() {
        let (_, foreign) = world_with(StoreClass::ModDb);
        let mut world = World::new(Precision::new(1).unwrap());
        assert_eq!(
            world.add_mod(foreign, modifier("Life", 1.0, "A"), &mut budget()),
            Err(Error::UnknownStore)
        );
        assert_eq!(
            world.add_child_store(foreign, StoreClass::ModDb, &mut budget()),
            Err(Error::UnknownStore)
        );
    }
}
