//! Stage 10, `setup.skills`: the virtuous mote multipliers and the skill diagnostics.

// Behaviour reference: src/Modules/CalcSetup.lua modDBHasThornsDamage (lines 736-749),
// calcs.initEnv (lines 2094, 2606-2609, 2666-2669), src/Classes/ItemsTab.lua GetWeaponSetCount
// (lines 1607-1611) @ 868135ae

use tc_core::budget::Counter;
use tc_core::model::{ModFlags, ModKind, ModName, VarId};
use tc_moddb::QueryCfg;

use crate::stages::setup::Setup;
use crate::{
    ActorRef, CalcError, DiagnosticKind, InvocationId, OutFamily, Stage, StageCtx, StageId,
};

/// The damage stats a thorns mod adds to.
const THORNS_STATS: [&str; 10] = [
    "PhysicalMin",
    "PhysicalMax",
    "FireMin",
    "FireMax",
    "ColdMin",
    "ColdMax",
    "LightningMin",
    "LightningMax",
    "ChaosMin",
    "ChaosMax",
];

/// Sets the actor's `StrengthMoteSkillCount`, `DexterityMoteSkillCount` and
/// `IntelligenceMoteSkillCount` multipliers, and reports each skill mechanic the build uses that
/// the engine does not model.
#[derive(Debug)]
pub(in crate::stages::setup) struct SkillsStage<'d> {
    /// The resolved setup, whose skill setup the stage reads.
    pub(in crate::stages::setup) setup: &'d Setup<'d>,
}

impl Stage for SkillsStage<'_> {
    fn id(&self) -> StageId {
        StageId::new("setup.skills")
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError> {
        let actor = invocation.actor;
        let skills = self.setup.skills();
        let motes = skills.motes();
        for (name, count) in [
            ("StrengthMoteSkillCount", motes.strength),
            ("DexterityMoteSkillCount", motes.dexterity),
            ("IntelligenceMoteSkillCount", motes.intelligence),
        ] {
            ctx.set_multiplier(actor, VarId::from_pob(name), count)?;
        }
        let mut mechanics = skills.unsupported().to_vec();
        if !mechanics.contains(&"skills.thorns") && has_thorns_damage(ctx, actor)? {
            mechanics.push("skills.thorns");
        }
        if skills.third_set_contexts
            && !mechanics.contains(&"skills.weapon_set_contexts")
            && has_third_set(ctx, actor)?
        {
            mechanics.push("skills.weapon_set_contexts");
        }
        for mechanic in mechanics {
            ctx.diagnose(DiagnosticKind::Unsupported { mechanic })?;
        }
        Ok(())
    }
}

/// `modDBHasThornsDamage`: whether the actor's ModDb holds a `BASE` mod with the `Thorns` flag
/// on a damage stat, whatever its tags. Charges a `ModEvals` per name and per mod it visits.
fn has_thorns_damage(ctx: &mut StageCtx<'_>, actor: ActorRef) -> Result<bool, CalcError> {
    let store = ctx.state().mod_db(actor)?;
    ctx.query(|world, budget| {
        for (name, bucket) in world.buckets(store)? {
            budget.charge_iter(Counter::ModEvals, 1)?;
            let ModName::Stat(stat) = name else {
                continue;
            };
            if !THORNS_STATS.contains(&stat.pob_name()) {
                continue;
            }
            for modifier in bucket {
                budget.charge_iter(Counter::ModEvals, 1)?;
                if modifier.kind == ModKind::Base && modifier.flags.contains(ModFlags::THORNS) {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    })
}

/// `modDB:Flag(nil, "AdditionalWeaponSet")`.
fn has_third_set(ctx: &mut StageCtx<'_>, actor: ActorRef) -> Result<bool, CalcError> {
    let store = ctx.state().mod_db(actor)?;
    let names = [ModName::from_pob("AdditionalWeaponSet")];
    ctx.query(|world, budget| world.flag(store, &QueryCfg::default(), &names, budget))
}
