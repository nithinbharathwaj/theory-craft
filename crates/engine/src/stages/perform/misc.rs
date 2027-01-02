// Behaviour reference: CalcPerform.lua doActorMisc (lines 784-1070), applyEnemyModifiers
// (lines 765-782, called at 1055) @ 868135ae; Mysticism (lines 867-871) @ 60e8e7c4b
// Behaviour reference: CalcPerform.lua doActorMisc § Bloodwell (lines 876-881), Wither
// (lines 928-942) @ 60e8e7c4b

use tc_core::calc::pob_math::lua;
use tc_core::model::{ActorLink, ModFlags, ModKind, ModName, TagKind, VarId};
use tc_moddb::QueryCfg;

use super::db::Db;
use super::enemy_modifiers;
use super::unmodelled;
use crate::stages::setup::new_mod::{NewMod, condition, multiplier};
use crate::{
    ActorRef, CalcError, DiagnosticKind, InvocationId, OutFamily, OutStat, Stage, StageCtx, StageId,
};

const ID: StageId = StageId::new("perform.misc_buffs");

const READS: [&str; 55] = [
    "MinimumRage",
    "MinimumFortification",
    "Fortified",
    "MaximumFortification",
    "FortificationStacks",
    "BuffEffectOnSelf",
    "Onslaught",
    "OnslaughtEffect",
    "Fanaticism",
    "UnholyMight",
    "Mysticism",
    "MysticismEffect",
    "ChaoticMight",
    "Bloodwell",
    "Adrenaline",
    "Convergence",
    "HerEmbrace",
    "Elusive",
    "ElusiveEffect",
    "NightbladeSupportedElusiveEffect",
    "ElusiveEffectMinThreshold",
    "WitherEffectStack",
    "WitherPlayerEffectStack",
    "WitheredAddsChaosHitDamageTaken",
    "WitheredAddsFireHitDamageTaken",
    "IncisionEffect",
    "WitherEffectOnSelf",
    "FullyBrokenArmourEffect",
    "FullyBrokenArmourIncreasesAllDamageFromHits",
    "ArmourBreakColdDamageTaken",
    "ArmourBreakFireDamageTaken",
    "ArmourBreakLightningDamageTaken",
    "Blind",
    "CannotBeBlinded",
    "Freeze",
    "SelfChillEffect",
    "Unravelling",
    "CanLeechLifeOnFullLife",
    "GhostReaver",
    "CanLeechEnergyShieldOnFullEnergyShield",
    "IgnoreBlindHitChance",
    "BlindEffect",
    "BlindEffectReversed",
    "RageRegen",
    "MaximumRage",
    "RageEffect",
    "InherentRageLossDelay",
    "InherentRageLossIsPrevented",
    "InherentRageLoss",
    "CoveredInAshEffect",
    "CoveredInFrostEffect",
    "HasMalediction",
    "HasMaddeningPresence",
    "HasShapersPresence",
    "SoulEaterMax",
];

const MAIN_SKILL: DiagnosticKind = DiagnosticKind::Unsupported {
    mechanic: "perform.main_skill_conditions",
};

/// The misc buff stage, `perform.misc_buffs`.
#[derive(Clone, Copy, Debug, Default)]
pub struct MiscBuffs;

impl MiscBuffs {
    /// The stage.
    #[must_use]
    pub fn new() -> Self {
        Self
    }
}

impl Stage for MiscBuffs {
    fn id(&self) -> StageId {
        ID
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[OutFamily::MiscBuffs]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError> {
        let db = Db::of(ctx, invocation)?;
        unmodelled::report_reads(ctx, db, &READS)?;
        let enemy = db.linked(ctx, ActorLink::Enemy)?;
        if db.condition(ctx, "Combat")? {
            minimum_rage(ctx, db)?;
            fortification(ctx, db)?;
            self_buffs(ctx, db)?;
            elusive(ctx, db)?;
            enemy_debuffs(ctx, db, enemy)?;
            self_debuffs(ctx, db)?;
            rage(ctx, db)?;
            presences(ctx, db, enemy)?;
        }
        enemy_modifiers::apply_again(ctx, db.actor)
    }
}

type FixedMod = (&'static str, ModKind, f64, ModFlags);

const NO_FLAGS: ModFlags = ModFlags::empty();

#[derive(Clone, Copy)]
struct Grant<'s> {
    actor: ActorRef,
    source: &'s str,
}

impl Grant<'_> {
    fn add(
        self,
        ctx: &mut StageCtx<'_>,
        name: &str,
        kind: ModKind,
        value: f64,
    ) -> Result<(), CalcError> {
        self.add_mod(ctx, NewMod::new(name, kind, value))
    }

    fn add_mod(self, ctx: &mut StageCtx<'_>, modifier: NewMod) -> Result<(), CalcError> {
        ctx.add_mod(self.actor, modifier.source(self.source).build())
    }

    fn add_all(self, ctx: &mut StageCtx<'_>, mods: &[FixedMod]) -> Result<(), CalcError> {
        for &(name, kind, value, flags) in mods {
            self.add_mod(ctx, NewMod::new(name, kind, value).flags(flags))?;
        }
        Ok(())
    }

    fn speed(self, ctx: &mut StageCtx<'_>, value: f64) -> Result<(), CalcError> {
        for flags in [ModFlags::ATTACK, ModFlags::CAST] {
            self.add_mod(ctx, NewMod::new("Speed", ModKind::Inc, value).flags(flags))?;
        }
        Ok(())
    }

    fn flag(self, ctx: &mut StageCtx<'_>, name: &str) -> Result<(), CalcError> {
        self.add_mod(ctx, NewMod::new(name, ModKind::Flag, true))
    }
}

fn grant(actor: ActorRef, source: &str) -> Grant<'_> {
    Grant { actor, source }
}

fn scale(ctx: &mut StageCtx<'_>, db: Db, names: &[&str]) -> Result<f64, CalcError> {
    let names: Vec<ModName> = names.iter().map(|name| ModName::from_pob(name)).collect();
    Ok(1.0 + db.sum_names(ctx, ModKind::Inc, &names)? / 100.0)
}

fn buff_scale(ctx: &mut StageCtx<'_>, db: Db) -> Result<f64, CalcError> {
    scale(ctx, db, &["BuffEffectOnSelf"])
}

fn minimum_rage(ctx: &mut StageCtx<'_>, db: Db) -> Result<(), CalcError> {
    let minimum = db.sum(ctx, ModKind::Base, "MinimumRage")?;
    if minimum > db.multiplier(ctx, "Rage")? {
        ctx.set_multiplier(db.actor, VarId::from_pob("Rage"), minimum)?;
    }
    Ok(())
}

fn fortification(ctx: &mut StageCtx<'_>, db: Db) -> Result<(), CalcError> {
    if db.sum(ctx, ModKind::Base, "MinimumFortification")? > 0.0 {
        ctx.set_condition(db.actor, VarId::from_pob("Fortified"), true)?;
    }
    let fortified =
        db.flag(ctx, "Fortified")? || db.sum(ctx, ModKind::Base, "Multiplier:Fortification")? > 0.0;
    if !fortified {
        return Ok(());
    }
    let max = match db.override_number(ctx, "MaximumFortification")? {
        Some(max) => max,
        None => db.sum(ctx, ModKind::Base, "MaximumFortification")?,
    };
    let min = lua::min(db.sum(ctx, ModKind::Base, "MinimumFortification")?, max);
    let stacks = match db.override_output(ctx, "FortificationStacks")? {
        Some(stacks) => stacks,
        None if min > 0.0 => min,
        None => max,
    };
    ctx.set_stat(db.actor, OutStat::FortificationStacks, stacks)?;
    if !db.flag(ctx, "Condition:NoFortificationMitigation")? {
        let effect = lua::floor(buff_scale(ctx, db)? * stacks);
        let fortification = grant(db.actor, "Fortification");
        fortification.add(ctx, "DamageTakenWhenHit", ModKind::More, -effect)?;
    }
    if stacks >= max {
        grant(db.actor, "").flag(ctx, "Condition:HaveMaximumFortification")?;
    }
    let buffs = db.multiplier(ctx, "BuffOnSelf")?;
    ctx.set_multiplier(db.actor, VarId::from_pob("BuffOnSelf"), buffs + 1.0)
}

const HER_EMBRACE: [FixedMod; 8] = [
    ("AvoidStun", ModKind::Base, 100.0, NO_FLAGS),
    (
        "PhysicalDamageGainAsFire",
        ModKind::Base,
        123.0,
        ModFlags::SWORD,
    ),
    ("AvoidFreeze", ModKind::Base, 100.0, NO_FLAGS),
    ("AvoidChill", ModKind::Base, 100.0, NO_FLAGS),
    ("AvoidIgnite", ModKind::Base, 100.0, NO_FLAGS),
    ("Speed", ModKind::Inc, 20.0, ModFlags::ATTACK),
    ("Speed", ModKind::Inc, 20.0, ModFlags::CAST),
    ("MovementSpeed", ModKind::Inc, 20.0, NO_FLAGS),
];

fn self_buffs(ctx: &mut StageCtx<'_>, db: Db) -> Result<(), CalcError> {
    let actor = db.actor;
    if db.flag(ctx, "Onslaught")? {
        let effect = lua::floor(10.0 * scale(ctx, db, &["OnslaughtEffect", "BuffEffectOnSelf"])?);
        let onslaught = grant(actor, "Onslaught");
        onslaught.speed(ctx, 2.0 * effect)?;
        onslaught.add(ctx, "WarcrySpeed", ModKind::Inc, 2.0 * effect)?;
        onslaught.add(ctx, "MovementSpeed", ModKind::Inc, effect)?;
    }
    if db.flag(ctx, "Fanaticism")? {
        ctx.diagnose(MAIN_SKILL)?;
    }
    if db.flag(ctx, "UnholyMight")? {
        let effect = buff_scale(ctx, db)?;
        let might = grant(actor, "Unholy Might");
        might.add(ctx, "Multiplier:UnholyMightMagnitude", ModKind::Base, 100.0)?;
        let gain = NewMod::new("DamageGainAsChaos", ModKind::Base, 0.3 * effect);
        might.add_mod(ctx, gain.tag(multiplier("UnholyMightMagnitude").into()))?;
    }
    if db.flag(ctx, "Mysticism")? {
        let effect = lua::floor(15.0 * scale(ctx, db, &["BuffEffectOnSelf", "MysticismEffect"])?);
        let mysticism = grant(actor, "Mysticism");
        let damage = NewMod::new("Damage", ModKind::More, effect).flags(ModFlags::SPELL);
        mysticism.add_mod(ctx, damage)?;
        mysticism.flag(ctx, "SpellCostESInsteadOfMana")?;
    }
    if db.flag(ctx, "ChaoticMight")? {
        let effect = lua::floor(30.0 * buff_scale(ctx, db)?);
        let might = grant(actor, "Chaotic Might");
        might.add(ctx, "PhysicalDamageGainAsChaos", ModKind::Base, effect)?;
    }
    if db.flag(ctx, "Bloodwell")? {
        let mechanic = "items.flasks";
        ctx.diagnose(DiagnosticKind::Unsupported { mechanic })?;
    }
    if db.flag(ctx, "Adrenaline")? {
        let scale = buff_scale(ctx, db)?;
        let adrenaline = grant(actor, "Adrenaline");
        adrenaline.add(ctx, "Damage", ModKind::Inc, lua::floor(100.0 * scale))?;
        adrenaline.speed(ctx, lua::floor(25.0 * scale))?;
        adrenaline.add(ctx, "MovementSpeed", ModKind::Inc, lua::floor(25.0 * scale))?;
        let reduction = lua::floor(10.0 * scale);
        adrenaline.add(ctx, "PhysicalDamageReduction", ModKind::Base, reduction)?;
    }
    if db.flag(ctx, "Convergence")? {
        let effect = lua::floor(30.0 * buff_scale(ctx, db)?);
        grant(actor, "Convergence").add(ctx, "ElementalDamage", ModKind::More, effect)?;
    }
    if db.flag(ctx, "HerEmbrace")? {
        ctx.set_condition(actor, VarId::from_pob("HerEmbrace"), true)?;
        grant(actor, "Her Embrace").add_all(ctx, &HER_EMBRACE)?;
    }
    Ok(())
}

fn elusive(ctx: &mut StageCtx<'_>, db: Db) -> Result<(), CalcError> {
    if !db.flag(ctx, "Elusive")? {
        return Ok(());
    }
    let mut skill = QueryCfg::default();
    skill.source = Some("Skill".to_owned());
    let max_skill_inc = db.max_cfg(ctx, &skill, "ElusiveEffect")?.unwrap_or(0.0);
    let names = [
        ModName::from_pob("ElusiveEffect"),
        ModName::from_pob("BuffEffectOnSelf"),
    ];
    let inc = db.sum_names(ctx, ModKind::Inc, &names)?;
    if db.has_mod(ctx, ModKind::Inc, "NightbladeSupportedElusiveEffect")? {
        ctx.diagnose(MAIN_SKILL)?;
    }
    let inc = inc + max_skill_inc;
    let scaled = (1.0 + inc / 100.0) * db.more_names(ctx, &names)? * 100.0;
    let threshold = db.override_number(ctx, "ElusiveEffectMinThreshold")?;
    let mut effect = (scaled + threshold.unwrap_or(0.0)) / 2.0;
    ctx.set_stat(db.actor, OutStat::ElusiveEffectMod, effect)?;
    let max_skill = grant(db.actor, "Max Skill Effect");
    max_skill.add(ctx, "ElusiveEffect", ModKind::Inc, max_skill_inc)?;
    if let Some(value) = db.override_number(ctx, "ElusiveEffect")? {
        effect = lua::min(value, scaled);
        ctx.set_stat(db.actor, OutStat::ElusiveEffectMod, effect)?;
    }
    let effect = effect / 100.0;
    ctx.set_condition(db.actor, VarId::from_pob("Elusive"), true)?;
    let elusive = grant(db.actor, "Elusive");
    let avoid = lua::floor(15.0 * effect);
    elusive.add(ctx, "AvoidAllDamageFromHitsChance", ModKind::Base, avoid)?;
    elusive.add(
        ctx,
        "MovementSpeed",
        ModKind::Inc,
        lua::floor(30.0 * effect),
    )
}

fn enemy_debuffs(ctx: &mut StageCtx<'_>, db: Db, enemy: Option<Db>) -> Result<(), CalcError> {
    if let Some(enemy) = enemy {
        wither(ctx, db, enemy)?;
        if db.flag(ctx, "Condition:CanInflictIncision")? {
            let effect = 10.0 * scale(ctx, db, &["IncisionEffect"])?;
            let bleed = NewMod::new("SelfBleedChance", ModKind::Base, effect);
            let incision = multiplier("IncisionStack").limit(10.0).into();
            grant(enemy.actor, "Incision").add_mod(ctx, bleed.tag(incision))?;
        }
    }
    if db.flag(ctx, "Condition:CanBeWithered")? {
        let inc = db.sum(ctx, ModKind::Inc, "WitherEffectOnSelf")?;
        let more = db.more_names(ctx, &[ModName::from_pob("WitherEffectOnSelf")])?;
        let effect = 5.0 * (100.0 + inc) / 100.0 * more;
        let taken = NewMod::new("DamageTakenOverTime", ModKind::Inc, effect);
        grant(db.actor, "Withered").add_mod(ctx, taken.tag(withered(10.0)))?;
    }
    if let Some(enemy) = enemy
        && enemy.flag(ctx, "Condition:ArmourFullyBroken")?
    {
        broken_armour(ctx, db, enemy)?;
    }
    Ok(())
}

fn withered(limit: f64) -> TagKind {
    multiplier("WitheredStack").limit(limit).into()
}

fn wither(ctx: &mut StageCtx<'_>, db: Db, enemy: Db) -> Result<(), CalcError> {
    let Some(effect) = db.max(ctx, "WitherEffectStack")? else {
        return Ok(());
    };
    grant(db.actor, "Config").flag(ctx, "Condition:CanWither")?;
    let wither = grant(enemy.actor, "Withered");
    let taken = NewMod::new("DamageTakenOverTime", ModKind::Inc, effect);
    wither.add_mod(ctx, taken.tag(withered(10.0)))?;
    let Some(effect) = db.max(ctx, "WitherPlayerEffectStack")? else {
        return Ok(());
    };
    let limit = enemy.override_number(ctx, "WitheredStacksFromYou")?;
    for (flag, name) in [
        ("WitheredAddsChaosHitDamageTaken", "ChaosDamageTaken"),
        ("WitheredAddsFireHitDamageTaken", "FireDamageTaken"),
    ] {
        if db.flag(ctx, flag)? {
            let taken = NewMod::new(name, ModKind::Inc, effect).flags(ModFlags::HIT);
            wither.add_mod(ctx, taken.tag(withered(limit.unwrap_or(10.0))))?;
        }
    }
    Ok(())
}

fn broken_armour(ctx: &mut StageCtx<'_>, db: Db, enemy: Db) -> Result<(), CalcError> {
    let effect = 25.0 * scale(ctx, db, &["FullyBrokenArmourEffect"])?;
    let broken = grant(enemy.actor, "Fully Broken Armour");
    let taken = |name| (name, ModKind::Inc, effect, ModFlags::HIT);
    if db.flag(ctx, "FullyBrokenArmourIncreasesAllDamageFromHits")? {
        return broken.add_all(ctx, &[taken("DamageTaken")]);
    }
    broken.add_all(ctx, &[taken("PhysicalDamageTaken")])?;
    for (flag, name) in [
        ("ArmourBreakColdDamageTaken", "ColdDamageTaken"),
        ("ArmourBreakFireDamageTaken", "FireDamageTaken"),
        ("ArmourBreakLightningDamageTaken", "LightningDamageTaken"),
    ] {
        if db.flag(ctx, flag)? {
            broken.add_all(ctx, &[taken(name)])?;
        }
    }
    Ok(())
}

fn self_debuffs(ctx: &mut StageCtx<'_>, db: Db) -> Result<(), CalcError> {
    let actor = db.actor;
    if db.flag(ctx, "Blind")? && !db.flag(ctx, "CannotBeBlinded")? {
        blind(ctx, db)?;
    }
    if db.flag(ctx, "Chill")? && actor != ActorRef::Enemy {
        let mechanic = "perform.charges_misc_buffs";
        ctx.diagnose(DiagnosticKind::Unsupported { mechanic })?;
    }
    if db.flag(ctx, "Freeze")? {
        let chill = db.scaler(ctx, "SelfChillEffect")?.factor();
        let effect = lua::max(lua::floor(70.0 * chill), 0.0);
        grant(actor, "Freeze").add(ctx, "ActionSpeed", ModKind::Inc, -effect)?;
    }
    if db.flag(ctx, "Unravelling")? {
        for (name, var) in [
            ("ChaosCanFreeze", "ColdUnravel"),
            ("ChaosCanIgnite", "FireUnravel"),
            ("ChaosCanShock", "LightningUnravel"),
        ] {
            let unravel = NewMod::new(name, ModKind::Flag, true).tag(condition(var));
            ctx.add_mod(actor, unravel.build())?;
        }
    }
    let life = db.flag(ctx, "CanLeechLifeOnFullLife")? && !db.flag(ctx, "GhostReaver")?;
    let energy_shield = db.flag(ctx, "CanLeechEnergyShieldOnFullEnergyShield")?;
    for (leeching, var) in [
        (life, "LeechingLife"),
        (energy_shield, "LeechingEnergyShield"),
    ] {
        if leeching {
            ctx.set_condition(actor, VarId::from_pob("Leeching"), true)?;
            ctx.set_condition(actor, VarId::from_pob(var), true)?;
        }
    }
    Ok(())
}

fn blind(ctx: &mut StageCtx<'_>, db: Db) -> Result<(), CalcError> {
    if db.flag(ctx, "IgnoreBlindHitChance")? {
        return Ok(());
    }
    let mut effect = scale(ctx, db, &["BlindEffect", "BuffEffectOnSelf"])?;
    if let Some(value) = db.override_number(ctx, "BlindEffect")? {
        effect = lua::min(value / 100.0, effect);
    }
    let base = if db.flag(ctx, "BlindEffectReversed")? {
        20.0
    } else {
        -20.0
    };
    let value = lua::floor(base * effect);
    let blind = grant(db.actor, "Blind");
    blind.add(ctx, "Accuracy", ModKind::More, value)?;
    blind.add(ctx, "Evasion", ModKind::More, value)
}

fn rage(ctx: &mut StageCtx<'_>, db: Db) -> Result<(), CalcError> {
    let gains =
        db.flag(ctx, "Condition:CanGainRage")? || db.sum(ctx, ModKind::Base, "RageRegen")? > 0.0;
    if !gains {
        return Ok(());
    }
    let base = db.sum(ctx, ModKind::Base, "MaximumRage")?;
    let max = db.scaler(ctx, "MaximumRage")?.apply(base);
    let min = lua::min(db.sum(ctx, ModKind::Base, "MinimumRage")?, max);
    let configured = db.sum(ctx, ModKind::Base, "Multiplier:RageStack")?;
    let stacks = lua::max(lua::min(configured, max), if min > 0.0 { min } else { 0.0 });
    let effect = match db.override_output(ctx, "RageEffect")? {
        Some(effect) => effect,
        None => lua::floor(db.scaler(ctx, "RageEffect")?.apply(stacks)),
    };
    let base_grant = grant(db.actor, "Base");
    ctx.set_stat(db.actor, OutStat::RageEffect, effect)?;
    base_grant.add(ctx, "Multiplier:RageEffect", ModKind::Base, effect)?;
    ctx.set_stat(db.actor, OutStat::Rage, stacks)?;
    ctx.set_stat(db.actor, OutStat::MaximumRage, max)?;
    base_grant.add(ctx, "Multiplier:Rage", ModKind::Base, stacks)?;
    let flags = if db.flag(ctx, "Condition:RageSpellDamage")? {
        ModFlags::SPELL
    } else {
        ModFlags::ATTACK
    };
    grant(db.actor, "Rage").add_all(ctx, &[("Damage", ModKind::More, effect, flags)])?;
    #[expect(
        clippy::float_cmp,
        reason = "PoB compares the stacks with the maximum exactly"
    )]
    if stacks == max {
        grant(db.actor, "").flag(ctx, "Condition:HaveMaximumRage")?;
    }
    let delay = 2.0 + db.sum(ctx, ModKind::Base, "InherentRageLossDelay")?;
    ctx.set_stat(db.actor, OutStat::InherentRageLossDelay, delay)?;
    let loss = if db.flag(ctx, "InherentRageLossIsPrevented")? {
        0.0
    } else {
        10.0 * (1.0 + db.sum(ctx, ModKind::Inc, "InherentRageLoss")? / 100.0)
    };
    ctx.set_stat(db.actor, OutStat::InherentRageLoss, loss)
}

const PRESENCES: [(&str, &str, &[FixedMod]); 3] = [
    (
        "HasMalediction",
        "Malediction",
        &[
            ("DamageTaken", ModKind::Inc, 10.0, NO_FLAGS),
            ("Damage", ModKind::Inc, -10.0, NO_FLAGS),
        ],
    ),
    (
        "HasMaddeningPresence",
        "Maddening Presence",
        &[
            ("ActionSpeed", ModKind::Inc, -10.0, NO_FLAGS),
            ("Damage", ModKind::Inc, -10.0, NO_FLAGS),
        ],
    ),
    (
        "HasShapersPresence",
        "Shapers Presence",
        &[("BuffExpireFaster", ModKind::More, -20.0, NO_FLAGS)],
    ),
];

fn presences(ctx: &mut StageCtx<'_>, db: Db, enemy: Option<Db>) -> Result<(), CalcError> {
    for (name, taken, source) in [
        ("CoveredInAshEffect", "FireDamageTaken", "Covered in Ash"),
        (
            "CoveredInFrostEffect",
            "ColdDamageTaken",
            "Covered in Frost",
        ),
    ] {
        let effect = db.sum(ctx, ModKind::Base, name)?;
        if let Some(enemy) = enemy
            && effect > 0.0
        {
            grant(enemy.actor, source).add(ctx, taken, ModKind::Inc, lua::min(effect, 20.0))?;
        }
    }
    for (flag, source, mods) in PRESENCES {
        if db.flag(ctx, flag)? {
            grant(db.actor, source).add_all(ctx, mods)?;
        }
    }
    if db.flag(ctx, "Condition:CanHaveSoulEater")? {
        let max = match db.override_number(ctx, "SoulEaterMax")? {
            Some(max) => max,
            None => db.sum(ctx, ModKind::Base, "SoulEaterMax")?,
        };
        let soul_eater = NewMod::new("Multiplier:SoulEater", ModKind::Base, 1.0);
        let stacks = multiplier("SoulEaterStack").limit(max).into();
        grant(db.actor, "Base").add_mod(ctx, soul_eater.tag(stacks))?;
    }
    Ok(())
}
