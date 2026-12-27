//! The skill's own damage over time, `offence.skill_dot` (design note 0027).

mod skill;
#[cfg(test)]
mod tests;

pub use skill::{DECAY, DOT_VARIANT, DROPS_BURNING_GROUND, SkillDot};
