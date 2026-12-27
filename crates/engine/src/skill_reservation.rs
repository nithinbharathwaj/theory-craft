//! What setup leaves for an active skill's reservation: its cfg, its bases from the active level
//! and `skillData`, and the level's cost (design note 0023 §2).

// Behaviour reference: Modules/CalcActiveSkill.lua calcs.buildActiveSkillModList § skillCfg
// (lines 702-716), the granted effect level (lines 833-850), skill data (lines 936-942);
// Modules/CalcDefence.lua calcs.doActorLifeManaSpiritReservation § bases (lines 216-228)
// @ 868135ae

use std::mem::size_of;

use tc_core::calc::reservation::{Amounts, Forced, PerPool, Pool, SkillBases};
use tc_core::model::{ModValue, TableKey};
use tc_data::SkillLevel;
use tc_moddb::QueryCfg;

/// The mechanic reported when a reservation `skillData` key holds something other than a number.
pub(crate) const UNREADABLE_DATA: &str = "defence.reservation_data";

/// The `Mana` and `Life` costs of a level that has a cost table.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct LevelCost {
    pub(crate) mana: f64,
    pub(crate) life: f64,
}

/// One active skill's reservation inputs, as setup leaves them.
#[derive(Clone, Debug)]
pub(crate) struct ReservationInputs {
    /// The skill cfg the reservation queries the skill mod list with.
    pub(crate) cfg: QueryCfg,
    /// Each pool's bases, `skillData`'s value else the level's else 0, and forced values.
    pub(crate) bases: SkillBases,
    /// The level's cost, when it has a cost table.
    pub(crate) cost: Option<LevelCost>,
    /// `skillData.SupportedByAutoexertion`.
    pub(crate) autoexertion: bool,
}

impl ReservationInputs {
    /// The inputs of a skill with the skill cfg `cfg`, the active level `level` and the
    /// `SkillData` values `skill_data` in PoB's list order (none for a disabled skill). A
    /// reservation key whose value is not a number or `false` counts as unset and reports
    /// [`UNREADABLE_DATA`] through `unsupported`.
    pub(crate) fn new(
        cfg: QueryCfg,
        level: Option<&SkillLevel>,
        skill_data: &[ModValue],
        unsupported: &mut dyn FnMut(&'static str),
    ) -> Self {
        let data = Data::read(skill_data, unsupported);
        let level_spirit = level.and_then(|level| level.spirit_reservation_flat);
        let mut bases = SkillBases::default();
        for pool in Pool::ALL {
            let set = data.base.get(pool);
            let level_flat = if pool == Pool::Spirit {
                level_spirit
            } else {
                None
            };
            *bases.base.get_mut(pool) = Amounts {
                flat: set.flat.or(level_flat).unwrap_or(0.0),
                percent: set.percent.unwrap_or(0.0),
            };
        }
        bases.forced = data.forced;
        let cost = level.filter(|level| !level.cost.is_empty()).map(|level| {
            let of = |resource: &str| {
                let found = level.cost.iter().find(|(name, _)| &**name == resource);
                found.map_or(0.0, |(_, amount)| *amount)
            };
            LevelCost {
                mana: of("Mana"),
                life: of("Life"),
            }
        });
        Self {
            cfg,
            bases,
            cost,
            autoexertion: data.autoexertion,
        }
    }

    /// The bytes the inputs hold on the heap, an upper bound for the cfg's skill part.
    pub(crate) fn heap_bytes(&self) -> usize {
        let skill = &self.cfg.skill;
        let text = |text: &Option<Box<str>>| text.as_ref().map_or(0, |text| text.len());
        let set_entry = 32;
        let gem = skill.gem.as_ref().map_or(0, |gem| {
            let tags: usize = gem.tags.iter().map(|tag| tag.len() + set_entry).sum();
            let flags: usize = (gem.base_flags.iter().flatten())
                .map(|flag| flag.len() + set_entry)
                .sum();
            gem.name.len() + tags + flags
        });
        let base_flags: usize = (skill.base_flags.iter())
            .map(|flag| flag.len() + set_entry)
            .sum();
        let conditions = self.cfg.skill_conditions().count() * set_entry;
        text(&skill.name)
            + text(&skill.summon_name)
            + text(&skill.id)
            + text(&skill.slot_name)
            + text(&skill.socket_color)
            + skill.types.len() * (size_of::<tc_core::model::SkillTypeId>() + set_entry)
            + gem
            + base_flags
            + conditions
            + self.cfg.source.as_ref().map_or(0, String::len)
    }
}

/// The optional values of a pool's `skillData` keys.
#[derive(Clone, Copy, Debug, Default)]
struct Set {
    flat: Option<f64>,
    percent: Option<f64>,
}

/// The reservation keys of a skill's `skillData`.
#[derive(Debug, Default)]
struct Data {
    base: PerPool<Set>,
    forced: PerPool<Forced>,
    autoexertion: bool,
}

impl Data {
    /// The keys `values` (`{ key = …, value = … }` tables) set, each value replacing the one
    /// before it and a missing value clearing the key.
    fn read(values: &[ModValue], unsupported: &mut dyn FnMut(&'static str)) -> Self {
        let mut data = Self::default();
        for value in values {
            let ModValue::Table(table) = value else {
                continue;
            };
            let field = |name: &str| table.get(&TableKey::Str(name.into()));
            let Some(ModValue::Str(key)) = field("key") else {
                continue;
            };
            let value = field("value");
            if &**key == "SupportedByAutoexertion" {
                data.autoexertion = !matches!(value, None | Some(ModValue::Bool(false)));
                continue;
            }
            if let Some(slot) = data.slot(key) {
                *slot = match value {
                    None | Some(ModValue::Bool(false)) => None,
                    Some(ModValue::Number(number)) => Some(*number),
                    Some(_) => {
                        unsupported(UNREADABLE_DATA);
                        None
                    }
                };
            }
        }
        data
    }

    /// The value `key` names, by [`KEYS`].
    fn slot(&mut self, key: &str) -> Option<&mut Option<f64>> {
        let (pool, field) = KEYS.iter().find_map(|(pool, names)| {
            let field = names.iter().position(|name| *name == key)?;
            Some((*pool, field))
        })?;
        let base = self.base.get_mut(pool);
        let forced = self.forced.get_mut(pool);
        [
            &mut base.flat,
            &mut base.percent,
            &mut forced.flat,
            &mut forced.percent,
        ]
        .into_iter()
        .nth(field)
    }
}

/// Each pool's reservation keys of `skillData`, in the case PoB writes them: the base flat and
/// percentage, then the forced flat and percentage.
const KEYS: [(Pool, [&str; 4]); 3] = [
    (
        Pool::Life,
        [
            "lifeReservationFlat",
            "lifeReservationPercent",
            "LifeReservationFlatForced",
            "LifeReservationPercentForced",
        ],
    ),
    (
        Pool::Mana,
        [
            "manaReservationFlat",
            "manaReservationPercent",
            "ManaReservationFlatForced",
            "ManaReservationPercentForced",
        ],
    ),
    (
        Pool::Spirit,
        [
            "spiritReservationFlat",
            "spiritReservationPercent",
            "SpiritReservationFlatForced",
            "SpiritReservationPercentForced",
        ],
    ),
];

#[cfg(test)]
mod tests {
    use tc_core::canon;
    use tc_core::model::Modifier;

    use super::*;

    /// The value of a `SkillData` mod whose value is `json`.
    fn value(json: &str) -> ModValue {
        let json = format!(
            r#"{{"flags":0,"keywordFlags":0,"name":"SkillData","type":"LIST","value":{json}}}"#
        );
        let canon = canon::decode(json.as_bytes()).unwrap();
        Modifier::try_from(&canon).unwrap().value
    }

    fn inputs(level: Option<&SkillLevel>, json: &[&str]) -> (ReservationInputs, Vec<&'static str>) {
        let values: Vec<ModValue> = json.iter().map(|json| value(json)).collect();
        let mut reported = Vec::new();
        let inputs = ReservationInputs::new(QueryCfg::default(), level, &values, &mut |m| {
            reported.push(m);
        });
        (inputs, reported)
    }

    fn level(spirit: Option<f64>, cost: &[(&str, f64)]) -> SkillLevel {
        let mut level = SkillLevel::default();
        level.spirit_reservation_flat = spirit;
        level.cost = cost.iter().map(|(name, n)| ((*name).into(), *n)).collect();
        level
    }

    #[test]
    fn new_takes_skill_data_over_the_level_and_zero_otherwise() {
        let herald = level(Some(30.0), &[]);
        let (plain, _) = inputs(Some(&herald), &[]);
        assert_eq!(
            plain.bases.base.spirit,
            Amounts {
                flat: 30.0,
                percent: 0.0
            }
        );
        assert_eq!(plain.bases.base.mana, Amounts::default());
        let (zeroed, reported) = inputs(
            Some(&herald),
            &[
                r#"{"key":"spiritReservationFlat","value":0}"#,
                r#"{"key":"manaReservationPercent","value":12.5}"#,
                r#"{"key":"lifeReservationFlat","value":7}"#,
            ],
        );
        assert_eq!(
            zeroed.bases.base.spirit,
            Amounts::default(),
            "0 is set in Lua"
        );
        assert_eq!(
            zeroed.bases.base.mana,
            Amounts {
                flat: 0.0,
                percent: 12.5
            }
        );
        assert_eq!(
            zeroed.bases.base.life,
            Amounts {
                flat: 7.0,
                percent: 0.0
            }
        );
        assert!(reported.is_empty());
    }

    #[test]
    fn new_keeps_the_last_value_of_a_key_and_a_missing_value_clears_it() {
        let (inputs, _) = inputs(
            None,
            &[
                r#"{"key":"ManaReservationPercentForced","value":45}"#,
                r#"{"key":"LifeReservationFlatForced","value":3}"#,
                r#"{"key":"LifeReservationFlatForced"}"#,
                r#"{"key":"SpiritReservationFlatForced","value":10}"#,
                r#"{"key":"SpiritReservationFlatForced","value":20}"#,
            ],
        );
        let forced = inputs.bases.forced;
        assert_eq!(forced.mana.percent, Some(45.0));
        assert_eq!(forced.life.flat, None);
        assert_eq!(forced.spirit.flat, Some(20.0));
    }

    #[test]
    fn new_matches_the_case_pob_writes_each_key_in() {
        let (inputs, _) = inputs(
            None,
            &[
                r#"{"key":"SpiritReservationFlat","value":5}"#,
                r#"{"key":"spiritReservationFlatForced","value":5}"#,
                r#"{"key":"blasphemyReservationFlatSpirit","value":5}"#,
            ],
        );
        assert_eq!(inputs.bases, SkillBases::default());
    }

    #[test]
    fn new_reads_autoexertion_as_lua_truthiness() {
        for (json, want) in [
            (r#"{"key":"SupportedByAutoexertion","value":true}"#, true),
            (r#"{"key":"SupportedByAutoexertion","value":0}"#, true),
            (r#"{"key":"SupportedByAutoexertion","value":false}"#, false),
            (r#"{"key":"SupportedByAutoexertion"}"#, false),
        ] {
            assert_eq!(inputs(None, &[json]).0.autoexertion, want, "{json}");
        }
    }

    #[test]
    fn new_reports_a_value_that_is_not_a_number_and_leaves_the_key_unset() {
        let herald = level(Some(30.0), &[]);
        let (inputs, reported) = inputs(
            Some(&herald),
            &[
                r#"{"key":"spiritReservationFlat","value":"5"}"#,
                r#"{"key":"manaReservationFlat","value":false}"#,
            ],
        );
        assert_eq!(inputs.bases.base.spirit.flat, 30.0);
        assert_eq!(reported, [UNREADABLE_DATA]);
    }

    #[test]
    fn new_reads_the_level_cost_only_when_the_level_has_one() {
        let (none, _) = inputs(Some(&level(None, &[])), &[]);
        assert_eq!(none.cost, None);
        let (mana, _) = inputs(Some(&level(None, &[("Mana", 9.0)])), &[]);
        assert_eq!(
            mana.cost,
            Some(LevelCost {
                mana: 9.0,
                life: 0.0
            })
        );
    }
}
