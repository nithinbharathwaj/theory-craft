//! The block stage, `defence.block`: the chances to block attacks and spells, their projectile
//! variants and their maxima.

// Behaviour reference: CalcDefence.lua calcs.defence § Block (lines 1003-1103) @ 868135ae

use tc_core::calc::avoidance::with_luck;
use tc_core::calc::pob_math::{helpers, lua};
use tc_core::model::{ActorLink, ModKind};
use tc_data::GameData;

use super::db::Db;
use super::unmodelled;
use crate::stages::setup::tables::Tables;
use crate::{
    ArmourSlot, CalcError, DiagnosticKind, InvocationId, OutFamily, OutStat, Stage, StageCtx,
    StageId,
};

/// The stage's id, which `checkpoint_map.toml` names.
const ID: StageId = StageId::new("defence.block");

/// Flags that take a block chance or its maximum from the actor's parent or a party member,
/// which the stage does not model (`defence.ally_block`).
const FROM_ALLY: [&str; 4] = [
    "MaximumBlockAttackChanceIsEqualToParent",
    "MaximumBlockAttackChanceIsEqualToPartyMember",
    "BlockAttackChanceIsEqualToParent",
    "BlockAttackChanceIsEqualToPartyMember",
];

const EFFECTIVE: [(OutStat, OutStat, &str, &str); 4] = [
    (
        OutStat::BlockChance,
        OutStat::EffectiveBlockChance,
        "BlockChanceIsLucky",
        "BlockChanceIsUnlucky",
    ),
    (
        OutStat::ProjectileBlockChance,
        OutStat::EffectiveProjectileBlockChance,
        "ProjectileBlockChanceIsLucky",
        "ProjectileBlockChanceIsUnlucky",
    ),
    (
        OutStat::SpellBlockChance,
        OutStat::EffectiveSpellBlockChance,
        "SpellBlockChanceIsLucky",
        "SpellBlockChanceIsUnlucky",
    ),
    (
        OutStat::SpellProjectileBlockChance,
        OutStat::EffectiveSpellProjectileBlockChance,
        "SpellProjectileBlockChanceIsLucky",
        "SpellProjectileBlockChanceIsUnlucky",
    ),
];

/// Every other mod name the stage reads on the actor.
const READS: [&str; 17] = [
    "MaxBlockChanceModsApplyMaxResist",
    "BlockChanceMax",
    "BaseBlockChanceMax",
    "ReplaceShieldBlock",
    "MaxBlockIfNotBlockedRecently",
    "BlockChance",
    "ProjectileBlockChance",
    "SpellBlockChanceMaxIsBlockChanceMax",
    "BaseSpellBlockChanceMax",
    "SpellBlockChanceMax",
    "MaxSpellBlockIfNotBlockedRecently",
    "SpellBlockChanceIsBlockChance",
    "SpellBlockChance",
    "ProjectileSpellBlockChance",
    "CannotBlockAttacks",
    "CannotBlockSpells",
    "BlockEffect",
];

/// The block stage of one calculation.
#[derive(Debug)]
pub struct Block<'d> {
    tables: Tables<'d>,
    /// Every mod name the stage reads on the actor, which [`unmodelled::report_reads`] checks.
    reads: Box<[&'static str]>,
}

impl<'d> Block<'d> {
    /// The stage, reading the game data's tables.
    #[must_use]
    pub fn new(data: &'d GameData) -> Self {
        Self {
            tables: Tables::new(data),
            reads: FROM_ALLY
                .into_iter()
                .chain(READS)
                .chain(
                    EFFECTIVE
                        .iter()
                        .flat_map(|&(.., lucky, unlucky)| [lucky, unlucky]),
                )
                .collect(),
        }
    }
}

impl Stage for Block<'_> {
    fn id(&self) -> StageId {
        ID
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[OutFamily::Block]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError> {
        ctx.charge_iter(FROM_ALLY.len())?;
        let db = Db::of(ctx, invocation)?;
        unmodelled::report_reads(ctx, db, &self.reads)?;
        for flag in FROM_ALLY {
            if db.flag(ctx, flag)? {
                ctx.diagnose(DiagnosticKind::Unsupported {
                    mechanic: "defence.ally_block",
                })?;
                break;
            }
        }
        let cap = self.tables.constant("misc", "BlockChanceCap")?;
        let attack = attack_block(ctx, db, cap)?;
        spell_block(ctx, db, cap, attack)?;
        cannot_block(ctx, db)?;
        effective(ctx, db)?;
        block_effect(ctx, db)
    }
}

/// The attack block chances, as [`attack_block`] writes them.
#[derive(Clone, Copy, Debug)]
struct AttackBlock {
    max: f64,
    chance: f64,
    projectile: f64,
    over_cap: f64,
}

/// `BlockChanceMax`, the over-cap outputs, `ShieldBlockChance`, `BlockChance` and
/// `ProjectileBlockChance`, in PoB's order. The base chance is the off hand's, unless
/// `ReplaceShieldBlock` overrides it; the chance is the maximum under
/// `MaxBlockIfNotBlockedRecently`.
fn attack_block(ctx: &mut StageCtx<'_>, db: Db, cap: f64) -> Result<AttackBlock, CalcError> {
    let actor = db.actor;
    let overridden = db.override_number(ctx, "BlockChanceMax")?;
    let max = if db.flag(ctx, "MaxBlockChanceModsApplyMaxResist")? {
        match overridden {
            Some(max) => max,
            None => db.sum(ctx, ModKind::Base, "BaseBlockChanceMax")?,
        }
    } else {
        let max = match overridden {
            Some(max) => max,
            None => {
                let base = db.sum(ctx, ModKind::Base, "BaseBlockChanceMax")?;
                base + db.sum(ctx, ModKind::Base, "BlockChanceMax")?
            }
        };
        lua::min(max, cap)
    };
    ctx.set_stat(actor, OutStat::BlockChanceMax, max)?;
    ctx.set_stat(actor, OutStat::BlockChanceOverCap, 0.0)?;
    ctx.set_stat(actor, OutStat::SpellBlockChanceOverCap, 0.0)?;
    let armour = ctx.state().armour(actor)?;
    let shield = armour
        .get(ArmourSlot::OffHand)
        .and_then(|piece| piece.block_chance)
        .unwrap_or(0.0);
    ctx.set_stat(actor, OutStat::ShieldBlockChance, shield)?;
    let base = db
        .override_number(ctx, "ReplaceShieldBlock")?
        .unwrap_or(shield);
    let (chance, over_cap) = if db.flag(ctx, "MaxBlockIfNotBlockedRecently")? {
        (max, 0.0)
    } else {
        let scaler = db.scaler(ctx, "BlockChance")?;
        let added = db.sum(ctx, ModKind::Base, "BlockChance")?;
        let total = helpers::round(scaler.apply_left_to_right(base + added));
        (lua::min(total, max), lua::max(0.0, total - max))
    };
    ctx.set_stat(actor, OutStat::BlockChance, chance)?;
    ctx.set_stat(actor, OutStat::BlockChanceOverCap, over_cap)?;
    let added = db.sum(ctx, ModKind::Base, "ProjectileBlockChance")?;
    let modifier = db.scaler(ctx, "BlockChance")?.factor();
    let projectile = lua::min(chance + added * modifier, max);
    ctx.set_stat(actor, OutStat::ProjectileBlockChance, projectile)?;
    Ok(AttackBlock {
        max,
        chance,
        projectile,
        over_cap,
    })
}

/// `SpellBlockChanceMax`, `SpellBlockChance`, its over-cap output and
/// `SpellProjectileBlockChance`, in PoB's order: the maximum is the attack maximum under
/// `SpellBlockChanceMaxIsBlockChanceMax`; the chances are the maximum under
/// `MaxSpellBlockIfNotBlockedRecently`, else the attack chances under
/// `SpellBlockChanceIsBlockChance`, else the attack chance plus the scaled spell block chance.
fn spell_block(
    ctx: &mut StageCtx<'_>,
    db: Db,
    cap: f64,
    attack: AttackBlock,
) -> Result<(), CalcError> {
    let actor = db.actor;
    let max = if db.flag(ctx, "SpellBlockChanceMaxIsBlockChanceMax")? {
        attack.max
    } else {
        let max = match db.override_number(ctx, "BlockChanceMax")? {
            Some(max) => max,
            None => {
                let base = db.sum(ctx, ModKind::Base, "BaseSpellBlockChanceMax")?;
                let spell = db.sum(ctx, ModKind::Base, "SpellBlockChanceMax")?;
                base + spell + db.sum(ctx, ModKind::Base, "BlockChanceMax")?
            }
        };
        lua::min(max, cap)
    };
    ctx.set_stat(actor, OutStat::SpellBlockChanceMax, max)?;
    if db.flag(ctx, "MaxSpellBlockIfNotBlockedRecently")? {
        ctx.set_stat(actor, OutStat::SpellBlockChance, max)?;
        return ctx.set_stat(actor, OutStat::SpellProjectileBlockChance, max);
    }
    if db.flag(ctx, "SpellBlockChanceIsBlockChance")? {
        ctx.set_stat(actor, OutStat::SpellBlockChance, attack.chance)?;
        ctx.set_stat(
            actor,
            OutStat::SpellProjectileBlockChance,
            attack.projectile,
        )?;
        return ctx.set_stat(actor, OutStat::SpellBlockChanceOverCap, attack.over_cap);
    }
    let scaler = db.scaler(ctx, "BlockChance")?;
    let added = db.sum(ctx, ModKind::Base, "SpellBlockChance")?;
    let total = helpers::round(attack.chance + scaler.apply_left_to_right(added));
    let chance = lua::min(total, max);
    ctx.set_stat(actor, OutStat::SpellBlockChance, chance)?;
    ctx.set_stat(
        actor,
        OutStat::SpellBlockChanceOverCap,
        lua::max(0.0, total - max),
    )?;
    let added = db.sum(ctx, ModKind::Base, "ProjectileSpellBlockChance")?;
    let modifier = db.scaler(ctx, "SpellBlockChance")?.factor();
    let projectile = lua::min(chance + added * modifier, max);
    let projectile = lua::max(lua::max(projectile, attack.projectile), 0.0);
    ctx.set_stat(actor, OutStat::SpellProjectileBlockChance, projectile)
}

/// Sets the attack chances to 0 under `CannotBlockAttacks`, and the spell chances under
/// `CannotBlockSpells`, or both when the enemy has `CannotBeBlocked`.
fn cannot_block(ctx: &mut StageCtx<'_>, db: Db) -> Result<(), CalcError> {
    let enemy = db.linked(ctx, ActorLink::Enemy)?;
    let unblockable = |ctx: &mut StageCtx<'_>| match enemy {
        Some(enemy) => enemy.flag(ctx, "CannotBeBlocked"),
        None => Ok(false),
    };
    let sides = [
        (
            "CannotBlockAttacks",
            [OutStat::BlockChance, OutStat::ProjectileBlockChance],
        ),
        (
            "CannotBlockSpells",
            [
                OutStat::SpellBlockChance,
                OutStat::SpellProjectileBlockChance,
            ],
        ),
    ];
    for (flag, stats) in sides {
        if db.flag(ctx, flag)? || unblockable(ctx)? {
            for stat in stats {
                ctx.set_stat(db.actor, stat, 0.0)?;
            }
        }
    }
    Ok(())
}

fn effective(ctx: &mut StageCtx<'_>, db: Db) -> Result<(), CalcError> {
    let effective_mode = db.condition(ctx, "Effective")?;
    let reduction = match db.linked(ctx, ActorLink::Enemy)? {
        Some(enemy) if effective_mode => enemy.sum(ctx, ModKind::Base, "reduceEnemyBlock")?,
        Some(_) | None => 0.0,
    };
    let mut total = 0.0;
    for (stat, effective, lucky, unlucky) in EFFECTIVE {
        let chance = written(ctx, db, stat)?;
        let value = if effective_mode {
            let luck = i32::from(db.flag(ctx, lucky)?) - i32::from(db.flag(ctx, unlucky)?);
            with_luck(lua::max(chance - reduction, 0.0), luck)
        } else {
            chance
        };
        ctx.set_stat(db.actor, effective, value)?;
        total += value;
    }
    ctx.set_stat(db.actor, OutStat::EffectiveAverageBlockChance, total / 4.0)
}

fn block_effect(ctx: &mut StageCtx<'_>, db: Db) -> Result<(), CalcError> {
    let effect = 100.0 - db.sum(ctx, ModKind::Base, "BlockEffect")?;
    ctx.set_stat(db.actor, OutStat::BlockEffect, effect)?;
    if effect != 0.0 {
        ctx.set_flag(db.actor, OutStat::ShowBlockEffect, true)?;
        ctx.set_stat(db.actor, OutStat::DamageTakenOnBlock, 100.0 - effect)?;
    }
    Ok(())
}

fn written(ctx: &StageCtx<'_>, db: Db, stat: OutStat) -> Result<f64, CalcError> {
    let value = ctx.state().stats(db.actor)?.get(stat);
    value.ok_or(CalcError::NotANumber {
        stage: ID,
        stat: stat.pob_name(),
    })
}
