//! The hit avoidance stage, `defence.hit_avoidance`: the chances to evade and deflect the
//! enemy's hits, spell suppression and dodge (design note 0028).

// Behaviour reference: CalcDefence.lua calcs.defence § Primary defences, the evade and deflect
// chances (lines 1487-1578), § Dodge (lines 1580-1629) @ 868135ae

use tc_core::calc::avoidance::{deflect_chance, monster_hit_chance, with_luck};
use tc_core::calc::pob_math::{helpers, lua};
use tc_core::model::{ActorLink, ModKind, ModName};
use tc_data::GameData;

use super::db::Db;
use super::unmodelled;
use crate::stages::setup::new_mod::NewMod;
use crate::stages::setup::tables::Tables;
use crate::{CalcError, InvocationId, OutFamily, OutStat, Stage, StageCtx, StageId};

const ID: StageId = StageId::new("defence.hit_avoidance");

const EVADES: [(OutStat, OutStat, &[&str]); 4] = [
    (
        OutStat::MeleeEvadeChance,
        OutStat::MeleeEvasion,
        &["EvadeChance", "MeleeEvadeChance"],
    ),
    (
        OutStat::ProjectileEvadeChance,
        OutStat::ProjectileEvasion,
        &["EvadeChance", "ProjectileEvadeChance"],
    ),
    (
        OutStat::SpellEvadeChance,
        OutStat::SpellEvasion,
        &["EvadeChance", "SpellEvadeChance"],
    ),
    (
        OutStat::SpellProjectileEvadeChance,
        OutStat::SpellProjectileEvasion,
        &[
            "EvadeChance",
            "ProjectileEvadeChance",
            "SpellProjectileEvadeChance",
        ],
    ),
];

const READS: [&str; 24] = [
    "EnemyAccuracyDistancePenalty",
    "CannotEvade",
    "AlwaysEvade",
    "EvadeChance",
    "EvadeChanceMax",
    "MeleeEvadeChance",
    "ProjectileEvadeChance",
    "SpellEvadeChance",
    "SpellProjectileEvadeChance",
    "UnluckyEvade",
    "DeflectionRating",
    "EvasionGainAsDeflection",
    "ArmourGainAsDeflection",
    "DeflectIsLucky",
    "DeflectEffect",
    "SpellSuppressionChance",
    "ConvertSpellSuppressionToSpellDodge",
    "SpellSuppressionEffect",
    "SpellSuppressionChanceIsLucky",
    "SpellSuppressionChanceIsUnlucky",
    "AttackDodgeChance",
    "SpellDodgeChance",
    "SpellDodgeChanceMax",
    "DodgeChanceIsUnlucky",
];

/// The hit avoidance stage of one calculation.
#[derive(Debug)]
pub struct HitAvoidance<'d> {
    tables: Tables<'d>,
    evade_names: [Box<[ModName]>; 4],
}

impl<'d> HitAvoidance<'d> {
    /// The stage, reading the game data's tables.
    #[must_use]
    pub fn new(data: &'d GameData) -> Self {
        Self {
            tables: Tables::new(data),
            evade_names: EVADES
                .map(|(.., names)| names.iter().map(|n| ModName::from_pob(n)).collect()),
        }
    }
}

impl Stage for HitAvoidance<'_> {
    fn id(&self) -> StageId {
        ID
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[OutFamily::HitAvoidance]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError> {
        ctx.charge_iter(EVADES.len())?;
        let db = Db::of(ctx, invocation)?;
        unmodelled::report_reads(ctx, db, &READS)?;
        let enemy = Enemy(db.linked(ctx, ActorLink::Enemy)?);
        let accuracy = enemy_accuracy(ctx, db, enemy)?;
        self.evade(ctx, db, enemy, accuracy)?;
        self.deflect(ctx, db, accuracy)?;
        let effective = db.condition(ctx, "Effective")?;
        self.suppression(ctx, db, enemy, effective)?;
        self.dodge(ctx, db, enemy, effective)
    }
}

#[derive(Clone, Copy)]
struct Enemy(Option<Db>);

impl Enemy {
    fn flag(self, ctx: &mut StageCtx<'_>, name: &str) -> Result<bool, CalcError> {
        self.0.map_or(Ok(false), |enemy| enemy.flag(ctx, name))
    }

    fn sum(self, ctx: &mut StageCtx<'_>, name: &str) -> Result<f64, CalcError> {
        self.0
            .map_or(Ok(0.0), |enemy| enemy.sum(ctx, ModKind::Base, name))
    }
}

fn enemy_accuracy(ctx: &mut StageCtx<'_>, db: Db, enemy: Enemy) -> Result<f64, CalcError> {
    let accuracy = match enemy.0 {
        Some(enemy) => helpers::round(enemy.val(ctx, "Accuracy")?),
        None => 0.0,
    };
    if !db.flag(ctx, "EnemyAccuracyDistancePenalty")? {
        return Ok(accuracy);
    }
    let distance = db.sum(ctx, ModKind::Base, "Multiplier:enemyDistance")?;
    let distance = lua::max(lua::min(distance, 120.0), 20.0);
    let penalty = 1.0 - ((distance - 20.0) / 100.0) * (1.0 - 0.1);
    Ok(lua::floor(accuracy * penalty))
}

fn written(ctx: &StageCtx<'_>, db: Db, stat: OutStat) -> Result<f64, CalcError> {
    let value = ctx.state().stats(db.actor)?.get(stat);
    value.ok_or(CalcError::NotANumber {
        stage: ID,
        stat: stat.pob_name(),
    })
}

impl HitAvoidance<'_> {
    #[expect(clippy::float_cmp, reason = "PoB compares the evade chances exactly")]
    fn evade(
        &self,
        ctx: &mut StageCtx<'_>,
        db: Db,
        enemy: Enemy,
        accuracy: f64,
    ) -> Result<(), CalcError> {
        let fixed = if db.flag(ctx, "CannotEvade")? || enemy.flag(ctx, "CannotBeEvaded")? {
            Some(0.0)
        } else if db.flag(ctx, "AlwaysEvade")? {
            Some(100.0)
        } else {
            None
        };
        if let Some(chance) = fixed {
            ctx.set_stat(db.actor, OutStat::EvadeChance, chance)?;
            for (stat, ..) in EVADES {
                ctx.set_stat(db.actor, stat, chance)?;
            }
            return Ok(());
        }
        let added = db.sum(ctx, ModKind::Base, "EvadeChance")?;
        let hit = match enemy.0 {
            Some(enemy) => enemy.scaler(ctx, "HitChance")?.factor(),
            None => 1.0,
        };
        let cap = self.tables.constant("misc", "EvadeChanceCap")?;
        let max = db.max(ctx, "EvadeChanceMax")?.unwrap_or(cap);
        let chance = |evasion: f64| 100.0 - (monster_hit_chance(evasion, accuracy) - added) * hit;
        let mut general = chance(written(ctx, db, OutStat::Evasion)?);
        let mut chances = [0.0; 4];
        for (((_, rating, _), names), value) in
            EVADES.iter().zip(&self.evade_names).zip(&mut chances)
        {
            let factor = db.scaler_names(ctx, names)?.factor();
            let raw = chance(written(ctx, db, *rating)?) * factor;
            *value = lua::max(0.0, lua::min(max, raw));
        }
        let [melee, projectile, spell, spell_projectile] = chances;
        if melee != projectile && melee != spell && melee != spell_projectile {
            ctx.set_flag(db.actor, OutStat::SplitEvade, true)?;
        } else {
            general = melee;
            ctx.set_flag(db.actor, OutStat::NoSplitEvade, true)?;
        }
        let mut general = lua::min(general, max);
        if db.flag(ctx, "UnluckyEvade")? {
            general = general * general / 100.0;
            for value in &mut chances {
                *value = *value * *value / 100.0;
            }
        }
        ctx.set_stat(db.actor, OutStat::EvadeChance, general)?;
        for ((stat, ..), value) in EVADES.iter().zip(chances) {
            ctx.set_stat(db.actor, *stat, value)?;
        }
        Ok(())
    }

    fn deflect(&self, ctx: &mut StageCtx<'_>, db: Db, accuracy: f64) -> Result<(), CalcError> {
        let flat = db.sum(ctx, ModKind::Base, "DeflectionRating")?;
        let evasion = written(ctx, db, OutStat::Evasion)?;
        let from_evasion = evasion * db.sum(ctx, ModKind::Base, "EvasionGainAsDeflection")? / 100.0;
        let armour = written(ctx, db, OutStat::Armour)?;
        let from_armour = armour * db.sum(ctx, ModKind::Base, "ArmourGainAsDeflection")? / 100.0;
        let factor = db.scaler(ctx, "DeflectionRating")?.factor();
        let rating = flat + (from_evasion + from_armour) * factor;
        ctx.set_stat(db.actor, OutStat::DeflectionRating, rating)?;
        let cap = self.tables.constant("misc", "DeflectionChanceCap")?;
        let mut chance = deflect_chance(rating, accuracy, cap);
        if db.flag(ctx, "DeflectIsLucky")? {
            chance = with_luck(chance, 1);
        }
        ctx.set_stat(db.actor, OutStat::DeflectChance, chance)?;
        let base = self.tables.constant("misc", "DeflectEffect")?;
        let effect = base + db.sum(ctx, ModKind::Base, "DeflectEffect")?;
        ctx.set_stat(
            db.actor,
            OutStat::DeflectEffect,
            lua::min(lua::max(effect, 0.0), 100.0),
        )
    }

    fn suppression(
        &self,
        ctx: &mut StageCtx<'_>,
        db: Db,
        enemy: Enemy,
        effective: bool,
    ) -> Result<(), CalcError> {
        let added = db.sum(ctx, ModKind::Base, "SpellSuppressionChance")?;
        let total = db
            .override_number(ctx, "SpellSuppressionChance")?
            .unwrap_or(added);
        if db.flag(ctx, "ConvertSpellSuppressionToSpellDodge")? {
            let dodge = NewMod::new("SpellDodgeChance", ModKind::Base, added / 2.0);
            ctx.add_mod(db.actor, dodge.source("Acrobatics").build())?;
        }
        let cap = self.tables.constant("misc", "SuppressionChanceCap")?;
        let chance = lua::min(total, cap);
        ctx.set_stat(db.actor, OutStat::SpellSuppressionChance, chance)?;
        let base = self.tables.constant("misc", "SuppressionEffect")?;
        let effect = base + db.sum(ctx, ModKind::Base, "SpellSuppressionEffect")?;
        ctx.set_stat(
            db.actor,
            OutStat::SpellSuppressionEffect,
            lua::max(effect, 0.0),
        )?;
        let mut effective_chance = if enemy.flag(ctx, "CannotBeSuppressed")? {
            0.0
        } else {
            chance
        };
        if effective {
            let lucky = db.flag(ctx, "SpellSuppressionChanceIsLucky")?;
            let unlucky = db.flag(ctx, "SpellSuppressionChanceIsUnlucky")?;
            effective_chance = with_luck(effective_chance, i32::from(lucky) - i32::from(unlucky));
        }
        ctx.set_stat(
            db.actor,
            OutStat::EffectiveSpellSuppressionChance,
            effective_chance,
        )?;
        let over_cap = lua::max(0.0, total - cap);
        ctx.set_stat(db.actor, OutStat::SpellSuppressionChanceOverCap, over_cap)
    }

    fn dodge(
        &self,
        ctx: &mut StageCtx<'_>,
        db: Db,
        enemy: Enemy,
        effective: bool,
    ) -> Result<(), CalcError> {
        let attack_total = db.sum(ctx, ModKind::Base, "AttackDodgeChance")?;
        let spell_total = db.sum(ctx, ModKind::Base, "SpellDodgeChance")?;
        let attack_max = self.tables.constant("misc", "DodgeChanceCap")?;
        let spell_max = match db.override_number(ctx, "SpellDodgeChanceMax")? {
            Some(max) => max,
            None => db.sum(ctx, ModKind::Base, "SpellDodgeChanceMax")?,
        };
        let reduction = enemy.sum(ctx, "reduceEnemyDodge")?;
        let undodgeable = enemy.flag(ctx, "CannotBeDodged")?;
        let unlucky = effective && db.flag(ctx, "DodgeChanceIsUnlucky")?;
        let sides = [
            (
                attack_total,
                attack_max,
                [
                    OutStat::AttackDodgeChance,
                    OutStat::EffectiveAttackDodgeChance,
                    OutStat::AttackDodgeChanceOverCap,
                ],
            ),
            (
                spell_total,
                spell_max,
                [
                    OutStat::SpellDodgeChance,
                    OutStat::EffectiveSpellDodgeChance,
                    OutStat::SpellDodgeChanceOverCap,
                ],
            ),
        ];
        for (total, max, [chance, effective_chance, over_cap]) in sides {
            ctx.set_stat(db.actor, chance, lua::min(total, max))?;
            let mut value = if undodgeable {
                0.0
            } else {
                lua::min(lua::max(total - reduction, 0.0), max)
            };
            if unlucky {
                value = value / 100.0 * value;
            }
            ctx.set_stat(db.actor, effective_chance, value)?;
            ctx.set_stat(db.actor, over_cap, lua::max(0.0, total - max))?;
        }
        Ok(())
    }
}
