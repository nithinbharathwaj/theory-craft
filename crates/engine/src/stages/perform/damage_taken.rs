// Behaviour reference: CalcDefence.lua calcs.buildDefenceEstimations § chance to not be hit,
// enemy damage input, Damage Taken as, Damage taken multipliers (lines 2201-2493);
// CalcPerform.lua calcs.perform § exposure (lines 3705-3738) @ 868135ae

use std::collections::BTreeMap;
use std::slice;

use tc_core::calc::damage::{DamageType, DamageTypeMap};
use tc_core::calc::damage_shift::ShiftTable;
use tc_core::calc::pob_math::lua;
use tc_core::calc::scaler::Scaler;
use tc_core::model::{KeywordFlags, ModFlags, ModKind, ModName};
use tc_data::GameData;
use tc_moddb::QueryCfg;

use super::db::{Db, Enemy};
use super::unmodelled;
use crate::{
    CalcError, DiagnosticKind, InvocationId, OutFamily, OutStat, Stage, StageCtx, StageId,
};

const ID: StageId = StageId::new("defence.damage_taken");

const READS: [&str; 6] = [
    "enemyCritChance",
    "EnemyCritChance",
    "EnemyUnluckyCrit",
    "EnemyPhysicalOverwhelm",
    "AttackDamageTaken",
    "SpellDamageTaken",
];

const EXPOSURES: [&str; 3] = ["FireExposure", "ColdExposure", "LightningExposure"];

#[derive(Clone, Copy, Debug)]
struct TypeStats {
    pen: OutStat,
    mult: OutStat,
    overwhelm: OutStat,
    enemy: OutStat,
    taken: OutStat,
    attack: OutStat,
    spell: OutStat,
    reflect: OutStat,
    dot: OutStat,
    resist: OutStat,
    resist_over_time: Option<OutStat>,
    reduction: OutStat,
}

const fn type_stats(kind: DamageType) -> TypeStats {
    match kind {
        DamageType::Physical => TypeStats {
            pen: OutStat::PhysicalEnemyPen,
            mult: OutStat::PhysicalEnemyDamageMult,
            overwhelm: OutStat::PhysicalEnemyOverwhelm,
            enemy: OutStat::PhysicalEnemyDamage,
            taken: OutStat::PhysicalTakenDamage,
            attack: OutStat::PhysicalAttackTakenHitMult,
            spell: OutStat::PhysicalSpellTakenHitMult,
            reflect: OutStat::PhysicalTakenReflect,
            dot: OutStat::PhysicalTakenDotMult,
            resist: OutStat::PhysicalResist,
            resist_over_time: None,
            reduction: OutStat::BasePhysicalDamageReduction,
        },
        DamageType::Lightning => TypeStats {
            pen: OutStat::LightningEnemyPen,
            mult: OutStat::LightningEnemyDamageMult,
            overwhelm: OutStat::LightningEnemyOverwhelm,
            enemy: OutStat::LightningEnemyDamage,
            taken: OutStat::LightningTakenDamage,
            attack: OutStat::LightningAttackTakenHitMult,
            spell: OutStat::LightningSpellTakenHitMult,
            reflect: OutStat::LightningTakenReflect,
            dot: OutStat::LightningTakenDotMult,
            resist: OutStat::LightningResist,
            resist_over_time: Some(OutStat::LightningResistOverTime),
            reduction: OutStat::BaseLightningDamageReduction,
        },
        DamageType::Cold => TypeStats {
            pen: OutStat::ColdEnemyPen,
            mult: OutStat::ColdEnemyDamageMult,
            overwhelm: OutStat::ColdEnemyOverwhelm,
            enemy: OutStat::ColdEnemyDamage,
            taken: OutStat::ColdTakenDamage,
            attack: OutStat::ColdAttackTakenHitMult,
            spell: OutStat::ColdSpellTakenHitMult,
            reflect: OutStat::ColdTakenReflect,
            dot: OutStat::ColdTakenDotMult,
            resist: OutStat::ColdResist,
            resist_over_time: Some(OutStat::ColdResistOverTime),
            reduction: OutStat::BaseColdDamageReduction,
        },
        DamageType::Fire => TypeStats {
            pen: OutStat::FireEnemyPen,
            mult: OutStat::FireEnemyDamageMult,
            overwhelm: OutStat::FireEnemyOverwhelm,
            enemy: OutStat::FireEnemyDamage,
            taken: OutStat::FireTakenDamage,
            attack: OutStat::FireAttackTakenHitMult,
            spell: OutStat::FireSpellTakenHitMult,
            reflect: OutStat::FireTakenReflect,
            dot: OutStat::FireTakenDotMult,
            resist: OutStat::FireResist,
            resist_over_time: Some(OutStat::FireResistOverTime),
            reduction: OutStat::BaseFireDamageReduction,
        },
        DamageType::Chaos => TypeStats {
            pen: OutStat::ChaosEnemyPen,
            mult: OutStat::ChaosEnemyDamageMult,
            overwhelm: OutStat::ChaosEnemyOverwhelm,
            enemy: OutStat::ChaosEnemyDamage,
            taken: OutStat::ChaosTakenDamage,
            attack: OutStat::ChaosAttackTakenHitMult,
            spell: OutStat::ChaosSpellTakenHitMult,
            reflect: OutStat::ChaosTakenReflect,
            dot: OutStat::ChaosTakenDotMult,
            resist: OutStat::ChaosResist,
            resist_over_time: Some(OutStat::ChaosResistOverTime),
            reduction: OutStat::BaseChaosDamageReduction,
        },
    }
}

#[derive(Debug)]
struct TakenNames {
    names: [ModName; 2],
    elemental: Option<ModName>,
}

impl TakenNames {
    fn new(kind: DamageType, generic: &str) -> Self {
        let name = kind.name();
        Self {
            names: [
                ModName::from_pob(generic),
                ModName::from_pob(&format!("{name}{generic}")),
            ],
            elemental: (kind.is_elemental())
                .then(|| ModName::from_pob(&format!("Elemental{generic}"))),
        }
    }

    fn all(&self) -> impl Iterator<Item = &ModName> {
        self.names.iter().chain(&self.elemental)
    }
}

#[derive(Debug, Default)]
struct Shares {
    over_time: Box<[ModName]>,
    hits: Box<[ModName]>,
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
    shares: DamageTypeMap<Shares>,
    taken: TakenNames,
    when_hit: TakenNames,
    reflected: TakenNames,
    over_time: TakenNames,
    ignore_resist: ModName,
    ignore_reduction: ModName,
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
        let share = |to: DamageType| {
            if to == kind {
                return Shares::default();
            }
            let to = to.name();
            let group = |infix: &str| {
                let own = ModName::from_pob(&format!("{name}{infix}{to}"));
                let elemental = (kind.is_elemental())
                    .then(|| ModName::from_pob(&format!("Elemental{infix}{to}")));
                [own].into_iter().chain(elemental).collect()
            };
            Shares {
                over_time: group("DamageTakenAs"),
                hits: group("DamageFromHitsTakenAs"),
            }
        };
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
            shares: DamageTypeMap::from_fn(share),
            taken: TakenNames::new(kind, "DamageTaken"),
            when_hit: TakenNames::new(kind, "DamageTakenWhenHit"),
            reflected: TakenNames::new(kind, "ReflectedDamageTaken"),
            over_time: TakenNames::new(kind, "DamageTakenOverTime"),
            ignore_resist: ModName::from_pob(&format!("SelfIgnore{name}Resistance")),
            ignore_reduction: ModName::from_pob(&format!("SelfIgnoreBase{name}DamageReduction")),
        }
    }

    fn player_names(&self) -> impl Iterator<Item = &ModName> {
        let groups = [
            &self.taken,
            &self.when_hit,
            &self.reflected,
            &self.over_time,
        ];
        let shares = self.shares.iter();
        (shares.flat_map(|(_, shares)| shares.over_time.iter().chain(shares.hits.iter())))
            .chain(groups.into_iter().flat_map(TakenNames::all))
            .chain([&self.ignore_resist, &self.ignore_reduction])
    }
}

/// The damage taken stage of one calculation.
#[derive(Debug)]
pub struct DamageTaken<'d> {
    placeholders: &'d BTreeMap<Box<str>, f64>,
    names: DamageTypeMap<TypeNames>,
    attack_taken: ModName,
    spell_taken: ModName,
    reads: Box<[&'static str]>,
}

impl<'d> DamageTaken<'d> {
    /// The stage, reading the enemy's configured damage from the game data's config defaults.
    #[must_use]
    pub fn new(data: &'d GameData) -> Self {
        let names = DamageTypeMap::from_fn(TypeNames::new);
        let per_type = unmodelled::stat_names(names.iter().flat_map(|(_, n)| n.player_names()));
        Self {
            placeholders: &data.config_defaults().placeholders,
            attack_taken: ModName::from_pob("AttackDamageTaken"),
            spell_taken: ModName::from_pob("SpellDamageTaken"),
            reads: READS.into_iter().chain(per_type.iter().copied()).collect(),
            names,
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
        unmodelled::report_reads(ctx, db, &self.reads)?;
        let enemy = Enemy::of(ctx, db)?;
        report_exposure(ctx, enemy)?;
        let evade = not_hit_chances(ctx, db)?;
        let damage = self.enemy_damage(ctx, db, enemy, evade)?;
        self.taken_damage(ctx, db, &damage)?;
        self.multipliers(ctx, db)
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
    ) -> Result<DamageTypeMap<f64>, CalcError> {
        let effect = self.crit_effect(ctx, db, enemy, evade)?;
        let cfg = every_keyword();
        let enemy_overwhelm = enemy.sum(ctx, "PhysicalOverwhelm")?;
        let player_overwhelm = db.sum(ctx, ModKind::Base, "EnemyPhysicalOverwhelm")?;
        let mut converted: DamageTypeMap<Option<f64>> = DamageTypeMap::default();
        let mut damage_in = 0.0;
        let mut total = 0.0;
        let mut damages = DamageTypeMap::default();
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
            damages[kind] = value;
        }
        ctx.set_stat(db.actor, OutStat::TotalEnemyDamageIn, damage_in)?;
        ctx.set_stat(db.actor, OutStat::TotalEnemyDamage, total)?;
        Ok(damages)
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

    fn taken_damage(
        &self,
        ctx: &mut StageCtx<'_>,
        db: Db,
        damage: &DamageTypeMap<f64>,
    ) -> Result<(), CalcError> {
        let table = ShiftTable::try_new(|from, to| {
            let shares = &self.names[from].shares[to];
            let over_time = db.sum_names(ctx, ModKind::Base, &shares.over_time)?;
            Ok::<_, CalcError>(over_time + db.sum_names(ctx, ModKind::Base, &shares.hits)?)
        })?;
        let taken = table.taken(damage);
        let mut total = 0.0;
        for (kind, value) in taken.iter() {
            ctx.set_stat(db.actor, type_stats(kind).taken, *value)?;
            total += value;
        }
        ctx.set_stat(db.actor, OutStat::TotalTakenDamage, total)
    }

    fn multipliers(&self, ctx: &mut StageCtx<'_>, db: Db) -> Result<(), CalcError> {
        ctx.set_flag(db.actor, OutStat::AnyTakenReflect, false)?;
        for (kind, names) in self.names.iter() {
            let stats = type_stats(kind);
            let base = taken(ctx, db, &names.taken, Scaler::new(0.0, 1.0))?;
            let hit = taken(ctx, db, &names.when_hit, base)?;
            let hit_kinds = [
                (
                    &self.attack_taken,
                    OutStat::AttackTakenHitMult,
                    stats.attack,
                ),
                (&self.spell_taken, OutStat::SpellTakenHitMult, stats.spell),
            ];
            for (name, total, typed) in hit_kinds {
                let multiplier = floored(add(ctx, db, slice::from_ref(name), hit)?);
                ctx.set_stat(db.actor, total, multiplier)?;
                ctx.set_stat(db.actor, typed, multiplier)?;
            }
            let reflected = taken(ctx, db, &names.reflected, hit)?;
            ctx.set_stat(db.actor, stats.reflect, floored(reflected))?;
            let over_time = taken(ctx, db, &names.over_time, base)?;
            let dot = over_time_multiplier(ctx, db, names, stats, over_time)?;
            ctx.set_stat(db.actor, stats.dot, dot)?;
        }
        Ok(())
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

fn add(
    ctx: &mut StageCtx<'_>,
    db: Db,
    names: &[ModName],
    scaler: Scaler,
) -> Result<Scaler, CalcError> {
    let increased = scaler.increased() + db.sum_names(ctx, ModKind::Inc, names)?;
    let more = scaler.more() * db.more_names(ctx, names)?;
    Ok(Scaler::new(increased, more))
}

fn taken(
    ctx: &mut StageCtx<'_>,
    db: Db,
    group: &TakenNames,
    scaler: Scaler,
) -> Result<Scaler, CalcError> {
    let scaler = add(ctx, db, &group.names, scaler)?;
    match &group.elemental {
        Some(name) => add(ctx, db, slice::from_ref(name), scaler),
        None => Ok(scaler),
    }
}

fn floored(scaler: Scaler) -> f64 {
    lua::max(scaler.factor(), 0.0)
}

fn over_time_multiplier(
    ctx: &mut StageCtx<'_>,
    db: Db,
    names: &TypeNames,
    stats: TypeStats,
    scaler: Scaler,
) -> Result<f64, CalcError> {
    let ignore_resist = db.flag_names(ctx, slice::from_ref(&names.ignore_resist))?;
    let ignore_reduction = db.flag_names(ctx, slice::from_ref(&names.ignore_reduction))?;
    let resist = if ignore_resist {
        0.0
    } else {
        let written = ctx.state().stats(db.actor)?;
        let over_time = stats.resist_over_time.and_then(|stat| written.get(stat));
        match over_time {
            Some(resist) => resist,
            None => db.written(ctx, stats.resist)?,
        }
    };
    let reduction = if ignore_reduction {
        0.0
    } else {
        db.written(ctx, stats.reduction)?
    };
    let product = (1.0 - resist / 100.0)
        * (1.0 - reduction / 100.0)
        * (1.0 + scaler.increased() / 100.0)
        * scaler.more();
    Ok(lua::max(product, 0.0))
}
