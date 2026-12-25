//! The skill's conversion table, `offence.conversion`: its mod list queried with the skill cfg
//! (design note 0010 §1, §3, §4, §5).

// Behaviour reference: Modules/CalcOffence.lua processDamageConversion (lines 74-107),
// calcs.offence § conversion table (lines 2583-2664) @ 868135ae

use tc_core::calc::conversion::{ConversionMatrix, ConversionSums};
use tc_core::model::ModKind;

use super::mods::Mods;
use crate::{
    CalcError, CfgSel, DiagnosticKind, InvocationId, OffenceAt, OutFamily, SkillRef, Stage,
    StageCtx, StageId,
};

/// The mechanic reported when a source's shares depend on the order PoB applies its global
/// conversions in, which changes between PoB processes.
pub const CONVERSION_ORDER: &str = "offence.conversion_order";

/// Builds the conversion table of the invocation's skill and makes it its actor's offence
/// call's table, replacing the previous call's.
#[derive(Clone, Copy, Debug, Default)]
pub struct Conversion;

impl Stage for Conversion {
    fn id(&self) -> StageId {
        StageId::new("offence.conversion")
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError> {
        let at = OffenceAt::of(invocation)?;
        let matrix = conversion_table(ctx, &at.skill, CfgSel::Skill(&at.skill))?;
        ctx.set_conversion(at.actor, matrix)
    }
}

/// The conversion table PoB builds for `skill`, its mod list queried with `cfg`.
fn conversion_table(
    ctx: &mut StageCtx<'_>,
    skill: &SkillRef,
    cfg: CfgSel<'_>,
) -> Result<ConversionMatrix, CalcError> {
    let mods = Mods::skill(ctx, skill)?;
    let sums = ConversionSums::query(|names| mods.sum(ctx, ModKind::Base, cfg, names))?;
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
    use tc_core::calc::damage::DamageType;
    use tc_core::model::ModFlags;
    use tc_moddb::{Precision, QueryCfg};

    use super::*;
    use crate::stages::setup::new_mod::NewMod;
    use crate::{
        ActorRef, OffenceCall, PassKind, SkillCalc, SkillData, SkillFlags, SkillId, State,
    };

    /// Where a test mod goes: the skill's own mod list, or the actor's ModDb, its parent.
    #[derive(Clone, Copy)]
    enum On {
        Skill,
        Actor,
    }

    /// A player with one skill whose cfg is `cfg`, holding `mods`, all `BASE`.
    fn state_with(mods: &[(On, &str, f64, ModFlags)], cfg: QueryCfg) -> (State, SkillRef) {
        let mut budget = RequestBudget::default();
        let mut state = State::new(Precision::new(2).unwrap());
        state.add_actor(ActorRef::Player, &mut budget).unwrap();
        let id = SkillId::new("BoneshatterPlayer").unwrap();
        let skill = state.add_skill(ActorRef::Player, id, &mut budget).unwrap();
        let calc = SkillCalc::new(
            SkillFlags::default(),
            SkillData::default(),
            cfg,
            [None, None],
        );
        state.set_skill_calc(&skill, calc, &mut budget).unwrap();
        for &(on, name, value, flags) in mods {
            add(&mut state, &skill, on, name, value, flags);
        }
        (state, skill)
    }

    fn add(state: &mut State, skill: &SkillRef, on: On, name: &str, value: f64, flags: ModFlags) {
        let store = match on {
            On::Skill => state.skill(skill).unwrap().mod_list(),
            On::Actor => state.mod_db(ActorRef::Player).unwrap(),
        };
        let mut modifier = NewMod::new(name, ModKind::Base, value).build();
        modifier.flags = flags;
        let mut budget = RequestBudget::default();
        state
            .world_mut()
            .add_mod(store, modifier, &mut budget)
            .unwrap();
    }

    fn invocation(skill: Option<SkillRef>) -> InvocationId {
        InvocationId {
            stage: Conversion.id(),
            actor: ActorRef::Player,
            skill,
            hand: None,
            pass: PassKind::Main,
            occurrence: NonZeroU32::MIN,
        }
    }

    /// Runs the stage for the player's `skill` and returns the table it left in the call.
    fn table(state: &mut State, skill: &SkillRef) -> Result<ConversionMatrix, CalcError> {
        let mut budget = RequestBudget::default();
        let invocation = invocation(Some(skill.clone()));
        let mut ctx = StageCtx::new(state, &mut budget, &Conversion, &invocation);
        Conversion.run(&mut ctx, &invocation)?;
        let call = state.offence_call(ActorRef::Player)?;
        Ok(*call.and_then(OffenceCall::conversion).unwrap())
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
        let (mut state, skill) = state_with(
            &[
                (
                    On::Skill,
                    "SkillPhysicalDamageConvertToLightning",
                    80.0,
                    none,
                ),
                (On::Actor, "LightningDamageConvertToCold", 50.0, none),
            ],
            QueryCfg::default(),
        );
        let matrix = table(&mut state, &skill).unwrap();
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
        let (mut state, skill) = state_with(
            &[
                (On::Actor, "DamageConvertToLightning", 1.0, none),
                (On::Actor, "FireDamageConvertToLightning", 2.0, none),
                (On::Actor, "ElementalDamageConvertToPhysical", 4.0, none),
                (On::Actor, "NonChaosDamageConvertToCold", 8.0, none),
            ],
            QueryCfg::default(),
        );
        let matrix = table(&mut state, &skill).unwrap();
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
        let (mut state, skill) = state_with(
            &[
                (On::Skill, "SkillDamageConvertToChaos", 10.0, none),
                (On::Skill, "SkillColdDamageConvertToFire", 20.0, none),
            ],
            QueryCfg::default(),
        );
        let matrix = table(&mut state, &skill).unwrap();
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
        let attack_mod = [(
            On::Actor,
            "PhysicalDamageConvertToFire",
            50.0,
            ModFlags::ATTACK,
        )];
        let (mut state, skill) = state_with(&attack_mod, QueryCfg::default());
        let unflagged = table(&mut state, &skill).unwrap();
        assert_eq!(unflagged.share(Physical, Fire).to_bits(), 0.0_f64.to_bits());
        let mut cfg = QueryCfg::default();
        cfg.flags = ModFlags::ATTACK;
        let (mut state, skill) = state_with(&attack_mod, cfg);
        let attack = table(&mut state, &skill).unwrap();
        assert_eq!(attack.share(Physical, Fire).to_bits(), 0.5_f64.to_bits());
    }

    #[test]
    fn each_run_replaces_the_previous_calls_table() {
        let none = ModFlags::empty();
        let (mut state, skill) = state_with(
            &[(On::Actor, "PhysicalDamageConvertToCold", 30.0, none)],
            QueryCfg::default(),
        );
        let first = table(&mut state, &skill).unwrap();
        assert_eq!(first.share(Physical, Cold).to_bits(), 0.3_f64.to_bits());
        add(
            &mut state,
            &skill,
            On::Skill,
            "SkillDamageConvertToChaos",
            100.0,
            none,
        );
        let second = table(&mut state, &skill).unwrap();
        assert_eq!(second.share(Physical, Cold).to_bits(), 0.0_f64.to_bits());
        assert_eq!(second.share(Physical, Chaos).to_bits(), 1.0_f64.to_bits());
        assert_eq!(second.mult(Physical).to_bits(), 0.0_f64.to_bits());
    }

    #[test]
    fn order_dependent_shares_report_the_conversion_order_mechanic_once() {
        // Physical's unconverted part and Fire's skill-converted part both write Physical's
        // Fire share (design note 0010 §5); so do Cold's.
        let none = ModFlags::empty();
        let (mut state, skill) = state_with(
            &[
                (On::Skill, "SkillPhysicalDamageConvertToFire", 50.0, none),
                (On::Skill, "SkillColdDamageConvertToFire", 50.0, none),
                (On::Actor, "PhysicalDamageConvertToFire", 50.0, none),
                (On::Actor, "ColdDamageConvertToFire", 50.0, none),
                (On::Actor, "FireDamageConvertToChaos", 50.0, none),
            ],
            QueryCfg::default(),
        );
        let matrix = table(&mut state, &skill).unwrap();
        assert_eq!(
            matrix.order_dependent().collect::<Vec<_>>(),
            [Physical, Cold]
        );
        assert_eq!(mechanics(&state), [CONVERSION_ORDER]);
    }

    #[test]
    fn a_skill_of_another_state_is_an_error() {
        let (_, foreign) = state_with(&[], QueryCfg::default());
        let mut budget = RequestBudget::default();
        let mut state = State::new(Precision::new(2).unwrap());
        state.add_actor(ActorRef::Player, &mut budget).unwrap();
        let got = table(&mut state, &foreign);
        assert!(matches!(got, Err(CalcError::UnknownSkill)), "{got:?}");
    }

    #[test]
    fn the_stage_needs_an_invocation_skill_with_its_calc() {
        let mut budget = RequestBudget::default();
        let (mut state, _) = state_with(&[], QueryCfg::default());
        let no_skill = invocation(None);
        let mut ctx = StageCtx::new(&mut state, &mut budget, &Conversion, &no_skill);
        let got = Conversion.run(&mut ctx, &no_skill);
        assert!(matches!(got, Err(CalcError::NoInvocationSkill)), "{got:?}");
        let skill = state
            .add_skill(ActorRef::Player, SkillId::new("Bare").unwrap(), &mut budget)
            .unwrap();
        let got = table(&mut state, &skill);
        assert!(matches!(got, Err(CalcError::NoSkillCalc)), "{got:?}");
    }
}
