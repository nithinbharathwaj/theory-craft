//! Typed game data loaded from bytes, and `OracleModSource`.
//!
//! Calculates no build, and does no I/O: a caller reads or fetches the files of a data directory
//! such as `data/pob-0ed218c5/` and hands their bytes to [`GameData::load`], on native and WASM
//! alike. The directory's [`Manifest`] lists each file under a content-addressed name with its
//! sha256 and record count, and the loader checks the bytes against it (ADR-0002 §2, §5).
//!
//! Each file holds canon documents (`docs/design/crosscheck.md` §3), one record per line. Nodes
//! and classes load into typed values, with every node mod converted to a
//! [`Modifier`](tc_core::model::Modifier), and the oracle parse table loads into
//! [`OracleModSource`]. Skills, gems and the skill stat map load typed, stat maps as mod templates
//! (design note 0008), and the tree's node positions and edges are computed at load, as PoB
//! computes them when it loads the tree, into [`TreeGeometry`]. Item bases, unique and rare item
//! texts, item mods, runes and the functions the data embeds load as typed values that hold the
//! identity of each record. The config tab's option list loads typed, its functions named by
//! [`FnRef`](tc_core::model::FnRef). The other tables stay canon values until a consumer needs
//! them typed.

#![forbid(unsafe_code)]
#![deny(clippy::indexing_slicing)]

mod ailment;
mod class;
mod config;
mod config_option;
mod cost;
mod error;
mod frame;
mod game_data;
mod geometry;
mod item;
mod manifest;
mod minion;
mod node;
mod oracle;
mod parser;
mod pin;
mod read;
mod scalability;
mod skill;
mod stat_map;
mod weapon;

pub use ailment::{AilmentSource, AilmentTables, NonDamagingAilment};
pub use class::{Ascendancy, Attributes, Class};
pub use config::{CONFIG_DEFAULTS_MOD_PATHS, ConfigDefaults, ConfigInput};
pub use config_option::{
    ConfigEntry, ConfigLabel, ConfigOption, ConfigSection, Control, Implied, ListItem, NameKind,
    ShowRule, Tooltip,
};
pub use cost::Cost;
pub use error::{Counted, Error, ManifestProblem, RecordProblem};
pub use frame::NodeFrame;
pub use game_data::GameData;
pub use geometry::{Edge, EdgeShape, Group, NodePosition, OrbitArc, Point, TreeGeometry};
pub use item::{
    AffixType, ArmourBase, BaseRequirements, ItemBase, ItemMod, RareTemplate, Rune, RuneLines,
    RuneSlot, UniqueItem, Usable, WeaponBase,
};
pub use manifest::{
    Counts, FileEntry, FileName, MAX_MANIFEST_BYTES, Manifest, ParserFiles, SCHEMA,
};
pub use minion::{MINION_MOD_PATHS, Minion, Resists};
pub use node::{
    EffectId, NODE_MOD_PATHS, Node, NodeArt, NodeId, NodeKind, NodeOption, NodeOptions,
    NodeOverlay, VariantRequirement,
};
pub use oracle::{OracleModSource, OracleOrigin, UnsupportedLine};
pub use parser::{
    Captured, Conqueror, Entry, Enums, FlagType, Form, Fragment, HandlerRef, JewelFunc, Lookup,
    Misc, NameEntry, ParserTables, PatternList, PatternTable, TagSpec, Upvalue,
};
pub use pin::{POB_LOCK, data_dir_name, locked_data_path};
pub use scalability::{ModScalability, Scalability};
pub use skill::{
    AltQuality, Colour, EmbeddedFunction, Gem, Instance, InstanceError, Interpolation, Levels,
    Skill, SkillLevel, StatSet, StatSetLevel, StatValue, SupportContext,
};
pub use stat_map::{MapPart, Scale, StatMap, StatMapping};
pub use weapon::{DefaultAttacks, UnarmedWeapon, WeaponType};
