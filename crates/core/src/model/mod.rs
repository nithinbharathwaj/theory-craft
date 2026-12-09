//! The typed PoB modifier model (design note 0001 §2).
//!
//! The model types carry no serde derives: the canon codec is the only boundary.

// Behaviour reference: ModTools.lua modLib.createMod @ 0ed218c5

mod flags;
mod mod_name;
mod modifier;
mod source;

pub use flags::{KeywordFlags, ModFlags};
pub use mod_name::{ModName, OutputName, StatId, VarId};
pub use modifier::ModKind;
pub use source::Source;
