//! Every query of a store, on untagged mods: the traversal, the filter each store applies, and
//! the arithmetic each query folds the visited mods with.

use std::iter;

use tc_core::model::{KeywordFlags, ModFlags, ModKind, ModName, ModValue, Modifier};

use crate::scale::{power_of_ten, round_to_hundredths};
use crate::store::{EntryRef, Store, StoreClass};
use crate::value::{arithmetic, lua_eq, truthy};
use crate::{Error, Operation, StoreId, World};

/// PoB's limit on the names of one query (`nameAt`).
const MAX_NAMES: usize = 8;

/// The settings of one query: the part of PoB's `cfg` that untagged queries read.
///
/// The default is PoB's `nil` cfg: no flags, no keyword flags, no source filter.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct QueryCfg {
    /// The query's mod flags; a mod matches when it has no flag outside them (`cfg.flags`).
    pub flags: ModFlags,
    /// The query's keyword flags (`cfg.keywordFlags`).
    pub keyword_flags: KeywordFlags,
    /// A source category, or for a ModDB's `Sum` a whole source, that mods must come from
    /// (`cfg.source`).
    pub source: Option<String>,
}

impl Default for QueryCfg {
    fn default() -> Self {
        Self {
            flags: ModFlags::empty(),
            keyword_flags: KeywordFlags::empty(),
            source: None,
        }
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

/// One row of [`World::tabulate`].
#[derive(Clone, Copy, Debug)]
pub struct Tabulated<'w> {
    /// The mod's value.
    pub value: &'w ModValue,
    /// The mod.
    pub modifier: &'w Modifier,
    /// Whether a ModDB's `ConvertMod` put the mod there.
    pub converted: bool,
}

/// How a store compares `cfg.source` with a mod's source.
#[derive(Clone, Copy)]
enum SourceRule {
    /// The source's category must equal the filter. A mod without a source is PoB's crash.
    Category,
    /// A ModDB's `Sum`: the category or the whole source may equal the filter, and a mod
    /// without a source does not match.
    CategoryOrWhole,
}

/// What one query visits: a type, the cfg, and the source rule each store class applies.
struct Filter<'q> {
    kind: KindFilter,
    cfg: &'q QueryCfg,
    rule: fn(StoreClass, &QueryCfg) -> SourceRule,
}

// Behaviour reference: Classes/ModDB.lua SumInternal, FlagInternal (the match conditions);
// Classes/ModList.lua SumInternal, FlagInternal; Data/Global.lua MatchKeywordFlags, AND64,
// NOT64 @ 0ed218c5
impl Filter<'_> {
    fn new(kind: KindFilter, cfg: &QueryCfg) -> Filter<'_> {
        Filter {
            kind,
            cfg,
            rule: |_, _| SourceRule::Category,
        }
    }

    /// The entries of `store` named `name` that pass, in order. A crash case ends in an error.
    fn visit<'s>(
        &self,
        store: &'s Store,
        name: &ModName,
    ) -> impl Iterator<Item = Result<EntryRef<'s>, Error>> {
        let rule = (self.rule)(store.mods.class(), self.cfg);
        store
            .mods
            .named(name)
            .filter_map(move |entry| match self.admits(entry.modifier, rule) {
                Ok(true) => Some(Ok(entry)),
                Ok(false) => None,
                Err(error) => Some(Err(error)),
            })
    }

    /// PoB's test, in PoB's order: type, flags, keyword flags, then source.
    fn admits(&self, modifier: &Modifier, rule: SourceRule) -> Result<bool, Error> {
        let kind = match self.kind {
            KindFilter::Any => true,
            KindFilter::Only(kind) => modifier.kind == kind,
        };
        if !kind
            || !flags_match(self.cfg.flags.bits(), modifier.flags.bits())
            || !keywords_match(self.cfg.keyword_flags.bits(), modifier.keyword_flags.bits())
        {
            return Ok(false);
        }
        let Some(filter) = self.cfg.source.as_deref() else {
            return Ok(true);
        };
        match (rule, &modifier.source) {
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

/// `band(cfg, mod) == mod`, with PoB's `AND64` dropping bits from 53 up.
fn flags_match(cfg: u64, modifier: u64) -> bool {
    cfg & modifier & LOW_53_BITS == modifier
}

/// PoB's `MatchKeywordFlags`: any of the mod's keywords, or all of them under `MatchAll`.
fn keywords_match(cfg: u64, modifier: u64) -> bool {
    let match_all = KeywordFlags::MATCH_ALL.bits();
    let mask = LOW_53_BITS & !match_all;
    let (cfg, wanted) = (cfg & mask, modifier & mask);
    if modifier & match_all != 0 {
        cfg & wanted == wanted
    } else {
        wanted == 0 || cfg & wanted != 0
    }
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

    /// The value a query sees for a stored mod. This is the one step that tag evaluation
    /// (PLAN M1-08) replaces: until then a tagged mod fails closed.
    fn evaluate<'m>(&self, modifier: &'m Modifier) -> Result<&'m ModValue, Error> {
        if modifier.tags.is_empty() {
            Ok(&modifier.value)
        } else {
            Err(Error::TaggedMod)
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
    /// [`Error::TaggedMod`]; [`Error::UnknownStore`].
    // Behaviour reference: Classes/ModDB.lua SumInternal, SumInternalMulti; Classes/ModList.lua
    // SumInternal, SumInternalMulti @ 0ed218c5
    pub fn sum(
        &self,
        store: StoreId,
        kind: ModKind,
        cfg: &QueryCfg,
        names: &[ModName],
    ) -> Result<f64, Error> {
        let filter = Filter {
            rule: |class, _| match class {
                StoreClass::ModDb => SourceRule::CategoryOrWhole,
                StoreClass::ModList => SourceRule::Category,
            },
            ..Filter::new(KindFilter::Only(kind), cfg)
        };
        self.sum_from(self.store(store)?, checked(names)?, &filter)
    }

    fn sum_from(
        &self,
        store: &Store,
        names: &[ModName],
        filter: &Filter<'_>,
    ) -> Result<f64, Error> {
        let mut own = 0.0;
        for name in names {
            for entry in filter.visit(store, name) {
                own += arithmetic(self.evaluate(entry?.modifier)?, Operation::Sum)?;
            }
        }
        match self.parent(store) {
            Some(parent) => Ok(own + self.sum_from(parent, names, filter)?),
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
    pub fn more(&self, store: StoreId, cfg: &QueryCfg, names: &[ModName]) -> Result<f64, Error> {
        let filter = Filter::new(KindFilter::Only(ModKind::More), cfg);
        self.more_from(self.store(store)?, checked(names)?, &filter)
    }

    fn more_from(
        &self,
        store: &Store,
        names: &[ModName],
        filter: &Filter<'_>,
    ) -> Result<f64, Error> {
        let mut own = 1.0;
        let mut digits: Option<u8> = None;
        for name in names {
            let mut product = 1.0;
            for entry in filter.visit(store, name) {
                let modifier = entry?.modifier;
                let value = match (store.mods.class(), self.evaluate(modifier)?) {
                    (StoreClass::ModDb, ModValue::Bool(false)) => 0.0,
                    (_, value) => arithmetic(value, Operation::More)?,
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
            Some(parent) => Ok(own * self.more_from(parent, names, filter)?),
            None => Ok(own),
        }
    }

    /// The mods named `names` of the types `kinds` with their values, in traversal order (PoB's
    /// `Tabulate`). A `false` value is left out, and so is a zero value unless the mod is an
    /// OVERRIDE.
    ///
    /// # Errors
    ///
    /// [`Error::SourcelessMod`] when a source filter meets a sourceless mod;
    /// [`Error::TooManyNames`]; [`Error::TaggedMod`]; [`Error::UnknownStore`].
    // Behaviour reference: Classes/ModDB.lua TabulateInternal, TabulateInternalMulti;
    // Classes/ModList.lua TabulateInternal, TabulateInternalMulti @ 0ed218c5
    pub fn tabulate(
        &self,
        store: StoreId,
        kinds: KindFilter,
        cfg: &QueryCfg,
        names: &[ModName],
    ) -> Result<Vec<Tabulated<'_>>, Error> {
        let filter = Filter::new(kinds, cfg);
        let mut rows = Vec::new();
        for entry in self.matching(store, names, &filter)? {
            let entry = entry?;
            let value = self.evaluate(entry.modifier)?;
            let zero = matches!(value, ModValue::Number(x) if lua_eq(*x, 0.0));
            if truthy(value) && (!zero || entry.modifier.kind == ModKind::Override) {
                rows.push(Tabulated {
                    value,
                    modifier: entry.modifier,
                    converted: entry.converted,
                });
            }
        }
        Ok(rows)
    }

    /// The value PoB's `EvalMod` gives `modifier`: for an untagged mod, its value.
    ///
    /// # Errors
    ///
    /// [`Error::TaggedMod`] for a mod with tags.
    // Behaviour reference: Classes/ModStore.lua ModStoreClass:EvalMod @ 0ed218c5
    pub fn eval_mod<'m>(&self, modifier: &'m Modifier) -> Result<&'m ModValue, Error> {
        self.evaluate(modifier)
    }
}
