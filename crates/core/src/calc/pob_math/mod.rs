//! PoB's numeric vocabulary: the Lua primitives with LuaJIT's exact results (ADR-0001 §9).
//!
//! Transcendental functions are computed here and nowhere else (`clippy.toml`): `log` and `log2`
//! by a port of the image's musl, which the `libm` crate does not match bit for bit.

pub mod lua;
mod musl;
