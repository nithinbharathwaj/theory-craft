// Behaviour reference: CalcDefence.lua calcs.buildDefenceEstimations § chance to not be hit,
// enemy damage input (lines 2201-2357); CalcPerform.lua calcs.perform § exposure
// (lines 3705-3738) @ 868135ae

use std::collections::BTreeMap;
use std::slice;

use tc_core::calc::damage::{DamageType, DamageTypeMap};
use tc_core::calc::pob_math::lua;
use tc_core::model::{KeywordFlags, ModFlags, ModKind, ModName};
use tc_data::GameData;
use tc_moddb::QueryCfg;

use super::db::{Db, Enemy};
use super::unmodelled;
use crate::{
    CalcError, DiagnosticKind, InvocationId, OutFamily, OutStat, Stage, StageCtx, StageId,
};

const ID: StageId = StageId::new("defence.damage_taken");

const READS: [&str; 4] = [
    "enemyCritChance",
    "EnemyCritChance",
    "EnemyUnluckyCrit",
    "EnemyPhysicalOverwhelm",
];

const EXPOSURES: [&str; 3] = ["FireExposure", "ColdExposure", "LightningExposure"];

#[derive(Clone, Copy, Debug)]
struct TypeStats {
    pen: OutStat,
    mult: OutStat,
    overwhelm: OutStat,
    enemy: OutStat,
}

const fn type_stats(kind: DamageType) -> TypeStats {
    match kind {
        DamageType::Physical => TypeStats {
            pen: OutStat::PhysicalEnemyPen,
            mult: OutStat::PhysicalEnemyDamageMult,
            overwhelm: OutStat::PhysicalEnemyOverwhelm,
            enemy: OutStat::PhysicalEnemyDamage,
        },
        DamageType::Lightning => TypeStats {
            pen: OutStat::LightningEnemyPen,
            mult: OutStat::LightningEnemyDamageMult,
            overwhelm: OutStat::LightningEnemyOverwhelm,
            enemy: OutStat::LightningEnemyDamage,
        },
        DamageType::Cold => TypeStats {
            pen: OutStat::ColdEnemyPen,
            mult: OutStat::ColdEnemyDamageMult,
            overwhelm: OutStat::ColdEnemyOverwhelm,
            enemy: OutStat::ColdEnemyDamage,
        },
        DamageType::Fire => TypeStats {
            pen: OutStat::FireEnemyPen,
            mult: OutStat::FireEnemyDamageMult,
            overwhelm: OutStat::FireEnemyOverwhelm,
            enemy: OutStat::FireEnemyDamage,
        },
        DamageType::Chaos => TypeStats {
            pen: OutStat::ChaosEnemyPen,
            mult: OutStat::ChaosEnemyDamageMult,
            overwhelm: OutStat::ChaosEnemyOverwhelm,
            enemy: OutStat::ChaosEnemyDamage,
        },
    }
}

#[derive(Debug)]
struct TypeNames {
    damage_key: Box<str>,
    pen_key: Box<str>,
    overwhelm_key: Box<str>,
    damage: Box<[ModName]>,
    converted: Box<[ModName]>,
    added: [ModName; 2],
    skill_conversion: ModName,
    conversion: ModName,
    gain: [ModName; 2],
}

impl TypeNames {
    fn new(kind: DamageType) -> Self {
        let name = kind.name();
        let elemental = || {
            kind.is_elemental()
                .then(|| ModName::from_pob("ElementalDamage"))
        };
        let damage = [
            ModName::from_pob("Damage"),
            ModName::from_pob(&format!("{name}Damage")),
        ];
        Self {
            damage_key: format!("enemy{name}Damage").into(),
            pen_key: format!("enemy{name}Pen").into(),
            overwhelm_key: format!("enemy{name}enemyOverwhelm").into(),
            damage: damage.iter().cloned().chain(elemental()).collect(),
            converted: (damage.into_iter())
                .chain([ModName::from_pob("PhysicalDamage")])
                .chain(elemental())
                .collect(),
            added: [
                ModName::from_pob(&format!("{name}Min")),
                ModName::from_pob(&format!("{name}Max")),
            ],
            skill_conversion: ModName::from_pob(&format!("PhysicalDamageSkillConvertTo{name}")),
            conversion: ModName::from_pob(&format!("PhysicalDamageConvertTo{name}")),
            gain: [
                ModName::from_pob(&format!("PhysicalDamageGainAs{name}")),
                ModName::from_pob(&format!("DamageGainAs{name}")),
            ],
        }
    }
}

/// The damage taken stage of one calculation.
#[derive(Debug)]
pub struct DamageTaken<'d> {
    placeholders: &'d BTreeMap<Box<str>, f64>,
    names: DamageTypeMap<TypeNames>,
}

impl<'d> DamageTaken<'d> {
    /// The stage, reading the enemy's configured damage from the game data's config defaults.
    #[must_use]
    pub fn new(data: &'d GameData) -> Self {
        Self {
            placeholders: &data.config_defaults().placeholders,
            names: DamageTypeMap::from_fn(TypeNames::new),
        }
    }
}

impl Stage for DamageTaken<'_> {
    fn id(&self) -> StageId {
        ID
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[OutFamily::DamageTaken]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError> {
        ctx.charge_iter(DamageType::ALL.len().saturating_mul(DamageType::ALL.len()))?;
        let db = Db::of(ctx, invocation)?;
        unmodelled::report_reads(ctx, db, &READS)?;
        let enemy = Enemy::of(ctx, db)?;
        report_exposure(ctx, enemy)?;
        let evade = not_hit_chances(ctx, db)?;
        self.enemy_damage(ctx, db, enemy, evade)
    }
}

fn report_exposure(ctx: &mut StageCtx<'_>, enemy: Enemy) -> Result<(), CalcError> {
    for name in EXPOSURES {
        if enemy.has_mod(ctx, ModKind::Base, name)? {
            let mechanic = "perform.exposure";
            return ctx.diagnose(DiagnosticKind::Unsupported { mechanic });
        }
    }
    Ok(())
}

fn not_hit_chances(ctx: &mut StageCtx<'_>, db: Db) -> Result<f64, CalcError> {
    let value = |stat| db.written(ctx, stat);
    let [melee, projectile, spell, spell_projectile] = [
        OutStat::MeleeEvadeChance,
        OutStat::ProjectileEvadeChance,
        OutStat::SpellEvadeChance,
        OutStat::SpellProjectileEvadeChance,
    ]
    .map(value);
    let (melee, projectile, spell, spell_projectile) =
        (melee?, projectile?, spell?, spell_projectile?);
    let attack_dodge = value(OutStat::EffectiveAttackDodgeChance)?;
    let spell_dodge = value(OutStat::EffectiveSpellDodgeChance)?;
    let avoid_all = value(OutStat::AvoidAllDamageFromHitsChance)?;
    let specific = ctx
        .state()
        .stats(db.actor)?
        .flag(OutStat::SpecificTypeAvoidance);
    let avoid_projectiles = if specific == Some(true) {
        0.0
    } else {
        value(OutStat::AvoidProjectilesChance)?
    };
    let not_hit = |chances: &[f64]| {
        let hit = chances
            .iter()
            .fold(1.0, |hit, chance| hit * (1.0 - chance / 100.0));
        100.0 - hit * 100.0
    };
    let chances = [
        not_hit(&[melee, attack_dodge, avoid_all]),
        not_hit(&[projectile, attack_dodge, avoid_all, avoid_projectiles]),
        not_hit(&[spell, spell_dodge, avoid_all]),
        not_hit(&[spell_projectile, spell_dodge, avoid_all, avoid_projectiles]),
    ];
    let [
        melee_not_hit,
        projectile_not_hit,
        spell_not_hit,
        spell_projectile_not_hit,
    ] = chances;
    let average =
        (melee_not_hit + projectile_not_hit + spell_not_hit + spell_projectile_not_hit) / 4.0;
    let average_evade = (melee + projectile + spell_not_hit + spell_projectile_not_hit) / 4.0;
    let written = [
        (OutStat::MeleeNotHitChance, melee_not_hit),
        (OutStat::ProjectileNotHitChance, projectile_not_hit),
        (OutStat::SpellNotHitChance, spell_not_hit),
        (
            OutStat::SpellProjectileNotHitChance,
            spell_projectile_not_hit,
        ),
        (OutStat::UntypedNotHitChance, not_hit(&[avoid_all])),
        (OutStat::AverageNotHitChance, average),
        (OutStat::AverageEvadeChance, average_evade),
        (OutStat::ConfiguredNotHitChance, average),
        (OutStat::ConfiguredEvadeChance, average_evade),
    ];
    for (stat, value) in written {
        ctx.set_stat(db.actor, stat, value)?;
    }
    Ok(average_evade)
}

fn every_keyword() -> QueryCfg {
    let low_bits = (1_u64 << 53) - 1;
    let unmatchable = KeywordFlags::MATCH_ALL.bits() | (1 << 31);
    let mut cfg = QueryCfg::default();
    cfg.keyword_flags = Some(KeywordFlags::from_bits_retain(low_bits & !unmatchable));
    cfg
}

struct Conversion {
    skill: DamageTypeMap<f64>,
    other: DamageTypeMap<f64>,
    total: f64,
}

impl DamageTaken<'_> {
    fn placeholder(&self, key: &str) -> f64 {
        self.placeholders.get(key).copied().unwrap_or(0.0)
    }

    fn crit_effect(
        &self,
        ctx: &mut StageCtx<'_>,
        db: Db,
        enemy: Enemy,
        evade: f64,
    ) -> Result<f64, CalcError> {
        let mut chance = if enemy.flag(ctx, "NeverCrit")? {
            0.0
        } else if enemy.flag(ctx, "AlwaysCrit")? {
            100.0
        } else {
            let base = match db.override_number(ctx, "enemyCritChance")? {
                Some(base) => base,
                None => self.placeholder("enemyCritChance"),
            };
            let increased = db.sum(ctx, ModKind::Inc, "EnemyCritChance")?;
            let enemy_increased = enemy_sum(ctx, enemy, ModKind::Inc, "CritChance")?;
            let scale = 1.0 + increased / 100.0 + enemy_increased / 100.0;
            lua::max(lua::min(base * scale * (1.0 - evade / 100.0), 100.0), 0.0)
        };
        if db.flag(ctx, "EnemyUnluckyCrit")? {
            chance = chance / 100.0 * chance;
        }
        ctx.set_stat(db.actor, OutStat::EnemyCritChance, chance)?;
        let base = self.placeholder("enemyCritDamage") + enemy.sum(ctx, "CritMultiplier")?;
        let bonus = lua::max(base * enemy_crit_bonus(ctx, enemy)?, 0.0);
        let reduction = db.written(ctx, OutStat::CritExtraDamageReduction)?;
        let effect = 1.0 + chance / 100.0 * (bonus / 100.0) * (1.0 - reduction / 100.0);
        ctx.set_stat(db.actor, OutStat::EnemyCritEffect, effect)?;
        Ok(effect)
    }

    fn enemy_damage(
        &self,
        ctx: &mut StageCtx<'_>,
        db: Db,
        enemy: Enemy,
        evade: f64,
    ) -> Result<(), CalcError> {
        let effect = self.crit_effect(ctx, db, enemy, evade)?;
        let cfg = every_keyword();
        let enemy_overwhelm = enemy.sum(ctx, "PhysicalOverwhelm")?;
        let player_overwhelm = db.sum(ctx, ModKind::Base, "EnemyPhysicalOverwhelm")?;
        let mut converted: DamageTypeMap<Option<f64>> = DamageTypeMap::default();
        let mut damage_in = 0.0;
        let mut total = 0.0;
        for (kind, names) in self.names.iter() {
            let stats = type_stats(kind);
            let mult = enemy.factor(ctx, &names.damage)?;
            let [min, max] = &names.added;
            let min = enemy.sum_cfg(ctx, ModKind::Base, &cfg, slice::from_ref(min))?;
            let max = enemy.sum_cfg(ctx, ModKind::Base, &cfg, slice::from_ref(max))?;
            let damage = self.placeholder(&names.damage_key) + (min + max) / 2.0;
            let mut converted_total = 0.0;
            if kind == DamageType::Physical {
                let conversion = self.conversion(ctx, enemy, &cfg)?;
                converted_total = conversion.total;
                for (to, names) in self.names.iter() {
                    let gain = enemy.sum_cfg(ctx, ModKind::Base, &cfg, &names.gain)?;
                    let share = (gain + conversion.skill[to] + conversion.other[to]) / 100.0;
                    if share > 0.0 {
                        converted[to] = Some(damage * share);
                    }
                }
            }
            let overwhelm =
                self.placeholder(&names.overwhelm_key) + enemy_overwhelm + player_overwhelm;
            ctx.set_stat(db.actor, stats.pen, self.placeholder(&names.pen_key))?;
            ctx.set_stat(db.actor, stats.mult, mult)?;
            ctx.set_stat(db.actor, stats.overwhelm, overwhelm)?;
            damage_in += damage;
            let mut value = damage * (1.0 - converted_total / 100.0) * mult * effect;
            if let Some(from_physical) = converted[kind] {
                value += from_physical * enemy.factor(ctx, &names.converted)? * effect;
            }
            ctx.set_stat(db.actor, stats.enemy, value)?;
            total += value;
        }
        ctx.set_stat(db.actor, OutStat::TotalEnemyDamageIn, damage_in)?;
        ctx.set_stat(db.actor, OutStat::TotalEnemyDamage, total)
    }

    fn conversion(
        &self,
        ctx: &mut StageCtx<'_>,
        enemy: Enemy,
        cfg: &QueryCfg,
    ) -> Result<Conversion, CalcError> {
        let (mut skill, mut other) = (DamageTypeMap::default(), DamageTypeMap::default());
        let (mut skill_total, mut other_total) = (0.0, 0.0);
        for (to, names) in self.names.iter() {
            let base = ModKind::Base;
            skill[to] = enemy.sum_cfg(ctx, base, cfg, slice::from_ref(&names.skill_conversion))?;
            other[to] = enemy.sum_cfg(ctx, base, cfg, slice::from_ref(&names.conversion))?;
            skill_total += skill[to];
            other_total += other[to];
        }
        if skill_total > 100.0 {
            let mult = 100.0 / skill_total;
            skill_total *= mult;
            other_total = 0.0;
            skill = skill.map(|_, share| share * mult);
            other = DamageTypeMap::default();
        } else if other_total + skill_total > 100.0 {
            let mult = (100.0 - skill_total) / other_total;
            other_total *= mult;
            other = other.map(|_, share| share * mult);
        }
        Ok(Conversion {
            skill,
            other,
            total: other_total + skill_total,
        })
    }
}

fn enemy_sum(
    ctx: &mut StageCtx<'_>,
    enemy: Enemy,
    kind: ModKind,
    name: &str,
) -> Result<f64, CalcError> {
    let names = [ModName::from_pob(name)];
    enemy.sum_cfg(ctx, kind, &QueryCfg::default(), &names)
}

fn enemy_crit_bonus(ctx: &mut StageCtx<'_>, enemy: Enemy) -> Result<f64, CalcError> {
    let mut cfg = QueryCfg::default();
    cfg.flags = ModFlags::HIT;
    let names = [ModName::from_pob("CritMultiplier")];
    let increased = enemy.sum_cfg(ctx, ModKind::Inc, &cfg, &names)?;
    Ok(1.0 + increased / 100.0)
}
