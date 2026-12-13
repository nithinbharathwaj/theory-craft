//! Stage 4 of design note 0003 §2: the rest of the character's base mods.

// Behaviour reference: src/Modules/CalcSetup.lua calcs.initEnv (lines 984-1045) @ 0ed218c5

use tc_build::{Build, ConfigValue, Element, Node as XmlNode};
use tc_core::model::{ActorLink, KeywordFlags, ModFlags, ModKind, ModValue};
use tc_data::{ConfigInput, GameData};

use super::new_mod::{
    NewMod, actor_condition, condition, multiplier, not_condition, per_stat, raw, text,
};
use super::tables::{CHARACTER, GAME, Tables};
use crate::{CalcError, DiagnosticKind, InvocationId, OutFamily, Stage, StageCtx, StageId};

/// Stage 4: the rest of the character's base mods (`CalcSetup.lua:984-1045`), and the
/// `Unsupported` diagnostics for the build parts setup does not read.
#[derive(Debug)]
pub(super) struct Character<'d> {
    pub(super) build: &'d Build,
    pub(super) data: &'d GameData,
    pub(super) tables: Tables<'d>,
}

impl Stage for Character<'_> {
    fn id(&self) -> StageId {
        StageId::new("setup.character")
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError> {
        for (mechanic, used) in [
            ("items", self.build.items.as_ref().is_some_and(has_items)),
            ("skills", self.build.skills.as_ref().is_some_and(has_skills)),
            ("party", self.build.party_buffs),
        ] {
            if used {
                ctx.diagnose(DiagnosticKind::Unsupported { mechanic })?;
            }
        }
        for modifier in self.mods()? {
            ctx.add_mod(invocation.actor, modifier.build())?;
        }
        Ok(())
    }
}

impl Character<'_> {
    /// `configInput.resistancePenalty or -60`: the saved input, else the new set's default.
    fn resist_penalty(&self) -> ModValue {
        let name = "resistancePenalty";
        let saved = self.build.config.inputs.get(name).map(|value| match value {
            ConfigValue::Number(number) => ModValue::Number(*number),
            ConfigValue::Text(text) => ModValue::Str(text.as_str().into()),
            ConfigValue::Boolean(flag) => ModValue::Bool(*flag),
        });
        let default = || {
            let inputs = &self.data.config_defaults().inputs;
            inputs.get(name).map(|value| match value {
                ConfigInput::Number(number) => ModValue::Number(*number),
                ConfigInput::Text(text) => ModValue::Str(text.clone()),
                ConfigInput::Boolean(flag) => ModValue::Bool(*flag),
            })
        };
        match saved.or_else(default) {
            Some(ModValue::Bool(false)) | None => ModValue::Number(-60.0),
            Some(value) => value,
        }
    }

    /// The base trap limit: the character constant `base_number_of_traps_allowed`, else
    /// `TrapBaseLimit`, else 0. The data of PoE2 1.0 has neither character constant, so its
    /// limit is 0.
    // Behaviour reference: src/Modules/CalcSetup.lua calcs.initEnv § ActiveTrapLimit @ 0ed218c5,
    // @ d6633d642 (the constant gone, else 0), @ ca83891fd (TrapBaseLimit)
    fn trap_limit(&self) -> Result<f64, CalcError> {
        let character = |key| self.tables.optional_constant(CHARACTER, key);
        Ok(match character("base_number_of_traps_allowed")? {
            Some(limit) => limit,
            None => character("TrapBaseLimit")?.unwrap_or(0.0),
        })
    }

    /// The base mine limit: the character constant `base_number_of_remote_mines_allowed`, else 0,
    /// as for the data of PoE2 1.0.
    // Behaviour reference: src/Modules/CalcSetup.lua calcs.initEnv § ActiveMineLimit @ 0ed218c5,
    // @ d6633d642 (the constant gone, else 0)
    fn mine_limit(&self) -> Result<f64, CalcError> {
        let limit = self
            .tables
            .optional_constant(CHARACTER, "base_number_of_remote_mines_allowed")?;
        Ok(limit.unwrap_or(0.0))
    }

    #[expect(
        clippy::too_many_lines,
        reason = "one row per PoB `NewMod`, in its order"
    )]
    fn mods(&self) -> Result<Vec<NewMod>, CalcError> {
        let character = |key| self.tables.constant(CHARACTER, key);
        let game = |key| self.tables.constant(GAME, key);
        let inc = |name, value| NewMod::new(name, ModKind::Inc, value).source("Base");
        let more = |name, value| NewMod::new(name, ModKind::More, value).source("Base");
        let rampage = || {
            Ok::<_, CalcError>(
                multiplier("Rampage")
                    .limit(character("max_rampage_stacks")? / 20.0)
                    .div(20.0),
            )
        };
        let tailwind = || multiplier("Tailwind").limit(10.0).into();
        let boosted = || condition("AncestrallyBoosted");
        let slam = self.tables.constant("SkillType", "Slam")?;
        let skill_type = |neg: bool| {
            let mut fields = vec![
                ("type", text("SkillType")),
                ("skillType", ModValue::Number(slam)),
            ];
            if neg {
                fields.push(("neg", ModValue::Bool(true)));
            }
            raw(&fields)
        };
        let penalty = self.resist_penalty();
        let mut mods = vec![
            NewMod::base("ManaRegen", self.tables.constant("misc", "ManaRegenBase")?)
                .tags([per_stat("Mana", 1.0), not_condition("NoInherentManaRegen")]),
            NewMod::base(
                "WardRegenPercent",
                game("BaseWardRegenerationPercentPerMinute")? / 60.0,
            ),
            NewMod::base("Spirit", 0.0),
            NewMod::base("Devotion", 0.0),
            NewMod::base("Tribute", 0.0),
            NewMod::base("Evasion", character("base_evasion_rating")?),
            NewMod::base(
                "CritMultiplier",
                character("base_critical_hit_damage_bonus")?,
            ),
            NewMod::base("DotMultiplier", 50.0).tag(condition("CriticalStrike")),
        ];
        for element in ["Fire", "Cold", "Lightning"] {
            let resist = NewMod::new(&format!("{element}Resist"), ModKind::Base, penalty.clone());
            mods.push(resist.source("Base"));
        }
        mods.extend([
            NewMod::base("ChaosResist", 0.0),
            NewMod::base("TotemFireResist", 40.0),
            NewMod::base("TotemColdResist", 40.0),
            NewMod::base("TotemLightningResist", 40.0),
            NewMod::base("TotemChaosResist", 20.0),
            NewMod::base("MaximumFortification", character("base_max_fortification")?),
            NewMod::base("MaximumValour", 50.0),
            NewMod::base("SoulEaterMax", 45.0),
            NewMod::base("Multiplier:IntensityLimit", 3.0),
            NewMod::base("Multiplier:DemonFlameMaximum", 10.0),
            inc("Damage", character("damage_+%_per_10_rampage_stacks")?)
                .tag(rampage()?.into()),
            inc(
                "MovementSpeed",
                character("movement_velocity_+%_per_10_rampage_stacks")?,
            )
            .tag(rampage()?.into()),
            inc("Speed", 5.0)
                .flags(ModFlags::ATTACK)
                .tag(multiplier("SoulEater").into()),
            inc("Speed", 5.0)
                .flags(ModFlags::CAST)
                .tag(multiplier("SoulEater").into()),
            NewMod::base("ActiveTrapLimit", self.trap_limit()?),
            NewMod::base("ActiveMineLimit", self.mine_limit()?),
            NewMod::base("MineThrowCount", 1.0),
            NewMod::base("TrapThrowCount", 1.0),
            NewMod::base("ActiveBrandLimit", 3.0),
            NewMod::base("EnemyCurseLimit", 1.0),
            NewMod::base("EnemyMarkLimit", 1.0),
            NewMod::base("SocketedCursesHexLimitValue", 1.0),
            NewMod::base("ProjectileCount", 1.0),
            NewMod::new(
                "PhysicalHeavyStunBuildup",
                ModKind::More,
                character("physical_hit_damage_stun_multiplier_+%_final_from_ot")?,
            )
            .source("Physical Damage"),
            NewMod::new(
                "EnemyHeavyStunBuildup",
                ModKind::More,
                character("melee_hit_damage_stun_multiplier_+%_final_from_ot")?,
            )
            .source("Melee Damage")
            .flags(ModFlags::MELEE),
            more("AilmentMagnitude", 100.0)
                .keyword_flags(KeywordFlags::BLEED)
                .tags([
                    actor_condition(ActorLink::Enemy, &["Moving", "BleedAggravated"]),
                    not_condition("NoExtraBleedDamageToMovingEnemy"),
                ]),
            NewMod::flag("Condition:BloodStance").tag(not_condition("SandStance")),
            NewMod::flag("Condition:PrideMinEffect").tag(not_condition("PrideMaxEffect")),
            inc("MovementSpeed", 50.0).tag(condition("Sprinting")),
            NewMod::flag("Condition:CanSprint").tag(not_condition("CannotSprint")),
            NewMod::base(
                "PerBrutalTripleDamageChance",
                character("chance_to_deal_triple_damage_%_per_brutal_charge")?,
            ),
            NewMod::base("PerAfflictionAilmentDamage", 8.0),
            NewMod::base("PerAfflictionNonDamageEffect", 8.0),
            NewMod::base(
                "PerAbsorptionElementalEnergyShieldRecoup",
                character(
                    "elemental_damage_taken_goes_to_energy_shield_over_4_seconds_%_per_absorption_charge",
                )?,
            ),
            NewMod::base("CharmLimit", 0.0),
            NewMod::base("ManaDegenPercent", 1.0)
                .tag(multiplier("EffectiveManaBurnStacks").into()),
            NewMod::base("LifeDegenPercent", 1.0).tag(multiplier("WeepingWoundsStacks").into()),
            NewMod::base("WeaponSwapSpeed", character("base_weapon_swap_duration_ms")?),
            inc("Speed", 2.0).flags(ModFlags::ATTACK).tag(tailwind()),
            inc("Speed", 2.0).flags(ModFlags::CAST).tag(tailwind()),
            inc("MovementSpeed", 1.0).tag(tailwind()),
            inc("DeflectEffect", 1.0).tag(tailwind()),
            inc("Evasion", 10.0).tag(tailwind()),
            NewMod::base("SkillSlots", 9.0),
            NewMod::base("MaxLineageCount", 1.0),
            NewMod::base("Multiplier:AncestralBoostEffect", 1.0).tag(boosted()),
            NewMod::base("AncestralBoostMoreDamage", 30.0).tags([
                multiplier("AncestralBoostEffect").into(),
                skill_type(false),
                boosted(),
            ]),
            inc("AncestralBoostAreaOfEffect", 25.0).tags([
                multiplier("AncestralBoostEffect").into(),
                skill_type(false),
                boosted(),
            ]),
            NewMod::base("AdditionalStrikeTarget", 2.0).tags([
                multiplier("AncestralBoostEffect").into(),
                skill_type(true),
                boosted(),
            ]),
            NewMod::new("Condition:Empowered", ModKind::Flag, 1.0)
                .source("Base")
                .tag(boosted()),
        ]);
        Ok(mods)
    }
}

/// Whether the build's `Items` element holds an item.
fn has_items(items: &Element) -> bool {
    children(items).any(|child| child.name == "Item")
}

/// Whether any skill set of the build's `Skills` element holds a socket group.
fn has_skills(skills: &Element) -> bool {
    children(skills).any(|set| children(set).next().is_some())
}

fn children(element: &Element) -> impl Iterator<Item = &Element> {
    element.children.iter().filter_map(|child| match child {
        XmlNode::Element(element) => Some(element),
        _ => None,
    })
}
