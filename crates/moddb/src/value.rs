//! How PoB's Lua reads a mod value: as a truth value, or as a number in arithmetic.

// Behaviour reference: Classes/ModDB.lua ModDBClass:SumInternal (`result + mod.value`) @ 0ed218c5

use tc_core::model::{ModValue, Numeral};

use crate::{Error, Operation};

/// Lua truthiness: every value but `false` is true.
pub(crate) fn truthy(value: &ModValue) -> bool {
    !matches!(value, ModValue::Bool(false))
}

/// The number Lua arithmetic reads from `value`.
///
/// A numeral string is coerced with [`Numeral`] semantics (design note 0001 §8). Any other string
/// fails, including ones Lua would also coerce (`" 1"`, `"0x10"`, `"1e3"`): no PoB mod has one,
/// and failing is never a wrong value.
pub(crate) fn arithmetic(value: &ModValue, operation: Operation) -> Result<f64, Error> {
    match value {
        ModValue::Number(x) => Ok(*x),
        ModValue::Str(text) => Numeral::new(text)
            .map(|numeral| numeral.value())
            .ok_or(Error::NotANumber { operation }),
        _ => Err(Error::NotANumber { operation }),
    }
}

/// Lua's `==` on two numbers: IEEE equality, so NaN equals nothing and `-0` equals `0`.
pub(crate) fn lua_eq(a: f64, b: f64) -> bool {
    a == b
}

/// LuaJIT's `math.min(a, b)`: `a` when `a < b`, else `b`. So a NaN `a` gives `b`, a NaN `b`
/// gives NaN, and of `0` and `-0` the second is kept.
pub(crate) fn lua_min(a: f64, b: f64) -> f64 {
    if a < b { a } else { b }
}

/// LuaJIT's `math.max(a, b)`: `a` when `a > b`, else `b`, with the NaN and zero rules of
/// [`lua_min`].
pub(crate) fn lua_max(a: f64, b: f64) -> f64 {
    if a > b { a } else { b }
}
