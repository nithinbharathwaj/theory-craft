//! One request's calculation of a build: the schedule a composition root runs (design note 0002
//! §9, design note 0005 §2).

use tc_build::Build;
use tc_core::budget::BudgetedVec;
use tc_core::calc::full_dps::FullDpsPass;
use tc_core::canon::CanonValue;
use tc_core::{ModSource, RequestBudget};
use tc_data::GameData;

use crate::build_output::{FullDpsOutput, SpecTotals};
use crate::perform::{
    ArmourItems, Attributes, BaseDefences, Block, Charges, DEFAULT_MAIN_SKILL, DamageTaken,
    EhpPools, EstimationStages, HitAvoidance, HitsToDie, KeystoneMerge, Keystones, MaximumHit,
    MiscBuffs, Mitigation, PerformOptions, PerformStages, Pools, Resistances, Stun, TakenFromHit,
};
use crate::setup::{SetupKey, SetupStages, Setups, new_state, resolve};
use crate::{
    ActorRef, CalcError, Capture, Diagnostic, EnvSetup, Envs, FullDpsRounds, PassEnv, PassKind,
    Passes, PerformCall, ScheduleRun, Scope, SkillId, State,
};

/// A finished calculation: the player's output and the diagnostics the stages reported.
#[derive(Debug)]
pub struct Calculation {
    output: CanonValue,
    captures: BudgetedVec<Capture>,
    envs: Envs,
}

impl Calculation {
    /// The player's output table after the last step, in the nested canon form of
    /// [`StatStore::project`](crate::StatStore::project).
    #[must_use]
    pub fn output(&self) -> &CanonValue {
        &self.output
    }

    /// Each checkpoint step's instance and its actor's output, in step order.
    #[must_use]
    pub fn captures(&self) -> &[Capture] {
        self.captures.as_slice()
    }

    /// The diagnostics, in the order the stages reported them. Results that a diagnostic names
    /// may differ from PoB's.
    #[must_use]
    pub fn diagnostics(&self) -> &[Diagnostic] {
        self.envs.main().diagnostics()
    }

    /// The harvest of each Full DPS round, in round order. A Living Lightning bolt runs no round,
    /// and no harvest has a minion actor; both are reported in the diagnostics.
    #[must_use]
    pub fn full_dps(&self) -> &[FullDpsPass] {
        self.envs.main().full_dps()
    }

    pub(crate) fn state(&self) -> &State {
        self.envs.main()
    }
}

/// Calculates `build` on `data`, with mod lines parsed by `source`: setup and the M1 perform
/// stages in one main pass, as [`calculate_with`] runs them.
///
/// # Errors
///
/// As [`calculate_with`].
pub fn calculate(
    build: &Build,
    data: &GameData,
    source: &dyn ModSource,
    budget: &mut RequestBudget,
) -> Result<Calculation, CalcError> {
    let (attributes, pools) = (Attributes::new(data), Pools::new(data));
    let (resistances, block) = (Resistances::new(data), Block::new(data));
    let (base_defences, mitigation) = (BaseDefences::new(), Mitigation::new(data));
    let (hit_avoidance, damage_taken) = (HitAvoidance::new(data), DamageTaken::new(data));
    let (taken_from_hit, ehp_pools) = (TakenFromHit::new(data), EhpPools::new());
    let (stun, hits_to_die) = (Stun::new(data), HitsToDie::new(data));
    let maximum_hit = MaximumHit::new(data);
    let keystones = Keystones::new(data, source, KeystoneMerge::Start);
    let keystones_after_buffs = Keystones::new(data, source, KeystoneMerge::AfterBuffs);
    let (charges, misc_buffs) = (Charges::new(), MiscBuffs::new());
    let perform = PerformStages {
        keystones: &keystones,
        attributes: &attributes,
        keystones_after_buffs: &keystones_after_buffs,
        charges: &charges,
        misc_buffs: &misc_buffs,
        pools: &pools,
        armour_items: &ArmourItems,
        resistances: &resistances,
        block: &block,
        base_defences: &base_defences,
        hit_avoidance: &hit_avoidance,
        mitigation: &mitigation,
        estimations: EstimationStages {
            damage_taken: &damage_taken,
            taken_from_hit: &taken_from_hit,
            stun: &stun,
            ehp_pools: &ehp_pools,
            hits_to_die: &hits_to_die,
            maximum_hit: &maximum_hit,
        },
    };
    calculate_with(build, data, source, perform, budget)
}

/// Calculates `build` on `data` with `perform` in the perform slots: resolves the build, then runs
/// the main pass of the setup steps and `perform`'s steps for the main skill, with the Full DPS
/// pass inside it, capturing each checkpoint, and projects the player's output.
///
/// # Errors
///
/// [`CalcError::InvalidBuild`] when PoB would refuse the build; [`CalcError::BudgetExceeded`];
/// otherwise the first error of a stage.
pub fn calculate_with(
    build: &Build,
    data: &GameData,
    source: &dyn ModSource,
    perform: PerformStages<'_>,
    budget: &mut RequestBudget,
) -> Result<Calculation, CalcError> {
    let resolved = resolve(build, data, source, budget)?;
    let main_skill = resolved.skills().main_skill();
    let skill = SkillId::new(main_skill.map_or(DEFAULT_MAIN_SKILL, |effect| &effect.skill.id))?;
    let setups = Setups::new(resolved, budget)?;
    let setup = SetupStages::new(build, data, &setups, source);
    let (full_dps_output, spec_totals) = (FullDpsOutput::new(data), SpecTotals);
    let mut state = new_state(data, EnvSetup::MAIN, budget)?;
    let main = state.add_skill(ActorRef::Player, skill, budget)?;
    let mut passes = Passes::new(Envs::new(state));
    let push_setup = |schedule: &mut _, budget: &mut _| setup.push(schedule, budget);
    passes.open(PassKind::Main, PassEnv::Main, push_setup, budget)?;
    PerformCall::new(perform, PerformOptions::default()).run(&mut passes, &main, budget)?;
    let skip_ehp = PerformCall::new(perform, PerformOptions { skip_ehp: true });
    let skills = setups.get(SetupKey::Main)?.skills();
    let full_dps = FullDpsRounds::new(&setup, skills, skip_ehp).run(&mut passes, data, budget)?;
    passes
        .envs_mut()
        .state_mut(PassEnv::Main)?
        .set_full_dps(full_dps);
    let player = Scope::actor(ActorRef::Player);
    passes.run(
        |schedule, budget| {
            schedule.invoke(&full_dps_output, player.clone(), budget)?;
            schedule.invoke(&spec_totals, player, budget)
        },
        budget,
    )?;
    passes.close(budget)?;
    let ScheduleRun { envs, captures, .. } = passes.finish(budget)?;
    let output = envs.main().stats(ActorRef::Player)?.project(budget)?;
    Ok(Calculation {
        output,
        captures,
        envs,
    })
}
