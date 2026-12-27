//! What an actor's active skills reserve of its pools, which the pool stage adds to the
//! skill-less reservation (design note 0023).

// Behaviour reference: CalcDefence.lua calcs.doActorLifeManaSpiritReservation (lines 196-335)
// @ 868135ae

use tc_core::calc::pool::Reservation;
use tc_core::calc::reservation::{Amounts, PerPool, Pool, ReservationMods, multiplier};
use tc_core::model::{ModKind, ModName, SkillTypeId, TagKind};
use tc_moddb::StoreId;

use super::db::Db;
use super::unmodelled;
use crate::skill_reservation::ReservationInputs;
use crate::stages::setup::tables::Tables;
use crate::{CalcError, DiagnosticKind, SkillRef, StageCtx, State};

/// The skill types the reservation reads, PoB's `SkillType` numbers from the game data.
#[derive(Clone, Copy, Debug)]
pub(super) struct Types {
    has_reservation: f64,
    becomes_cost: f64,
    multiple: f64,
    summons_totem: f64,
    blasphemy: f64,
}

impl Types {
    pub(super) fn new(tables: Tables<'_>) -> Result<Self, CalcError> {
        let of = |name| tables.constant("SkillType", name);
        Ok(Self {
            has_reservation: of("HasReservation")?,
            becomes_cost: of("ReservationBecomesCost")?,
            multiple: of("MultipleReservation")?,
            summons_totem: of("SummonsTotem")?,
            blasphemy: of("IsBlasphemy")?,
        })
    }
}

/// The mod names the reservation of a skill reads, on its mod list and the actor's ModDb.
pub(super) const READS: [&str; 18] = [
    "ReservationMultiplier",
    "ExtraSpirit",
    "ManaCostGainAsReservation",
    "ManaCostBase",
    "LifeCostGainAsReservation",
    "LifeCostBase",
    "BloodMagicReserved",
    "LifeReservePercentPerSpirit",
    "HasUncancellableReservation",
    "LifeReserved",
    "ManaReserved",
    "SpiritReserved",
    "Reserved",
    "LifeReservationEfficiency",
    "ManaReservationEfficiency",
    "SpiritReservationEfficiency",
    "ReservationEfficiency",
    "SkillData",
];

/// A skill that reserves: its mod list and its inputs.
#[derive(Debug)]
pub(super) struct Reserving {
    pub(super) store: StoreId,
    inputs: ReservationInputs,
}

/// What the reservation reads of an active skill besides its inputs.
struct Candidate {
    mod_list: SkillRef,
    has_reservation: bool,
    becomes_cost: bool,
    multiple: bool,
    summons_totem: bool,
    blasphemy: bool,
    mine: bool,
}

impl Candidate {
    /// The active skill at `index` of `activeSkillList`: the effects' skills, then the default
    /// skill.
    fn at(state: &State, types: Types, index: usize) -> Option<Self> {
        let effects = state.effects();
        let skill = match effects.get(index) {
            Some(effect) => &effect.skill,
            None if index == effects.len() => state.default_skill()?,
            None => return None,
        };
        let has = |value: f64| skill.types.iter().any(|id| same(*id, value));
        Some(Self {
            mod_list: skill.mod_list.clone(),
            has_reservation: has(types.has_reservation),
            becomes_cost: has(types.becomes_cost),
            multiple: has(types.multiple),
            summons_totem: has(types.summons_totem),
            blasphemy: has(types.blasphemy),
            mine: skill.flags.contains("mine"),
        })
    }
}

/// The skills of the actor that reserve, in `activeSkillList` order (the effects, then the
/// default skill), reporting each part of their reservation the engine does not model. Charges
/// an iteration per skill first.
pub(super) fn reserving(
    ctx: &mut StageCtx<'_>,
    db: Db,
    types: Types,
) -> Result<Vec<Reserving>, CalcError> {
    let state = ctx.state();
    let count = state.effects().len() + usize::from(state.default_skill().is_some());
    ctx.charge_iter(count)?;
    let mut found = Vec::new();
    let mut ancestral_bond = None;
    for index in 0..count {
        let Some(skill) = Candidate::at(ctx.state(), types, index) else {
            continue;
        };
        let Some(inputs) = ctx.state().reservation_inputs(&skill.mod_list)?.cloned() else {
            if skill.has_reservation && !skill.becomes_cost {
                diagnose(ctx, "defence.skill_reservation")?;
            }
            continue;
        };
        let totem_bond = skill.summons_totem
            && *match &mut ancestral_bond {
                Some(bond) => bond,
                slot @ None => slot.insert(db.flag(ctx, "AncestralBond")?),
            };
        let reserves =
            (skill.has_reservation || inputs.autoexertion) && !skill.becomes_cost || totem_bond;
        if !reserves {
            continue;
        }
        let name = inputs.cfg.skill.name.as_deref().unwrap_or_default();
        if name.starts_with("Companion:") || name.starts_with("Spectre:") {
            diagnose(ctx, "defence.minion_reservation")?;
        }
        if skill.multiple || totem_bond {
            diagnose(ctx, "defence.multiple_reservation")?;
        }
        if skill.blasphemy {
            diagnose(ctx, "defence.blasphemy_reservation")?;
        }
        if skill.mine {
            diagnose(ctx, "defence.mine_reservation")?;
        }
        let store = ctx.state().skill(&skill.mod_list)?.mod_list();
        ctx.reserve_bytes(size_of::<Reserving>().saturating_add(inputs.heap_bytes()))?;
        found.push(Reserving { store, inputs });
    }
    Ok(found)
}

/// Whether skill type `id` is PoB's number `value`.
fn same(id: SkillTypeId, value: f64) -> bool {
    id.pob_value().total_cmp(&value).is_eq()
}

fn diagnose(ctx: &mut StageCtx<'_>, mechanic: &'static str) -> Result<(), CalcError> {
    ctx.diagnose(DiagnosticKind::Unsupported { mechanic })
}

/// Reports `defence.reservation_cfg` when a mod named as one of [`READS`], on the actor's ModDb
/// or a reserving skill's mod list, has a tag that reads a part of the skill cfg setup does not
/// record: the slot name or the distance to the target. Charges a `ModEvals` per name and mod.
pub(super) fn report_cfg_reads(
    ctx: &mut StageCtx<'_>,
    db: Db,
    skills: &[Reserving],
) -> Result<(), CalcError> {
    let stores = std::iter::once(db.store()).chain(skills.iter().map(|skill| skill.store));
    let reads_cfg =
        |kind: &TagKind| matches!(kind, TagKind::SlotName(_) | TagKind::DistanceRamp(_));
    for store in stores {
        let found = unmodelled::any_mod(ctx, store, &READS, |_, modifier| {
            modifier.tags.iter().any(|tag| reads_cfg(&tag.kind))
        })?;
        if found {
            return diagnose(ctx, "defence.reservation_cfg");
        }
    }
    Ok(())
}

/// Adds what each of `skills` reserves to `totals`, in order: the flat amount and the
/// percentage when not 0, and the percentage to the uncancellable share under
/// `HasUncancellableReservation`.
pub(super) fn add(
    ctx: &mut StageCtx<'_>,
    skills: &[Reserving],
    totals: &mut PerPool<Reservation>,
) -> Result<(), CalcError> {
    for skill in skills {
        let query = Query {
            store: skill.store,
            inputs: &skill.inputs,
        };
        let reserved = query.reserved(ctx)?;
        let uncancellable = query.flag(ctx, "HasUncancellableReservation")?;
        for pool in Pool::ALL {
            let reserved = reserved.get(pool);
            let total = totals.get_mut(pool);
            if reserved.flat != 0.0 {
                total.flat += reserved.flat;
            }
            if reserved.percent != 0.0 {
                total.percent += reserved.percent;
            }
            if uncancellable {
                total.uncancellable += reserved.percent;
            }
        }
    }
    Ok(())
}

/// Each pool's reservation names: `<pool>Reserved` and `<pool>ReservationEfficiency`.
const POOL_NAMES: PerPool<[&str; 2]> = PerPool {
    life: ["LifeReserved", "LifeReservationEfficiency"],
    mana: ["ManaReserved", "ManaReservationEfficiency"],
    spirit: ["SpiritReserved", "SpiritReservationEfficiency"],
};

/// One skill's mod list, queried with its skill cfg.
struct Query<'s> {
    store: StoreId,
    inputs: &'s ReservationInputs,
}

impl Query<'_> {
    /// What the skill reserves of each pool.
    fn reserved(&self, ctx: &mut StageCtx<'_>) -> Result<PerPool<Amounts>, CalcError> {
        let mult = multiplier(self.more(ctx, ["ReservationMultiplier"])?);
        let mut bases = self.inputs.bases;
        bases.base.spirit.flat += self.sum(ctx, ModKind::Base, ["ExtraSpirit"])?;
        let cost = self.inputs.cost;
        if self.flag(ctx, "ManaCostGainAsReservation")?
            && let Some(cost) = cost
        {
            let base = self.sum(ctx, ModKind::Base, ["ManaCostBase"])?;
            bases.base.spirit.flat = base + cost.mana;
        }
        if self.flag(ctx, "LifeCostGainAsReservation")?
            && let Some(cost) = cost
        {
            let base = self.sum(ctx, ModKind::Base, ["LifeCostBase"])?;
            bases.base.life.flat = base + cost.life;
        }
        if self.flag(ctx, "BloodMagicReserved")? && bases.reserve_life_instead_of_mana() {
            diagnose(ctx, "defence.blood_magic_forced_reservation")?;
        }
        let per_spirit = self.sum(ctx, ModKind::Base, ["LifeReservePercentPerSpirit"])?;
        bases.reserve_life_per_spirit(per_spirit);
        let mut reserved = PerPool::<Amounts>::default();
        for pool in Pool::ALL {
            let [own, efficiency] = *POOL_NAMES.get(pool);
            let scaled = [own, "Reserved"];
            let efficiencies = [efficiency, "ReservationEfficiency"];
            let mods = ReservationMods {
                more: self.more(ctx, scaled)?,
                increased: self.sum(ctx, ModKind::Inc, scaled)?,
                efficiency: self.sum(ctx, ModKind::Inc, efficiencies)?,
                efficiency_more: self.more(ctx, efficiencies)?,
            };
            let (base, forced) = (*bases.base.get(pool), *bases.forced.get(pool));
            *reserved.get_mut(pool) = mods.reserve(base, mult, forced);
        }
        Ok(reserved)
    }

    /// `skillModList:Sum(kind, skillCfg, names…)`.
    fn sum<const N: usize>(
        &self,
        ctx: &mut StageCtx<'_>,
        kind: ModKind,
        names: [&str; N],
    ) -> Result<f64, CalcError> {
        let names = names.map(ModName::from_pob);
        let (store, cfg) = (self.store, &self.inputs.cfg);
        ctx.query(|world, budget| world.sum(store, kind, cfg, &names, budget))
    }

    /// `skillModList:More(skillCfg, names…)`.
    fn more<const N: usize>(
        &self,
        ctx: &mut StageCtx<'_>,
        names: [&str; N],
    ) -> Result<f64, CalcError> {
        let names = names.map(ModName::from_pob);
        let (store, cfg) = (self.store, &self.inputs.cfg);
        ctx.query(|world, budget| world.more(store, cfg, &names, budget))
    }

    /// `skillModList:Flag(skillCfg, name)`.
    fn flag(&self, ctx: &mut StageCtx<'_>, name: &str) -> Result<bool, CalcError> {
        let names = [ModName::from_pob(name)];
        let (store, cfg) = (self.store, &self.inputs.cfg);
        ctx.query(|world, budget| world.flag(store, cfg, &names, budget))
    }
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU32;

    use tc_core::RequestBudget;
    use tc_core::budget::{BudgetLimits, Counter};
    use tc_core::model::KeywordFlags;
    use tc_core::model::ModFlags;

    use super::*;
    use crate::setup::new_state;
    use crate::stages::perform::Pools;
    use crate::test_data::DATA;
    use crate::{
        ActiveSkill, ActorRef, EffectState, InvocationId, OutStat, PassKind, SkillFlags, SkillId,
        Stage,
    };

    /// A state whose player has an effect per skill id in `ids`, each a skill of type
    /// `HasReservation` that setup recorded no reservation inputs for.
    fn state_with_effects(ids: &[&str]) -> State {
        let budget = &mut RequestBudget::default();
        let mut state = new_state(&DATA, budget).unwrap();
        let has_reservation = Tables::new(&DATA)
            .constant("SkillType", "HasReservation")
            .unwrap();
        for (index, id) in ids.iter().enumerate() {
            let skill_id = SkillId::new(id).unwrap();
            let mod_list = state.add_skill(ActorRef::Player, skill_id, budget).unwrap();
            let skill = ActiveSkill {
                id: (*id).into(),
                types: [SkillTypeId::from_pob(has_reservation).unwrap()].into(),
                flags: SkillFlags::default(),
                supports: Box::new([]),
                weapon_flags: [ModFlags::empty(); 2],
                mod_flags: ModFlags::empty(),
                keyword_flags: KeywordFlags::empty(),
                disabled: None,
                mod_list,
                buffs: Box::new([]),
            };
            let effect = EffectState {
                effect: index,
                level: 1.0,
                quality: 0.0,
                stat_set: 1.0,
                supports: Box::new([]),
                skill,
            };
            state.push_effect(effect, budget).unwrap();
        }
        state
    }

    /// Runs the pool stage on `state` within `budget`.
    fn run_pools(state: &mut State, budget: &mut RequestBudget) -> Result<(), CalcError> {
        let stage = Pools::new(&DATA);
        let invocation = InvocationId {
            stage: stage.id(),
            actor: ActorRef::Player,
            skill: None,
            hand: None,
            pass: PassKind::Main,
            occurrence: NonZeroU32::MIN,
        };
        let mut ctx = StageCtx::new(state, budget, &stage, &invocation);
        stage.run(&mut ctx, &invocation)
    }

    #[test]
    fn reserving_skill_without_recorded_inputs_is_reported() {
        let mut state = state_with_effects(&["BerserkPlayer"]);
        run_pools(&mut state, &mut RequestBudget::default()).unwrap();
        let mechanics: Vec<_> = state
            .diagnostics()
            .iter()
            .map(|diagnostic| &diagnostic.kind)
            .collect();
        let expected = DiagnosticKind::Unsupported {
            mechanic: "defence.skill_reservation",
        };
        assert_eq!(mechanics, [&expected]);
    }

    #[test]
    fn skill_scan_over_the_budget_writes_no_pool() {
        let mut state = state_with_effects(&["BerserkPlayer", "AttritionPlayer"]);
        let limits = BudgetLimits::default().with(Counter::Iterations, 1);
        let result = run_pools(&mut state, &mut RequestBudget::new(limits));
        assert!(
            matches!(result, Err(CalcError::BudgetExceeded(_))),
            "{result:?}"
        );
        let life = state.stats(ActorRef::Player).unwrap().get(OutStat::Life);
        assert_eq!(life, None);
    }
}
