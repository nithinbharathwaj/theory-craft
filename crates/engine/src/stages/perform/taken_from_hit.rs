// Behaviour reference: CalcDefence.lua calcs.buildDefenceEstimations § incoming hit damage
// multipliers (lines 2495-2709) @ 868135ae

use std::slice;

use tc_core::calc::armour::armour_reduction;
use tc_core::calc::damage::{DamageType, DamageTypeMap};
use tc_core::calc::pob_math::lua;
use tc_core::model::{ModFlags, ModKind, ModName};
use tc_data::GameData;
use tc_moddb::QueryCfg;

use super::db::{Db, Enemy};
use super::unmodelled;
use crate::stages::setup::tables::Tables;
use crate::{CalcError, InvocationId, OutFamily, OutStat, Stage, StageCtx, StageId};

const ID: StageId = StageId::new("defence.taken_from_hit");

const READS: [&str; 7] = [
    "DamageTaken",
    "DamageTakenWhenHit",
    "DamageTakenFromAttacks",
    "DamageTakenFromSpells",
    "DamageTakenFromSpellProjectiles",
    "ArmourDoesNotApplyToElementalDamageTaken",
    "ArmourAppliesToElementalDamageTaken",
];

#[derive(Clone, Copy, Debug)]
pub(super) struct TypeStats {
    resist: OutStat,
    reduction: OutStat,
    pub(super) reduction_when_hit: OutStat,
    pub(super) max: OutStat,
    pen: OutStat,
    pub(super) overwhelm: OutStat,
    damage: OutStat,
    attack: OutStat,
    spell: OutStat,
    reflect: OutStat,
    pub(super) flat: OutStat,
    pub(super) total_reduction: OutStat,
    pub(super) armour: OutStat,
    pub(super) resist_mult: OutStat,
    pub(super) after_reduction: OutStat,
    base_mult: OutStat,
    hit: OutStat,
    hit_mult: OutStat,
}

#[expect(clippy::too_many_lines, reason = "one table row per damage type")]
pub(super) const fn type_stats(kind: DamageType) -> TypeStats {
    match kind {
        DamageType::Physical => TypeStats {
            resist: OutStat::PhysicalResist,
            reduction: OutStat::BasePhysicalDamageReduction,
            reduction_when_hit: OutStat::BasePhysicalDamageReductionWhenHit,
            max: OutStat::PhysicalDamageReductionMax,
            pen: OutStat::PhysicalEnemyPen,
            overwhelm: OutStat::PhysicalEnemyOverwhelm,
            damage: OutStat::PhysicalTakenDamage,
            attack: OutStat::PhysicalAttackTakenHitMult,
            spell: OutStat::PhysicalSpellTakenHitMult,
            reflect: OutStat::PhysicalTakenReflect,
            flat: OutStat::PhysicaltakenFlat,
            total_reduction: OutStat::PhysicalDamageReduction,
            armour: OutStat::PhysicalEffectiveAppliedArmour,
            resist_mult: OutStat::PhysicalResistTakenHitMulti,
            after_reduction: OutStat::PhysicalAfterReductionTakenHitMulti,
            base_mult: OutStat::PhysicalBaseTakenHitMult,
            hit: OutStat::PhysicalTakenHit,
            hit_mult: OutStat::PhysicalTakenHitMult,
        },
        DamageType::Lightning => TypeStats {
            resist: OutStat::LightningResist,
            reduction: OutStat::BaseLightningDamageReduction,
            reduction_when_hit: OutStat::BaseLightningDamageReductionWhenHit,
            max: OutStat::LightningDamageReductionMax,
            pen: OutStat::LightningEnemyPen,
            overwhelm: OutStat::LightningEnemyOverwhelm,
            damage: OutStat::LightningTakenDamage,
            attack: OutStat::LightningAttackTakenHitMult,
            spell: OutStat::LightningSpellTakenHitMult,
            reflect: OutStat::LightningTakenReflect,
            flat: OutStat::LightningtakenFlat,
            total_reduction: OutStat::LightningDamageReduction,
            armour: OutStat::LightningEffectiveAppliedArmour,
            resist_mult: OutStat::LightningResistTakenHitMulti,
            after_reduction: OutStat::LightningAfterReductionTakenHitMulti,
            base_mult: OutStat::LightningBaseTakenHitMult,
            hit: OutStat::LightningTakenHit,
            hit_mult: OutStat::LightningTakenHitMult,
        },
        DamageType::Cold => TypeStats {
            resist: OutStat::ColdResist,
            reduction: OutStat::BaseColdDamageReduction,
            reduction_when_hit: OutStat::BaseColdDamageReductionWhenHit,
            max: OutStat::ColdDamageReductionMax,
            pen: OutStat::ColdEnemyPen,
            overwhelm: OutStat::ColdEnemyOverwhelm,
            damage: OutStat::ColdTakenDamage,
            attack: OutStat::ColdAttackTakenHitMult,
            spell: OutStat::ColdSpellTakenHitMult,
            reflect: OutStat::ColdTakenReflect,
            flat: OutStat::ColdtakenFlat,
            total_reduction: OutStat::ColdDamageReduction,
            armour: OutStat::ColdEffectiveAppliedArmour,
            resist_mult: OutStat::ColdResistTakenHitMulti,
            after_reduction: OutStat::ColdAfterReductionTakenHitMulti,
            base_mult: OutStat::ColdBaseTakenHitMult,
            hit: OutStat::ColdTakenHit,
            hit_mult: OutStat::ColdTakenHitMult,
        },
        DamageType::Fire => TypeStats {
            resist: OutStat::FireResist,
            reduction: OutStat::BaseFireDamageReduction,
            reduction_when_hit: OutStat::BaseFireDamageReductionWhenHit,
            max: OutStat::FireDamageReductionMax,
            pen: OutStat::FireEnemyPen,
            overwhelm: OutStat::FireEnemyOverwhelm,
            damage: OutStat::FireTakenDamage,
            attack: OutStat::FireAttackTakenHitMult,
            spell: OutStat::FireSpellTakenHitMult,
            reflect: OutStat::FireTakenReflect,
            flat: OutStat::FiretakenFlat,
            total_reduction: OutStat::FireDamageReduction,
            armour: OutStat::FireEffectiveAppliedArmour,
            resist_mult: OutStat::FireResistTakenHitMulti,
            after_reduction: OutStat::FireAfterReductionTakenHitMulti,
            base_mult: OutStat::FireBaseTakenHitMult,
            hit: OutStat::FireTakenHit,
            hit_mult: OutStat::FireTakenHitMult,
        },
        DamageType::Chaos => TypeStats {
            resist: OutStat::ChaosResist,
            reduction: OutStat::BaseChaosDamageReduction,
            reduction_when_hit: OutStat::BaseChaosDamageReductionWhenHit,
            max: OutStat::ChaosDamageReductionMax,
            pen: OutStat::ChaosEnemyPen,
            overwhelm: OutStat::ChaosEnemyOverwhelm,
            damage: OutStat::ChaosTakenDamage,
            attack: OutStat::ChaosAttackTakenHitMult,
            spell: OutStat::ChaosSpellTakenHitMult,
            reflect: OutStat::ChaosTakenReflect,
            flat: OutStat::ChaostakenFlat,
            total_reduction: OutStat::ChaosDamageReduction,
            armour: OutStat::ChaosEffectiveAppliedArmour,
            resist_mult: OutStat::ChaosResistTakenHitMulti,
            after_reduction: OutStat::ChaosAfterReductionTakenHitMulti,
            base_mult: OutStat::ChaosBaseTakenHitMult,
            hit: OutStat::ChaosTakenHit,
            hit_mult: OutStat::ChaosTakenHitMult,
        },
    }
}

#[derive(Debug)]
struct TypeNames {
    ignore_resist: ModName,
    cannot_pen: ModName,
    ignore_base_reduction: ModName,
    ignore_reduction: ModName,
    armour_does_not_apply: ModName,
    armour_applies: ModName,
    evasion_does_not_apply: ModName,
    evasion_applies: ModName,
    energy_shield_does_not_apply: ModName,
    energy_shield_applies: ModName,
    flat: [ModName; 4],
    from_attacks: [ModName; 2],
    from_projectile_attacks: ModName,
    from_spells: [ModName; 2],
    from_spell_projectiles: [ModName; 2],
}

impl TypeNames {
    fn new(kind: DamageType) -> Self {
        let t = kind.name();
        let name = |name: String| ModName::from_pob(&name);
        Self {
            ignore_resist: name(format!("SelfIgnore{t}Resistance")),
            cannot_pen: name(format!("EnemyCannotPen{t}Resistance")),
            ignore_base_reduction: name(format!("SelfIgnoreBase{t}DamageReduction")),
            ignore_reduction: name(format!("SelfIgnore{t}DamageReduction")),
            armour_does_not_apply: name(format!("ArmourDoesNotApplyTo{t}DamageTaken")),
            armour_applies: name(format!("ArmourAppliesTo{t}DamageTaken")),
            evasion_does_not_apply: name(format!("EvasionDoesNotApplyTo{t}DamageTaken")),
            evasion_applies: name(format!("EvasionAppliesTo{t}DamageTaken")),
            energy_shield_does_not_apply: name(format!("EnergyShieldDoesNotApplyTo{t}DamageTaken")),
            energy_shield_applies: name(format!("EnergyShieldAppliesTo{t}DamageTaken")),
            flat: [
                ModName::from_pob("DamageTaken"),
                name(format!("{t}DamageTaken")),
                ModName::from_pob("DamageTakenWhenHit"),
                name(format!("{t}DamageTakenWhenHit")),
            ],
            from_attacks: [
                ModName::from_pob("DamageTakenFromAttacks"),
                name(format!("{t}DamageTakenFromAttacks")),
            ],
            from_projectile_attacks: name(format!("{t}DamageTakenFromProjectileAttacks")),
            from_spells: [
                ModName::from_pob("DamageTakenFromSpells"),
                name(format!("{t}DamageTakenFromSpells")),
            ],
            from_spell_projectiles: [
                ModName::from_pob("DamageTakenFromSpellProjectiles"),
                name(format!("{t}DamageTakenFromSpellProjectiles")),
            ],
        }
    }

    fn all(&self) -> impl Iterator<Item = &ModName> {
        [
            &self.ignore_resist,
            &self.cannot_pen,
            &self.ignore_base_reduction,
            &self.ignore_reduction,
            &self.armour_does_not_apply,
            &self.armour_applies,
            &self.evasion_does_not_apply,
            &self.evasion_applies,
            &self.energy_shield_does_not_apply,
            &self.energy_shield_applies,
            &self.from_projectile_attacks,
        ]
        .into_iter()
        .chain(&self.flat)
        .chain(&self.from_attacks)
        .chain(&self.from_spells)
        .chain(&self.from_spell_projectiles)
    }
}

/// The taken-from-hit stage of one calculation.
#[derive(Debug)]
pub struct TakenFromHit<'d> {
    tables: Tables<'d>,
    names: DamageTypeMap<TypeNames>,
    armour_elemental: [ModName; 2],
    reads: Box<[&'static str]>,
}

impl<'d> TakenFromHit<'d> {
    /// The stage, reading the game data's tables.
    #[must_use]
    pub fn new(data: &'d GameData) -> Self {
        let names = DamageTypeMap::from_fn(TypeNames::new);
        let per_type = unmodelled::stat_names(names.iter().flat_map(|(_, names)| names.all()));
        Self {
            tables: Tables::new(data),
            armour_elemental: [
                ModName::from_pob("ArmourDoesNotApplyToElementalDamageTaken"),
                ModName::from_pob("ArmourAppliesToElementalDamageTaken"),
            ],
            reads: READS.into_iter().chain(per_type.iter().copied()).collect(),
            names,
        }
    }
}

impl Stage for TakenFromHit<'_> {
    fn id(&self) -> StageId {
        ID
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[OutFamily::TakenFromHit]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError> {
        ctx.charge_iter(DamageType::ALL.len())?;
        let db = Db::of(ctx, invocation)?;
        unmodelled::report_reads(ctx, db, &self.reads)?;
        let enemy = Enemy::of(ctx, db)?;
        let shared = Shared::read(ctx, db, enemy)?;
        let ratio = self.tables.constant("misc", "ArmourRatio")?;
        let impale_base = self.tables.constant("misc", "ImpaleStoredDamageBase")?;
        let mut total = 0.0;
        for (kind, names) in self.names.iter() {
            let hit = taken_hit(ctx, db, kind, names)?;
            let stats = type_stats(kind);
            let damage = db.written(ctx, stats.damage)?;
            let max = db.written(ctx, stats.max)?;
            let armour = shared.applied_armour(ctx, db, names, kind, &self.armour_elemental)?;
            let mut armour_reduction_hit = 0.0;
            let mut impale = if shared.impale_chance > 0.0 && kind == DamageType::Physical {
                damage * impale_base
            } else {
                0.0
            };
            let mut impale_reduction = 0.0;
            if armour > 0.0 {
                armour_reduction_hit = lua::min(max, armour_reduction(armour, damage, ratio));
                if impale > 0.0 {
                    impale_reduction = lua::min(max, armour_reduction(armour, impale, ratio));
                }
            }
            let reduced = |armour_reduction: f64| {
                let total = lua::min(max, armour_reduction + hit.reduction);
                1.0 - lua::max(lua::min(max, total - hit.overwhelm), 0.0) / 100.0
            };
            let reduction_mult = reduced(armour_reduction_hit);
            ctx.set_stat(
                db.actor,
                stats.total_reduction,
                100.0 - reduction_mult * 100.0,
            )?;
            if impale > 0.0 {
                let reflect = db.written(ctx, stats.reflect)?;
                impale = impale * hit.resist_mult * reduced(impale_reduction);
                impale = impale * shared.impale_chance / 100.0 * 5.0 * reflect;
            }
            let after_reduction = hit.taken_mult * shared.suppress_mult * shared.deflect_mult;
            let base_mult = hit.resist_mult * reduction_mult;
            let taken = lua::max(damage * base_mult + hit.flat, 0.0) * after_reduction + impale;
            let written = [
                (stats.armour, armour),
                (stats.resist_mult, hit.resist_mult),
                (stats.after_reduction, after_reduction),
                (stats.base_mult, base_mult * after_reduction),
                (stats.hit, taken),
                (
                    stats.hit_mult,
                    if damage > 0.0 { taken / damage } else { 0.0 },
                ),
            ];
            for (stat, value) in written {
                ctx.set_stat(db.actor, stat, value)?;
            }
            total += taken;
        }
        ctx.set_stat(db.actor, OutStat::TotalTakenHit, total)
    }
}

struct Shared {
    impale_chance: f64,
    suppress_mult: f64,
    deflect_mult: f64,
    armour: f64,
    armour_defense: f64,
    evasion: f64,
    energy_shield: f64,
}

impl Shared {
    #[expect(
        clippy::float_cmp,
        reason = "PoB compares the chances with 100 exactly"
    )]
    fn read(ctx: &mut StageCtx<'_>, db: Db, enemy: Enemy) -> Result<Self, CalcError> {
        let mut cfg = QueryCfg::default();
        cfg.flags = ModFlags::ATTACK;
        let names = [ModName::from_pob("ImpaleChance")];
        let enemy_impale = enemy.sum_cfg(ctx, ModKind::Base, &cfg, &names)?;
        let avoid = db.written(ctx, OutStat::ImpaleAvoidChance)?;
        let suppression = db.written(ctx, OutStat::EffectiveSpellSuppressionChance)?;
        let suppress_mult = if suppression == 100.0 {
            1.0 - db.written(ctx, OutStat::SpellSuppressionEffect)? / 100.0 / 2.0
        } else {
            1.0
        };
        let deflect_mult = if db.written(ctx, OutStat::DeflectChance)? == 100.0 {
            1.0 - db.written(ctx, OutStat::DeflectEffect)? / 100.0
        } else {
            1.0
        };
        Ok(Self {
            impale_chance: enemy_impale * 0.5 * (1.0 - avoid),
            suppress_mult,
            deflect_mult,
            armour: db.written(ctx, OutStat::Armour)?,
            armour_defense: db.written(ctx, OutStat::ArmourDefense)?,
            evasion: db.written(ctx, OutStat::Evasion)?,
            energy_shield: db.written(ctx, OutStat::EnergyShield)?,
        })
    }

    fn applied_armour(
        &self,
        ctx: &mut StageCtx<'_>,
        db: Db,
        names: &TypeNames,
        kind: DamageType,
        elemental: &[ModName; 2],
    ) -> Result<f64, CalcError> {
        let applies = |ctx: &mut StageCtx<'_>, does_not: &ModName, applies: &ModName| {
            if db.flag_names(ctx, slice::from_ref(does_not))? {
                Ok(0.0)
            } else {
                db.sum_names(ctx, ModKind::Base, slice::from_ref(applies))
            }
        };
        let mut armour = applies(ctx, &names.armour_does_not_apply, &names.armour_applies)?;
        if kind.is_elemental() {
            let [does_not, applies_elemental] = elemental;
            armour += applies(ctx, does_not, applies_elemental)?;
        }
        let mut applied = (self.armour * armour / 100.0) * (1.0 + self.armour_defense);
        let evasion = applies(ctx, &names.evasion_does_not_apply, &names.evasion_applies)?;
        if evasion > 0.0 {
            applied += lua::max(self.evasion * evasion / 100.0, 0.0);
        }
        let energy_shield = applies(
            ctx,
            &names.energy_shield_does_not_apply,
            &names.energy_shield_applies,
        )?;
        if energy_shield > 0.0 {
            applied += lua::max(self.energy_shield * energy_shield / 100.0, 0.0);
        }
        Ok(applied)
    }
}

struct HitInputs {
    resist_mult: f64,
    reduction: f64,
    overwhelm: f64,
    flat: f64,
    taken_mult: f64,
}

fn taken_hit(
    ctx: &mut StageCtx<'_>,
    db: Db,
    kind: DamageType,
    names: &TypeNames,
) -> Result<HitInputs, CalcError> {
    let stats = type_stats(kind);
    let flag = |ctx: &mut StageCtx<'_>, name: &ModName| db.flag_names(ctx, slice::from_ref(name));
    let ignore_resist = flag(ctx, &names.ignore_resist)?;
    let resist = if ignore_resist {
        0.0
    } else {
        db.written(ctx, stats.resist)?
    };
    let reduction = if flag(ctx, &names.ignore_base_reduction)? {
        0.0
    } else {
        let written = ctx.state().stats(db.actor)?;
        match written.get(stats.reduction_when_hit) {
            Some(reduction) => reduction,
            None => db.written(ctx, stats.reduction)?,
        }
    };
    let pen = if ignore_resist || flag(ctx, &names.cannot_pen)? {
        0.0
    } else {
        db.written(ctx, stats.pen)?
    };
    let overwhelm = if flag(ctx, &names.ignore_reduction)? {
        0.0
    } else {
        db.written(ctx, stats.overwhelm)?
    };
    let effective = if resist > 0.0 {
        lua::max(resist - pen, 0.0)
    } else {
        resist
    };
    let sum = |ctx: &mut StageCtx<'_>, names: &[ModName]| db.sum_names(ctx, ModKind::Base, names);
    let flat = sum(ctx, &names.flat)?
        + sum(ctx, &names.from_attacks)? / 2.0
        + sum(ctx, slice::from_ref(&names.from_projectile_attacks))? / 4.0
        + sum(ctx, &names.from_spells)? / 2.0
        + sum(ctx, &names.from_spell_projectiles)? / 4.0;
    ctx.set_stat(db.actor, stats.flat, flat)?;
    let taken_mult = (db.written(ctx, stats.spell)? + db.written(ctx, stats.attack)?) / 2.0;
    Ok(HitInputs {
        resist_mult: 1.0 - effective / 100.0,
        reduction,
        overwhelm,
        flat,
        taken_mult,
    })
}
