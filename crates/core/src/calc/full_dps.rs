//! The Full DPS merge: every round's `SkillDPS` entries, best ailments and the `FullDPS` and
//! `FullDotDPS` totals (design note 0030 §6).

// Behaviour reference: Modules/Calcs.lua captureFields, mergeStatsSpec and mergeFullDPSPass
// (lines 150-208) and calcs.calcFullDPS § re-add ailment DPS components (lines 438-489)
// @ 60e8e7c4b

use super::pob_math::lua;
use crate::budget::{BudgetExceeded, RequestBudget, reserve_vec};
use crate::stats::SkillDpsEntry;

/// The output a round's `PoisonDPS` is harvested as.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PoisonKind {
    /// `PoisonDPS`.
    Poison,
    /// `GasCloudPoisonDPS`: the round's output has `GasCloudPoison`.
    GasCloud,
    /// `NecroticPoisonDPS`: the round's output has `NecroticPoison` and not `GasCloudPoison`.
    Necrotic,
}

/// A round's harvested `PoisonDPS`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HarvestedPoison {
    /// The output it is harvested as.
    pub kind: PoisonKind,
    /// The value of `PoisonDPS`.
    pub dps: f64,
}

/// The outputs of one actor a round harvests; `None` where the output has no value.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Harvest {
    /// `TotalDPS`.
    pub total_dps: Option<f64>,
    /// `BleedDPS`.
    pub bleed_dps: Option<f64>,
    /// `IgniteDPS`.
    pub ignite_dps: Option<f64>,
    /// `BurningGroundDPS`.
    pub burning_ground_dps: Option<f64>,
    /// `PoisonDPS`, under the output it is harvested as.
    pub poison: Option<HarvestedPoison>,
    /// `CausticGroundDPS`.
    pub caustic_ground_dps: Option<f64>,
    /// `ImpaleDPS`.
    pub impale_dps: Option<f64>,
    /// `DecayDPS`.
    pub decay_dps: Option<f64>,
    /// `TotalDot`.
    pub total_dot: Option<f64>,
    /// `CullMultiplier`.
    pub cull_multiplier: Option<f64>,
}

/// Whether the player's `TotalDot` of a round stacks per skill count (`DotCanStack`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DotStacking {
    /// The skill has `DotCanStack`: the DoT counts once per skill count.
    Stacks,
    /// The DoT counts once.
    Single,
}

/// One actor of a round: the skill's entry fields and its harvested outputs.
#[derive(Clone, Debug, PartialEq)]
pub struct FullDpsActor {
    /// The skill's display name, which is also the source of the best ailments it sets.
    pub name: String,
    /// The skill's count.
    pub count: f64,
    /// The skill's trigger label.
    pub trigger: Option<String>,
    /// The skill part label of its entry.
    pub skill_part: Option<String>,
    /// The actor's harvested outputs.
    pub harvest: Harvest,
}

/// The harvest of one Full DPS round, merged minion first.
#[derive(Clone, Debug, PartialEq)]
pub struct FullDpsPass {
    /// The minion's actor, when the round's state holds a minion.
    pub minion: Option<FullDpsActor>,
    /// The player's actor.
    pub player: FullDpsActor,
    /// How the player's DoT scales; the minion's counts once.
    pub player_dot: DotStacking,
}

/// The largest value of a `max` field so far, always above zero, and the actor that set it.
#[derive(Clone, Debug, PartialEq)]
struct Best {
    dps: f64,
    source: String,
}

/// The running Full DPS totals of a calculation's rounds, in round order.
#[derive(Debug, Default)]
pub struct FullDps {
    entries: Vec<SkillDpsEntry>,
    combined: f64,
    bleed: Option<Best>,
    ignite: Option<Best>,
    burning_ground: Option<Best>,
    poison: Option<Best>,
    gas_cloud: Option<Best>,
    caustic_ground: Option<Best>,
    necrotic: f64,
    impale: f64,
    decay: f64,
    dot: f64,
    culling_multi: f64,
}

/// The Full DPS outputs of a calculation.
#[derive(Clone, Debug, PartialEq)]
pub struct FullDpsTotals {
    /// `SkillDPS`, in merge order.
    pub skill_dps: Vec<SkillDpsEntry>,
    /// `FullDPS`.
    pub full_dps: f64,
    /// `FullDotDPS`.
    pub full_dot_dps: f64,
}

/// The total a named entry adds to.
#[derive(Clone, Copy)]
enum Total {
    Dot,
    Combined,
}

impl FullDps {
    /// No rounds merged.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Merges one round: its minion, then its player.
    ///
    /// # Errors
    ///
    /// [`BudgetExceeded`] when an entry or a source name cannot be reserved.
    pub fn merge(
        &mut self,
        pass: &FullDpsPass,
        budget: &mut RequestBudget,
    ) -> Result<(), BudgetExceeded> {
        if let Some(minion) = &pass.minion {
            self.merge_actor(minion, 1.0, budget)?;
        }
        let dot_scale = match pass.player_dot {
            DotStacking::Stacks => pass.player.count,
            DotStacking::Single => 1.0,
        };
        self.merge_actor(&pass.player, dot_scale, budget)
    }

    fn merge_actor(
        &mut self,
        actor: &FullDpsActor,
        dot_scale: f64,
        budget: &mut RequestBudget,
    ) -> Result<(), BudgetExceeded> {
        let out = &actor.harvest;
        if let Some(dps) = out.total_dps
            && dps > 0.0
        {
            push_actor_entry(&mut self.entries, actor, dps, budget)?;
            self.combined += dps * actor.count;
        }
        keep_best(&mut self.bleed, out.bleed_dps, &actor.name, budget)?;
        keep_best(&mut self.ignite, out.ignite_dps, &actor.name, budget)?;
        keep_best(
            &mut self.burning_ground,
            out.burning_ground_dps,
            &actor.name,
            budget,
        )?;
        if let Some(poison) = out.poison {
            let dps = Some(poison.dps);
            match poison.kind {
                PoisonKind::Poison => keep_best(&mut self.poison, dps, &actor.name, budget)?,
                PoisonKind::GasCloud => keep_best(&mut self.gas_cloud, dps, &actor.name, budget)?,
                PoisonKind::Necrotic => add_positive(&mut self.necrotic, dps, actor.count),
            }
        }
        keep_best(
            &mut self.caustic_ground,
            out.caustic_ground_dps,
            &actor.name,
            budget,
        )?;
        add_positive(&mut self.impale, out.impale_dps, actor.count);
        add_positive(&mut self.decay, out.decay_dps, 1.0);
        if let Some(cull) = out.cull_multiplier
            && cull > 1.0
            && cull > self.culling_multi
        {
            self.culling_multi = cull;
        }
        add_positive(&mut self.dot, out.total_dot, dot_scale);
        Ok(())
    }

    /// Appends the named entries in PoB's order, caps the DoT total at `dot_dps_cap`
    /// (`data.misc.DotDpsCap`) and adds culling last.
    ///
    /// # Errors
    ///
    /// [`BudgetExceeded`] when a named entry cannot be reserved.
    pub fn finish(
        self,
        dot_dps_cap: f64,
        budget: &mut RequestBudget,
    ) -> Result<FullDpsTotals, BudgetExceeded> {
        let Self {
            mut entries,
            mut combined,
            ..
        } = self;
        let sourced = |best: Option<Best>| best.map(|best| (best.dps, Some(best.source)));
        let unsourced = |dps: f64| (dps > 0.0).then_some((dps, None));
        let named = [
            ("Best Bleed DPS", Total::Dot, sourced(self.bleed)),
            ("Best Ignite DPS", Total::Dot, sourced(self.ignite)),
            (
                "Best Burning Ground DPS",
                Total::Dot,
                sourced(self.burning_ground),
            ),
            ("Best Poison DPS", Total::Dot, sourced(self.poison)),
            ("Best Gas Cloud DPS", Total::Dot, sourced(self.gas_cloud)),
            ("Necrotic Poison DPS", Total::Dot, unsourced(self.necrotic)),
            (
                "Best Caustic Ground DPS",
                Total::Dot,
                sourced(self.caustic_ground),
            ),
            ("Full Impale DPS", Total::Combined, unsourced(self.impale)),
            ("Full Decay DPS", Total::Dot, unsourced(self.decay)),
            ("Full DoT DPS", Total::Dot, unsourced(self.dot)),
        ];
        let mut total_dot = 0.0;
        for (name, total, value) in named {
            let Some((dps, source)) = value else { continue };
            push_named_entry(&mut entries, name, dps, source, budget)?;
            match total {
                Total::Dot => total_dot += dps,
                Total::Combined => combined += dps,
            }
        }
        let full_dot_dps = lua::min(total_dot, dot_dps_cap);
        combined += full_dot_dps;
        if self.culling_multi > 0.0 {
            let culling = combined * (self.culling_multi - 1.0);
            push_named_entry(&mut entries, "Full Culling DPS", culling, None, budget)?;
            combined += culling;
        }
        Ok(FullDpsTotals {
            skill_dps: entries,
            full_dps: combined,
            full_dot_dps,
        })
    }
}

/// A `max` field: `value` replaces the best and records `source` when strictly larger.
fn keep_best(
    best: &mut Option<Best>,
    value: Option<f64>,
    source: &str,
    budget: &mut RequestBudget,
) -> Result<(), BudgetExceeded> {
    let Some(dps) = value else { return Ok(()) };
    if dps > best.as_ref().map_or(0.0, |best| best.dps) {
        budget.reserve_bytes(source.len())?;
        *best = Some(Best {
            dps,
            source: source.to_owned(),
        });
    }
    Ok(())
}

/// An `add` field: a positive `value` adds `value * scale`.
fn add_positive(sum: &mut f64, value: Option<f64>, scale: f64) {
    if let Some(value) = value
        && value > 0.0
    {
        *sum += value * scale;
    }
}

fn push_actor_entry(
    entries: &mut Vec<SkillDpsEntry>,
    actor: &FullDpsActor,
    dps: f64,
    budget: &mut RequestBudget,
) -> Result<(), BudgetExceeded> {
    let labels = [actor.trigger.as_deref(), actor.skill_part.as_deref()];
    let bytes = labels.into_iter().flatten().map(str::len).sum::<usize>();
    reserve_entry(entries, actor.name.len().saturating_add(bytes), budget)?;
    entries.push(SkillDpsEntry {
        name: actor.name.clone(),
        dps,
        count: actor.count,
        trigger: actor.trigger.clone(),
        skill_part: actor.skill_part.clone(),
        source: None,
    });
    Ok(())
}

fn push_named_entry(
    entries: &mut Vec<SkillDpsEntry>,
    name: &str,
    dps: f64,
    source: Option<String>,
    budget: &mut RequestBudget,
) -> Result<(), BudgetExceeded> {
    reserve_entry(entries, name.len(), budget)?;
    entries.push(SkillDpsEntry {
        name: name.to_owned(),
        dps,
        count: 1.0,
        trigger: None,
        skill_part: None,
        source,
    });
    Ok(())
}

fn reserve_entry(
    entries: &mut Vec<SkillDpsEntry>,
    string_bytes: usize,
    budget: &mut RequestBudget,
) -> Result<(), BudgetExceeded> {
    reserve_vec(entries, 1, budget)?;
    budget.reserve_bytes(string_bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::budget::{BudgetLimits, Counter};

    const DOT_DPS_CAP: f64 = 35_791_394.0;

    fn actor(name: &str, count: f64, harvest: Harvest) -> FullDpsActor {
        FullDpsActor {
            name: name.to_owned(),
            count,
            trigger: None,
            skill_part: None,
            harvest,
        }
    }

    fn hit(total_dps: f64) -> Harvest {
        Harvest {
            total_dps: Some(total_dps),
            total_dot: Some(0.0),
            cull_multiplier: Some(1.0),
            ..Harvest::default()
        }
    }

    fn player(actor: FullDpsActor) -> FullDpsPass {
        FullDpsPass {
            minion: None,
            player: actor,
            player_dot: DotStacking::Single,
        }
    }

    fn run(passes: &[FullDpsPass]) -> FullDpsTotals {
        let mut budget = RequestBudget::default();
        let mut full = FullDps::new();
        for pass in passes {
            full.merge(pass, &mut budget).unwrap();
        }
        full.finish(DOT_DPS_CAP, &mut budget).unwrap()
    }

    fn entry(name: &str, dps: f64, count: f64) -> SkillDpsEntry {
        SkillDpsEntry {
            name: name.to_owned(),
            dps,
            count,
            trigger: None,
            skill_part: None,
            source: None,
        }
    }

    fn named(name: &str, dps: f64, source: Option<&str>) -> SkillDpsEntry {
        SkillDpsEntry {
            source: source.map(str::to_owned),
            ..entry(name, dps, 1.0)
        }
    }

    fn names(totals: &FullDpsTotals) -> Vec<&str> {
        totals
            .skill_dps
            .iter()
            .map(|entry| entry.name.as_str())
            .collect()
    }

    #[test]
    fn two_skill_rounds_add_entries_and_totals_in_round_order() {
        let totals = run(&[
            player(actor("Arc", 1.0, hit(5.202_272_727_272_727))),
            player(actor("Spark", 1.0, hit(4.282_142_857_142_857_5))),
        ]);
        assert_eq!(
            totals,
            FullDpsTotals {
                skill_dps: vec![
                    entry("Arc", 5.202_272_727_272_727, 1.0),
                    entry("Spark", 4.282_142_857_142_857_5, 1.0),
                ],
                full_dps: 9.484_415_584_415_585,
                full_dot_dps: 0.0,
            }
        );
    }

    #[test]
    fn fractional_count_scales_the_total_but_not_the_entry() {
        let totals = run(&[player(actor("Ball Lightning", 0.5, hit(170.3125)))]);
        assert_eq!(totals.skill_dps, [entry("Ball Lightning", 170.3125, 0.5)]);
        assert_eq!(totals.full_dps, 85.156_25);
    }

    #[test]
    fn best_ignite_is_its_own_dot_entry_with_its_source() {
        let fireball = Harvest {
            ignite_dps: Some(0.001_088_581_787_894_229_2),
            ..hit(4.904_166_666_666_667)
        };
        let totals = run(&[
            player(actor("Fireball", 1.0, fireball)),
            player(actor("Spark", 1.0, hit(4.282_142_857_142_857_5))),
        ]);
        assert_eq!(
            totals,
            FullDpsTotals {
                skill_dps: vec![
                    entry("Fireball", 4.904_166_666_666_667, 1.0),
                    entry("Spark", 4.282_142_857_142_857_5, 1.0),
                    named(
                        "Best Ignite DPS",
                        0.001_088_581_787_894_229_2,
                        Some("Fireball")
                    ),
                ],
                full_dps: 9.187_398_105_597_417,
                full_dot_dps: 0.001_088_581_787_894_229_2,
            }
        );
    }

    #[test]
    fn minion_merges_before_its_player_and_a_zero_player_adds_no_entry() {
        let zombie = FullDpsPass {
            minion: Some(FullDpsActor {
                skill_part: Some("Raised Zombie: Basic Attack".to_owned()),
                ..actor("Raise Zombie", 1.0, hit(0.525))
            }),
            player: actor("Raise Zombie", 1.0, hit(0.0)),
            player_dot: DotStacking::Single,
        };
        let totals = run(&[
            player(actor("Spark", 1.0, hit(4.282_142_857_142_857_5))),
            zombie,
        ]);
        let zombie_entry = SkillDpsEntry {
            skill_part: Some("Raised Zombie: Basic Attack".to_owned()),
            ..entry("Raise Zombie", 0.525, 1.0)
        };
        assert_eq!(
            totals.skill_dps,
            [entry("Spark", 4.282_142_857_142_857_5, 1.0), zombie_entry]
        );
        assert_eq!(totals.full_dps, 4.807_142_857_142_858);
    }

    #[test]
    fn minion_sets_a_best_ailment_before_an_equal_player_value() {
        let poisons = |dps| Harvest {
            poison: Some(HarvestedPoison {
                kind: PoisonKind::Poison,
                dps,
            }),
            ..Harvest::default()
        };
        let pass = FullDpsPass {
            minion: Some(actor("Minion", 1.0, poisons(3.0))),
            player: actor("Player", 1.0, poisons(3.0)),
            player_dot: DotStacking::Single,
        };
        let totals = run(&[pass]);
        assert_eq!(
            totals.skill_dps,
            [named("Best Poison DPS", 3.0, Some("Minion"))]
        );
    }

    #[test]
    fn best_ailment_replaces_only_on_a_strictly_larger_value() {
        let bleeds = |dps| Harvest {
            bleed_dps: Some(dps),
            ..Harvest::default()
        };
        let totals = run(&[
            player(actor("First", 1.0, bleeds(2.0))),
            player(actor("Tie", 1.0, bleeds(2.0))),
            player(actor("Lower", 1.0, bleeds(1.0))),
        ]);
        assert_eq!(
            totals.skill_dps,
            [named("Best Bleed DPS", 2.0, Some("First"))]
        );
        let totals = run(&[
            player(actor("First", 1.0, bleeds(2.0))),
            player(actor("Larger", 1.0, bleeds(2.5))),
        ]);
        assert_eq!(
            totals.skill_dps,
            [named("Best Bleed DPS", 2.5, Some("Larger"))]
        );
        assert_eq!(totals.full_dot_dps, 2.5);
    }

    #[test]
    fn count_zero_adds_its_entry_and_ailments_but_no_total() {
        let spark = Harvest {
            ignite_dps: Some(1.5),
            total_dot: Some(4.0),
            ..hit(10.0)
        };
        let pass = FullDpsPass {
            player_dot: DotStacking::Stacks,
            ..player(actor("Spark", 0.0, spark))
        };
        let totals = run(&[pass]);
        assert_eq!(
            totals.skill_dps,
            [
                entry("Spark", 10.0, 0.0),
                named("Best Ignite DPS", 1.5, Some("Spark"))
            ]
        );
        assert_eq!(totals.full_dps, 1.5);
    }

    #[test]
    fn zero_or_missing_total_dps_adds_no_entry_but_merges_ailments() {
        let ignites = Harvest {
            total_dps: Some(0.0),
            ignite_dps: Some(2.0),
            ..Harvest::default()
        };
        let bleeds = Harvest {
            bleed_dps: Some(1.0),
            ..Harvest::default()
        };
        let totals = run(&[
            player(actor("Zero", 1.0, ignites)),
            player(actor("Missing", 1.0, bleeds)),
        ]);
        assert_eq!(
            totals.skill_dps,
            [
                named("Best Bleed DPS", 1.0, Some("Missing")),
                named("Best Ignite DPS", 2.0, Some("Zero")),
            ]
        );
        assert_eq!((totals.full_dps, totals.full_dot_dps), (3.0, 3.0));
    }

    #[test]
    fn named_entries_follow_pobs_order_and_impale_joins_the_combined_total() {
        let everything = Harvest {
            bleed_dps: Some(1.0),
            ignite_dps: Some(2.0),
            burning_ground_dps: Some(4.0),
            caustic_ground_dps: Some(8.0),
            impale_dps: Some(16.0),
            decay_dps: Some(32.0),
            total_dot: Some(64.0),
            ..hit(1024.0)
        };
        let poisons = |kind, dps| Harvest {
            poison: Some(HarvestedPoison { kind, dps }),
            ..Harvest::default()
        };
        let totals = run(&[
            player(actor("All", 1.0, everything)),
            player(actor("Poison", 1.0, poisons(PoisonKind::Poison, 128.0))),
            player(actor("Gas", 1.0, poisons(PoisonKind::GasCloud, 256.0))),
            player(actor("Necrotic", 1.0, poisons(PoisonKind::Necrotic, 512.0))),
        ]);
        assert_eq!(
            totals.skill_dps,
            [
                entry("All", 1024.0, 1.0),
                named("Best Bleed DPS", 1.0, Some("All")),
                named("Best Ignite DPS", 2.0, Some("All")),
                named("Best Burning Ground DPS", 4.0, Some("All")),
                named("Best Poison DPS", 128.0, Some("Poison")),
                named("Best Gas Cloud DPS", 256.0, Some("Gas")),
                named("Necrotic Poison DPS", 512.0, None),
                named("Best Caustic Ground DPS", 8.0, Some("All")),
                named("Full Impale DPS", 16.0, None),
                named("Full Decay DPS", 32.0, None),
                named("Full DoT DPS", 64.0, None),
            ]
        );
        assert_eq!(totals.full_dot_dps, 1007.0);
        assert_eq!(totals.full_dps, 1024.0 + 16.0 + 1007.0);
    }

    #[test]
    fn gas_cloud_keeps_the_best_and_necrotic_poison_adds_per_count() {
        let poisons = |kind, dps| Harvest {
            poison: Some(HarvestedPoison { kind, dps }),
            ..Harvest::default()
        };
        let totals = run(&[
            player(actor("Gas A", 1.0, poisons(PoisonKind::GasCloud, 3.0))),
            player(actor("Gas B", 2.0, poisons(PoisonKind::GasCloud, 2.0))),
            player(actor("Necrotic A", 2.0, poisons(PoisonKind::Necrotic, 1.5))),
            player(actor("Necrotic B", 1.0, poisons(PoisonKind::Necrotic, 4.0))),
        ]);
        assert_eq!(
            totals.skill_dps,
            [
                named("Best Gas Cloud DPS", 3.0, Some("Gas A")),
                named("Necrotic Poison DPS", 7.0, None),
            ]
        );
        assert_eq!(totals.full_dot_dps, 10.0);
    }

    #[test]
    fn impale_scales_by_count_and_decay_does_not() {
        let harvest = Harvest {
            impale_dps: Some(3.0),
            decay_dps: Some(5.0),
            ..Harvest::default()
        };
        let totals = run(&[player(actor("Spear", 2.0, harvest))]);
        assert_eq!(
            totals.skill_dps,
            [
                named("Full Impale DPS", 6.0, None),
                named("Full Decay DPS", 5.0, None)
            ]
        );
        assert_eq!((totals.full_dps, totals.full_dot_dps), (11.0, 5.0));
    }

    #[test]
    fn negative_add_fields_add_nothing() {
        let negative = Harvest {
            impale_dps: Some(-3.0),
            decay_dps: Some(-5.0),
            total_dot: Some(-1.0),
            ..Harvest::default()
        };
        let positive = Harvest {
            impale_dps: Some(4.0),
            decay_dps: Some(6.0),
            total_dot: Some(2.0),
            ..Harvest::default()
        };
        let totals = run(&[
            player(actor("Negative", 1.0, negative)),
            player(actor("Positive", 1.0, positive)),
        ]);
        assert_eq!(
            totals.skill_dps,
            [
                named("Full Impale DPS", 4.0, None),
                named("Full Decay DPS", 6.0, None),
                named("Full DoT DPS", 2.0, None),
            ]
        );
        assert_eq!((totals.full_dps, totals.full_dot_dps), (12.0, 8.0));
    }

    #[test]
    fn player_dot_scales_by_count_only_when_it_stacks() {
        let dot = Harvest {
            total_dot: Some(3.0),
            ..Harvest::default()
        };
        let stacking = FullDpsPass {
            player_dot: DotStacking::Stacks,
            ..player(actor("Stacks", 2.0, dot))
        };
        let single = player(actor("Single", 2.0, dot));
        let minion = FullDpsPass {
            minion: Some(actor("Minion", 4.0, dot)),
            ..player(actor("Player", 4.0, Harvest::default()))
        };
        assert_eq!(run(&[stacking]).full_dot_dps, 6.0);
        assert_eq!(run(&[single]).full_dot_dps, 3.0);
        assert_eq!(run(&[minion]).full_dot_dps, 3.0);
    }

    #[test]
    fn dot_total_is_capped_before_it_joins_the_combined_total() {
        let harvest = Harvest {
            ignite_dps: Some(30_000_000.0),
            total_dot: Some(10_000_000.0),
            ..hit(5.0)
        };
        let totals = run(&[player(actor("Big", 1.0, harvest))]);
        assert_eq!(totals.full_dot_dps, DOT_DPS_CAP);
        assert_eq!(totals.full_dps, 5.0 + DOT_DPS_CAP);
        assert_eq!(names(&totals), ["Big", "Best Ignite DPS", "Full DoT DPS"]);
    }

    #[test]
    fn culling_keeps_the_largest_multiplier_and_scales_the_capped_total_last() {
        let cull = |total, multi| Harvest {
            cull_multiplier: Some(multi),
            impale_dps: Some(2.0),
            ignite_dps: Some(2.0),
            ..hit(total)
        };
        let totals = run(&[
            player(actor("A", 1.0, cull(10.0, 1.25))),
            player(actor("B", 1.0, cull(6.0, 1.125))),
        ]);
        assert_eq!(
            totals.skill_dps.last(),
            Some(&named("Full Culling DPS", 5.5, None))
        );
        assert_eq!(totals.full_dps, 27.5);
        assert_eq!(totals.full_dot_dps, 2.0);
    }

    #[test]
    fn a_cull_multiplier_of_one_adds_no_culling_entry() {
        let totals = run(&[player(actor("A", 1.0, hit(10.0)))]);
        assert_eq!(names(&totals), ["A"]);
        assert_eq!(totals.full_dps, 10.0);
    }

    #[test]
    fn no_rounds_give_no_entries_and_zero_totals() {
        let totals = run(&[]);
        assert_eq!(
            totals,
            FullDpsTotals {
                skill_dps: Vec::new(),
                full_dps: 0.0,
                full_dot_dps: 0.0
            }
        );
    }

    #[test]
    fn exhausted_memory_fails_the_merge() {
        let mut budget = RequestBudget::new(BudgetLimits::default().with(Counter::Memory, 8));
        let mut full = FullDps::new();
        let pass = player(actor("Arc", 1.0, hit(5.0)));
        let err = full.merge(&pass, &mut budget).unwrap_err();
        assert_eq!(err, budget.exceeded(Counter::Memory));
    }
}
