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
//! 2. within a store, the query's names in argument order (at most 8);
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
//! A query reads each visited mod's value through one evaluation step. An untagged mod gives
//! its value as stored; a tagged mod fails closed with [`Error::TaggedMod`] until tag evaluation
//! (PLAN M1-08) replaces that step. Where PoB does arithmetic on a value, a numeral string is
//! coerced with `Numeral` semantics (design note 0001 §8).

#![deny(clippy::indexing_slicing)]

pub mod calc;
mod error;
mod query;
mod scale;
mod store;
mod value;
mod world;

pub use error::{Error, Operation};
pub use query::{KindFilter, ModLookup, QueryCfg, Tabulated};
pub use scale::{Precision, Rounding};
pub use store::StoreClass;
pub use world::{ActorId, StoreId, World};
