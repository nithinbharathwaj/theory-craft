//! Setup: the character, config, custom mods and passive tree, in PoB's `initEnv` order (design
//! note 0003).

mod resolve;

pub use resolve::{AllocatedNode, Setup, resolve};
