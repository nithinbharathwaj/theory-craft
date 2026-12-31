//! The stages of one calculation, and the passes and perform calls that run them
//! (docs/design/notes/0015-offence-in-production.md §3, §4,
//! docs/design/notes/0030-full-dps-passes.md §5.1).

// Behaviour reference: Modules/Calcs.lua calcs.buildOutput (lines 508-519); CalcPerform.lua
// calcs.perform (lines 1403-1425, 3741-3752); CalcOffence.lua calcs.offence § a disabled skill
// (lines 670-697) @ 868135ae

pub(crate) mod full_dps;
mod passes;
mod perform_call;

use std::fmt;
use std::num::NonZeroU32;

use tc_build::Build;
use tc_core::{ModSource, RequestBudget};
use tc_data::GameData;

pub use self::full_dps::FullDpsRounds;
pub use self::passes::{Passes, ScheduleRun};
pub use self::perform_call::PerformCall;
use crate::build_output::{FullDpsOutput, SpecTotals};
use crate::offence::{Offence, OffenceStages, PassList};
use crate::perform::{
    ArmourItems, Attributes, BaseDefences, Block, Charges, DamageTaken, EhpPools, EstimationStages,
    HitAvoidance, HitsToDie, KeystoneMerge, Keystones, MaximumHit, MiscBuffs, Mitigation,
    PerformOptions, PerformStages, Pools, Resistances, SpeedMods, Stun, TakenFromHit,
};
use crate::setup::{SetupKey, SetupStages, Setups, new_state};
use crate::{
    ActorRef, CalcEnv, CalcError, EnvSetup, Envs, InvocationId, OutFamily, PassEnv, PassKind,
    Scope, SkillRef, Stage, State,
};

/// Every stage of one calculation of a build: setup, the perform stages, offence and the build
/// output.
pub struct Pipeline<'d> {
    data: &'d GameData,
    setups: &'d Setups<'d>,
    setup: SetupStages<'d>,
    keystones: Keystones<'d>,
    attributes: Attributes<'d>,
    keystones_after_buffs: Keystones<'d>,
    charges: Charges,
    misc_buffs: MiscBuffs,
    pools: Pools<'d>,
    resistances: Resistances<'d>,
    block: Block<'d>,
    base_defences: BaseDefences,
    hit_avoidance: HitAvoidance<'d>,
    mitigation: Mitigation<'d>,
    speed: SpeedMods<'d>,
    damage_taken: DamageTaken<'d>,
    taken_from_hit: TakenFromHit<'d>,
    stun: Stun<'d>,
    ehp_pools: EhpPools,
    hits_to_die: HitsToDie<'d>,
    maximum_hit: MaximumHit<'d>,
    offence: Offence<'d>,
    full_dps_output: FullDpsOutput<'d>,
}

impl<'d> Pipeline<'d> {
    /// The stages for `build`, resolved as `setups`, in `env`, on `data`, parsing mod lines with
    /// `source`.
    ///
    /// # Errors
    ///
    /// [`CalcError::MissingData`] when the data lacks a constant or table an offence stage reads.
    pub fn new(
        build: &'d Build,
        data: &'d GameData,
        setups: &'d Setups<'d>,
        env: &CalcEnv,
        source: &'d dyn ModSource,
    ) -> Result<Self, CalcError> {
        Ok(Self {
            data,
            setups,
            setup: SetupStages::new(build, data, setups, source),
            keystones: Keystones::new(data, source, KeystoneMerge::Start),
            attributes: Attributes::new(data),
            keystones_after_buffs: Keystones::new(data, source, KeystoneMerge::AfterBuffs),
            charges: Charges::new(),
            misc_buffs: MiscBuffs::new(),
            pools: Pools::new(data),
            resistances: Resistances::new(data),
            block: Block::new(data),
            base_defences: BaseDefences::new(),
            hit_avoidance: HitAvoidance::new(data),
            mitigation: Mitigation::new(data),
            speed: SpeedMods::new(data),
            damage_taken: DamageTaken::new(data),
            taken_from_hit: TakenFromHit::new(data),
            stun: Stun::new(data),
            ehp_pools: EhpPools::new(),
            hits_to_die: HitsToDie::new(data),
            maximum_hit: MaximumHit::new(data),
            offence: Offence::new(data, env)?,
            full_dps_output: FullDpsOutput::new(data),
        })
    }

    /// The perform stages, lent in schedule order.
    #[must_use]
    pub fn perform(&self) -> PerformStages<'_> {
        PerformStages {
            keystones: &self.keystones,
            attributes: &self.attributes,
            keystones_after_buffs: &self.keystones_after_buffs,
            charges: &self.charges,
            misc_buffs: &self.misc_buffs,
            pools: &self.pools,
            armour_items: &ArmourItems,
            resistances: &self.resistances,
            block: &self.block,
            base_defences: &self.base_defences,
            hit_avoidance: &self.hit_avoidance,
            mitigation: &self.mitigation,
            speed: &self.speed,
            estimations: EstimationStages {
                damage_taken: &self.damage_taken,
                taken_from_hit: &self.taken_from_hit,
                stun: &self.stun,
                ehp_pools: &self.ehp_pools,
                hits_to_die: &self.hits_to_die,
                maximum_hit: &self.maximum_hit,
            },
        }
    }

    /// Every stage the pipeline schedules, each once, in the order they first run.
    pub fn stages(&self) -> impl Iterator<Item = &dyn Stage> {
        let setup = self.setup.in_order();
        let perform = self.perform();
        let perform = (perform.in_order().into_iter()).chain(perform.estimations.in_order());
        let offence = self.offence.stages().in_order();
        let build_output: [&dyn Stage; 2] = [&self.full_dps_output, &SpecTotals];
        (setup.into_iter())
            .chain(perform)
            .chain(offence)
            .chain(build_output)
    }

    /// Runs the calculation: the main pass of setup, then, for the main skill setup chose, the
    /// perform stages and the player's offence; the Full DPS pass inside it; then the build
    /// output. An offence error other than the budget's drops what offence wrote and is reported
    /// as [`DiagnosticKind::Failed`](crate::DiagnosticKind::Failed) (`offence.error`).
    ///
    /// # Errors
    ///
    /// [`CalcError::NoMainSkill`] when setup chose no main skill; [`CalcError::NoSkillCalc`]
    /// when it set none for it; otherwise the first error of a setup or perform step, or the
    /// budget.
    pub fn run(&'d self, budget: &mut RequestBudget) -> Result<ScheduleRun<'d>, CalcError> {
        let calc = Calc {
            data: self.data,
            setups: self.setups,
            setup: &self.setup,
            perform: self.perform(),
            offence: Some(self.offence.stages()),
            full_dps_output: &self.full_dps_output,
        };
        calc.run(budget)
    }
}

impl fmt::Debug for Pipeline<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let ids: Vec<_> = self.stages().map(|stage| stage.id()).collect();
        f.debug_tuple("Pipeline").field(&ids).finish()
    }
}

/// The stages one calculation runs, borrowed.
pub(crate) struct Calc<'s> {
    pub(crate) data: &'s GameData,
    pub(crate) setups: &'s Setups<'s>,
    pub(crate) setup: &'s SetupStages<'s>,
    pub(crate) perform: PerformStages<'s>,
    pub(crate) offence: Option<OffenceStages<'s>>,
    pub(crate) full_dps_output: &'s FullDpsOutput<'s>,
}

impl<'s> Calc<'s> {
    /// The main pass on a new main env: setup, a perform call for the main skill setup chose,
    /// the player's offence when there is one, the Full DPS pass, then the build output.
    pub(crate) fn run(&self, budget: &mut RequestBudget) -> Result<ScheduleRun<'s>, CalcError> {
        let state = new_state(self.data, EnvSetup::MAIN, budget)?;
        let mut passes = Passes::new(Envs::new(state));
        let setup = self.setup;
        let push_setup = |schedule: &mut _, budget: &mut _| setup.push(schedule, budget);
        passes.open(PassKind::Main, PassEnv::Main, push_setup, budget)?;
        let main = main_skill(passes.envs().main())?;
        let call = PerformCall::new(self.perform, PerformOptions::default());
        call.run(&mut passes, &main, budget)?;
        if let Some(offence) = self.offence {
            run_offence(&mut passes, offence, &main, budget)?;
        }
        let skip_ehp = PerformCall::new(self.perform, PerformOptions { skip_ehp: true });
        let skills = self.setups.get(SetupKey::Main)?.skills();
        let rounds = FullDpsRounds::new(setup, skills, skip_ehp);
        let full_dps = rounds.run(&mut passes, self.data, budget)?;
        (passes.envs_mut().state_mut(PassEnv::Main)?).set_full_dps(full_dps);
        let (full_dps_output, player) = (self.full_dps_output, Scope::actor(ActorRef::Player));
        passes.run(
            |schedule, budget| {
                schedule.invoke(full_dps_output, player.clone(), budget)?;
                schedule.invoke(&SpecTotals, player, budget)
            },
            budget,
        )?;
        passes.close(budget)?;
        passes.finish(budget)
    }
}

/// Pushes the player's offence for `main` onto the top pass of `passes` and runs it: the
/// disabled path when the skill has `disable`, else the passes its flags give. An offence error
/// other than the budget's drops what offence wrote and is reported as `offence.error`.
fn run_offence<'s>(
    passes: &mut Passes<'s>,
    offence: OffenceStages<'s>,
    main: &SkillRef,
    budget: &mut RequestBudget,
) -> Result<(), CalcError> {
    let (kind, env) = passes.top()?;
    let flags = &passes.envs().state(env)?.skill_calc(main)?.flags;
    let disabled = flags.contains("disable");
    let list = PassList::from(flags);
    let scope = Scope::in_perform(ActorRef::Player, main.clone());
    let ran = passes.run(
        |schedule, budget| {
            if disabled {
                offence.push_disabled(schedule, &scope, budget)
            } else {
                offence.push(schedule, &scope, list, budget)
            }
        },
        budget,
    );
    match ran {
        Ok(()) => Ok(()),
        Err(err @ CalcError::BudgetExceeded(_)) => Err(err),
        Err(err) => {
            let families: Vec<OutFamily> = (offence.in_order().iter())
                .flat_map(|stage| stage.writes().iter().copied())
                .collect();
            let invocation = InvocationId {
                stage: offence.skill_data.id(),
                actor: ActorRef::Player,
                skill: Some(main.clone()),
                hand: None,
                pass: kind,
                occurrence: NonZeroU32::MIN,
            };
            passes.fail(invocation, OFFENCE_ERROR, &err, &families, budget)
        }
    }
}

/// The mechanic of the [`DiagnosticKind::Failed`](crate::DiagnosticKind::Failed) an offence
/// error reports.
const OFFENCE_ERROR: &str = "offence.error";

/// The player's main skill, as setup chose it.
pub(crate) fn main_skill(state: &State) -> Result<SkillRef, CalcError> {
    (state.main_skill(ActorRef::Player)?.cloned()).ok_or(CalcError::NoMainSkill)
}
