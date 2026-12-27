//! The skill's own damage over time, `offence.skill_dot`, and the combined DPS of its hits,
//! ailments and damage over time, `offence.combined_dps` (design note 0027).

mod combined;
mod skill;
#[cfg(test)]
mod tests;

pub use combined::CombinedDps;
pub use skill::{DECAY, DOT_VARIANT, DROPS_BURNING_GROUND, SkillDot};
