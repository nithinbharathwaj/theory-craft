//! Typed payloads of the tag kinds that scale or cap a mod's value: `Limit` and `DistanceRamp`
//! (design note 0001 §2).

// Behaviour reference: ModStore.lua ModStoreClass:EvalMod (DistanceRamp :722, Limit :739)
// @ 868135ae

use crate::model::tag::fields::{Misfit, Reader, Writer, required, sequence};
use crate::model::tag::payload::Amount;
use crate::model::{LuaTable, ModValue};

/// `Limit`: caps the value at an amount, or, with `neg`, floors it at minus the amount.
#[derive(Clone, Debug, PartialEq)]
pub struct LimitTag {
    /// `limit` or `limitVar`.
    pub amount: Amount,
    /// `neg`: floors the value at minus the amount instead.
    pub neg: bool,
}

/// `DistanceRamp`: scales the value by a multiplier interpolated linearly over the skill's
/// distance to its target, held at the first and last points outside them.
#[derive(Clone, Debug, PartialEq)]
pub struct DistanceRampTag {
    /// `ramp`: the points, in PoB's order; never empty.
    pub ramp: Vec<RampPoint>,
}

/// A point of a distance ramp: `{ distance, multiplier }`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RampPoint {
    /// The distance.
    pub distance: f64,
    /// The multiplier at that distance.
    pub multiplier: f64,
}

impl LimitTag {
    pub(super) fn read(fields: &mut Reader) -> Result<Self, Misfit> {
        Ok(Self {
            amount: required(fields.amount("limit", "limitVar")?, "limit")?,
            neg: fields.switch("neg")?,
        })
    }

    pub(super) fn write(&self) -> LuaTable {
        let mut fields = Writer::new("Limit");
        fields.amount("limit", "limitVar", Some(&self.amount));
        fields.switch("neg", self.neg);
        fields.finish()
    }
}

impl DistanceRampTag {
    pub(super) fn read(fields: &mut Reader) -> Result<Self, Misfit> {
        let ramp = fields.field("ramp", |value| match value {
            ModValue::Table(table) => sequence(table, point).filter(|points| !points.is_empty()),
            _ => None,
        })?;
        Ok(Self {
            ramp: required(ramp, "ramp")?,
        })
    }

    pub(super) fn write(&self) -> LuaTable {
        let mut fields = Writer::new("DistanceRamp");
        let points = self.ramp.iter().map(|point| {
            let pair = [point.distance, point.multiplier].map(ModValue::Number);
            ModValue::Table(LuaTable::sequence(pair))
        });
        fields.value("ramp", ModValue::Table(LuaTable::sequence(points)));
        fields.finish()
    }
}

/// A ramp point: a sequence of two Lua numbers.
fn point(value: &ModValue) -> Option<RampPoint> {
    let ModValue::Table(table) = value else {
        return None;
    };
    match sequence(table, |item| match item {
        ModValue::Number(x) => Some(*x),
        _ => None,
    })?
    .as_slice()
    {
        &[distance, multiplier] => Some(RampPoint {
            distance,
            multiplier,
        }),
        _ => None,
    }
}
