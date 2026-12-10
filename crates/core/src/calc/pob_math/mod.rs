//! PoB's numeric vocabulary: the Lua primitives with LuaJIT's exact results (ADR-0001 §9).
//!
//! Transcendental functions go through `libm` here and nowhere else (`clippy.toml`).

pub mod lua;
