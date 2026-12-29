//! The conditions, multipliers and outputs PoB's `calcs.perform` sets before `calcs.defence`
//! that the engine does not model yet, and the scan that reports a defence stage's mods reading
//! them (design note 0004 §6).

// Behaviour reference: CalcPerform.lua calcs.perform § banners, brands, totems, minions, loot,
// flasks and charms (lines 1193-1862), buffs, auras, curses and enemy ailments (lines 1863-3451)
// @ 0ed218c5; the skill buff loop is CalcPerform.lua lines 2343-2360 @ 868135ae

use std::slice;

use tc_core::budget::Counter;
use tc_core::model::{
    Amount, Limit, ModName, ModValue, Modifier, OneOrList, OutputName, StatAmount, StatSet,
    TagKind, VarId, VarSet,
};
use tc_moddb::StoreId;

use super::db::Db;
use crate::{ActorRef, CalcError, DiagnosticKind, OutFamily, OutStat, StageCtx};

/// The `Unsupported` mechanic a read of an unmodelled variable reports.
pub(super) const MECHANIC: &str = "perform.charges_misc_buffs";

/// How a rule names variables: one name, or every name with a prefix or a suffix, for the names
/// PoB builds from a buff's, aura's or curse's name.
#[derive(Clone, Copy, Debug)]
enum Rule {
    Exact(&'static str),
    Prefix(&'static str),
    Suffix(&'static str),
    Affixes(&'static str, &'static str),
}

impl Rule {
    fn matches(self, var: &str) -> bool {
        match self {
            Self::Exact(name) => var == name,
            Self::Prefix(prefix) => var.starts_with(prefix),
            Self::Suffix(suffix) => var.ends_with(suffix),
            Self::Affixes(prefix, suffix) => var.starts_with(prefix) && var.ends_with(suffix),
        }
    }
}

/// The conditions those steps set, on the actor or its enemy: `Using<flask or charm base>` among
/// them, every such base's name ending in `Flask` or `Charm`.
const CONDITIONS: [Rule; 10] = [
    Rule::Exact("HaveCompanion"),
    Rule::Exact("OnlyMinion"),
    Rule::Affixes("Using", "Flask"),
    Rule::Affixes("Using", "Charm"),
    Rule::Exact("Slowed"),
    Rule::Exact("Chilled"),
    Rule::Exact("Shocked"),
    Rule::Exact("AlreadyChilled"),
    Rule::Exact("AlreadyShocked"),
    Rule::Prefix("AffectedBy"),
];

/// The multipliers those steps set, on the actor or its enemy.
const MULTIPLIERS: [Rule; 21] = [
    Rule::Exact("BannerValour"),
    Rule::Exact("ActiveBrand"),
    Rule::Exact("BrandsAttachedToEnemy"),
    Rule::Exact("BrandsAttached"),
    Rule::Exact("HexDoom"),
    Rule::Exact("SummonedMinion"),
    Rule::Exact("MinionPresenceCount"),
    Rule::Exact("PersistentMinionTypes"),
    Rule::Exact("AmmoTypes"),
    Rule::Exact("GrenadeTypes"),
    Rule::Exact("Cruelty"),
    Rule::Exact("BuffOnSelf"),
    Rule::Exact("EmpoweringWarcryCount"),
    Rule::Exact("CurseOnSelf"),
    Rule::Exact("ImpaleStacks"),
    Rule::Exact("ChillEffect"),
    Rule::Exact("ShockEffect"),
    Rule::Exact("100msEarthquakeDuration"),
    Rule::Suffix("Stack"),
    Rule::Suffix("MaxStages"),
    Rule::Suffix("StageAfterFirst"),
];

const CHARGE_MULTIPLIERS: [Rule; 20] = [
    Rule::Exact("PowerCharge"),
    Rule::Exact("PowerChargeMax"),
    Rule::Exact("RemovablePowerCharge"),
    Rule::Exact("FrenzyCharge"),
    Rule::Exact("RemovableFrenzyCharge"),
    Rule::Exact("EnduranceCharge"),
    Rule::Exact("RemovableEnduranceCharge"),
    Rule::Exact("TotalCharges"),
    Rule::Exact("RemovableTotalCharges"),
    Rule::Exact("SiphoningCharge"),
    Rule::Exact("ChallengerCharge"),
    Rule::Exact("BlitzCharge"),
    Rule::Exact("InspirationCharge"),
    Rule::Exact("GhostShroud"),
    Rule::Exact("CrabBarrier"),
    Rule::Exact("BrutalCharge"),
    Rule::Exact("AbsorptionCharge"),
    Rule::Exact("AfflictionCharge"),
    Rule::Exact("BloodCharge"),
    Rule::Exact("SpiritCharge"),
];

/// The outputs those steps write, which `PerStat`, `PercentStat` and `StatThreshold` tags read
/// through `GetStat`: loot, flask and charm values, every `…Limit` (hex doom, minions, charms,
/// the enemy's curses and marks) but the totems' ([`MODELLED`]), the chill and shock values,
/// and the attribute requirements (`Req<attr>…`, `<attr>RequirementsOn<slot>`). `EmptyCharms`
/// is modelled (`perform::charms`); the early `Spirit` is the pool stage's own output.
const OUTPUTS: [Rule; 23] = [
    Rule::Exact("EffectiveLootRarityMod"),
    Rule::Exact("LootQuantityNormalEnemies"),
    Rule::Exact("LootRarityMagicEnemies"),
    Rule::Exact("HasBonechill"),
    Rule::Exact("FlaskEffect"),
    Rule::Exact("FlaskChargeGen"),
    Rule::Exact("LifeFlaskChargeGen"),
    Rule::Exact("ManaFlaskChargeGen"),
    Rule::Exact("UtilityFlaskChargeGen"),
    Rule::Exact("CharmEffect"),
    Rule::Suffix("Limit"),
    Rule::Exact("GlobalGemAttributeRequirements"),
    Rule::Exact("GlobalItemAttributeRequirements"),
    Rule::Exact("GlobalWeaponAttributeRequirements"),
    Rule::Exact("ShockStackCount"),
    Rule::Exact("CurrentChill"),
    Rule::Exact("CurrentShock"),
    Rule::Exact("MaximumChill"),
    Rule::Exact("MaximumShock"),
    Rule::Prefix("Req"),
    Rule::Prefix("StrRequirementsOn"),
    Rule::Prefix("DexRequirementsOn"),
    Rule::Prefix("IntRequirementsOn"),
];

/// The conditions `calcs.perform` sets before its buff loop that the engine does not model:
/// the minion-only condition, and `Using<flask or charm base>`.
const BEFORE_BUFFS_CONDITIONS: [Rule; 3] = [
    Rule::Exact("OnlyMinion"),
    Rule::Affixes("Using", "Flask"),
    Rule::Affixes("Using", "Charm"),
];

/// The multipliers `calcs.perform` sets before its buff loop that the engine does not model:
/// banners, brands, hex doom and minions.
const BEFORE_BUFFS_MULTIPLIERS: [Rule; 10] = [
    Rule::Exact("BannerValour"),
    Rule::Exact("ActiveBrand"),
    Rule::Exact("BrandsAttachedToEnemy"),
    Rule::Exact("BrandsAttached"),
    Rule::Exact("HexDoom"),
    Rule::Exact("SummonedMinion"),
    Rule::Exact("MinionPresenceCount"),
    Rule::Exact("PersistentMinionTypes"),
    Rule::Exact("AmmoTypes"),
    Rule::Exact("GrenadeTypes"),
];

/// The outputs `calcs.perform` writes before its buff loop that the engine does not model:
/// loot, flask and charm values, every `…Limit` but the totems' and the global attribute
/// requirements.
const BEFORE_BUFFS_OUTPUTS: [Rule; 14] = [
    Rule::Exact("HasBonechill"),
    Rule::Exact("EffectiveLootRarityMod"),
    Rule::Exact("LootQuantityNormalEnemies"),
    Rule::Exact("LootRarityMagicEnemies"),
    Rule::Exact("FlaskEffect"),
    Rule::Exact("FlaskChargeGen"),
    Rule::Exact("LifeFlaskChargeGen"),
    Rule::Exact("ManaFlaskChargeGen"),
    Rule::Exact("UtilityFlaskChargeGen"),
    Rule::Exact("CharmEffect"),
    Rule::Suffix("Limit"),
    Rule::Exact("GlobalGemAttributeRequirements"),
    Rule::Exact("GlobalItemAttributeRequirements"),
    Rule::Exact("GlobalWeaponAttributeRequirements"),
];

/// Names the rules match that no step sets: the config sets the Faerie Fire stacks and Glorious
/// Madness, and nothing sets `PoisonStack`. Setup's Base and config mods read all three.
const NOT_SET: [&str; 3] = [
    "FaerieFireStack",
    "PoisonStack",
    "AffectedByGloriousMadness",
];

/// What a tag may read, by the kind of name: each test says whether the name counts.
pub(in crate::stages) struct Reads<'r> {
    /// Conditions, read by `Condition` and `ActorCondition` tags.
    pub(in crate::stages) condition: &'r dyn Fn(&str) -> bool,
    /// Multipliers, read by `Multiplier` and `MultiplierThreshold` tags, and as `divVar`,
    /// `limitVar` (a `Limit` tag's too), `thresholdVar` and `percentVar` values.
    pub(in crate::stages) multiplier: &'r dyn Fn(&str) -> bool,
    /// Outputs, read through `GetStat` by `PerStat`, `PercentStat` and `StatThreshold` tags.
    pub(in crate::stages) output: &'r dyn Fn(&str) -> bool,
}

impl Reads<'_> {
    /// Whether `kind` reads a name that counts.
    fn tag(&self, kind: &TagKind) -> bool {
        let amount = |amount: &Amount| match amount {
            Amount::Var(var) => (self.multiplier)(var.pob_name()),
            Amount::Value(_) => false,
        };
        let limit =
            |limit: &Option<Limit>| limit.as_ref().is_some_and(|limit| amount(&limit.amount));
        let var = |var: &Option<VarId>| {
            var.as_ref()
                .is_some_and(|var| (self.multiplier)(var.pob_name()))
        };
        let conditions = |vars: &VarSet| any(vars, self.condition, VarId::pob_name);
        let multipliers = |vars: &VarSet| any(vars, self.multiplier, VarId::pob_name);
        let outputs = |stats: &StatSet| any(stats, self.output, OutputName::pob_name);
        match kind {
            TagKind::Condition(tag) => conditions(&tag.vars),
            TagKind::ActorCondition(tag) => tag.vars.as_ref().is_some_and(conditions),
            TagKind::Multiplier(tag) => {
                multipliers(&tag.vars) || var(&tag.div_var) || limit(&tag.limit)
            }
            TagKind::MultiplierThreshold(tag) => multipliers(&tag.vars) || amount(&tag.threshold),
            TagKind::PerStat(tag) => outputs(&tag.stats) || var(&tag.div_var) || limit(&tag.limit),
            TagKind::PercentStat(tag) => {
                outputs(&tag.stats) || tag.percent.as_ref().is_some_and(amount) || limit(&tag.limit)
            }
            TagKind::StatThreshold(tag) => {
                let threshold = match &tag.threshold {
                    StatAmount::Stat(stat) => (self.output)(stat.pob_name()),
                    StatAmount::Value(_) => false,
                };
                threshold
                    || outputs(&tag.stats)
                    || tag.threshold_percent.as_ref().is_some_and(amount)
            }
            TagKind::Limit(tag) => amount(&tag.amount),
            TagKind::SkillType(_)
            | TagKind::SkillName(_)
            | TagKind::SkillId(_)
            | TagKind::SkillPart(_)
            | TagKind::SlotName(_)
            | TagKind::GemTag(_)
            | TagKind::MonsterTag(_)
            | TagKind::BaseFlag(_)
            | TagKind::ModFlagOr(_)
            | TagKind::KeywordFlagAnd(_)
            | TagKind::DistanceRamp(_)
            | TagKind::SocketedIn(_)
            | TagKind::ItemCondition(_)
            | TagKind::Global
            | TagKind::GlobalEffect(_)
            | TagKind::IgnoreCond
            | TagKind::Unknown(_) => false,
        }
    }

    /// Whether `modifier`, or a mod nested in its value, has a tag that reads a name that counts.
    pub(in crate::stages) fn modifier(&self, modifier: &Modifier) -> bool {
        let mut next = Some(modifier);
        while let Some(modifier) = next {
            if modifier.tags.iter().any(|tag| self.tag(&tag.kind)) {
                return true;
            }
            next = match &modifier.value {
                ModValue::Table(table) => table.nested_mod(),
                _ => None,
            };
        }
        false
    }
}

/// Whether a mod of the store `store` itself named one of `names` (stat names), or a mod nested
/// in it, reads a name that counts for `reads(name)`, which gives the test for mods of that
/// name. Charges a `ModEvals` per name and per mod it visits, before visiting it.
pub(super) fn any_read<'r>(
    ctx: &mut StageCtx<'_>,
    store: StoreId,
    names: &[&str],
    reads: impl Fn(&'static str) -> Reads<'r>,
) -> Result<bool, CalcError> {
    any_mod(ctx, store, names, |name, modifier| {
        reads(name).modifier(modifier)
    })
}

/// Whether `test(name, mod)` holds for a mod of the store `store` itself (a ModDB or a ModList)
/// named one of `names` (stat names). Charges a `ModEvals` per name of a ModDB and per mod it
/// visits, before visiting it.
pub(super) fn any_mod(
    ctx: &mut StageCtx<'_>,
    store: StoreId,
    names: &[&str],
    mut test: impl FnMut(&'static str, &Modifier) -> bool,
) -> Result<bool, CalcError> {
    let named = |modifier: &Modifier| match &modifier.name {
        ModName::Stat(stat) => Some(stat.pob_name()).filter(|name| names.contains(name)),
        ModName::Condition(_) | ModName::Multiplier(_) => None,
    };
    ctx.query(|world, budget| {
        if let Ok(mods) = world.list_mods(store) {
            for modifier in mods {
                budget.charge_iter(Counter::ModEvals, 1)?;
                if named(modifier).is_some_and(|name| test(name, modifier)) {
                    return Ok(true);
                }
            }
            return Ok(false);
        }
        for (name, bucket) in world.buckets(store)? {
            budget.charge_iter(Counter::ModEvals, 1)?;
            let ModName::Stat(stat) = name else {
                continue;
            };
            let name = stat.pob_name();
            if !names.contains(&name) {
                continue;
            }
            for modifier in bucket {
                budget.charge_iter(Counter::ModEvals, 1)?;
                if test(name, modifier) {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    })
}

/// Whether a mod of the store `store` itself named one of `names` reads a condition,
/// multiplier or output of [`CONDITIONS`], [`MULTIPLIERS`] or [`OUTPUTS`].
pub(super) fn store_reads_unmodelled(
    ctx: &mut StageCtx<'_>,
    store: StoreId,
    names: &[&str],
) -> Result<bool, CalcError> {
    any_read(ctx, store, names, |_| unmodelled())
}

/// Reports [`MECHANIC`] unsupported, once, when a mod of the actor named one of `names` (the stat
/// names a defence stage queries) reads a condition, multiplier or output of [`CONDITIONS`],
/// [`MULTIPLIERS`] or [`OUTPUTS`].
pub(super) fn report_reads(
    ctx: &mut StageCtx<'_>,
    db: Db,
    names: &[&str],
) -> Result<(), CalcError> {
    report_reads_also(ctx, db, names, &|_| false, &|_| false)
}

pub(super) fn report_reads_before_charges(
    ctx: &mut StageCtx<'_>,
    db: Db,
    names: &[&str],
) -> Result<(), CalcError> {
    let multiplier = |name: &str| matches(name, &CHARGE_MULTIPLIERS);
    let output = |name: &str| {
        OutStat::from_pob(name).is_some_and(|stat| stat.family() == OutFamily::Charges)
    };
    report_reads_also(ctx, db, names, &multiplier, &output)
}

fn report_reads_also(
    ctx: &mut StageCtx<'_>,
    db: Db,
    names: &[&str],
    multiplier: &dyn Fn(&str) -> bool,
    output: &dyn Fn(&str) -> bool,
) -> Result<(), CalcError> {
    let condition = |name: &str| !NOT_SET.contains(&name) && matches(name, &CONDITIONS);
    let multiplier =
        |name: &str| (!NOT_SET.contains(&name) && matches(name, &MULTIPLIERS)) || multiplier(name);
    let output = |name: &str| is_output(name) || output(name);
    let unmodelled = |_| Reads {
        condition: &condition,
        multiplier: &multiplier,
        output: &output,
    };
    let unmodelled = any_read(ctx, db.store(), names, unmodelled)?;
    report_if(ctx, unmodelled)
}

/// Reports [`MECHANIC`] unsupported when `unmodelled` holds.
pub(super) fn report_if(ctx: &mut StageCtx<'_>, unmodelled: bool) -> Result<(), CalcError> {
    if unmodelled {
        ctx.diagnose(DiagnosticKind::Unsupported { mechanic: MECHANIC })?;
    }
    Ok(())
}

pub(super) fn reads_in_own_tags(
    ctx: &mut StageCtx<'_>,
    actor: ActorRef,
    stat: &str,
) -> Result<bool, CalcError> {
    let reads = unmodelled();
    let store = ctx.state().mod_db(actor)?;
    ctx.query(|world, budget| {
        for (name, bucket) in world.buckets(store)? {
            budget.charge_iter(Counter::ModEvals, 1)?;
            if !matches!(name, ModName::Stat(name) if name.pob_name() == stat) {
                continue;
            }
            for modifier in bucket {
                budget.charge_iter(Counter::ModEvals, 1)?;
                if modifier.tags.iter().any(|tag| reads.tag(&tag.kind)) {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    })
}

/// Whether one of `mods`, which a stage before `perform.charges` adds, reads a condition,
/// multiplier or output of [`CONDITIONS`], [`MULTIPLIERS`] or [`OUTPUTS`], or a charge
/// multiplier or output.
pub(super) fn added_reads<'m>(
    ctx: &mut StageCtx<'_>,
    mods: impl IntoIterator<Item = &'m Modifier>,
) -> Result<bool, CalcError> {
    let reads = unmodelled_before_charges();
    let mut any = false;
    for modifier in mods {
        ctx.charge_iter(1)?;
        any = any || reads.modifier(modifier);
    }
    Ok(any)
}

/// Whether a mod named one of `names` in one of `stores` or their parents reads a variable
/// `calcs.perform` sets before its buff loop and the engine does not model. Charges and
/// `doActorMisc` come after the loop, so their variables are rightly unset there.
pub(super) fn reads_before_buff_loop(
    ctx: &mut StageCtx<'_>,
    stores: &[StoreId],
    names: &[&str],
) -> Result<bool, CalcError> {
    fn condition(name: &str) -> bool {
        matches(name, &BEFORE_BUFFS_CONDITIONS)
    }
    fn multiplier(name: &str) -> bool {
        matches(name, &BEFORE_BUFFS_MULTIPLIERS)
    }
    fn output(name: &str) -> bool {
        matches(name, &BEFORE_BUFFS_OUTPUTS)
    }
    let reads = Reads {
        condition: &condition,
        multiplier: &multiplier,
        output: &output,
    };
    any_read_in(ctx, stores, names, &reads)
}

/// Whether a mod named one of `names` in one of `stores` or their parents reads a condition,
/// multiplier or output of [`CONDITIONS`], [`MULTIPLIERS`] or [`OUTPUTS`], or a charge
/// multiplier or output.
pub(super) fn reads_unmodelled(
    ctx: &mut StageCtx<'_>,
    stores: &[StoreId],
    names: &[&str],
) -> Result<bool, CalcError> {
    any_read_in(ctx, stores, names, &unmodelled_before_charges())
}

/// Whether a mod named one of `names` in one of `stores`, ModDBs or ModLists, or in a parent of
/// one, reads a name that counts for `reads`. Charges a `ModEvals` per store and per mod it
/// visits.
fn any_read_in(
    ctx: &mut StageCtx<'_>,
    stores: &[StoreId],
    names: &[&str],
    reads: &Reads<'_>,
) -> Result<bool, CalcError> {
    let named = |name: &ModName| match name {
        ModName::Stat(stat) => names.contains(&stat.pob_name()),
        ModName::Condition(_) | ModName::Multiplier(_) => false,
    };
    ctx.query(|world, budget| {
        let mut seen: Vec<StoreId> = Vec::new();
        for &first in stores {
            let mut next = Some(first);
            while let Some(store) = next.filter(|store| !seen.contains(store)) {
                budget.charge_iter(Counter::ModEvals, 1)?;
                seen.push(store);
                let mods: Vec<&Modifier> = match world.list_mods(store) {
                    Ok(mods) => mods.iter().filter(|m| named(&m.name)).collect(),
                    Err(_) => (world.buckets(store)?)
                        .filter(|(name, _)| named(name))
                        .flat_map(|(_, bucket)| bucket)
                        .collect(),
                };
                for modifier in mods {
                    budget.charge_iter(Counter::ModEvals, 1)?;
                    if reads.modifier(modifier) {
                        return Ok(true);
                    }
                }
                next = world.parent_of(store)?;
            }
        }
        Ok(false)
    })
}

/// [`unmodelled`], and the charge multipliers and outputs, which `perform.charges` sets later.
fn unmodelled_before_charges() -> Reads<'static> {
    fn multiplier(name: &str) -> bool {
        (!NOT_SET.contains(&name) && matches(name, &MULTIPLIERS))
            || matches(name, &CHARGE_MULTIPLIERS)
    }
    fn output(name: &str) -> bool {
        is_output(name)
            || OutStat::from_pob(name).is_some_and(|stat| stat.family() == OutFamily::Charges)
    }
    Reads {
        multiplier: &multiplier,
        output: &output,
        ..unmodelled()
    }
}

/// The reads of a variable no step before `calcs.defence` sets yet.
fn unmodelled() -> Reads<'static> {
    fn condition(name: &str) -> bool {
        !NOT_SET.contains(&name) && matches(name, &CONDITIONS)
    }
    fn multiplier(name: &str) -> bool {
        !NOT_SET.contains(&name) && matches(name, &MULTIPLIERS)
    }
    Reads {
        condition: &condition,
        multiplier: &multiplier,
        output: &is_output,
    }
}

/// Whether `name` is an output of [`OUTPUTS`], which a step before `calcs.defence` writes.
pub(super) fn is_output(name: &str) -> bool {
    matches(name, &OUTPUTS)
}

/// The stat names among `names`, as [`report_reads`] takes them.
pub(super) fn stat_names<'n>(names: impl IntoIterator<Item = &'n ModName>) -> Box<[&'static str]> {
    let stats = names.into_iter().filter_map(|name| match name {
        ModName::Stat(stat) => Some(stat.pob_name()),
        ModName::Condition(_) | ModName::Multiplier(_) => None,
    });
    stats.collect()
}

/// Whether a name of `set`, as `name` gives it, counts for `counts`.
fn any<T>(set: &OneOrList<T>, counts: &dyn Fn(&str) -> bool, name: fn(&T) -> &'static str) -> bool {
    let items = match set {
        OneOrList::One(item) => slice::from_ref(item),
        OneOrList::List(items) => items,
    };
    items.iter().any(|item| counts(name(item)))
}

/// The names the rules match that a modelled step sets: the totem limit (`perform::totems`).
const MODELLED: [&str; 1] = ["ActiveTotemLimit"];

fn matches(name: &str, rules: &[Rule]) -> bool {
    !MODELLED.contains(&name) && rules.iter().any(|rule| rule.matches(name))
}
