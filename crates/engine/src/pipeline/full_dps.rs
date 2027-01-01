//! The Full DPS pass: a round per Full DPS skill on one env, rebuilt between rounds, and the
//! harvest of each round (docs/design/notes/0030-full-dps-passes.md §2, §5).

// Behaviour reference: Modules/Calcs.lua captureFields (lines 152-164), calcs.calcFullDPS § the
// rounds, the harvest and the rebuild (lines 321-433); Modules/CalcDefence.lua
// calcs.getActiveSkillCount (lines 157-181); Modules/CalcActiveSkill.lua
// calcs.getActiveSkillDisplayName (lines 282-297); Modules/CalcTriggers.lua
// calcs.isLivingLightningSkill (lines 719-723) @ 60e8e7c4b

mod dot_sources;

use std::collections::HashMap;

use tc_core::RequestBudget;
use tc_core::budget::{Counter, reserve_map, reserve_vec};
use tc_core::calc::full_dps::{
    DotStacking, FullDpsActor, FullDpsPass, Harvest, HarvestedPoison, PoisonKind,
};
use tc_data::{GameData, Skill, SupportContext};

pub use self::dot_sources::DotSources;
use super::{Passes, PerformCall};
use crate::setup::{GemInstance, Group, SetupStages, SkillSetup, new_state};
use crate::{
    ActorRef, CalcError, Diagnostic, DiagnosticKind, EnvSetup, Envs, InvocationId, OutFamily,
    OutStat, PassEnv, PassKind, Scope, SkillRef, Stage, StageCtx, StageId, StatStore, State,
};

/// The granted effects of the Living Lightning supports' gems.
const LIVING_LIGHTNING_SUPPORTS: [&str; 2] = [
    "SupportLivingLightningPlayer",
    "SupportLivingLightningPlayerTwo",
];

/// The Full DPS pass of one calculation: setup on a layered env, then a round per Full DPS
/// skill, each a perform call that skips the defence estimations.
#[derive(Clone, Copy, Debug)]
pub struct FullDpsRounds<'s> {
    setup: &'s SetupStages<'s>,
    skills: &'s SkillSetup<'s>,
    perform: PerformCall<'s>,
    dot_sources: &'s DotSources<'s>,
}

impl<'s> FullDpsRounds<'s> {
    /// The rounds of `skills`, the main setup's skill setup, with `setup`'s stages and the
    /// perform call `perform`; `dot_sources` runs after each round's call, to report the
    /// ailment and damage over time DPS the harvest leaves out.
    #[must_use]
    pub const fn new(
        setup: &'s SetupStages<'s>,
        skills: &'s SkillSetup<'s>,
        perform: PerformCall<'s>,
        dot_sources: &'s DotSources<'s>,
    ) -> Self {
        Self {
            setup,
            skills,
            perform,
            dot_sources,
        }
    }

    /// Suspends the top pass of `passes`, runs the Full DPS pass on a new Full DPS env, reports
    /// in the main env each of its diagnostics whose kind the main env has not reported, and
    /// resumes the suspended pass. Returns each round's harvest, in round order.
    ///
    /// # Errors
    ///
    /// As [`Passes::open`] and [`new_state`]; [`CalcError::UnknownSkill`] when the env's
    /// skills are not the skill setup's.
    pub fn run(
        &self,
        passes: &mut Passes<'s>,
        data: &GameData,
        budget: &mut RequestBudget,
    ) -> Result<Vec<FullDpsPass>, CalcError> {
        passes.suspend(budget)?;
        let env = new_state(data, EnvSetup::FULL_DPS, budget)?;
        passes.envs_mut().set_full_dps(env);
        // This setup parses the custom lines again and charges `ParsedLines` for them, as it is
        // real work; the default limit still fits 32k custom lines, far beyond any real build.
        let setup = self.setup;
        let push_setup = |schedule: &mut _, budget: &mut _| setup.push(schedule, budget);
        passes.open(PassKind::FullDps, PassEnv::FullDps, push_setup, budget)?;
        let plan = plan(full_dps(passes.envs())?, self.skills, budget)?;
        let mut harvests = Vec::new();
        reserve_vec(&mut harvests, plan.len(), budget)?;
        for (index, skill) in plan.iter().enumerate() {
            if let Some(stage) = skill.unmodelled.stage() {
                let scope = round_scope(&skill.skill);
                passes.run(
                    |schedule, budget| schedule.invoke(stage, scope, budget),
                    budget,
                )?;
            }
            if skill.unmodelled == Unmodelled::LivingLightning {
                continue;
            }
            self.perform.run(passes, &skill.skill, budget)?;
            let (dot_sources, scope) = (self.dot_sources, round_scope(&skill.skill));
            passes.run(
                |schedule, budget| schedule.invoke(dot_sources, scope, budget),
                budget,
            )?;
            let state = full_dps(passes.envs())?;
            let entry = skill.entry(dot_stacking(state, &skill.skill)?);
            let player = harvested(state.stats(ActorRef::Player)?);
            harvests.push(harvest(&entry, player, None, budget)?);
            if index + 1 < plan.len() {
                passes.run(
                    |schedule, budget| setup.push_rebuild(schedule, budget),
                    budget,
                )?;
            }
        }
        passes.close(budget)?;
        import_diagnostics(passes.envs_mut(), budget)?;
        passes.resume(budget)?;
        Ok(harvests)
    }
}

fn round_scope(skill: &SkillRef) -> Scope {
    Scope::in_perform(ActorRef::Player, skill.clone())
}

fn full_dps(envs: &Envs) -> Result<&State, CalcError> {
    envs.state(PassEnv::FullDps)
}

/// A mechanic of a Full DPS skill the rounds do not model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Unmodelled {
    None,
    /// The skill has a minion, whose actor the round does not harvest.
    Minion,
    /// The skill is a Living Lightning bolt, whose round needs its trigger sources; it does not
    /// run.
    LivingLightning,
}

/// Reports one unmodelled mechanic of a round's skill.
#[derive(Debug)]
struct Report(&'static str);

static MINION: Report = Report("fulldps.minion");
static LIVING_LIGHTNING_BOLT: Report = Report("fulldps.living_lightning");

impl Unmodelled {
    fn stage(self) -> Option<&'static Report> {
        match self {
            Self::None => None,
            Self::Minion => Some(&MINION),
            Self::LivingLightning => Some(&LIVING_LIGHTNING_BOLT),
        }
    }
}

impl Stage for Report {
    fn id(&self) -> StageId {
        StageId::new("fulldps.unmodelled")
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, _: &InvocationId) -> Result<(), CalcError> {
        ctx.diagnose(DiagnosticKind::Unsupported { mechanic: self.0 })
    }
}

/// A skill of the Full DPS env's active skill list whose group is in Full DPS.
#[derive(Clone, Debug, PartialEq)]
struct PlannedSkill {
    skill: SkillRef,
    name: String,
    count: f64,
    unmodelled: Unmodelled,
}

impl PlannedSkill {
    fn entry(&self, dot: DotStacking) -> RoundSkill<'_> {
        RoundSkill {
            name: &self.name,
            count: self.count,
            trigger: None,
            skill_part: None,
            info_message: None,
            dot,
        }
    }
}

/// The skills of `state`'s active skill list whose group is in Full DPS, in list order, as
/// `skills` sets them up.
fn plan(
    state: &State,
    skills: &SkillSetup<'_>,
    budget: &mut RequestBudget,
) -> Result<Vec<PlannedSkill>, CalcError> {
    let effects = state.effects();
    budget.charge_iter(Counter::Iterations, effects.len())?;
    let mut plan = Vec::new();
    for recorded in effects {
        let effect = (skills.effects().get(recorded.effect)).ok_or(CalcError::UnknownSkill)?;
        let group = (skills.groups().get(effect.group)).ok_or(CalcError::UnknownSkill)?;
        if !group.include_in_full_dps {
            continue;
        }
        budget.charge_iter(Counter::Iterations, group.gems.len())?;
        let gem = group.gems.get(effect.gem).and_then(|gem| gem.gem);
        let unmodelled =
            if gem.is_some_and(|gem| LIVING_LIGHTNING_SUPPORTS.contains(&&*gem.granted_effect)) {
                Unmodelled::LivingLightning
            } else if effect
                .skill
                .minion_list
                .as_deref()
                .is_none_or(<[_]>::is_empty)
            {
                Unmodelled::None
            } else {
                Unmodelled::Minion
            };
        let name = display_name(&effect.skill);
        budget.reserve_bytes(name.len())?;
        reserve_vec(&mut plan, 1, budget)?;
        plan.push(PlannedSkill {
            skill: recorded.skill.mod_list.clone(),
            name,
            count: count(group, &effect.skill),
            unmodelled,
        });
    }
    Ok(plan)
}

/// `calcs.getActiveSkillDisplayName` for a skill without a minion.
fn display_name(skill: &Skill) -> String {
    match skill.support_context {
        None => skill.name.to_string(),
        Some(SupportContext::Attack) => format!("{} (Attack)", skill.name),
        Some(SupportContext::Spell) => format!("{} (Spell)", skill.name),
    }
}

/// `calcs.getActiveSkillCount`: the group's count, else the count of the first gem in the group
/// that grants `skill` as an active skill, else 1. No gem at the pin is a Vaal gem.
fn count(group: &Group<'_>, skill: &Skill) -> f64 {
    if let Some(count) = group.count {
        return count;
    }
    let grants = |instance: &&GemInstance<'_>| {
        instance.gem.is_some_and(|gem| {
            let first = gem.granted_effect == skill.id
                && instance.skill.as_ref().is_some_and(|first| !first.support);
            first || gem.additional_granted_effects.contains(&skill.id)
        })
    };
    group.gems.iter().find(grants).map_or(1.0, |gem| gem.count)
}

/// Whether the round's DoT stacks per count: the skill's `DotCanStack` flag, which offence sets.
fn dot_stacking(state: &State, skill: &SkillRef) -> Result<DotStacking, CalcError> {
    let stacks = match state.skill_calc(skill) {
        Ok(calc) => calc.flags.contains("DotCanStack"),
        Err(CalcError::NoSkillCalc) => false,
        Err(err) => return Err(err),
    };
    Ok(if stacks {
        DotStacking::Stacks
    } else {
        DotStacking::Single
    })
}

/// What a round's harvest takes from its skill.
#[derive(Clone, Copy, Debug)]
struct RoundSkill<'a> {
    name: &'a str,
    count: f64,
    trigger: Option<&'a str>,
    skill_part: Option<&'a str>,
    info_message: Option<&'a str>,
    dot: DotStacking,
}

/// A round's minion: its minion data's name and its harvested outputs.
#[derive(Clone, Copy, Debug)]
struct RoundMinion<'a> {
    name: &'a str,
    harvest: Harvest,
}

/// The harvest of a round of `skill`, from the player's outputs and the minion's, if the round
/// has one. Both count as the skill does; the minion's part is prefixed with its name, and the
/// player's part is the skill's info message when the minion has DPS.
fn harvest(
    skill: &RoundSkill<'_>,
    player: Harvest,
    minion: Option<RoundMinion<'_>>,
    budget: &mut RequestBudget,
) -> Result<FullDpsPass, CalcError> {
    let actor = |harvest, skill_part: Option<&str>, budget: &mut RequestBudget| {
        let labels = [skill.trigger, skill_part].into_iter().flatten();
        budget.reserve_bytes(skill.name.len() + labels.map(str::len).sum::<usize>())?;
        Ok::<_, CalcError>(FullDpsActor {
            name: skill.name.to_owned(),
            count: skill.count,
            trigger: skill.trigger.map(str::to_owned),
            skill_part: skill_part.map(str::to_owned),
            harvest,
        })
    };
    let minion = match minion {
        Some(minion) => {
            let part = skill.skill_part.unwrap_or_default();
            budget.reserve_bytes(minion.name.len() + 2 + part.len())?;
            let part = format!("{}: {part}", minion.name);
            Some(actor(minion.harvest, Some(&part), budget)?)
        }
        None => None,
    };
    let contributed =
        (minion.as_ref().and_then(|minion| minion.harvest.total_dps)).is_some_and(|dps| dps > 0.0);
    let part = if contributed {
        skill.info_message.or(skill.skill_part)
    } else {
        skill.skill_part
    };
    Ok(FullDpsPass {
        minion,
        player: actor(player, part, budget)?,
        player_dot: skill.dot,
    })
}

/// The harvested outputs of `output`.
fn harvested(output: &StatStore) -> Harvest {
    let stat = OutStat::from_pob;
    captured(
        |name| stat(name).and_then(|stat| output.get(stat)),
        |name| {
            stat(name).is_some_and(|stat| {
                output.flag(stat) == Some(true)
                    || output.get(stat).is_some()
                    || output.label(stat).is_some()
            })
        },
    )
}

/// `captureFields`, over an output's numbers by name and whether Lua reads each name as true:
/// `PoisonDPS` moves under the poison kind the output has, gas cloud first.
pub(crate) fn captured(
    value: impl Fn(&str) -> Option<f64>,
    truthy: impl Fn(&str) -> bool,
) -> Harvest {
    let kind = if truthy("GasCloudPoison") {
        PoisonKind::GasCloud
    } else if truthy("NecroticPoison") {
        PoisonKind::Necrotic
    } else {
        PoisonKind::Poison
    };
    Harvest {
        total_dps: value("TotalDPS"),
        bleed_dps: value("BleedDPS"),
        ignite_dps: value("IgniteDPS"),
        burning_ground_dps: value("BurningGroundDPS"),
        poison: value("PoisonDPS").map(|dps| HarvestedPoison { kind, dps }),
        caustic_ground_dps: value("CausticGroundDPS"),
        impale_dps: value("ImpaleDPS"),
        decay_dps: value("DecayDPS"),
        total_dot: value("TotalDot"),
        cull_multiplier: value("CullMultiplier"),
    }
}

/// Reports in the main env each diagnostic of the Full DPS env whose kind the main env has not
/// reported: the rebuild runs setup stages again, and the cached ones run in both envs.
fn import_diagnostics(envs: &mut Envs, budget: &mut RequestBudget) -> Result<(), CalcError> {
    let (main, full) = (envs.main().diagnostics(), full_dps(envs)?.diagnostics());
    // Linear in both envs' diagnostics: one pass over each, matched through a set of kinds.
    budget.charge_iter(Counter::Iterations, main.len().saturating_add(full.len()))?;
    let mut reported: HashMap<&DiagnosticKind, ()> = HashMap::new();
    reserve_map(&mut reported, main.len(), budget)?;
    reported.extend(main.iter().map(|diagnostic| (&diagnostic.kind, ())));
    let mut new: Vec<Diagnostic> = Vec::new();
    for diagnostic in full {
        if reported.contains_key(&diagnostic.kind) {
            continue;
        }
        reserve_vec(&mut new, 1, budget)?;
        budget.reserve_bytes(diagnostic.kind.heap_bytes())?;
        new.push(diagnostic.clone());
    }
    let main = envs.state_mut(PassEnv::Main)?;
    for diagnostic in new {
        main.report(diagnostic, budget)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    const ZOMBIE: RoundSkill<'static> = RoundSkill {
        name: "Raise Zombie",
        count: 3.0,
        trigger: Some("Cast on Crit"),
        skill_part: Some("Basic Attack"),
        info_message: Some("DPS reported assuming Self-Cast"),
        dot: DotStacking::Stacks,
    };

    fn dps(total_dps: Option<f64>) -> Harvest {
        Harvest {
            total_dps,
            ..Harvest::default()
        }
    }

    fn zombie(minion_dps: Option<f64>) -> FullDpsPass {
        let minion = RoundMinion {
            name: "Raised Zombie",
            harvest: dps(minion_dps),
        };
        let budget = &mut RequestBudget::default();
        harvest(&ZOMBIE, dps(Some(2.0)), Some(minion), budget).unwrap()
    }

    fn actor(skill_part: &str, total_dps: Option<f64>) -> FullDpsActor {
        FullDpsActor {
            name: "Raise Zombie".to_owned(),
            count: 3.0,
            trigger: Some("Cast on Crit".to_owned()),
            skill_part: Some(skill_part.to_owned()),
            harvest: dps(total_dps),
        }
    }

    #[test]
    fn harvest_minion_with_dps_counts_as_the_skill_and_gives_the_player_the_info_message() {
        let want = FullDpsPass {
            minion: Some(actor("Raised Zombie: Basic Attack", Some(5.0))),
            player: actor("DPS reported assuming Self-Cast", Some(2.0)),
            player_dot: DotStacking::Stacks,
        };
        assert_eq!(zombie(Some(5.0)), want);
    }

    #[test]
    fn harvest_minion_without_dps_leaves_the_player_its_skill_part() {
        for minion_dps in [None, Some(0.0)] {
            let pass = zombie(minion_dps);
            assert_eq!(
                pass.player,
                actor("Basic Attack", Some(2.0)),
                "{minion_dps:?}"
            );
            assert_eq!(
                pass.minion,
                Some(actor("Raised Zombie: Basic Attack", minion_dps))
            );
        }
    }

    #[test]
    fn harvest_minion_with_dps_and_no_info_message_leaves_the_player_its_skill_part() {
        let skill = RoundSkill {
            info_message: None,
            ..ZOMBIE
        };
        let minion = RoundMinion {
            name: "Raised Zombie",
            harvest: dps(Some(5.0)),
        };
        let budget = &mut RequestBudget::default();
        let pass = harvest(&skill, dps(Some(2.0)), Some(minion), budget).unwrap();
        assert_eq!(pass.player, actor("Basic Attack", Some(2.0)));
    }

    /// An env with the player and `lines` diagnostics, one per mod line, in pass `pass`.
    fn reporting(pass: PassKind, lines: std::ops::Range<u32>) -> State {
        let budget = &mut RequestBudget::default();
        let mut state = State::new(tc_moddb::Precision::new(2).unwrap());
        state.add_actor(ActorRef::Player, budget).unwrap();
        for line in lines {
            let invocation = InvocationId {
                stage: StageId::new("setup.custom_mods"),
                actor: ActorRef::Player,
                skill: None,
                hand: None,
                pass,
                occurrence: std::num::NonZeroU32::MIN,
            };
            let kind = DiagnosticKind::ModLine {
                origin: crate::LineOrigin::Custom { block: 0 },
                line: line.to_string().into(),
                problem: crate::LineProblem::NotInSource,
            };
            state
                .report(Diagnostic { invocation, kind }, budget)
                .unwrap();
        }
        state
    }

    #[test]
    fn import_diagnostics_charges_one_iteration_per_diagnostic_and_adds_only_new_kinds() {
        let mut envs = Envs::new(reporting(PassKind::Main, 0..300));
        envs.set_full_dps(reporting(PassKind::FullDps, 100..400));
        let budget = &mut RequestBudget::default();
        import_diagnostics(&mut envs, budget).unwrap();
        assert_eq!(budget.used(Counter::Iterations), 600);
        let imported: Vec<_> = (envs.main().diagnostics().iter())
            .filter(|diagnostic| diagnostic.invocation.pass == PassKind::FullDps)
            .map(|diagnostic| diagnostic.kind.clone())
            .collect();
        let new = reporting(PassKind::FullDps, 300..400);
        let want: Vec<_> = (new.diagnostics().iter())
            .map(|diagnostic| diagnostic.kind.clone())
            .collect();
        assert_eq!(imported, want);
    }

    #[test]
    fn harvest_without_a_minion_is_the_player_alone() {
        let budget = &mut RequestBudget::default();
        let pass = harvest(&ZOMBIE, dps(Some(2.0)), None, budget).unwrap();
        assert_eq!(pass.minion, None);
        assert_eq!(pass.player, actor("Basic Attack", Some(2.0)));
    }

    #[test]
    fn captured_poison_dps_moves_under_gas_cloud_before_necrotic() {
        let cases: [(&[&str], Option<PoisonKind>); 5] = [
            (&["PoisonDPS"], Some(PoisonKind::Poison)),
            (&["PoisonDPS", "NecroticPoison"], Some(PoisonKind::Necrotic)),
            (&["PoisonDPS", "GasCloudPoison"], Some(PoisonKind::GasCloud)),
            (
                &["PoisonDPS", "NecroticPoison", "GasCloudPoison"],
                Some(PoisonKind::GasCloud),
            ),
            (&["GasCloudPoison"], None),
        ];
        for (names, kind) in cases {
            let output: BTreeMap<&str, f64> = names.iter().map(|&name| (name, 7.0)).collect();
            let harvest = captured(
                |name| output.get(name).copied(),
                |name| output.contains_key(name),
            );
            let want = kind.map(|kind| HarvestedPoison { kind, dps: 7.0 });
            assert_eq!(harvest.poison, want, "{names:?}");
        }
    }

    #[test]
    fn harvest_reserves_its_labels_before_it_copies_them() {
        let minion = RoundMinion {
            name: "Raised Zombie",
            harvest: dps(Some(1.0)),
        };
        let limits = tc_core::budget::BudgetLimits::default();
        let budget = &mut RequestBudget::new(limits.with(Counter::Memory, 8));
        let err = harvest(&ZOMBIE, dps(None), Some(minion), budget).unwrap_err();
        assert!(matches!(err, CalcError::BudgetExceeded(_)), "{err:?}");
    }
}
