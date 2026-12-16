//! ModDB storage with PoB-exact query semantics, actor links and routing, and the ModDB-backed
//! calculation adapters ([`calc::calc_val`], [`calc::calc_mod`]).
//!
//! Knows nothing about stages, skills or the UI.
//!
//! A [`World`] holds every store and actor. A store is one of PoB's two classes
//! ([`StoreClass`]), may have a parent store, and belongs to an actor; actors link to each other
//! (`player`, `parent`, `enemy`, `minion`, `partyMembers`). Mutations and queries follow PoB's
//! `ModStore`, `ModDB` and `ModList` classes exactly, including where the two classes differ.
//!
//! # Traversal order
//!
//! Every query visits mods in PoB's order, and its results depend on it bit for bit:
//!
//! 1. the queried store, then its parent, then the parent's parent, and so on;
//! 2. within a store, the query's names in argument order. PoB raises an error on a ninth name
//!    when it reaches it, which `Flag`, `Override` and `HasMod` may not do once a match among the
//!    first eight returns; this crate rejects more than 8 names up front, for every query, with
//!    [`Error::TooManyNames`];
//! 3. within a name, the store's mods of that name in their stored order. A ModDB keeps one
//!    bucket per name in insertion order, and `ConvertMod` moves a converted mod to the end of
//!    its new name's bucket. A ModList keeps one list in insertion order, and `ConvertMod`
//!    replaces a mod in place.
//!
//! `Sum` and `More` fold each store's mods in that order, then combine with the parent's result
//! last: `own + (parent + …)` and `own × (parent × …)`. `Flag`, `Override` and `HasMod` stop at
//! the first match; a crash case met before it is an error, one after it is never reached.
//!
//! # Budget
//!
//! Every operation takes the request's [`RequestBudget`](tc_core::budget::RequestBudget). A
//! mutation reserves the memory it grows by before it grows, and a query charges `ModEvals` for
//! every mod it scans (a ModDB's bucket for the name, or a ModList's whole list), before the scan,
//! nested tag queries included. Either fails with [`Error::BudgetExceeded`] before the work.
//!
//! # Values
//!
//! A query reads each visited mod's value through one evaluation step, PoB's
//! `context:EvalMod(mod, cfg, globalLimits)`:
//!
//! - `context` is the store the query was asked of. It stays the same as the query walks up the
//!   parents, so a parent's tagged mod is evaluated against the queried store.
//! - `globalLimits` is a slot that a ModDB's `Sum`, `More` and `Tabulate` make fresh for each
//!   store level. A ModList passes none, and so do `Flag`, `Override`, `List`, `Max` and
//!   `EvalMod`.
//! - The step may give PoB's `nil`. Each query handles it where PoB does: `Sum` and `More` count
//!   it as 0 (`or 0`, which for a tagged mod covers `false` too), and `Flag`, `Override`, `List`
//!   (PoB's `nullValue` is an undefined global) and `Tabulate` pass over it. `Max` fails on it.
//!
//! An untagged mod gives its value as stored. Where PoB does arithmetic on a value, a numeral
//! string is coerced with `Numeral` semantics (design note 0001 §8).
//!
//! # Tags
//!
//! A tagged mod's value passes through its tags in order; each keeps it, scales it, or drops the
//! mod (`nil`), and the first drop ends the evaluation:
//!
//! - `Condition`, `ActorCondition`, `MultiplierThreshold` and `StatThreshold` keep or drop it;
//! - `Multiplier`, `PerStat` and `PercentStat` scale the number a value holds: a nested mod's
//!   value, else a value table's `value` entry, else the value itself, which becomes a number.
//!
//! A tag reads conditions, multipliers and stats through the same queries as everyone else, on
//! the evaluating store or, for a tag that names an actor, on that actor's main store, found
//! through the evaluating store's actor's links as PoB's `getActor` finds it. A link that does
//! not resolve drops a `Multiplier` or `MultiplierThreshold` mod, makes `PerStat` and
//! `PercentStat` read the evaluating store, and makes an `ActorCondition` not match (unless the
//! query's [`QueryCfg::actor`] is the tag's actor). After every tag, each tag's global limit caps the
//! value against the running total of its key, kept for one store level of a ModDB's `Sum`,
//! `More` or `Tabulate`.
//!
//! A numeral string tag field is converted where PoB does arithmetic on it, or `math.min` reads
//! it. Lua cannot order a number and a string, so a numeral threshold fails with
//! [`Error::NotANumber`] where PoB compares it with `<` or `>`, and differs from every number
//! where it compares with `~=`.
//!
//! A tag whose type none of `EvalMod`'s branches names is passed over, as PoB passes over it:
//! a type that is not a PoB tag type, or one of the PoB tag types that only other code reads
//! (`DisablesItem`, `Global`, `GlobalEffect`, `IgnoreCond`, `InSlot`, `SlotNumber`). Evaluation
//! otherwise fails closed rather than give a value PoB might not: a tag of a kind `EvalMod`
//! handles but this crate does not evaluate yet, or whose fields do not fit its kind, fails with
//! [`Error::UnknownTag`] when evaluation reaches it, and tags whose queries nest
//! more than 32 deep fail with [`Error::TooDeep`] where PoB recurses until Lua's stack
//! overflows.
//!
//! A tag with a field its kind does not read is one such misfit, although PoB ignores the field:
//! the model keeps it raw. None occur in the dumped tree mods; PLAN M3-23 re-counts them in
//! captured runtime mods.

#![forbid(unsafe_code)]
#![deny(clippy::indexing_slicing)]

pub mod calc;
mod context;
mod error;
mod query;
mod scale;
mod store;
mod tags;
mod value;
mod world;

pub use context::{CfgForm, EquippedItem, Gem, GemIds, ItemList, SkillCfg};
pub use error::{Error, Operation, TagProblem};
pub use query::{Combined, KindFilter, ModLookup, QueryCfg, Tabulated};
pub use scale::{Precision, Rounding, scaled};
pub use store::StoreClass;
pub use world::{ActorId, StoreId, Unmerged, World};
