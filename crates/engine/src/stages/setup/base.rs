//! The base mods setup gives every character and enemy: stages 1, 2, 3, 5 and 6 of design note
//! 0003 §2.

// Behaviour reference: src/Modules/CalcSetup.lua calcs.initModDB (lines 26-111), calcs.initEnv
// (lines 968-985, 1044-1046) @ 868135ae, § Condition:Poisoned @ 60e8e7c4b

use tc_core::model::{ActorLink, ModFlags, ModKind, VarId};

use super::Setups;
use super::new_mod::{
    NewMod, actor_condition, condition, multiplier, multiplier_threshold, not_condition,
    percent_stat, raw, text,
};
use super::tables::{CHARACTER, GAME, Tables};
use crate::{CalcError, DbLayer, InvocationId, OutFamily, Stage, StageCtx, StageId};

/// Stage 1: the class's base attributes (`CalcSetup.lua:977-979`).
#[derive(Debug)]
pub(super) struct ClassAttributes<'d> {
    pub(super) setups: &'d Setups<'d>,
}

impl Stage for ClassAttributes<'_> {
    fn id(&self) -> StageId {
        StageId::new("setup.class_attributes")
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[]
    }

    fn layer(&self) -> DbLayer {
        DbLayer::Cache
    }

    fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError> {
        let base = &ctx.setup(self.setups)?.class().base;
        for (name, value) in [
            ("Str", base.strength),
            ("Dex", base.dexterity),
            ("Int", base.intelligence),
        ] {
            let attribute = NewMod::base(name, f64::from(value));
            ctx.add_mod(invocation.actor, attribute.build())?;
        }
        Ok(())
    }
}

/// Stages 2 and 5: `calcs.initModDB`, the mods and conditions common to every actor.
#[derive(Debug)]
pub(super) struct BaseMods<'d> {
    pub(super) tables: Tables<'d>,
}

impl Stage for BaseMods<'_> {
    fn id(&self) -> StageId {
        StageId::new("setup.base_mods")
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[]
    }

    fn layer(&self) -> DbLayer {
        DbLayer::Cache
    }

    fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError> {
        let actor = invocation.actor;
        for modifier in self.mods()? {
            ctx.add_mod(actor, modifier.build())?;
        }
        for name in ["Buffed", "Combat", "Effective"] {
            ctx.set_condition(actor, VarId::from_pob(name), true)?;
        }
        Ok(())
    }
}

impl BaseMods<'_> {
    #[expect(
        clippy::too_many_lines,
        reason = "one row per PoB `NewMod`, in its order"
    )]
    fn mods(&self) -> Result<Vec<NewMod>, CalcError> {
        let character = |key| self.tables.constant(CHARACTER, key);
        let game = |key| self.tables.constant(GAME, key);
        let max_resist = character("base_maximum_all_resistances_%")?;
        let max_block = character("object_inherent_base_maximum_block_%_from_ot")?;
        let mut mods: Vec<NewMod> = ["Fire", "Cold", "Lightning", "Chaos"]
            .into_iter()
            .map(|element| NewMod::base(&format!("{element}ResistMax"), max_resist))
            .chain(
                ["Fire", "Cold", "Lightning", "Chaos"]
                    .into_iter()
                    .map(|element| NewMod::base(&format!("Totem{element}ResistMax"), 75.0)),
            )
            .collect();
        let bases = [
            ("BaseBlockChanceMax", max_block),
            ("BaseSpellBlockChanceMax", max_block),
            ("SpellDodgeChanceMax", 75.0),
            ("ChargeDuration", 15.0),
            ("PowerChargesMax", character("max_power_charges")?),
            ("FrenzyChargesMax", character("max_frenzy_charges")?),
            ("EnduranceChargesMax", character("max_endurance_charges")?),
            ("MaximumRage", game("BaseMaximumRage")?),
            ("SiphoningChargesMax", 0.0),
            ("ChallengerChargesMax", 0.0),
            ("BlitzChargesMax", 0.0),
            ("InspirationChargesMax", 5.0),
            ("CrabBarriersMax", 0.0),
            ("BrutalChargesMax", 0.0),
            ("AbsorptionChargesMax", 0.0),
            ("AfflictionChargesMax", 0.0),
            ("BloodChargesMax", 5.0),
            ("ImpaleStacksMax", 5.0),
            ("IgniteStacksMax", 1.0),
            ("BleedStacksMax", 1.0),
            ("PoisonStacksMax", 1.0),
            ("DodgeRollDistance", 4.6),
            ("DodgeRollTime", 1.0),
            ("MonsterPower", 20.0),
            ("TrapThrowingTime", 0.6),
            ("MineLayingTime", 0.3),
            ("WarcryCastTime", 0.8),
            ("TotemPlacementTime", 0.6),
            ("BallistaPlacementTime", 0.35),
            ("ShockStacksMax", 1.0),
            ("ChillStacksMax", 1.0),
            ("ScorchStacksMax", 1.0),
        ];
        mods.extend(bases.iter().map(|&(name, value)| NewMod::base(name, value)));
        let inc = |name, value| NewMod::new(name, ModKind::Inc, value).source("Base");
        let party = |name| condition(&format!("Party:{name}"));
        mods.extend([
            inc("MovementSpeed", -30.0).tag(condition("Maimed")),
            inc("Evasion", -15.0).tag(condition("Maimed")),
            inc("MovementSpeed", -30.0).tag(condition("Hindered")),
            NewMod::base("AilmentThreshold", 50.0)
                .tag(percent_stat("LifeBeforeChaosInoculation", 1.0)),
            NewMod::base("PoiseThreshold", 50.0).tag(percent_stat("Life", 1.0)),
            inc("DamageTaken", 10.0).tag(condition("Intimidated")),
            inc("DamageTaken", 10.0).tags([not_condition("Intimidated"), party("Intimidated")]),
            inc("Damage", -10.0).tag(condition("Intimidated")),
            inc("Damage", -10.0).tags([not_condition("Intimidated"), party("Intimidated")]),
            inc("DamageTaken", 10.0)
                .flags(ModFlags::SPELL)
                .tag(condition("Unnerved")),
            inc("DamageTaken", 10.0)
                .flags(ModFlags::SPELL)
                .tags([not_condition("Unnerved"), party("Unnerved")]),
            NewMod::new("Damage", ModKind::More, -10.0)
                .source("Base")
                .tag(condition("Debilitated")),
            NewMod::base("DamageGainAsRandom", 2.0)
                .source("Faerie Fire")
                .tag(
                    multiplier("FaerieFireStack")
                        .limit(10.0)
                        .actor(ActorLink::Enemy)
                        .into(),
                ),
            NewMod::flag("Condition:Burning")
                .tags([raw(&[("type", text("IgnoreCond"))]), condition("Ignited")]),
            NewMod::flag("Condition:Poisoned").tags([
                raw(&[("type", text("IgnoreCond"))]),
                multiplier_threshold("PoisonStacks", 1.0),
            ]),
            NewMod::base("ShockBase", game("BaseShockMagnitude")?)
                .tag(actor_condition(ActorLink::Enemy, &["Shocked"])),
            NewMod::base("ChillBase", 30.0).tag(actor_condition(ActorLink::Enemy, &["Chilled"])),
        ]);
        mods.extend(
            [
                ("Blind", "Blinded"),
                ("Chill", "Chilled"),
                ("Freeze", "Frozen"),
                ("Fortify", "Fortify"),
                ("Fortified", "Fortified"),
                ("Fanaticism", "Fanaticism"),
                ("Onslaught", "Onslaught"),
                ("UnholyMight", "UnholyMight"),
                ("ChaoticMight", "ChaoticMight"),
                ("Adrenaline", "Adrenaline"),
                ("LesserMassiveShrine", "LesserMassiveShrine"),
                ("LesserBrutalShrine", "LesserBrutalShrine"),
                ("DiamondShrine", "DiamondShrine"),
                ("MassiveShrine", "MassiveShrine"),
                ("AlchemistsGenius", "AlchemistsGenius"),
                ("LuckyHits", "LuckyHits"),
            ]
            .into_iter()
            .map(|(name, var)| NewMod::flag(name).tag(condition(var))),
        );
        mods.extend([
            NewMod::new("HeavyStunBuildup", ModKind::More, 50.0)
                .source("Base")
                .tag(condition("Dazed")),
            NewMod::new("ColdCannotHeavyStun", ModKind::Flag, true),
            NewMod::flag("Convergence").tag(condition("Convergence")),
            NewMod::base("PhysicalDamageReduction", -15.0).tag(condition("Crushed")),
            NewMod::base("CritChanceCap", 100.0),
            NewMod::base("PresenceRadius", character("base_presence_radius")?),
            NewMod::base(
                "SurroundedRadius",
                self.tables.constant("misc", "SurroundedRadiusBase")?,
            ),
            NewMod::base(
                "SurroundedMinimum",
                game("BaseRequiredEnemiesToBeConsideredSurrounded")?,
            ),
        ]);
        Ok(mods)
    }
}

/// Stage 3: the level multiplier and the per-level pools (`CalcSetup.lua:980-983`, `:990`).
#[derive(Debug)]
pub(super) struct Level<'d> {
    pub(super) level: u8,
    pub(super) tables: Tables<'d>,
}

impl Stage for Level<'_> {
    fn id(&self) -> StageId {
        StageId::new("setup.level")
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[]
    }

    fn layer(&self) -> DbLayer {
        DbLayer::Cache
    }

    fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError> {
        let actor = invocation.actor;
        let level = f64::from(self.level.clamp(1, 100));
        ctx.set_multiplier(actor, VarId::from_pob("Level"), level)?;
        let character = |key| self.tables.constant(CHARACTER, key);
        let accuracy = character("accuracy_rating_per_level")?;
        for modifier in [
            NewMod::base("Life", character("life_per_level")?)
                .tag(multiplier("Level").base(16.0).into()),
            NewMod::base("Mana", character("mana_per_level")?)
                .tag(multiplier("Level").base(30.0).into()),
            NewMod::base("Accuracy", accuracy).tag(multiplier("Level").base(-accuracy).into()),
        ] {
            ctx.add_mod(actor, modifier.build())?;
        }
        Ok(())
    }
}

/// Stage 6: the enemy's own mods (`CalcSetup.lua:1050-1051`), at the config tab's enemy level.
#[derive(Debug)]
pub(super) struct Enemy<'d> {
    pub(super) setups: &'d Setups<'d>,
    pub(super) tables: Tables<'d>,
}

impl Stage for Enemy<'_> {
    fn id(&self) -> StageId {
        StageId::new("setup.enemy")
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[]
    }

    fn layer(&self) -> DbLayer {
        DbLayer::Cache
    }

    fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError> {
        let level = ctx.setup(self.setups)?.config().enemy_level();
        let accuracy = self.tables.entry("monsterAccuracyTable", level)?;
        for modifier in [
            NewMod::base("Accuracy", accuracy),
            NewMod::flag("Condition:AgainstDamageOverTime")
                .flags(ModFlags::DOT)
                .tag(actor_condition(ActorLink::Player, &["Combat"])),
        ] {
            ctx.add_mod(invocation.actor, modifier.build())?;
        }
        Ok(())
    }
}
