//! The skill's conversion table, from its mod list queried with its cfg (design note 0010 §1,
//! §4, §5).

// Behaviour reference: Modules/CalcOffence.lua processDamageConversion (lines 74-107),
// calcs.offence § conversion table (lines 2583-2664) @ 868135ae

use tc_core::calc::conversion::{ConversionMatrix, ConversionSums};
use tc_core::model::ModKind;
use tc_moddb::QueryCfg;

use crate::{CalcError, DiagnosticKind, SkillRef, StageCtx};

/// The mechanic reported when a source's shares depend on the order PoB applies its global
/// conversions in, which changes between PoB processes.
pub const CONVERSION_ORDER: &str = "offence.conversion_order";

/// The conversion table PoB builds for `skill`, its mod list queried with `cfg`.
///
/// # Errors
///
/// [`CalcError::UnknownSkill`]; [`CalcError::BudgetExceeded`]; [`CalcError::ModDb`].
pub fn conversion_table(
    ctx: &mut StageCtx<'_>,
    skill: &SkillRef,
    cfg: &QueryCfg,
) -> Result<ConversionMatrix, CalcError> {
    let mod_list = ctx.state().skill(skill)?.mod_list();
    let sums = ConversionSums::query(|names| {
        ctx.query(|world, budget| world.sum(mod_list, ModKind::Base, cfg, names, budget))
    })?;
    let matrix = ConversionMatrix::new(&sums);
    if matrix.order_dependent().next().is_some() {
        ctx.diagnose(DiagnosticKind::Unsupported {
            mechanic: CONVERSION_ORDER,
        })?;
    }
    Ok(matrix)
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU32;

    use DamageType::{Chaos, Cold, Fire, Lightning, Physical};
    use tc_core::budget::RequestBudget;
    use tc_core::model::ModFlags;
    use tc_moddb::Precision;

    use tc_core::calc::damage::DamageType;

    use super::*;
    use crate::stages::setup::new_mod::NewMod;
    use crate::{ActorRef, InvocationId, OutFamily, PassKind, SkillId, Stage, StageId, State};

    struct Probe;

    impl Stage for Probe {
        fn id(&self) -> StageId {
            StageId::new("offence.conversion")
        }

        fn writes(&self) -> &'static [OutFamily] {
            &[]
        }

        fn run(&self, _: &mut StageCtx<'_>, _: &InvocationId) -> Result<(), CalcError> {
            Ok(())
        }
    }

    /// Where a test mod goes: the skill's own mod list, or the actor's ModDb, its parent.
    #[derive(Clone, Copy)]
    enum On {
        Skill,
        Actor,
    }

    /// A player with one skill holding `mods`, all `BASE`.
    fn state_with(mods: &[(On, &str, f64, ModFlags)]) -> (State, SkillRef) {
        let mut budget = RequestBudget::default();
        let mut state = State::new(Precision::new(2).unwrap());
        state.add_actor(ActorRef::Player, &mut budget).unwrap();
        let id = SkillId::new("BoneshatterPlayer").unwrap();
        let skill = state.add_skill(ActorRef::Player, id, &mut budget).unwrap();
        for &(on, name, value, flags) in mods {
            let store = match on {
                On::Skill => state.skill(&skill).unwrap().mod_list(),
                On::Actor => state.mod_db(ActorRef::Player).unwrap(),
            };
            let mut modifier = NewMod::new(name, ModKind::Base, value).build();
            modifier.flags = flags;
            state
                .world_mut()
                .add_mod(store, modifier, &mut budget)
                .unwrap();
        }
        (state, skill)
    }

    fn table(
        state: &mut State,
        skill: &SkillRef,
        cfg: &QueryCfg,
    ) -> Result<ConversionMatrix, CalcError> {
        let mut budget = RequestBudget::default();
        let invocation = InvocationId {
            stage: Probe.id(),
            actor: ActorRef::Player,
            skill: Some(skill.clone()),
            hand: None,
            pass: PassKind::Main,
            occurrence: NonZeroU32::MIN,
        };
        let mut ctx = StageCtx::new(state, &mut budget, &Probe, &invocation);
        conversion_table(&mut ctx, skill, cfg)
    }

    fn mechanics(state: &State) -> Vec<&'static str> {
        state
            .diagnostics()
            .iter()
            .map(|diagnostic| match diagnostic.kind {
                DiagnosticKind::Unsupported { mechanic } => mechanic,
                ref other => panic!("unexpected diagnostic {other:?}"),
            })
            .collect()
    }

    fn assert_shares(matrix: &ConversionMatrix, want: &[(DamageType, DamageType, f64)]) {
        for from in DamageType::ALL {
            for to in DamageType::ALL {
                let share = want
                    .iter()
                    .find(|&&(f, t, _)| f == from && t == to)
                    .map_or(0.0, |&(_, _, share)| share);
                assert_eq!(
                    matrix.share(from, to).to_bits(),
                    share.to_bits(),
                    "{from} to {to}"
                );
            }
        }
    }

    #[test]
    fn skill_and_global_conversions_come_from_the_skill_list_and_its_actor() {
        // offence-conversion-skill-global-ranger-l50: Electrocuting Arrow's skill conversion on
        // its mod list, and 50% of Lightning converted to Cold on the player.
        let none = ModFlags::empty();
        let (mut state, skill) = state_with(&[
            (
                On::Skill,
                "SkillPhysicalDamageConvertToLightning",
                80.0,
                none,
            ),
            (On::Actor, "LightningDamageConvertToCold", 50.0, none),
        ]);
        let matrix = table(&mut state, &skill, &QueryCfg::default()).unwrap();
        assert_shares(
            &matrix,
            &[
                (Physical, Lightning, 0.4),
                (Physical, Cold, 0.4),
                (Lightning, Cold, 0.5),
            ],
        );
        assert_eq!(
            matrix.mult(Physical).to_bits(),
            0.199_999_999_999_999_96_f64.to_bits()
        );
        assert_eq!(mechanics(&state), Vec::<&str>::new());
    }

    #[test]
    fn each_global_conversion_name_reaches_only_the_sources_pob_queries_it_for() {
        let none = ModFlags::empty();
        let (mut state, skill) = state_with(&[
            (On::Actor, "DamageConvertToLightning", 1.0, none),
            (On::Actor, "FireDamageConvertToLightning", 2.0, none),
            (On::Actor, "ElementalDamageConvertToPhysical", 4.0, none),
            (On::Actor, "NonChaosDamageConvertToCold", 8.0, none),
        ]);
        let matrix = table(&mut state, &skill, &QueryCfg::default()).unwrap();
        assert_shares(
            &matrix,
            &[
                (Physical, Lightning, 0.01),
                (Physical, Cold, 0.08),
                (Lightning, Lightning, 0.01),
                (Lightning, Physical, 0.04),
                (Lightning, Cold, 0.08),
                (Cold, Lightning, 0.01),
                (Cold, Physical, 0.04),
                (Cold, Cold, 0.08),
                (Fire, Lightning, 0.03),
                (Fire, Physical, 0.04),
                (Fire, Cold, 0.08),
                (Chaos, Lightning, 0.01),
            ],
        );
    }

    #[test]
    fn each_skill_conversion_name_reaches_only_the_sources_pob_queries_it_for() {
        let none = ModFlags::empty();
        let (mut state, skill) = state_with(&[
            (On::Skill, "SkillDamageConvertToChaos", 10.0, none),
            (On::Skill, "SkillColdDamageConvertToFire", 20.0, none),
        ]);
        let matrix = table(&mut state, &skill, &QueryCfg::default()).unwrap();
        assert_shares(
            &matrix,
            &[
                (Physical, Chaos, 0.1),
                (Lightning, Chaos, 0.1),
                (Cold, Chaos, 0.1),
                (Cold, Fire, 0.2),
                (Fire, Chaos, 0.1),
                (Chaos, Chaos, 0.1),
            ],
        );
    }

    #[test]
    fn the_skill_cfg_decides_which_mods_count() {
        let (mut state, skill) = state_with(&[(
            On::Actor,
            "PhysicalDamageConvertToFire",
            50.0,
            ModFlags::ATTACK,
        )]);
        let unflagged = table(&mut state, &skill, &QueryCfg::default()).unwrap();
        assert_eq!(unflagged.share(Physical, Fire).to_bits(), 0.0_f64.to_bits());
        let mut cfg = QueryCfg::default();
        cfg.flags = ModFlags::ATTACK;
        let attack = table(&mut state, &skill, &cfg).unwrap();
        assert_eq!(attack.share(Physical, Fire).to_bits(), 0.5_f64.to_bits());
    }

    #[test]
    fn order_dependent_shares_report_the_conversion_order_mechanic_once() {
        // Physical's unconverted part and Fire's skill-converted part both write Physical's
        // Fire share (design note 0010 §5); so do Cold's.
        let none = ModFlags::empty();
        let (mut state, skill) = state_with(&[
            (On::Skill, "SkillPhysicalDamageConvertToFire", 50.0, none),
            (On::Skill, "SkillColdDamageConvertToFire", 50.0, none),
            (On::Actor, "PhysicalDamageConvertToFire", 50.0, none),
            (On::Actor, "ColdDamageConvertToFire", 50.0, none),
            (On::Actor, "FireDamageConvertToChaos", 50.0, none),
        ]);
        let matrix = table(&mut state, &skill, &QueryCfg::default()).unwrap();
        assert_eq!(
            matrix.order_dependent().collect::<Vec<_>>(),
            [Physical, Cold]
        );
        assert_eq!(mechanics(&state), [CONVERSION_ORDER]);
    }

    #[test]
    fn a_skill_of_another_state_is_an_error() {
        let (_, foreign) = state_with(&[]);
        let mut budget = RequestBudget::default();
        let mut state = State::new(Precision::new(2).unwrap());
        state.add_actor(ActorRef::Player, &mut budget).unwrap();
        let got = table(&mut state, &foreign, &QueryCfg::default());
        assert!(matches!(got, Err(CalcError::UnknownSkill)), "{got:?}");
    }
}
