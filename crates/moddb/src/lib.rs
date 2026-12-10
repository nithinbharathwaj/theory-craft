//! ModDB storage with PoB-exact query semantics, actor links and routing, and the ModDB-backed
//! calculation adapters (`calc_val`, `calc_mod`).
//!
//! Knows nothing about stages, skills or the UI.
//!
//! A [`World`] holds every store and actor. A store is one of PoB's two classes
//! ([`StoreClass`]), may have a parent store, and belongs to an actor; actors link to each other
//! (`player`, `parent`, `enemy`, `minion`, `partyMembers`). Mutations follow PoB's
//! `ModStore`, `ModDB` and `ModList` classes exactly, including where the two classes differ.

#![deny(clippy::indexing_slicing)]

mod error;
mod scale;
mod store;
mod value;
mod world;

pub use error::{Error, Operation};
pub use scale::{Precision, Rounding};
pub use store::StoreClass;
pub use world::{ActorId, StoreId, World};
