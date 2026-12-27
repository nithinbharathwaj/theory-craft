//! Every query of a store: the traversal, the filter each store applies, and the arithmetic each
//! query folds the visited mods with.

use std::borrow::Cow;
use std::sync::Arc;
use std::{iter, slice};

use tc_core::model::{
    ActorLink, KeywordFlags, ModFlags, ModKind, ModName, ModValue, Modifier, OutputName, VarId,
};

use crate::scale::{power_of_ten, round_to_hundredths};
use crate::store::{EntryRef, Map, Store, StoreClass};
use tc_core::budget::RequestBudget;

use crate::tags::{self, Depth, GlobalLimits, metered};
use crate::value::{arithmetic, lua_eq, truthy};
use crate::{CfgForm, EquippedItem, Error, Operation, SkillCfg, StoreId, World};

/// PoB's limit on the names of one query (`nameAt`).
const MAX_NAMES: usize = 8;

/// The settings of one query: the part of PoB's `cfg` that queries and tags read.
///
/// The default is PoB's `nil` cfg: no flags, no keyword flags, no source filter, no skill.
/// [`QueryCfg::table`] is an empty cfg table, and a cfg with anything set is a table too (see
/// [`QueryCfg::form`]).
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct QueryCfg {
    /// The query's mod flags; a mod matches when it has no flag outside them (`cfg.flags`).
    pub flags: ModFlags,
    /// The query's keyword flags (`cfg.keywordFlags`). Queries read `None` as no flags; a
    /// `KeywordFlagAnd` tag drops the mod on it.
    pub keyword_flags: Option<KeywordFlags>,
    /// A source category, or for a ModDB's `Sum` a whole source, that mods must come from
    /// (`cfg.source`).
    pub source: Option<String>,
    /// Whether a ModDB's `Flag`, and so `GetCondition`, ignores [`source`](Self::source)
    /// (`cfg.ignoreSourceInCheckConditions`). A ModList never does.
    pub ignore_source_in_conditions: bool,
    /// The actor the query is made for, which an `ActorCondition` tag without a var matches
    /// (`cfg.actor`).
    pub actor: Option<ActorLink>,
    /// The skill the query is for, which the skill-matching tags read.
    pub skill: SkillCfg,
    /// `cfg.item`: the item an `ItemCondition` tag reads when the actor has none in its slot.
    pub item: Option<Arc<dyn EquippedItem>>,
    override_conditions: Map<VarId, bool>,
    skill_conditions: Map<VarId, bool>,
    skill_stats: Map<OutputName, f64>,
    table: bool,
}

impl Default for QueryCfg {
    fn default() -> Self {
        Self {
            flags: ModFlags::empty(),
            keyword_flags: None,
            source: None,
            ignore_source_in_conditions: false,
            actor: None,
            skill: SkillCfg::default(),
            item: None,
            override_conditions: Map::default(),
            skill_conditions: Map::default(),
            skill_stats: Map::default(),
            table: false,
        }
    }
}

impl QueryCfg {
    /// An empty cfg table (`{}`).
    #[must_use]
    pub fn table() -> Self {
        Self {
            table: true,
            ..Self::default()
        }
    }

    /// Whether the cfg is PoB's `nil`: only a cfg with nothing set that [`QueryCfg::table`] did
    /// not build is; any field or setter makes it a table.
    #[must_use]
    pub fn form(&self) -> CfgForm {
        let empty = self.flags.is_empty()
            && self.keyword_flags.is_none()
            && self.source.is_none()
            && !self.ignore_source_in_conditions
            && self.actor.is_none()
            && self.skill == SkillCfg::default()
            && self.item.is_none()
            && self.override_conditions.is_empty()
            && self.skill_conditions.is_empty()
            && self.skill_stats.is_empty();
        if self.table || !empty {
            CfgForm::Table
        } else {
            CfgForm::Nil
        }
    }

    /// Makes `GetCondition` answer `value` for `var` (`cfg.overrideCond`).
    pub fn override_condition(&mut self, var: VarId, value: bool) {
        self.override_conditions.insert(var, value);
    }

    /// Makes a `Condition` tag on `var` match when `value` is true, whatever `GetCondition`
    /// answers (`cfg.skillCond`).
    pub fn set_skill_condition(&mut self, var: VarId, value: bool) {
        self.skill_conditions.insert(var, value);
    }

    /// Whether `cfg.skillCond` holds `var` true.
    pub(crate) fn skill_condition(&self, var: &VarId) -> bool {
        self.skill_conditions.get(var) == Some(&true)
    }

    /// Gives `GetStat` a value for `stat` when the actor has none (`cfg.skillStats`).
    pub fn set_skill_stat(&mut self, stat: OutputName, value: f64) {
        self.skill_stats.insert(stat, value);
    }

    /// Drops every `cfg.skillStats` value, as PoB does when it points the cfg at a new table.
    pub fn clear_skill_stats(&mut self) {
        self.skill_stats.clear();
    }

    /// Every `cfg.skillCond` entry, in no fixed order.
    pub fn skill_conditions(&self) -> impl Iterator<Item = (&VarId, bool)> {
        self.skill_conditions
            .iter()
            .map(|(var, value)| (var, *value))
    }
}

/// Which mod types a query visits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KindFilter {
    /// Every type (PoB's `nil` type).
    Any,
    /// Only this type.
    Only(ModKind),
}

/// Whether `GetCondition` and `GetMultiplier` read mods, or only stored values (PoB's `noMod`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModLookup {
    /// Stored values and mods (`noMod` unset).
    VarsAndMods,
    /// Stored values only (`noMod` set).
    VarsOnly,
}

/// One row of [`World::tabulate`].
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Tabulated<'w> {
    /// The mod's value, as the evaluation step gave it.
    pub value: Cow<'w, ModValue>,
    /// The mod.
    pub modifier: &'w Modifier,
    /// Whether a ModDB's `ConvertMod` put the mod there.
    pub converted: bool,
}

/// A fresh [`GlobalLimits`] for one level of a ModDB, as PoB makes one per `SumInternal`,
/// `MoreInternal` or `TabulateInternal` call; none for a ModList, which passes `EvalMod` none.
fn level_limits<'m>(class: StoreClass) -> Option<GlobalLimits<'m>> {
    match class {
        StoreClass::ModDb => Some(GlobalLimits::default()),
        StoreClass::ModList => None,
    }
}

/// What [`World::combine`] gives, by the query it ran.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Combined<'w> {
    /// The result of [`World::sum`] or [`World::more`].
    Number(f64),
    /// The result of [`World::flag`].
    Flag(bool),
    /// The result of [`World::override_value`].
    Override(Option<Cow<'w, ModValue>>),
    /// The result of [`World::list`].
    List(Vec<Cow<'w, ModValue>>),
    /// The result of [`World::max`].
    Max(Option<f64>),
}

/// How a store compares `cfg.source` with a mod's source.
#[derive(Clone, Copy)]
enum SourceRule {
    /// The source's category must equal the filter. A mod without a source is PoB's crash.
    Category,
    /// A ModDB's `Sum`: the category or the whole source may equal the filter, and a mod
    /// without a source does not match.
    CategoryOrWhole,
    /// A ModDB's `Flag` under `ignoreSourceInCheckConditions`: the source is not compared.
    Unchecked,
}

/// What one query visits: a type, the cfg, and the source rule each store class applies; and
/// how deep in tag evaluation the query runs.
struct Filter<'q> {
    kind: KindFilter,
    cfg: &'q QueryCfg,
    rule: fn(StoreClass, &QueryCfg) -> SourceRule,
    depth: Depth<'q>,
}

// Behaviour reference: Classes/ModDB.lua SumInternal, FlagInternal (the match conditions);
// Classes/ModList.lua SumInternal, FlagInternal; Data/Global.lua MatchKeywordFlags, AND64,
// NOT64 @ 0ed218c5
impl<'q> Filter<'q> {
    fn new(kind: KindFilter, cfg: &'q QueryCfg, depth: Depth<'q>) -> Self {
        Filter {
            kind,
            cfg,
            rule: |_, _| SourceRule::Category,
            depth,
        }
    }

    /// The entries of `store` named `name` that pass, in order. A crash case ends in an error.
    /// Every mod the scan reads is charged before it starts; a charge that fails is the only
    /// item.
    fn visit<'s>(
        &self,
        store: &'s Store,
        name: &ModName,
    ) -> impl Iterator<Item = Result<EntryRef<'s>, Error>> {
        let rule = (self.rule)(store.mods.class(), self.cfg);
        let charged = self.depth.charge(store.mods.scan_len(name));
        let entries = charged.is_ok().then(|| store.mods.named(name));
        let entries = entries.into_iter().flatten().filter_map(move |entry| {
            match self.admits(entry.modifier, rule) {
                Ok(true) => Some(Ok(entry)),
                Ok(false) => None,
                Err(error) => Some(Err(error)),
            }
        });
        charged.err().map(Err).into_iter().chain(entries)
    }

    /// PoB's test, in PoB's order: type, flags, keyword flags, then source.
    fn admits(&self, modifier: &Modifier, rule: SourceRule) -> Result<bool, Error> {
        let kind = match self.kind {
            KindFilter::Any => true,
            KindFilter::Only(kind) => modifier.kind == kind,
        };
        if !kind || !flags_match(self.cfg.flags.bits(), modifier.flags.bits()) {
            return Ok(false);
        }
        let keywords = self.cfg.keyword_flags.map_or(0, |flags| flags.bits());
        if !keywords_match(keywords, modifier.keyword_flags.bits())? {
            return Ok(false);
        }
        let Some(filter) = self.cfg.source.as_deref() else {
            return Ok(true);
        };
        match (rule, &modifier.source) {
            (SourceRule::Unchecked, _) => Ok(true),
            (SourceRule::CategoryOrWhole, None) => Ok(false),
            (SourceRule::Category, None) => Err(Error::SourcelessMod),
            (SourceRule::CategoryOrWhole, Some(source)) => {
                Ok(source.category() == Some(filter) || source.as_str() == filter)
            }
            (SourceRule::Category, Some(source)) => Ok(source.category() == Some(filter)),
        }
    }
}

/// The 53 bits PoB's 64-bit helpers keep (`HIGH_MASK_53`).
const LOW_53_BITS: u64 = (1 << 53) - 1;

/// The sign bit of LuaJIT's 32-bit `bit.band`, which `AND64` applies to each low half.
const BIT_31: u64 = 1 << 31;

/// `band(cfg, mod) == mod`, with PoB's `AND64` dropping bits from 53 up. A mod with flag bit 31
/// never matches: `bit.band` gives that low half back negative, so the sum is never the mod's.
pub(crate) fn flags_match(cfg: u64, modifier: u64) -> bool {
    modifier & BIT_31 == 0 && cfg & modifier & LOW_53_BITS == modifier
}

/// PoB's `MatchKeywordFlags`: any of the mod's keywords, or all of them under `MatchAll`.
///
/// Keyword bit 31 on either side fails closed: masking with `NOT64(MatchAll)` makes that value
/// negative, and `AND64` then borrows from its high half.
fn keywords_match(cfg: u64, modifier: u64) -> Result<bool, Error> {
    if (cfg | modifier) & BIT_31 != 0 {
        return Err(Error::KeywordBit31);
    }
    let match_all = KeywordFlags::MATCH_ALL.bits();
    let mask = LOW_53_BITS & !match_all;
    let (cfg, wanted) = (cfg & mask, modifier & mask);
    Ok(if modifier & match_all != 0 {
        cfg & wanted == wanted
    } else {
        wanted == 0 || cfg & wanted != 0
    })
}

fn checked(names: &[ModName]) -> Result<&[ModName], Error> {
    if names.len() > MAX_NAMES {
        return Err(Error::TooManyNames { count: names.len() });
    }
    Ok(names)
}

impl World {
    /// The store, then its parent, and so on.
    fn chain<'s>(&'s self, store: &'s Store) -> impl Iterator<Item = &'s Store> {
        iter::successors(Some(store), |current| self.parent(current))
    }

    /// A store's parent. Parents are added before their children and never removed, so a
    /// parent id always names a store.
    fn parent(&self, store: &Store) -> Option<&Store> {
        store.parent.and_then(|parent| self.store(parent).ok())
    }

    /// Every entry a query visits, in traversal order (crate docs).
    fn matching<'s>(
        &'s self,
        store: StoreId,
        names: &[ModName],
        filter: &Filter<'_>,
    ) -> Result<impl Iterator<Item = Result<EntryRef<'s>, Error>>, Error> {
        let names = checked(names)?;
        let chain = self.chain(self.store(store)?);
        Ok(chain
            .flat_map(move |store| names.iter().flat_map(move |name| filter.visit(store, name))))
    }

    /// The value a query sees for a stored mod: PoB's `context:EvalMod(mod, cfg, globalLimits)`.
    /// `context` is the store the query was asked of, unchanged as the query walks parents, so a
    /// parent's mod reads the queried store's conditions. `None` is PoB's `nil`; each query
    /// treats it as PoB does at that call. An untagged mod gives its stored value.
    fn evaluate<'m>(
        &self,
        context: StoreId,
        cfg: &QueryCfg,
        modifier: &'m Modifier,
        limits: Option<&mut GlobalLimits<'m>>,
        depth: Depth<'_>,
    ) -> Result<Option<Cow<'m, ModValue>>, Error> {
        if modifier.tags.is_empty() {
            Ok(Some(Cow::Borrowed(&modifier.value)))
        } else {
            tags::evaluate(self, context, cfg, modifier, limits, depth)
        }
    }

    /// The sum of the values of the `kind` mods named `names` (PoB's `Sum`).
    ///
    /// Each store adds its mods in order starting from `0`, then adds its parent's sum:
    /// `own + (parent + (grandparent + …))`. PoB's result depends on this order.
    ///
    /// # Errors
    ///
    /// [`Error::NotANumber`] for a value that is neither a number nor a numeral string;
    /// [`Error::SourcelessMod`] in a ModList under a source filter; [`Error::TooManyNames`];
    /// the errors of tag evaluation ([`eval_mod`](Self::eval_mod)); [`Error::UnknownStore`].
    // Behaviour reference: Classes/ModDB.lua SumInternal, SumInternalMulti; Classes/ModList.lua
    // SumInternal, SumInternalMulti @ 0ed218c5
    pub fn sum(
        &self,
        store: StoreId,
        kind: ModKind,
        cfg: &QueryCfg,
        names: &[ModName],
        budget: &mut RequestBudget,
    ) -> Result<f64, Error> {
        metered(budget, |depth| self.sum_at(store, kind, cfg, names, depth))
    }

    fn sum_at(
        &self,
        store: StoreId,
        kind: ModKind,
        cfg: &QueryCfg,
        names: &[ModName],
        depth: Depth<'_>,
    ) -> Result<f64, Error> {
        let filter = Filter {
            rule: |class, _| match class {
                StoreClass::ModDb => SourceRule::CategoryOrWhole,
                StoreClass::ModList => SourceRule::Category,
            },
            ..Filter::new(KindFilter::Only(kind), cfg, depth)
        };
        self.sum_from(store, self.store(store)?, checked(names)?, &filter)
    }

    fn sum_from<'s>(
        &'s self,
        context: StoreId,
        store: &'s Store,
        names: &[ModName],
        filter: &Filter<'_>,
    ) -> Result<f64, Error> {
        let mut limits = level_limits(store.mods.class());
        let mut own = 0.0;
        for name in names {
            for entry in filter.visit(store, name) {
                let modifier = entry?.modifier;
                let limits = limits.as_mut();
                own += match self.evaluate(context, filter.cfg, modifier, limits, filter.depth)? {
                    // A tagged mod adds `EvalMod(…) or 0`; an untagged mod's `false` is PoB's
                    // arithmetic error.
                    Some(value) if modifier.tags.is_empty() || truthy(&value) => {
                        arithmetic(&value, Operation::Sum)?
                    }
                    Some(_) | None => 0.0,
                };
            }
        }
        match self.parent(store) {
            Some(parent) => Ok(own + self.sum_from(context, parent, names, filter)?),
            None => Ok(own),
        }
    }

    /// The product of `1 + value / 100` over the MORE mods named `names` (PoB's `More`).
    ///
    /// Within a store, each name's product is rounded into the store's result: to two decimals,
    /// or floored to the highest [`Precision`](crate::Precision) any mod so far had. The
    /// result is then multiplied by the parent's: `own × (parent × …)`.
    ///
    /// # Errors
    ///
    /// As [`sum`](Self::sum); a ModList also fails on a `false` value, which a ModDB reads as 0.
    // Behaviour reference: Classes/ModDB.lua MoreInternal, MoreInternalMulti; Classes/ModList.lua
    // MoreInternal, MoreInternalMulti; Modules/Common.lua round @ 0ed218c5
    pub fn more(
        &self,
        store: StoreId,
        cfg: &QueryCfg,
        names: &[ModName],
        budget: &mut RequestBudget,
    ) -> Result<f64, Error> {
        metered(budget, |depth| self.more_at(store, cfg, names, depth))
    }

    fn more_at(
        &self,
        store: StoreId,
        cfg: &QueryCfg,
        names: &[ModName],
        depth: Depth<'_>,
    ) -> Result<f64, Error> {
        let filter = Filter::new(KindFilter::Only(ModKind::More), cfg, depth);
        self.more_from(store, self.store(store)?, checked(names)?, &filter)
    }

    fn more_from<'s>(
        &'s self,
        context: StoreId,
        store: &'s Store,
        names: &[ModName],
        filter: &Filter<'_>,
    ) -> Result<f64, Error> {
        let class = store.mods.class();
        let mut limits = level_limits(class);
        let mut own = 1.0;
        let mut digits: Option<u8> = None;
        for name in names {
            let mut product = 1.0;
            for entry in filter.visit(store, name) {
                let modifier = entry?.modifier;
                let untagged = modifier.tags.is_empty();
                let limits = limits.as_mut();
                let value =
                    match self.evaluate(context, filter.cfg, modifier, limits, filter.depth)? {
                        Some(value) if truthy(&value) => arithmetic(&value, Operation::More)?,
                        // `or 0` covers a tagged mod's nil or false and a ModDB's stored false; a
                        // ModList's stored false is PoB's arithmetic error.
                        Some(value) if untagged && class == StoreClass::ModList => {
                            arithmetic(&value, Operation::More)?
                        }
                        Some(_) | None => 0.0,
                    };
                product *= 1.0 + value / 100.0;
                let mod_digits = self.precision.of(&modifier.name, ModKind::More);
                digits = match digits {
                    Some(digits) => Some(digits.max(mod_digits.unwrap_or(digits))),
                    None => mod_digits,
                };
            }
            own = match digits {
                Some(digits) => {
                    let power = power_of_ten(digits);
                    (own * product * power).floor() / power
                }
                None => own * round_to_hundredths(product),
            };
        }
        match self.parent(store) {
            Some(parent) => Ok(own * self.more_from(context, parent, names, filter)?),
            None => Ok(own),
        }
    }

    /// Whether a FLAG mod named `names` has a true value (PoB's `Flag`, which gives `nil` for
    /// `false`). Stops at the first.
    ///
    /// # Errors
    ///
    /// [`Error::SourcelessMod`] when a source filter meets a sourceless mod before a true one,
    /// unless a ModDB ignores the source; [`Error::TooManyNames`]; the errors of tag evaluation;
    /// [`Error::UnknownStore`].
    // Behaviour reference: Classes/ModDB.lua FlagInternal, FlagInternalMulti; Classes/ModList.lua
    // FlagInternal, FlagInternalMulti @ 0ed218c5
    pub fn flag(
        &self,
        store: StoreId,
        cfg: &QueryCfg,
        names: &[ModName],
        budget: &mut RequestBudget,
    ) -> Result<bool, Error> {
        metered(budget, |depth| self.flag_at(store, cfg, names, depth))
    }

    fn flag_at(
        &self,
        store: StoreId,
        cfg: &QueryCfg,
        names: &[ModName],
        depth: Depth<'_>,
    ) -> Result<bool, Error> {
        let filter = Filter {
            rule: |class, cfg| match class {
                StoreClass::ModDb if cfg.ignore_source_in_conditions => SourceRule::Unchecked,
                StoreClass::ModDb | StoreClass::ModList => SourceRule::Category,
            },
            ..Filter::new(KindFilter::Only(ModKind::Flag), cfg, depth)
        };
        for entry in self.matching(store, names, &filter)? {
            // A nil value, like false, does not set the flag.
            let value = self.evaluate(store, cfg, entry?.modifier, None, depth)?;
            if value.is_some_and(|value| truthy(&value)) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// The first true value of an OVERRIDE mod named `names` (PoB's `Override`).
    ///
    /// # Errors
    ///
    /// [`Error::SourcelessMod`] when a source filter meets a sourceless mod before a value;
    /// [`Error::TooManyNames`]; the errors of tag evaluation; [`Error::UnknownStore`].
    // Behaviour reference: Classes/ModDB.lua OverrideInternal, OverrideInternalMulti;
    // Classes/ModList.lua OverrideInternal, OverrideInternalMulti @ 0ed218c5
    pub fn override_value(
        &self,
        store: StoreId,
        cfg: &QueryCfg,
        names: &[ModName],
        budget: &mut RequestBudget,
    ) -> Result<Option<Cow<'_, ModValue>>, Error> {
        metered(budget, |depth| self.override_at(store, cfg, names, depth))
    }

    fn override_at(
        &self,
        store: StoreId,
        cfg: &QueryCfg,
        names: &[ModName],
        depth: Depth<'_>,
    ) -> Result<Option<Cow<'_, ModValue>>, Error> {
        let filter = Filter::new(KindFilter::Only(ModKind::Override), cfg, depth);
        for entry in self.matching(store, names, &filter)? {
            // A nil value, like false, is passed over.
            if let Some(value) = self.evaluate(store, cfg, entry?.modifier, None, depth)?
                && truthy(&value)
            {
                return Ok(Some(value));
            }
        }
        Ok(None)
    }

    /// The true values of the LIST mods named `names`, in traversal order (PoB's `List`).
    ///
    /// # Errors
    ///
    /// As [`override_value`](Self::override_value), for any visited mod.
    // Behaviour reference: Classes/ModDB.lua ListInternal, ListInternalMulti; Classes/ModList.lua
    // ListInternal, ListInternalMulti @ 0ed218c5
    pub fn list(
        &self,
        store: StoreId,
        cfg: &QueryCfg,
        names: &[ModName],
        budget: &mut RequestBudget,
    ) -> Result<Vec<Cow<'_, ModValue>>, Error> {
        metered(budget, |depth| self.list_at(store, cfg, names, depth))
    }

    fn list_at(
        &self,
        store: StoreId,
        cfg: &QueryCfg,
        names: &[ModName],
        depth: Depth<'_>,
    ) -> Result<Vec<Cow<'_, ModValue>>, Error> {
        let filter = Filter::new(KindFilter::Only(ModKind::List), cfg, depth);
        let mut values = Vec::new();
        for entry in self.matching(store, names, &filter)? {
            // PoB substitutes `nullValue`, an undefined global, for nil: so nil is left out.
            if let Some(value) = self.evaluate(store, cfg, entry?.modifier, None, depth)?
                && truthy(&value)
            {
                values.push(value);
            }
        }
        Ok(values)
    }

    /// The mods named `names` of the types `kinds` with their values, in traversal order (PoB's
    /// `Tabulate`). A `false` value is left out, and so is a zero value unless the mod is an
    /// OVERRIDE.
    ///
    /// # Errors
    ///
    /// [`Error::SourcelessMod`] when a source filter meets a sourceless mod;
    /// [`Error::TooManyNames`]; the errors of tag evaluation; [`Error::UnknownStore`].
    // Behaviour reference: Classes/ModDB.lua TabulateInternal, TabulateInternalMulti;
    // Classes/ModList.lua TabulateInternal, TabulateInternalMulti @ 0ed218c5
    pub fn tabulate(
        &self,
        store: StoreId,
        kinds: KindFilter,
        cfg: &QueryCfg,
        names: &[ModName],
        budget: &mut RequestBudget,
    ) -> Result<Vec<Tabulated<'_>>, Error> {
        metered(budget, |depth| {
            self.tabulate_at(store, kinds, cfg, names, depth)
        })
    }

    fn tabulate_at(
        &self,
        store: StoreId,
        kinds: KindFilter,
        cfg: &QueryCfg,
        names: &[ModName],
        depth: Depth<'_>,
    ) -> Result<Vec<Tabulated<'_>>, Error> {
        let filter = Filter::new(kinds, cfg, depth);
        let names = checked(names)?;
        let mut rows = Vec::new();
        for level in self.chain(self.store(store)?) {
            let mut limits = level_limits(level.mods.class());
            for name in names {
                for entry in filter.visit(level, name) {
                    let entry = entry?;
                    // A nil value, like false, is left out.
                    let limits = limits.as_mut();
                    let value = self.evaluate(store, cfg, entry.modifier, limits, depth)?;
                    let Some(value) = value else {
                        continue;
                    };
                    let zero = matches!(*value, ModValue::Number(x) if lua_eq(x, 0.0));
                    if truthy(&value) && (!zero || entry.modifier.kind == ModKind::Override) {
                        rows.push(Tabulated {
                            value,
                            modifier: entry.modifier,
                            converted: entry.converted,
                        });
                    }
                }
            }
        }
        Ok(rows)
    }

    /// The largest positive value of the MAX mods named `names` (PoB's `Max`); `None` when no
    /// value is above zero.
    ///
    /// # Errors
    ///
    /// [`Error::NotANumber`] when a tabulated mod evaluates again to something other than a
    /// number, nil included, which PoB cannot compare; otherwise as [`tabulate`](Self::tabulate).
    // Behaviour reference: Classes/ModStore.lua ModStoreClass:Max @ 0ed218c5
    pub fn max(
        &self,
        store: StoreId,
        cfg: &QueryCfg,
        names: &[ModName],
        budget: &mut RequestBudget,
    ) -> Result<Option<f64>, Error> {
        metered(budget, |depth| self.max_at(store, cfg, names, depth))
    }

    fn max_at(
        &self,
        store: StoreId,
        cfg: &QueryCfg,
        names: &[ModName],
        depth: Depth<'_>,
    ) -> Result<Option<f64>, Error> {
        let mut max = None;
        let kinds = KindFilter::Only(ModKind::Max);
        for row in self.tabulate_at(store, kinds, cfg, names, depth)? {
            let value = self.evaluate(store, cfg, row.modifier, None, depth)?;
            let Some(&ModValue::Number(value)) = value.as_deref() else {
                return Err(Error::NotANumber {
                    operation: Operation::Max,
                });
            };
            if value > max.unwrap_or(0.0) {
                max = Some(value);
            }
        }
        Ok(max)
    }

    /// The query for `kind` (PoB's `Combine`): [`more`](Self::more), [`flag`](Self::flag),
    /// [`override_value`](Self::override_value), [`list`](Self::list) or [`max`](Self::max)
    /// for those types, and [`sum`](Self::sum) for every other.
    ///
    /// # Errors
    ///
    /// As the query it runs.
    // Behaviour reference: Classes/ModStore.lua ModStoreClass:Combine @ 0ed218c5
    pub fn combine(
        &self,
        store: StoreId,
        kind: ModKind,
        cfg: &QueryCfg,
        names: &[ModName],
        budget: &mut RequestBudget,
    ) -> Result<Combined<'_>, Error> {
        Ok(match kind {
            ModKind::More => Combined::Number(self.more(store, cfg, names, budget)?),
            ModKind::Flag => Combined::Flag(self.flag(store, cfg, names, budget)?),
            ModKind::Override => {
                Combined::Override(self.override_value(store, cfg, names, budget)?)
            }
            ModKind::List => Combined::List(self.list(store, cfg, names, budget)?),
            ModKind::Max => Combined::Max(self.max(store, cfg, names, budget)?),
            ModKind::Base
            | ModKind::Inc
            | ModKind::Min
            | ModKind::Chance
            | ModKind::Dummy
            | ModKind::ItemDisableFlag => {
                Combined::Number(self.sum(store, kind, cfg, names, budget)?)
            }
        })
    }

    /// The sum of the positive values among the `kind` mods named `name`, in tabulation order
    /// (PoB's `SumPositiveValues`, which reads only its first name).
    ///
    /// # Errors
    ///
    /// [`Error::NotANumber`] for a tabulated value that is not a number, which PoB cannot
    /// compare with 0; otherwise as [`tabulate`](Self::tabulate).
    // Behaviour reference: Classes/ModStore.lua ModStoreClass:SumPositiveValues @ 0ed218c5
    pub fn sum_positive(
        &self,
        store: StoreId,
        kind: ModKind,
        cfg: &QueryCfg,
        name: &ModName,
        budget: &mut RequestBudget,
    ) -> Result<f64, Error> {
        let rows = self.tabulate(
            store,
            KindFilter::Only(kind),
            cfg,
            slice::from_ref(name),
            budget,
        )?;
        sum_where(&rows, Operation::SumPositive, |x| x > 0.0)
    }

    /// The sum of the negative values among the `kind` mods named `name`, in tabulation order
    /// (PoB's `SumNegativeValues`, which reads only its first name).
    ///
    /// # Errors
    ///
    /// As [`sum_positive`](Self::sum_positive).
    // Behaviour reference: Classes/ModStore.lua ModStoreClass:SumNegativeValues @ 0ed218c5
    pub fn sum_negative(
        &self,
        store: StoreId,
        kind: ModKind,
        cfg: &QueryCfg,
        name: &ModName,
        budget: &mut RequestBudget,
    ) -> Result<f64, Error> {
        let rows = self.tabulate(
            store,
            KindFilter::Only(kind),
            cfg,
            slice::from_ref(name),
            budget,
        )?;
        sum_where(&rows, Operation::SumNegative, |x| x < 0.0)
    }

    /// Whether any `kind` mod is named `names`, whatever its value or tags (PoB's `HasMod`).
    ///
    /// # Errors
    ///
    /// [`Error::SourcelessMod`] when a source filter meets a sourceless mod before a match;
    /// [`Error::TooManyNames`]; [`Error::UnknownStore`].
    // Behaviour reference: Classes/ModDB.lua HasModInternal, HasModInternalMulti;
    // Classes/ModList.lua HasModInternal, HasModInternalMulti @ 0ed218c5
    pub fn has_mod(
        &self,
        store: StoreId,
        kind: ModKind,
        cfg: &QueryCfg,
        names: &[ModName],
        budget: &mut RequestBudget,
    ) -> Result<bool, Error> {
        metered(budget, |depth| {
            let filter = Filter::new(KindFilter::Only(kind), cfg, depth);
            let first = self.matching(store, names, &filter)?.next();
            Ok(first.transpose()?.is_some())
        })
    }

    /// The condition `var` (PoB's `GetCondition`): `cfg`'s override if it has one; else true if
    /// the store or an ancestor holds it true or, under [`ModLookup::VarsAndMods`], a
    /// `Condition:<var>` flag is set. Otherwise `Some(false)` under [`ModLookup::VarsOnly`] and
    /// `None` (PoB's `nil`) under [`ModLookup::VarsAndMods`].
    ///
    /// # Errors
    ///
    /// As [`flag`](Self::flag).
    // Behaviour reference: Classes/ModStore.lua ModStoreClass:GetCondition @ 0ed218c5
    pub fn condition(
        &self,
        store: StoreId,
        var: &VarId,
        cfg: &QueryCfg,
        lookup: ModLookup,
        budget: &mut RequestBudget,
    ) -> Result<Option<bool>, Error> {
        metered(budget, |depth| {
            self.condition_at(store, var, cfg, lookup, depth)
        })
    }

    pub(crate) fn condition_at(
        &self,
        store: StoreId,
        var: &VarId,
        cfg: &QueryCfg,
        lookup: ModLookup,
        depth: Depth<'_>,
    ) -> Result<Option<bool>, Error> {
        if let Some(&value) = cfg.override_conditions.get(var) {
            return Ok(Some(value));
        }
        let current = self.store(store)?;
        if current.conditions.get(var) == Some(&true) {
            return Ok(Some(true));
        }
        if let Some(parent) = current.parent
            && self.condition_at(parent, var, cfg, ModLookup::VarsOnly, depth)? == Some(true)
        {
            return Ok(Some(true));
        }
        match lookup {
            ModLookup::VarsOnly => Ok(Some(false)),
            ModLookup::VarsAndMods => {
                let name = [ModName::Condition(*var)];
                Ok(self.flag_at(store, cfg, &name, depth)?.then_some(true))
            }
        }
    }

    /// The multiplier `var` (PoB's `GetMultiplier`): under [`ModLookup::VarsAndMods`], an
    /// OVERRIDE `Multiplier:<var>` mod's value if there is one; otherwise the store's own value,
    /// plus the ancestors' own values, plus (under [`ModLookup::VarsAndMods`]) the
    /// `Multiplier:<var>` BASE sum, added in that order.
    ///
    /// # Errors
    ///
    /// [`Error::NotANumber`] for an override that is not a number; otherwise as
    /// [`sum`](Self::sum) and [`override_value`](Self::override_value).
    // Behaviour reference: Classes/ModStore.lua ModStoreClass:GetMultiplier @ 0ed218c5
    pub fn multiplier(
        &self,
        store: StoreId,
        var: &VarId,
        cfg: &QueryCfg,
        lookup: ModLookup,
        budget: &mut RequestBudget,
    ) -> Result<f64, Error> {
        metered(budget, |depth| {
            self.multiplier_at(store, var, cfg, lookup, depth)
        })
    }

    pub(crate) fn multiplier_at(
        &self,
        store: StoreId,
        var: &VarId,
        cfg: &QueryCfg,
        lookup: ModLookup,
        depth: Depth<'_>,
    ) -> Result<f64, Error> {
        let name = [ModName::Multiplier(*var)];
        if lookup == ModLookup::VarsAndMods
            && let Some(value) = self.override_at(store, cfg, &name, depth)?
        {
            return match *value {
                ModValue::Number(x) => Ok(x),
                _ => Err(Error::NotANumber {
                    operation: Operation::Multiplier,
                }),
            };
        }
        let current = self.store(store)?;
        let own = current.multipliers.get(var).copied().unwrap_or(0.0);
        let inherited = match current.parent {
            Some(parent) => self.multiplier_at(parent, var, cfg, ModLookup::VarsOnly, depth)?,
            None => 0.0,
        };
        let from_mods = match lookup {
            ModLookup::VarsAndMods => self.sum_at(store, ModKind::Base, cfg, &name, depth)?,
            ModLookup::VarsOnly => 0.0,
        };
        Ok(own + inherited + from_mods)
    }

    /// The output stat `stat` of the store's actor, else `cfg`'s skill stat, else 0 (PoB's
    /// `GetStat`).
    ///
    /// # Errors
    ///
    /// [`Error::SkillStateStat`] for the stats PoB derives from skill state: the reserved
    /// percentages of a non-zero pool, and an unreserved NaN mana without a mana stat.
    /// [`Error::UnknownStore`].
    // Behaviour reference: Classes/ModStore.lua ModStoreClass:GetStat @ 0ed218c5
    pub fn stat(&self, store: StoreId, stat: &OutputName, cfg: &QueryCfg) -> Result<f64, Error> {
        let output = self.output(self.store(store)?.actor)?;
        let read = |name: &str| output.get(&OutputName::from_pob(name)).copied();
        let pool = match stat.pob_name() {
            "ManaReservedPercent" => Some("Mana"),
            "LifeReservedPercent" => Some("Life"),
            "ManaUnreserved" if output.get(stat).is_some_and(|x| x.is_nan()) => {
                return read("Mana").ok_or(Error::SkillStateStat);
            }
            _ => None,
        };
        if let Some(pool) = pool {
            return match read(pool) {
                Some(total) if lua_eq(total, 0.0) => Ok(0.0),
                _ => Err(Error::SkillStateStat),
            };
        }
        Ok(output
            .get(stat)
            .or_else(|| cfg.skill_stats.get(stat))
            .copied()
            .unwrap_or(0.0))
    }

    /// The value PoB's `store:EvalMod(modifier, cfg)` gives, with no global limits; `None` is
    /// PoB's `nil`, for a mod a tag drops. An untagged mod gives its stored value; each tag, in
    /// order, keeps, drops or scales it (crate docs, `# Tags`).
    ///
    /// # Errors
    ///
    /// [`Error::UnknownTag`] when evaluation reaches a tag this crate does not evaluate;
    /// [`Error::NotANumber`] where a tag does arithmetic on a value that is neither a number nor
    /// a numeral string, or compares a numeral string threshold; [`Error::MalformedTag`];
    /// [`Error::StorelessActor`]; [`Error::TooDeep`]; the errors of the queries the tags make;
    /// [`Error::UnknownStore`].
    // Behaviour reference: Classes/ModStore.lua ModStoreClass:EvalMod @ 0ed218c5
    pub fn eval_mod<'m>(
        &self,
        store: StoreId,
        modifier: &'m Modifier,
        cfg: &QueryCfg,
        budget: &mut RequestBudget,
    ) -> Result<Option<Cow<'m, ModValue>>, Error> {
        self.store(store)?;
        metered(budget, |depth| {
            self.evaluate(store, cfg, modifier, None, depth)
        })
    }
}

/// The sum of the tabulated values `keep` accepts, in tabulation order.
fn sum_where(
    rows: &[Tabulated<'_>],
    operation: Operation,
    keep: fn(f64) -> bool,
) -> Result<f64, Error> {
    let mut total = 0.0;
    for row in rows {
        let ModValue::Number(value) = *row.value else {
            return Err(Error::NotANumber { operation });
        };
        if keep(value) {
            total += value;
        }
    }
    Ok(total)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skill_conditions_lists_true_and_false_entries() {
        let mut cfg = QueryCfg::default();
        assert_eq!(cfg.skill_conditions().count(), 0);
        cfg.set_skill_condition(VarId::from_pob("A"), true);
        cfg.set_skill_condition(VarId::from_pob("B"), false);
        cfg.set_skill_condition(VarId::from_pob("A"), false);
        let mut held: Vec<_> = cfg
            .skill_conditions()
            .map(|(var, value)| (var.pob_name(), value))
            .collect();
        held.sort_unstable();
        assert_eq!(held, [("A", false), ("B", false)]);
    }

    #[test]
    fn clear_skill_stats_drops_every_stat_and_keeps_conditions() {
        let mut cfg = QueryCfg::default();
        cfg.set_skill_stat(OutputName::from_pob("Speed"), 2.0);
        cfg.set_skill_condition(VarId::from_pob("A"), true);
        cfg.clear_skill_stats();
        assert!(cfg.skill_stats.is_empty());
        assert!(cfg.skill_condition(&VarId::from_pob("A")));
        cfg.clear_skill_stats();
        assert!(cfg.skill_stats.is_empty());
    }
}
