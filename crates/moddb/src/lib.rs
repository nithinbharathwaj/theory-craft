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
//! An untagged mod gives its value as stored, and a tagged mod fails closed with
//! [`Error::TaggedMod`] until tag evaluation (PLAN M1-08) replaces that step. Where PoB does
//! arithmetic on a value, a numeral string is coerced with `Numeral` semantics (design note 0001
//! §8).

#![deny(clippy::indexing_slicing)]

pub mod calc;
mod error;
mod query;
mod scale;
mod store;
mod value;
mod world;

pub use error::{Error, Operation};
pub use query::{Combined, KindFilter, ModLookup, QueryCfg, Tabulated};
pub use scale::{Precision, Rounding};
pub use store::StoreClass;
pub use world::{ActorId, StoreId, Unmerged, World};
