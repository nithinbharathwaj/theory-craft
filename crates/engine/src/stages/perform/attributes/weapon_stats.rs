// Behaviour reference: CalcPerform.lua addWeaponBaseStats (lines 361-380), its call in
// doActorAttribsConditions (line 517) @ 60e8e7c4b

use tc_core::calc::damage::DamageType;

use super::Db;
use crate::loadout::Held;
use crate::{CalcError, DiagnosticKind, OutStat, StageCtx};

struct HandStats {
    min: [OutStat; 5],
    max: [OutStat; 5],
    accuracy: OutStat,
}

const HANDS: [HandStats; 2] = [
    HandStats {
        min: [
            OutStat::PhysicalMinOnWeapon1,
            OutStat::LightningMinOnWeapon1,
            OutStat::ColdMinOnWeapon1,
            OutStat::FireMinOnWeapon1,
            OutStat::ChaosMinOnWeapon1,
        ],
        max: [
            OutStat::PhysicalMaxOnWeapon1,
            OutStat::LightningMaxOnWeapon1,
            OutStat::ColdMaxOnWeapon1,
            OutStat::FireMaxOnWeapon1,
            OutStat::ChaosMaxOnWeapon1,
        ],
        accuracy: OutStat::AccuracyOnWeapon1,
    },
    HandStats {
        min: [
            OutStat::PhysicalMinOnWeapon2,
            OutStat::LightningMinOnWeapon2,
            OutStat::ColdMinOnWeapon2,
            OutStat::FireMinOnWeapon2,
            OutStat::ChaosMinOnWeapon2,
        ],
        max: [
            OutStat::PhysicalMaxOnWeapon2,
            OutStat::LightningMaxOnWeapon2,
            OutStat::ColdMaxOnWeapon2,
            OutStat::FireMaxOnWeapon2,
            OutStat::ChaosMaxOnWeapon2,
        ],
        accuracy: OutStat::AccuracyOnWeapon2,
    },
];

const MECHANIC: &str = "perform.weapon_base_stats";

pub(super) fn write(ctx: &mut StageCtx<'_>, db: Db) -> Result<(), CalcError> {
    let loadout = ctx.state().loadout(db.actor)?;
    let weapon = |held: &Option<Held>| {
        held.as_ref()
            .filter(|held| held.weapon.is_some())
            .map(|held| held.base_stats)
    };
    let [main, off] = [weapon(&loadout.main_hand), weapon(&loadout.off_hand)];
    if main.is_none() {
        return Ok(());
    }
    for (hand, stats) in [main, off].into_iter().zip(&HANDS) {
        let Some(base) = hand else { continue };
        let Some(base) = base else {
            ctx.diagnose(DiagnosticKind::Unsupported { mechanic: MECHANIC })?;
            continue;
        };
        for ((kind, min), max) in DamageType::ALL.into_iter().zip(stats.min).zip(stats.max) {
            let range = base.damage[kind];
            for (stat, value) in [(min, range.min), (max, range.max)] {
                if let Some(value) = value {
                    ctx.set_stat(db.actor, stat, value)?;
                }
            }
        }
        ctx.set_stat(db.actor, stats.accuracy, base.accuracy)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use tc_core::calc::damage::DamageTypeMap;

    use super::super::conditions::tests::run_stage;
    use super::*;
    use crate::loadout::{Loadout, WeaponBaseStats, WeaponTraits};
    use crate::weapon::HitRange;
    use crate::{ActorRef, State};

    fn stats(physical: (f64, f64), accuracy: f64) -> WeaponBaseStats {
        let mut damage = DamageTypeMap::<HitRange>::default();
        damage[DamageType::Physical] = HitRange {
            min: Some(physical.0),
            max: Some(physical.1),
        };
        damage[DamageType::Fire] = HitRange {
            min: Some(2.0),
            max: None,
        };
        WeaponBaseStats { damage, accuracy }
    }

    fn held(kind: &str, weapon: bool, base_stats: Option<WeaponBaseStats>) -> Option<Held> {
        Some(Held {
            kind: kind.into(),
            weapon: weapon.then(WeaponTraits::default),
            base_stats,
        })
    }

    fn hands(main_hand: Option<Held>, off_hand: Option<Held>) -> Loadout {
        Loadout {
            main_hand,
            off_hand,
            worn: Vec::new(),
        }
    }

    fn written(state: &State) -> Vec<(&'static str, f64)> {
        let store = state.stats(ActorRef::Player).unwrap();
        HANDS
            .iter()
            .flat_map(|hand| hand.min.into_iter().chain(hand.max).chain([hand.accuracy]))
            .filter_map(|stat| Some((stat.pob_name(), store.get(stat)?)))
            .collect()
    }

    fn unsupported(state: &State) -> usize {
        let wanted = DiagnosticKind::Unsupported { mechanic: MECHANIC };
        state
            .diagnostics()
            .iter()
            .filter(|diagnostic| diagnostic.kind == wanted)
            .count()
    }

    #[test]
    fn write_sets_each_weapon_hands_set_ranges_and_accuracy() {
        let main = held("One Hand Mace", true, Some(stats((6.0, 10.0), 30.0)));
        let off = held("One Hand Mace", true, Some(stats((34.0, 56.0), 0.0)));
        let state = run_stage(hands(main, off), false);
        assert_eq!(
            written(&state),
            [
                ("PhysicalMinOnWeapon 1", 6.0),
                ("FireMinOnWeapon 1", 2.0),
                ("PhysicalMaxOnWeapon 1", 10.0),
                ("AccuracyOnWeapon 1", 30.0),
                ("PhysicalMinOnWeapon 2", 34.0),
                ("FireMinOnWeapon 2", 2.0),
                ("PhysicalMaxOnWeapon 2", 56.0),
                ("AccuracyOnWeapon 2", 0.0),
            ]
        );
        assert_eq!(unsupported(&state), 0);
    }

    #[test]
    fn write_skips_an_off_hand_that_is_no_weapon() {
        let main = held("Bow", true, Some(stats((6.0, 10.0), 0.0)));
        let state = run_stage(hands(main, held("Quiver", false, None)), false);
        let names: Vec<_> = written(&state).into_iter().map(|(name, _)| name).collect();
        assert_eq!(
            names,
            [
                "PhysicalMinOnWeapon 1",
                "FireMinOnWeapon 1",
                "PhysicalMaxOnWeapon 1",
                "AccuracyOnWeapon 1"
            ]
        );
    }

    #[test]
    fn write_sets_nothing_without_a_main_hand_weapon() {
        let off = || held("One Hand Mace", true, Some(stats((6.0, 10.0), 5.0)));
        for (case, main) in [
            ("empty main hand", None),
            (
                "main hand item that is no weapon",
                held("Sceptre", false, None),
            ),
        ] {
            let state = run_stage(hands(main, off()), false);
            assert_eq!(written(&state), [], "{case}");
        }
    }

    #[test]
    fn write_reports_a_weapon_whose_base_stats_are_not_modelled() {
        let main = held("One Hand Mace", true, None);
        let off = held("One Hand Mace", true, Some(stats((34.0, 56.0), 0.0)));
        let state = run_stage(hands(main, off), false);
        let names: Vec<_> = written(&state).into_iter().map(|(name, _)| name).collect();
        assert_eq!(
            names,
            [
                "PhysicalMinOnWeapon 2",
                "FireMinOnWeapon 2",
                "PhysicalMaxOnWeapon 2",
                "AccuracyOnWeapon 2"
            ]
        );
        assert_eq!(unsupported(&state), 1);
    }
}
