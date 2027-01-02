//! The conditions, multipliers and outputs PoB's `calcs.perform` sets before `calcs.defence`
//! that the engine does not model yet, and the scan that reports a defence stage's mods reading
//! them (design note 0004 §6).

// Behaviour reference: CalcPerform.lua calcs.perform § banners, brands, totems, minions, loot,
// flasks and charms (lines 1193-1862), buffs, auras, curses and enemy ailments (lines 1863-3451)
// @ 0ed218c5; the skill buff loop is CalcPerform.lua lines 2343-2360 @ 868135ae

use std::cell::Cell;
use std::slice;

use tc_core::budget::{Counter, RequestBudget};
use tc_core::model::{
    Amount, Limit, ModName, ModValue, Modifier, OneOrList, OutputName, StatAmount, StatSet,
    TagKind, VarId, VarSet,
};

use tc_moddb::{StoreId, World};

use super::db::Db;
use crate::{ActorRef, CalcError, DiagnosticKind, OutFamily, OutStat, StageCtx};

/// The `Unsupported` mechanic a read of an unmodelled variable reports.
pub(in crate::stages) const MECHANIC: &str = "perform.charges_misc_buffs";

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
const CONDITIONS: [Rule; 13] = [
    Rule::Exact("HaveCompanion"),
    Rule::Exact("OnlyMinion"),
    Rule::Affixes("Using", "Flask"),
    Rule::Affixes("Using", "Charm"),
    Rule::Exact("Slowed"),
    Rule::Exact("Cursed"),
    Rule::Exact("Marked"),
    Rule::Exact("Chilled"),
    Rule::Exact("Shocked"),
    Rule::Exact("AlreadyChilled"),
    Rule::Exact("AlreadyShocked"),
    Rule::Prefix("AffectedBy"),
    Rule::Prefix("SelfCast"),
];

/// The conditions of [`CONDITIONS`] the scan skips: PoB sets them only from a config option
/// (reported as `config.options`), and the config's defaults add mods reading them to every build.
const CONDITIONS_EXCEPT: [&str; 1] = ["AffectedByGloriousMadness"];

/// The multipliers those steps set, on the actor or its enemy.
const MULTIPLIERS: [Rule; 25] = [
    Rule::Exact("BannerValour"),
    Rule::Exact("ActiveBrand"),
    Rule::Exact("BrandsAttachedToEnemy"),
    Rule::Exact("BrandsAttached"),
    Rule::Exact("TotemsSummoned"),
    Rule::Exact("HexDoom"),
    Rule::Exact("SummonedMinion"),
    Rule::Exact("MinionPresenceCount"),
    Rule::Exact("PersistentMinionTypes"),
    Rule::Exact("AmmoTypes"),
    Rule::Exact("GrenadeTypes"),
    Rule::Exact("Cruelty"),
    Rule::Exact("BuffOnSelf"),
    Rule::Exact("Herald"),
    Rule::Exact("AuraAffectingSelf"),
    Rule::Exact("EmpoweringWarcryCount"),
    Rule::Exact("CurseOnSelf"),
    Rule::Exact("CurseOnEnemy"),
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
/// through `GetStat`: loot, flask and charm values, every `…Limit` (totems, hex doom, minions,
/// charms, the enemy's curses and marks), the chill and shock values, and the attribute
/// requirements (`Req<attr>…`, `<attr>RequirementsOn<slot>`). `EmptyCharms` is modelled
/// (`perform::charms`); the early `Spirit` is the pool stage's own output.
const OUTPUTS: [Rule; 24] = [
    Rule::Exact("EffectiveLootRarityMod"),
    Rule::Exact("LootQuantityNormalEnemies"),
    Rule::Exact("LootRarityMagicEnemies"),
    Rule::Exact("TotemsSummoned"),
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

/// Multipliers that their step sets only when the actor's store chain holds a mod of one of the
/// names given, as PoB checks first: Soul Eater (`CalcPerform.lua:1048-1050`),
/// which setup's Base `Speed` mods read for every player.
const GATES: [(&str, &[&str]); 1] = [("SoulEater", &["Condition:CanHaveSoulEater"])];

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

/// Whether a mod of the actor named one of `names` (stat names), or a mod nested in it, reads a
/// name that counts for `reads(name)`, which gives the test for mods of that name. Charges a
/// `ModEvals` per name and per mod it visits, before visiting it.
pub(super) fn any_read<'r>(
    ctx: &mut StageCtx<'_>,
    db: Db,
    names: &[&str],
    reads: impl Fn(&'static str) -> Reads<'r>,
) -> Result<bool, CalcError> {
    let store = ctx.state().mod_db(db.actor)?;
    ctx.query(|world, budget| {
        for (name, bucket) in world.buckets(store)? {
            budget.charge_iter(Counter::ModEvals, 1)?;
            let ModName::Stat(stat) = name else {
                continue;
            };
            let name = stat.pob_name();
            if !names.contains(&name) {
                continue;
            }
            let reads = reads(name);
            for modifier in bucket {
                budget.charge_iter(Counter::ModEvals, 1)?;
                if reads.modifier(modifier) {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    })
}

/// Whether a mod named `name` in `store` or a store it inherits from, or a mod nested in one,
/// reads a condition, multiplier or output of [`CONDITIONS`], [`MULTIPLIERS`] or [`OUTPUTS`].
/// Charges a `ModEvals` per mod of a mod list and per name and named mod of a ModDb it visits,
/// before visiting it.
pub(in crate::stages) fn chain_reads(
    world: &World,
    store: StoreId,
    name: &ModName,
    budget: &mut RequestBudget,
) -> Result<bool, tc_moddb::Error> {
    let triggers = GATES.map(|(_, names)| names.iter().map(|name| ModName::from_pob(name)));
    let triggers = triggers.map(Iterator::collect::<Vec<_>>);
    let (pending, mut held) = (
        [const { Cell::new(false) }; GATES.len()],
        [false; GATES.len()],
    );
    let mut hold = |name: &ModName| {
        for (held, triggers) in held.iter_mut().zip(&triggers) {
            *held |= triggers.contains(name);
        }
    };
    let condition = |var: &str| !NOT_SET.contains(&var) && matches(var, &CONDITIONS);
    let multiplier = |var: &str| {
        let gate = GATES
            .iter()
            .zip(&pending)
            .find(|((gated, _), _)| *gated == var);
        if let Some((_, pending)) = gate {
            pending.set(true);
        }
        gate.is_none() && !NOT_SET.contains(&var) && matches(var, &MULTIPLIERS)
    };
    let reads = Reads {
        condition: &condition,
        multiplier: &multiplier,
        output: &is_output,
    };
    let mut next = Some(store);
    while let Some(store) = next {
        let found = match world.list_mods(store) {
            Ok(list) => {
                let mods = list.iter().inspect(|modifier| hold(&modifier.name));
                any_named(mods, name, &reads, budget)?
            }
            Err(tc_moddb::Error::NotAModList) => {
                let mut named = None;
                for (held, bucket) in world.buckets(store)? {
                    budget.charge_iter(Counter::ModEvals, 1)?;
                    let mut bucket = bucket.peekable();
                    if bucket.peek().is_some() {
                        hold(held);
                    }
                    if held == name {
                        named = Some(bucket);
                    }
                }
                any_named(named.into_iter().flatten(), name, &reads, budget)?
            }
            Err(err) => return Err(err),
        };
        if found {
            return Ok(true);
        }
        next = world.parent_of(store)?;
    }
    Ok(pending
        .iter()
        .zip(held)
        .any(|(pending, held)| pending.get() && held))
}

/// Whether a mod of `mods` named `name` reads a name that counts for `reads`. Charges a
/// `ModEvals` per mod it visits, before visiting it.
fn any_named<'m>(
    mods: impl Iterator<Item = &'m Modifier>,
    name: &ModName,
    reads: &Reads<'_>,
    budget: &mut RequestBudget,
) -> Result<bool, tc_moddb::Error> {
    for modifier in mods {
        budget.charge_iter(Counter::ModEvals, 1)?;
        if modifier.name == *name && reads.modifier(modifier) {
            return Ok(true);
        }
    }
    Ok(false)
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
    let condition = |name: &str| {
        !NOT_SET.contains(&name) && matches(name, &CONDITIONS) && !CONDITIONS_EXCEPT.contains(&name)
    };
    let multiplier =
        |name: &str| (!NOT_SET.contains(&name) && matches(name, &MULTIPLIERS)) || multiplier(name);
    let output = |name: &str| is_output(name) || output(name);
    let unmodelled = |_| Reads {
        condition: &condition,
        multiplier: &multiplier,
        output: &output,
    };
    if any_read(ctx, db, names, unmodelled)? {
        ctx.diagnose(DiagnosticKind::Unsupported { mechanic: MECHANIC })?;
    }
    Ok(())
}

/// Reports [`MECHANIC`] unsupported when one of the player's active skills has a buff, an aura,
/// a curse or another effect, which `calcs.perform` would apply.
pub(super) fn report_skill_buffs(ctx: &mut StageCtx<'_>, db: Db) -> Result<(), CalcError> {
    if db.actor != ActorRef::Player {
        return Ok(());
    }
    let state = ctx.state();
    let skills = (state.effects().iter().map(|effect| &effect.skill)).chain(state.default_skill());
    if skills.into_iter().any(|skill| !skill.buffs.is_empty()) {
        ctx.diagnose(DiagnosticKind::Unsupported { mechanic: MECHANIC })?;
    }
    Ok(())
}

pub(super) fn reads_in_own_tags(
    ctx: &mut StageCtx<'_>,
    actor: ActorRef,
    stat: &str,
) -> Result<bool, CalcError> {
    let condition = |name: &str| !NOT_SET.contains(&name) && matches(name, &CONDITIONS);
    let multiplier = |name: &str| !NOT_SET.contains(&name) && matches(name, &MULTIPLIERS);
    let reads = Reads {
        condition: &condition,
        multiplier: &multiplier,
        output: &is_output,
    };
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

fn matches(name: &str, rules: &[Rule]) -> bool {
    rules.iter().any(|rule| rule.matches(name))
}

#[cfg(test)]
mod tests {
    use tc_core::canon;
    use tc_moddb::{Precision, StoreClass};

    use super::*;

    fn modifier(name: &str, var: &str) -> Modifier {
        let json = format!(
            r##"{{"#1":{{"type":"Multiplier","var":"{var}"}},"flags":0,"keywordFlags":0,"name":"{name}","type":"BASE","value":1}}"##
        );
        Modifier::try_from(&canon::decode(json.as_bytes()).unwrap()).unwrap()
    }

    /// A mod list holding `list`, under a ModDb holding `db`.
    fn chain(list: &[Modifier], db: &[Modifier]) -> (World, StoreId) {
        let budget = &mut RequestBudget::default();
        let mut world = World::new(Precision::new(2).unwrap());
        let actor = world.add_actor(budget).unwrap();
        let parent = world.add_store(actor, StoreClass::ModDb, budget).unwrap();
        let child = world
            .add_child_store(parent, StoreClass::ModList, budget)
            .unwrap();
        for (store, mods) in [(child, list), (parent, db)] {
            for modifier in mods {
                world.add_mod(store, modifier.clone(), budget).unwrap();
            }
        }
        (world, child)
    }

    /// Whether the chain reads an unmodelled variable through `name`, and the `ModEvals` charged.
    fn scan(world: &World, store: StoreId, name: &str) -> (bool, u64) {
        let mut budget = RequestBudget::default();
        let name = ModName::from_pob(name);
        let found = chain_reads(world, store, &name, &mut budget).unwrap();
        (found, budget.used(Counter::ModEvals))
    }

    #[test]
    fn chain_reads_charges_every_list_mod_then_each_db_name_and_named_mod() {
        let list = [modifier("Damage", "Level"), modifier("Life", "Cruelty")];
        let db = [
            modifier("Damage", "Level"),
            modifier("Damage", "Cruelty"),
            modifier("Mana", "Level"),
        ];
        let (world, store) = chain(&list, &db);
        assert_eq!(scan(&world, store, "Damage"), (true, 2 + 2 + 2));
        assert_eq!(scan(&world, store, "Mana"), (false, 2 + 2 + 1));
        assert_eq!(scan(&world, store, "Life"), (true, 2));
    }

    #[test]
    fn chain_reads_soul_eater_only_with_can_have_soul_eater_along_the_chain() {
        let speed = modifier("Speed", "SoulEater");
        let can_have = modifier("Condition:CanHaveSoulEater", "Level");
        let read = |list: &[Modifier], db: &[Modifier]| {
            let (world, store) = chain(list, db);
            scan(&world, store, "Speed").0
        };
        assert!(!read(slice::from_ref(&speed), &[]));
        assert!(read(slice::from_ref(&speed), slice::from_ref(&can_have)));
        assert!(read(&[speed, can_have], &[]));
    }

    #[test]
    fn chain_reads_skips_the_stacks_no_step_sets() {
        let list = [
            modifier("DamageGainAsRandom", "FaerieFireStack"),
            modifier("Condition:Poisoned", "PoisonStack"),
            modifier("Damage", "WitheredStack"),
            Modifier::try_from(&canon::decode(br##"{"#1":{"type":"Condition","var":"AffectedByGloriousMadness"},"flags":0,"keywordFlags":0,"name":"ActionSpeed","type":"INC","value":1}"##).unwrap()).unwrap(),
        ];
        let (world, store) = chain(&list, &[]);
        assert!(!scan(&world, store, "DamageGainAsRandom").0);
        assert!(!scan(&world, store, "Condition:Poisoned").0);
        assert!(!scan(&world, store, "ActionSpeed").0);
        assert!(scan(&world, store, "Damage").0);
    }
}
