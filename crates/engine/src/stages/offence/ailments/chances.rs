//! The chance each ailment is inflicted in one pass, `offence.ailment_chances`.

// Behaviour reference: Modules/CalcOffence.lua calcs.offence § legacy ailments (line 5338), flat
// chance ailments (lines 5883-5901), scaling threshold ailment chance (lines 5966-6002), user damage type config
// (lines 6011-6017) @ 868135ae

use tc_core::calc::ailment::{ChanceMods, DamagingAilment, InflictChance};
use tc_core::calc::pob_math::lua;
use tc_core::model::{ModKind, ModName, VarId};
use tc_data::GameData;

use super::source::AilmentSource;
use super::stats::stats;
use super::{CRITICAL_STRIKE, default_types, one};
use crate::stages::offence::mods::{Mods, lua_number};
use crate::stages::offence::speed::enemy_of;
use crate::stages::setup::tables::Tables;
use crate::{
    CalcError, CfgSel, HandStat, InputValue, InvocationId, OffenceAt, OutFamily, OutStat, Stage,
    StageCtx, StageId,
};

const ID: StageId = StageId::new("offence.ailment_chances");

/// PoB's `ailmentMode` config: what the base damage of an ailment is inflicted from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum AilmentMode {
    /// `AVERAGE`, the default: non-crits and crits.
    #[default]
    Average,
    /// `CRIT`: crits only, so no non-crit inflicts an ailment.
    Crit,
}

impl AilmentMode {
    /// The mode of the config input: crits only when it is `CRIT`.
    #[must_use]
    pub fn from_input(input: Option<InputValue<'_>>) -> Self {
        if input.and_then(InputValue::text) == Some("CRIT") {
            Self::Crit
        } else {
            Self::Average
        }
    }
}

/// The names of a chance that does not scale with damage: bleed's and poison's.
#[derive(Debug)]
struct FlatNames {
    ailment: DamagingAilment,
    cannot: [ModName; 1],
    chance: [ModName; 2],
    enemy: [ModName; 1],
    chance_override: [ModName; 1],
    inflict: Box<str>,
}

impl FlatNames {
    fn new(ailment: DamagingAilment) -> Self {
        Self {
            ailment,
            cannot: one(&format!("Cannot{ailment}")),
            chance: [
                ModName::from_pob(&format!("{ailment}Chance")),
                ModName::from_pob("AilmentChance"),
            ],
            enemy: one(&format!("Self{ailment}Chance")),
            chance_override: one(&format!("{ailment}Chance")),
            inflict: format!("inflict{ailment}").into(),
        }
    }
}

/// The names of ignite's chance, which scales with damage against the enemy's threshold.
#[derive(Debug)]
struct IgniteNames {
    chance: [ModName; 2],
    enemy: [ModName; 1],
    cannot: [ModName; 1],
    never_crit: [ModName; 1],
}

/// The ailment chance stage of one calculation.
#[derive(Debug)]
pub struct AilmentChances {
    mode: AilmentMode,
    multiplier: f64,
    flammability: f64,
    flat: [FlatNames; 2],
    ignite: IgniteNames,
    source: AilmentSource,
}

impl AilmentChances {
    /// The stage in `mode`, reading the game constants of `data`.
    ///
    /// # Errors
    ///
    /// [`CalcError::MissingData`] when the data lacks ignite's chance multiplier, flammability
    /// duration or default damage types.
    pub fn new(data: &GameData, mode: AilmentMode) -> Result<Self, CalcError> {
        let tables = Tables::new(data);
        let game = |key| tables.constant("gameConstants", key);
        let ignite = DamagingAilment::Ignite;
        let (scales_from, _) = default_types(tables, ignite)?;
        Ok(Self {
            mode,
            multiplier: game("IgniteChanceMultiplier")?,
            flammability: game("BaseFlammabilityDuration")?,
            flat: [DamagingAilment::Bleed, DamagingAilment::Poison].map(FlatNames::new),
            ignite: IgniteNames {
                chance: [
                    ModName::from_pob("EnemyIgniteChance"),
                    ModName::from_pob("AilmentChance"),
                ],
                enemy: one("SelfIgniteChance"),
                cannot: one("CannotIgnite"),
                never_crit: one("NeverCrit"),
            },
            source: AilmentSource::new(ignite.name(), scales_from),
        })
    }
}

impl Stage for AilmentChances {
    fn id(&self) -> StageId {
        ID
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[OutFamily::Offence, OutFamily::HandOffence]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError> {
        let at = OffenceAt::of(invocation)?;
        ctx.set_pass_stat(&at, HandStat::ChaosPoisonChance, 0.0)?;
        let hit = ctx.skill_calc(&at.skill)?.flags.contains("hit");
        for names in &self.flat {
            self.flat_chance(ctx, &at, hit, names)?;
        }
        self.ignite_chance(ctx, &at, hit)?;
        if self.mode == AilmentMode::Crit {
            for ailment in DamagingAilment::ALL {
                ctx.set_pass_stat(&at, stats(ailment).on_hit, 0.0)?;
            }
        }
        Ok(())
    }
}

impl AilmentChances {
    /// Bleed's or poison's chances. Each is queried with the pass cfg's `CriticalStrike` set
    /// for it, which stays set: PoB's copy of the cfg shares its conditions.
    fn flat_chance(
        &self,
        ctx: &mut StageCtx<'_>,
        at: &OffenceAt,
        hit: bool,
        names: &FlatNames,
    ) -> Result<(), CalcError> {
        let mods = Mods::skill(ctx, &at.skill)?;
        let enemy = Mods::actor(ctx, enemy_of(ctx, at.actor)?)?;
        let stats = stats(names.ailment);
        if !hit || mods.flag(ctx, at.cfg(), &names.cannot)? {
            ctx.set_pass_stat(at, stats.on_hit, 0.0)?;
            ctx.set_pass_stat(at, stats.on_crit, 0.0)?;
            return ctx.set_skill_flag(&at.skill, &names.inflict, false);
        }
        for (crit, stat) in [(false, stats.on_hit), (true, stats.on_crit)] {
            let var = VarId::from_pob(CRITICAL_STRIKE);
            ctx.set_cfg_condition(&at.skill, at.hand, var, crit)?;
            let cfg = at.cfg();
            let base = mods.sum(ctx, ModKind::Base, cfg, &names.chance)?
                + enemy.sum(ctx, ModKind::Base, CfgSel::Nil, &names.enemy)?;
            let increased = mods.sum(ctx, ModKind::Inc, cfg, &names.chance)?;
            let more = mods.more(ctx, cfg, &names.chance)?;
            let chance = match mods.override_value(ctx, cfg, &names.chance_override)? {
                Some(value) => lua_number(&value).ok_or(not_a_number("chance override"))?,
                None => base * (1.0 + increased / 100.0) * more,
            };
            ctx.set_pass_stat(at, stat, lua::min(100.0, chance))?;
        }
        ctx.set_skill_flag(&at.skill, &names.inflict, true)
    }

    /// Ignite's chances: the flammability of the hit's fire damage against the enemy's threshold,
    /// plus that of the other hits within the flammability duration.
    fn ignite_chance(
        &self,
        ctx: &mut StageCtx<'_>,
        at: &OffenceAt,
        hit: bool,
    ) -> Result<(), CalcError> {
        let mods = Mods::skill(ctx, &at.skill)?;
        let enemy = Mods::actor(ctx, enemy_of(ctx, at.actor)?)?;
        let names = &self.ignite;
        let source = self.source.range(ctx, at)?;
        let damage = source.halfway();
        let cfg = at.cfg();
        let chance_mods = ChanceMods {
            base: mods.sum(ctx, ModKind::Base, cfg, &names.chance)?
                + enemy.sum(ctx, ModKind::Base, CfgSel::Nil, &names.enemy)?,
            increased: mods.sum(ctx, ModKind::Inc, cfg, &names.chance)?
                + enemy.sum(ctx, ModKind::Inc, CfgSel::Nil, &names.enemy)?,
            more: mods.more(ctx, cfg, &names.chance)?
                * enemy.more(ctx, CfgSel::Nil, &names.enemy)?,
        };
        let threshold = ctx
            .state()
            .stats(at.actor)?
            .get(OutStat::EnemyAilmentThreshold);
        let threshold = threshold.ok_or(not_a_number("EnemyAilmentThreshold"))?;
        let scaled = |damage| chance_mods.threshold_chance(damage, threshold, self.multiplier);
        let raw = InflictChance {
            on_hit: scaled(damage.hit),
            on_crit: scaled(damage.crit),
        };
        let crit_chance = required(ctx, at, HandStat::CritChance)?;
        let hit_rate = hits_per_second(ctx, at)?;
        let flammable = raw.with_flammability(crit_chance, hit_rate, self.flammability);
        let chance = if hit && !mods.flag(ctx, cfg, &names.cannot)? {
            flammable.capped()
        } else {
            InflictChance::default()
        };
        let stats = stats(DamagingAilment::Ignite);
        ctx.set_pass_stat(at, stats.on_hit, chance.on_hit)?;
        ctx.set_pass_stat(at, stats.on_crit, chance.on_crit)?;
        let on_crit = if mods.flag(ctx, cfg, &names.never_crit)? {
            0.0
        } else {
            chance.on_crit
        };
        if chance.on_hit + on_crit > 0.0 {
            ctx.set_skill_flag(&at.skill, "inflictIgnite", true)?;
        }
        Ok(())
    }
}

/// A number of the pass output PoB does arithmetic on.
fn required(ctx: &StageCtx<'_>, at: &OffenceAt, stat: HandStat) -> Result<f64, CalcError> {
    ctx.pass_stat(at, stat)?
        .ok_or(not_a_number(stat.pob_name()))
}

/// The hits per second that land: hit chance times the hit rate, or the attack or cast rate,
/// times the DPS multiplier.
fn hits_per_second(ctx: &StageCtx<'_>, at: &OffenceAt) -> Result<f64, CalcError> {
    let stats = ctx.state().stats(at.actor)?;
    let speed = stats.get(OutStat::HitSpeed).or(stats.get(OutStat::Speed));
    let speed = speed.ok_or(not_a_number("Speed"))?;
    let hit_chance = required(ctx, at, HandStat::HitChance)?;
    Ok(hit_chance / 100.0 * speed * required(ctx, at, HandStat::DpsMultiplier)?)
}

/// The Lua error PoB raises doing arithmetic on `stat` when it is not a number.
const fn not_a_number(stat: &'static str) -> CalcError {
    CalcError::NotANumber { stage: ID, stat }
}
