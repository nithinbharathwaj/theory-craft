//! The build output stages of the main pass, after the Full DPS pass: `build_output.full_dps`
//! and `build_output.spec_totals` (docs/design/notes/0030-full-dps-passes.md §6).

// Behaviour reference: Modules/Calcs.lua calcs.buildOutput § Full DPS (lines 529-533), § points
// and spec totals (lines 579-590); calcs.calcFullDPS § re-add ailment DPS components
// (lines 438-489) @ 60e8e7c4b

use tc_core::budget::Counter;
use tc_core::calc::full_dps::FullDps;
use tc_core::model::{ModKind, ModName};
use tc_data::GameData;
use tc_moddb::QueryCfg;

use crate::stages::setup::tables::Tables;
use crate::{
    CalcError, CalcMode, DiagnosticKind, InvocationId, OutFamily, OutStat, SkillDpsEntry, Stage,
    StageCtx, StageId,
};

/// Reported when a Full DPS round ran without the player's `TotalDPS`: its skill's damage is
/// not calculated, so the totals leave it out.
const OFFENCE: &str = "fulldps.offence";

/// `build_output.full_dps`: writes the player's `SkillDPS`, `FullDPS`, `FullDotDPS` from the rounds.
/// # Errors
/// [`CalcError::MissingData`] without `misc.DotDpsCap`; [`CalcError::BudgetExceeded`] over budget.
#[derive(Debug)]
pub struct FullDpsOutput<'d> {
    tables: Tables<'d>,
}

impl<'d> FullDpsOutput<'d> {
    /// The stage, reading `data.misc.DotDpsCap` from `data`.
    #[must_use]
    pub fn new(data: &'d GameData) -> Self {
        Self {
            tables: Tables::new(data),
        }
    }
}

impl Stage for FullDpsOutput<'_> {
    fn id(&self) -> StageId {
        StageId::new("build_output.full_dps")
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[OutFamily::FullDps, SkillDpsEntry::FAMILY]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError> {
        let cap = self.tables.constant("misc", "DotDpsCap")?;
        let (totals, unmodelled) = ctx.with_full_dps(|passes, budget| {
            budget.charge_iter(Counter::Iterations, passes.len())?;
            let mut full = FullDps::new();
            let mut unmodelled = false;
            for pass in passes {
                full.merge(pass, budget)?;
                // Only a missing player `TotalDPS` shows that offence did not run. Once rounds
                // run it, also check the DoT outputs, so a partly modelled round is reported.
                unmodelled |= pass.player.harvest.total_dps.is_none();
            }
            Ok((full.finish(cap, budget)?, unmodelled))
        })?;
        if unmodelled {
            ctx.diagnose(DiagnosticKind::Unsupported { mechanic: OFFENCE })?;
        }
        let actor = invocation.actor;
        ctx.add_skill_dps(actor)?;
        ctx.charge_iter(totals.skill_dps.len())?;
        for entry in totals.skill_dps {
            ctx.push_skill_dps(actor, entry)?;
        }
        ctx.set_stat(actor, OutStat::FullDPS, totals.full_dps)?;
        ctx.set_stat(actor, OutStat::FullDotDPS, totals.full_dot_dps)
    }
}

/// `build_output.spec_totals`: writes the player's extra and weapon set point totals and `Spec:*`
/// increases from its ModDb; only `Spec:LifeInc` counts every source, the other `Spec:*` only
/// `Tree` mods. Writes nothing outside [`CalcMode::Main`].
#[derive(Debug)]
pub struct SpecTotals;

impl Stage for SpecTotals {
    fn id(&self) -> StageId {
        StageId::new("build_output.spec_totals")
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[OutFamily::SpecTotals]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError> {
        if ctx.state().mode() != CalcMode::Main {
            return Ok(());
        }
        let actor = invocation.actor;
        let store = ctx.state().mod_db(actor)?;
        let any = QueryCfg::default();
        let mut tree = QueryCfg::default();
        tree.source = Some("Tree".to_owned());
        let name = ModName::from_pob;
        let sums: [(OutStat, ModKind, &QueryCfg, &[ModName]); 8] = [
            (
                OutStat::ExtraPoints,
                ModKind::Base,
                &any,
                &[name("ExtraPoints")],
            ),
            (
                OutStat::WeaponSetPassivePoints,
                ModKind::Base,
                &any,
                &[name("WeaponSetPassivePoints")],
            ),
            (
                OutStat::PassivePointsToWeaponSetPoints,
                ModKind::Base,
                &any,
                &[name("PassivePointsToWeaponSetPoints")],
            ),
            (OutStat::SpecLifeInc, ModKind::Inc, &any, &[name("Life")]),
            (OutStat::SpecManaInc, ModKind::Inc, &tree, &[name("Mana")]),
            (
                OutStat::SpecArmourInc,
                ModKind::Inc,
                &tree,
                &[name("Armour"), name("ArmourAndEvasion")],
            ),
            (
                OutStat::SpecEvasionInc,
                ModKind::Inc,
                &tree,
                &[name("Evasion"), name("ArmourAndEvasion")],
            ),
            (
                OutStat::SpecEnergyShieldInc,
                ModKind::Inc,
                &tree,
                &[name("EnergyShield")],
            ),
        ];
        for (stat, kind, cfg, names) in sums {
            let value = ctx.query(|world, budget| world.sum(store, kind, cfg, names, budget))?;
            ctx.set_stat(actor, stat, value)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::num::NonZeroU32;
    use std::path::Path;

    use tc_build::{Build, Limits};
    use tc_core::RequestBudget;
    use tc_core::calc::full_dps::{DotStacking, FullDpsActor, FullDpsPass, Harvest};
    use tc_core::canon::{self, CanonValue};

    use super::*;
    use crate::pipeline::full_dps::captured;
    use crate::setup::new_state;
    use crate::test_data::DATA;
    use crate::{ActorRef, EnvSetup, PassKind, State, calculate};

    const KEYS: [&str; 3] = ["/SkillDPS", "/FullDPS", "/FullDotDPS"];

    /// The file at `path` under the L4 goldens.
    fn golden(path: &str) -> Vec<u8> {
        let goldens =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/crosscheck/golden/L4");
        fs::read(goldens.join(path)).unwrap()
    }

    fn json(path: &str) -> serde_json::Value {
        serde_json::from_slice(&golden(path)).unwrap()
    }

    /// Runs `stage` for the player of `state`.
    fn run(stage: &dyn Stage, state: &mut State) {
        let invocation = InvocationId {
            stage: stage.id(),
            actor: ActorRef::Player,
            skill: None,
            hand: None,
            pass: PassKind::Main,
            occurrence: NonZeroU32::MIN,
        };
        let budget = &mut RequestBudget::default();
        let mut ctx = StageCtx::new(state, budget, stage, &invocation);
        stage.run(&mut ctx, &invocation).unwrap();
    }

    /// The paths of the player's output under `KEYS`, as `path=value` lines.
    fn keys(output: &CanonValue) -> Vec<String> {
        let flat = canon::flatten(output).unwrap();
        (flat.into_iter())
            .map(|(path, value)| (path.to_string(), value))
            .filter(|(path, _)| {
                KEYS.iter()
                    .any(|key| path == key || path.starts_with(&format!("{key}/")))
            })
            .map(|(path, value)| format!("{path}={}", canon::encode(value)))
            .collect()
    }

    /// The Full DPS keys `build_output.full_dps` writes from `passes`.
    fn written(passes: Vec<FullDpsPass>) -> (Vec<String>, State) {
        let budget = &mut RequestBudget::default();
        let mut state = new_state(&DATA, EnvSetup::MAIN, budget).unwrap();
        state.set_full_dps(passes);
        run(&FullDpsOutput::new(&DATA), &mut state);
        let output = state
            .stats(ActorRef::Player)
            .unwrap()
            .project(budget)
            .unwrap();
        (keys(&output), state)
    }

    /// Fixture `id`'s rounds as the calculation plans them, each player harvest replaced by
    /// what `captureFields` takes from PoB's `offence.exit` output of the round.
    fn injected(id: &str) -> Vec<FullDpsPass> {
        let budget = &mut RequestBudget::default();
        let build = Build::from_xml(
            &golden(&format!("{id}/build.xml")),
            &Limits::default(),
            budget,
        );
        let build = build.unwrap();
        let calculation = calculate(&build, &DATA, DATA.oracle(), budget).unwrap();
        let trace = json(&format!("{id}/trace.json"));
        let rounds = (trace["captures"].as_array().unwrap().iter()).filter(|capture| {
            capture["point"]
                .as_str()
                .and_then(|point| point.split_once('.'))
                == Some(("offence", "exit"))
                && capture["actor"] == "player"
                && capture["pass"] == "fulldps"
        });
        let passes = calculation.full_dps().to_vec();
        assert_eq!(rounds.clone().count(), passes.len(), "{id}");
        (passes.into_iter().zip(rounds))
            .map(|(mut pass, round)| {
                let output = &round["output"];
                let at = |name: &str| &output[format!("/{name}")];
                pass.player.harvest = captured(
                    |name| at(name).as_f64(),
                    |name| !at(name).is_null() && at(name) != false,
                );
                pass
            })
            .collect()
    }

    /// The Full DPS fixtures whose `SkillDPS` the player rounds alone cannot give: the minion's
    /// actor is not harvested yet (`fulldps.minion`).
    const MINION: [&str; 1] = ["pass-minion-fulldps-witch-l50"];

    #[test]
    fn full_dps_output_of_pobs_round_outputs_matches_every_full_dps_golden() {
        for id in [
            "pass-dual-wield-maces-warrior-l50",
            "pass-fulldps-two-skills-sorceress-l50",
            "pass-minion-fulldps-witch-l50",
            "port-offence-armour-break-fulldps-witch-l50",
            "port-skills-fractional-count-fulldps-sorceress-l50",
            "proj-dual-wield-warrior-l50",
            "proj-two-skill-sorceress-l50",
        ] {
            let pob = json(&format!("{id}/golden.json"));
            let pob = serde_json::to_vec(&pob["actors"]["player"]["output"]).unwrap();
            let pob = keys(&canon::decode_flat(&pob).unwrap());
            let (ours, state) = written(injected(id));
            assert_eq!(ours == pob, !MINION.contains(&id), "{id}: {ours:#?}");
            assert_eq!(state.diagnostics(), [], "{id}");
        }
    }

    fn player(name: &str, harvest: Harvest) -> FullDpsPass {
        FullDpsPass {
            minion: None,
            player: FullDpsActor {
                name: name.to_owned(),
                count: 1.0,
                trigger: None,
                skill_part: None,
                harvest,
            },
            player_dot: DotStacking::Single,
        }
    }

    #[test]
    fn full_dps_output_caps_the_dot_total_at_the_datas_dot_dps_cap() {
        let harvest = Harvest {
            total_dps: Some(2.0),
            ignite_dps: Some(1e9),
            ..Harvest::default()
        };
        let (ours, _) = written(vec![player("Fireball", harvest)]);
        assert_eq!(
            ours,
            [
                "/FullDPS=35791396",
                "/FullDotDPS=35791394",
                "/SkillDPS/#1/count=1",
                "/SkillDPS/#1/dps=2",
                "/SkillDPS/#1/name=\"Fireball\"",
                "/SkillDPS/#2/count=1",
                "/SkillDPS/#2/dps=1000000000",
                "/SkillDPS/#2/name=\"Best Ignite DPS\"",
                "/SkillDPS/#2/source=\"Fireball\"",
            ]
        );
    }

    #[test]
    fn full_dps_output_reports_a_round_without_total_dps_once_and_leaves_it_out() {
        let ignite = Harvest {
            ignite_dps: Some(3.0),
            ..Harvest::default()
        };
        let hit = Harvest {
            total_dps: Some(2.0),
            ..Harvest::default()
        };
        let passes = vec![
            player("Fireball", ignite),
            player("Spark", hit),
            player("Arc", ignite),
        ];
        let (ours, state) = written(passes);
        assert_eq!(
            ours,
            [
                "/FullDPS=5",
                "/FullDotDPS=3",
                "/SkillDPS/#1/count=1",
                "/SkillDPS/#1/dps=2",
                "/SkillDPS/#1/name=\"Spark\"",
                "/SkillDPS/#2/count=1",
                "/SkillDPS/#2/dps=3",
                "/SkillDPS/#2/name=\"Best Ignite DPS\"",
                "/SkillDPS/#2/source=\"Fireball\"",
            ]
        );
        let kinds: Vec<&DiagnosticKind> = (state.diagnostics().iter())
            .map(|diagnostic| &diagnostic.kind)
            .collect();
        assert_eq!(kinds, [&DiagnosticKind::Unsupported { mechanic: OFFENCE }]);
    }
}
