//! The tags that cap or scale a mod's value itself: `Limit` and `DistanceRamp`.

// Behaviour reference: Classes/ModStore.lua ModStoreClass:EvalMod (DistanceRamp :722,
// Limit :739) @ 868135ae

use std::borrow::Cow;

use tc_core::model::{DistanceRampTag, LimitTag, ModValue, RampPoint};

use super::{Rule, Scope};
use crate::value::{arithmetic, lua_max, lua_min};
use crate::{Error, Operation};

/// The number a value is as `math.min`, `math.max` and `*` read it.
fn number(value: &ModValue) -> Result<f64, Error> {
    arithmetic(value, Operation::Tag)
}

// `math.min(value, limit)`, or with `neg`, `math.max(value, -limit)`. The limit is read on the
// evaluating store.
impl Rule for LimitTag {
    fn apply<'m>(
        &self,
        scope: &Scope<'_>,
        value: Cow<'m, ModValue>,
    ) -> Result<Option<Cow<'m, ModValue>>, Error> {
        let limit = scope.amount(scope.store, &self.amount)?;
        let value = number(&value)?;
        let limited = if self.neg {
            lua_max(value, -limit)
        } else {
            lua_min(value, limit)
        };
        Ok(Some(Cow::Owned(ModValue::Number(limited))))
    }
}

impl Rule for DistanceRampTag {
    fn apply<'m>(
        &self,
        scope: &Scope<'_>,
        value: Cow<'m, ModValue>,
    ) -> Result<Option<Cow<'m, ModValue>>, Error> {
        let Some(distance) = scope.cfg.skill.distance else {
            return Ok(None);
        };
        let multiplier = ramp(&self.ramp, distance).ok_or(Error::NotANumber {
            operation: Operation::Tag,
        })?;
        Ok(Some(Cow::Owned(ModValue::Number(
            number(&value)? * multiplier,
        ))))
    }
}

/// The multiplier at `distance`: the first point's at or before it, the last point's at or past
/// it, else interpolated between the first pair, in PoB's order, whose second point is at or past
/// it. `None` only for a NaN distance, which finds no pair, where PoB indexes past the last
/// point and fails.
fn ramp(points: &[RampPoint], distance: f64) -> Option<f64> {
    let (first, last) = (points.first()?, points.last()?);
    if distance <= first.distance {
        return Some(first.multiplier);
    }
    if distance >= last.distance {
        return Some(last.multiplier);
    }
    points.windows(2).find_map(|pair| match pair {
        [at, next] if distance <= next.distance => Some(
            at.multiplier
                + (next.multiplier - at.multiplier) * (distance - at.distance)
                    / (next.distance - at.distance),
        ),
        _ => None,
    })
}
