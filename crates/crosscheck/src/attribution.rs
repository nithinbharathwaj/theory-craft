//! Attribution of a failing fixture to a stage boundary, by matching PoB's capture instances with
//! our checkpoint instances through `meta/checkpoint_map.toml` (docs/design/crosscheck.md §7.1,
//! §7.3).
//!
//! Instances are matched per fixture, by key, never by their relative order.

mod instance;
mod map;

pub use self::instance::{
    INSTANCES_CAP, Instance, InstanceKey, NAME_LEN, Name, SKILL_LEN, SkillId, parse_instances,
    parse_trace_captures,
};
pub use self::map::{Boundary, CheckpointMap, Row, Side};
