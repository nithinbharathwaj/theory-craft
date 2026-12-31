// Behaviour reference: Modules/CalcSetup.lua calcs.initEnv § weapon data (lines 2295-2329),
// Classes/Item.lua ItemClass:BuildModListForSlotNum § weaponData (lines 2747-2790) @ 60e8e7c4
// Behaviour reference: CalcPerform.lua addWeaponBaseStats (lines 361-380), Classes/ModList.lua
// ModListClass:SumInternal, Data/Global.lua MatchKeywordFlags (line 322) @ 60e8e7c4b

use tc_core::calc::damage::DamageTypeMap;
use tc_core::model::{KeywordFlags, ModKind, ModName, ModValue, Modifier};

use crate::weapon::HitRange;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Held {
    pub(crate) kind: Box<str>,
    pub(crate) weapon: Option<WeaponTraits>,
    /// What `addWeaponBaseStats` writes for this hand; `None` for an item that is no weapon, or
    /// when the engine cannot compute the values.
    pub(crate) base_stats: Option<WeaponBaseStats>,
}

/// A hand's weapon damage ranges and base Accuracy, behind the `…OnWeapon 1` and `2` outputs.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct WeaponBaseStats {
    pub(crate) damage: DamageTypeMap<HitRange>,
    pub(crate) accuracy: f64,
}

/// The sum of the `Accuracy` BASE mods in `mods` that an empty cfg matches; `None` when one of
/// them is tagged or not a number.
pub(crate) fn base_accuracy(mods: &[Modifier]) -> Option<f64> {
    let name = ModName::from_pob("Accuracy");
    let keywords = !KeywordFlags::MATCH_ALL;
    mods.iter()
        .filter(|m| {
            m.name == name
                && m.kind == ModKind::Base
                && m.flags.is_empty()
                && (m.keyword_flags & keywords).is_empty()
        })
        .try_fold(0.0, |sum, m| match &m.value {
            ModValue::Number(value) if m.tags.is_empty() => Some(sum + value),
            _ => None,
        })
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct WeaponTraits {
    pub(crate) counts_as_all_1h: bool,
    pub(crate) counts_as_dual_wielding: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Worn {
    Helmet,
    BodyArmour,
    Gloves,
    Boots,
}

impl Worn {
    pub(crate) const ALL: [Self; 4] = [Self::Helmet, Self::BodyArmour, Self::Gloves, Self::Boots];

    pub(crate) const fn slot(self) -> &'static str {
        match self {
            Self::Helmet => "Helmet",
            Self::BodyArmour => "Body Armour",
            Self::Gloves => "Gloves",
            Self::Boots => "Boots",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Loadout {
    pub(crate) main_hand: Option<Held>,
    pub(crate) off_hand: Option<Held>,
    pub(crate) worn: Vec<Worn>,
}

impl Loadout {
    pub(crate) fn wears(&self, slot: Worn) -> bool {
        self.worn.contains(&slot)
    }

    pub(crate) fn heap_bytes(&self) -> usize {
        let kind = |held: &Option<Held>| held.as_ref().map_or(0, |held| held.kind.len());
        kind(&self.main_hand)
            .saturating_add(kind(&self.off_hand))
            .saturating_add(self.worn.len().saturating_mul(size_of::<Worn>()))
    }
}

#[cfg(test)]
mod tests {
    use tc_core::canon;

    use super::*;

    fn accuracy(fields: &str) -> Modifier {
        let json = format!(r#"{{{fields}"name":"Accuracy","type":"BASE","value":5}}"#);
        Modifier::try_from(&canon::decode(json.as_bytes()).unwrap()).unwrap()
    }

    #[test]
    fn base_accuracy_sums_the_untagged_base_mods_an_empty_cfg_matches() {
        let plain = r#""flags":0,"keywordFlags":0,"#;
        let cases = [
            ("no mod", vec![], Some(0.0)),
            (
                "two plain mods",
                vec![accuracy(plain), accuracy(plain)],
                Some(10.0),
            ),
            (
                "attack-flagged mod is skipped",
                vec![accuracy(plain), accuracy(r#""flags":1,"keywordFlags":0,"#)],
                Some(5.0),
            ),
            (
                "keyword mod is skipped",
                vec![accuracy(r#""flags":0,"keywordFlags":65536,"#)],
                Some(0.0),
            ),
            (
                "match-all alone matches",
                vec![accuracy(r#""flags":0,"keywordFlags":1073741824,"#)],
                Some(5.0),
            ),
            (
                "tagged mod is not modelled",
                vec![
                    accuracy(plain),
                    accuracy(
                        r##""#1":{"type":"Condition","var":"Moving"},"flags":0,"keywordFlags":0,"##,
                    ),
                ],
                None,
            ),
        ];
        for (case, mods, want) in cases {
            assert_eq!(base_accuracy(&mods), want, "{case}");
        }
    }
}
