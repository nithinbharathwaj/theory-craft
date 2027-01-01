//! Skill cost resources: PoB's `data.costs`.

// Behaviour reference: src/Data/Costs.lua, src/Modules/Data.lua data.costs (lines 770-777)
// @ 868135ae.

use crate::read::{At, Problem};

/// A resource a skill can cost, PoB's `data.costs[i]`.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Cost {
    /// The resource, such as `Mana` or `ManaPerMinute`, by which PoB looks the cost up.
    pub resource: Box<str>,
    /// The stat that sets the cost, such as `base_mana_cost`.
    pub stat: Box<str>,
    /// The cost's text, with `{0}` for the amount.
    pub text: Box<str>,
    /// What PoB divides the skill level's cost by: 60 for a cost per minute shown per second.
    pub divisor: f64,
}

impl Cost {
    /// Reads `data.costs` from the constants record, in PoB's order.
    pub(crate) fn read_all(constants: &At<'_>) -> Result<Box<[Self]>, Problem> {
        constants.field("costs")?.list(|at| {
            at.only_fields(&[&["Resource", "Stat", "ResourceString", "Divisor"]])?;
            Ok(Self {
                resource: at.field("Resource")?.text()?,
                stat: at.field("Stat")?.text()?,
                text: at.field("ResourceString")?.text()?,
                divisor: at.field("Divisor")?.f64()?,
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use tc_core::canon;

    use super::*;
    use crate::error::RecordProblem;

    #[test]
    fn read_all_keeps_pob_order_and_rejects_an_unknown_field() {
        let constants = canon::decode(
            br#"{"costs":[{"Divisor":1,"Resource":"Mana","ResourceString":"{0} Mana","Stat":"base_mana_cost"},{"Divisor":60,"Resource":"LifePerMinute","ResourceString":"{0} Life per second","Stat":"base_life_cost_per_minute"}]}"#,
        )
        .unwrap();
        let costs = Cost::read_all(&At::root(&constants)).unwrap();
        let got: Vec<_> = costs
            .iter()
            .map(|c| (&*c.resource, &*c.stat, &*c.text, c.divisor))
            .collect();
        assert_eq!(
            got,
            [
                ("Mana", "base_mana_cost", "{0} Mana", 1.0),
                (
                    "LifePerMinute",
                    "base_life_cost_per_minute",
                    "{0} Life per second",
                    60.0
                ),
            ]
        );
        let extra = canon::decode(
            br#"{"costs":[{"Divisor":1,"Resource":"Mana","ResourceString":"","Stat":"","x":1}]}"#,
        )
        .unwrap();
        let err = Cost::read_all(&At::root(&extra)).unwrap_err();
        assert!(
            matches!(err.problem, RecordProblem::UnexpectedField),
            "{err:?}"
        );
    }
}
