//! ModDB storage with PoB-exact query semantics, actor links and routing, and the ModDB-backed
//! calculation adapters (`calc_val`, `calc_mod`).
//!
//! Knows nothing about stages, skills or the UI.

#![deny(clippy::indexing_slicing)]
