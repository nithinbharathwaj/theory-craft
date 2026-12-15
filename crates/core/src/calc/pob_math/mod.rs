//! PoB's numeric vocabulary: the Lua primitives with LuaJIT's exact results, and PoB's rounding
//! helpers built on them (ADR-0001 §9).
//!
//! Transcendental functions are computed here and nowhere else (`clippy.toml`): `log`, `log2`
//! and `pow` by a port of the image's musl, which the `libm` crate does not match bit for bit,
//! and `sin`, `cos`, `tan` and `atan2` by the `libm` crate, whose ports of them are musl's.

pub mod helpers;
pub mod lua;
pub mod lua_table;
mod musl;
