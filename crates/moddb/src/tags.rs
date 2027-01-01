//! Tag evaluation: the step each tag kind takes in PoB's `EvalMod`, and the global limits applied
//! after every tag.
//!
//! Each kind is a [`Rule`]; adding a kind is one `impl Rule` and one arm in [`step`].

// Behaviour reference: Classes/ModStore.lua getActor, ModStoreClass:EvalMod (Multiplier :496,
// MultiplierThreshold :574, PerStat :605, PercentStat :654, StatThreshold :704, Condition :742,
// ActorCondition :773, global limits :1071) @ 0ed218c5

mod gear;
mod scale;
mod skill;

use std::borrow::Cow;
use std::cell::Cell;
use std::slice;

use tc_core::budget::{BudgetExceeded, Counter, RequestBudget};
use tc_core::model::{
    ActorConditionTag, ActorLink, Amount, ConditionTag, Fallback, Limit, LimitMode, ModValue,
    Modifier, MultiplierTag, MultiplierThresholdTag, Number, OneOrList, OutputName, PerStatTag,
    PercentStatTag, StatAmount, StatThresholdTag, TableKey, Tag, TagKind, VarId,
};

use crate::store::Map;
use crate::value::{arithmetic, lua_eq, lua_max, lua_min, truthy};
use crate::{ActorId, Error, ModLookup, Operation, QueryCfg, StoreId, TagProblem, World};

/// How many tagged evaluations may nest, each inside a query an outer tag made.
const MAX_DEPTH: u8 = 32;

/// The mod evaluations one public query may still make, from the request budget's
/// `ModEvals`. Queries walk through shared borrows, so the count is a `Cell`.
#[derive(Debug)]
pub(crate) struct Meter {
    left: Cell<u64>,
    used: Cell<u64>,
    exceeded: BudgetExceeded,
}

/// How many tagged evaluations enclose a query, and the meter every query of one public call
/// charges.
///
/// PoB recurses without a bound until Lua's stack overflows, as it does for a mod whose tag reads
/// the multiplier the mod itself adds to; this crate fails closed at [`MAX_DEPTH`] instead.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Depth<'m> {
    level: u8,
    meter: &'m Meter,
}

impl Depth<'_> {
    fn nested(self) -> Result<Self, Error> {
        if self.level >= MAX_DEPTH {
            return Err(Error::TooDeep);
        }
        Ok(Self {
            level: self.level + 1,
            meter: self.meter,
        })
    }

    /// Charges `n` mod evaluations, before scanning `n` mods.
    pub(crate) fn charge(self, n: usize) -> Result<(), Error> {
        let n = u64::try_from(n).unwrap_or(u64::MAX);
        let left = self.meter.left.get();
        if n > left {
            return Err(Error::BudgetExceeded(self.meter.exceeded));
        }
        self.meter.left.set(left - n);
        self.meter.used.set(self.meter.used.get() + n);
        Ok(())
    }
}

/// Runs one public query at the root depth, metered against `budget`'s `ModEvals`: a scan that
/// would exceed what is left fails before it starts, and what the query scanned is charged.
pub(crate) fn metered<T>(
    budget: &mut RequestBudget,
    query: impl FnOnce(Depth<'_>) -> Result<T, Error>,
) -> Result<T, Error> {
    let meter = Meter {
        left: Cell::new(budget.remaining(Counter::ModEvals)),
        used: Cell::new(0),
        exceeded: budget.exceeded(Counter::ModEvals),
    };
    let result = query(Depth {
        level: 0,
        meter: &meter,
    });
    let used = usize::try_from(meter.used.get()).unwrap_or(usize::MAX);
    budget.charge_iter(Counter::ModEvals, used)?;
    result
}

/// PoB's `globalLimits`: the running total of each `globalLimitKey` over one store level of a
/// ModDB's `Sum`, `More` or `Tabulate`. Keys are only looked up, so map order never matters.
#[derive(Debug, Default)]
pub(crate) struct GlobalLimits<'m>(Map<&'m str, f64>);

impl<'m> GlobalLimits<'m> {
    /// Caps `value` by each tag's global limit, in tag order, and adds it to that limit's total.
    /// A `false` value counts as 0 and comes back as 0.
    fn apply(
        &mut self,
        tags: &'m [Tag],
        mut value: Cow<'m, ModValue>,
    ) -> Result<Cow<'m, ModValue>, Error> {
        let number = |value: &ModValue| arithmetic(value, Operation::GlobalLimit);
        for limit in tags.iter().filter_map(|tag| tag.global_limit.as_ref()) {
            if !truthy(&value) {
                value = Cow::Owned(ModValue::Number(0.0));
            }
            let used = self.0.entry(&*limit.key).or_insert(0.0);
            if *used + number(&value)? > limit.limit {
                value = Cow::Owned(ModValue::Number(limit.limit - *used));
            }
            *used += number(&value)?;
        }
        Ok(value)
    }
}

/// `context:EvalMod(modifier, cfg, limits)` for a tagged mod: each tag in order keeps, scales or
/// drops (`None`) the value, then the global limits cap what is left. A tag after the first drop
/// is never reached, so it cannot fail.
pub(crate) fn evaluate<'m>(
    world: &World,
    context: StoreId,
    cfg: &QueryCfg,
    modifier: &'m Modifier,
    limits: Option<&mut GlobalLimits<'m>>,
    depth: Depth<'_>,
) -> Result<Option<Cow<'m, ModValue>>, Error> {
    let scope = Scope {
        world,
        store: context,
        actor: world.store(context)?.actor,
        cfg,
        depth: depth.nested()?,
    };
    let mut value = Cow::Borrowed(&modifier.value);
    for tag in &modifier.tags {
        match step(&tag.kind, &scope, value)? {
            Some(next) => value = next,
            None => return Ok(None),
        }
    }
    match limits {
        Some(_) if modifier.is_gapped() => Err(Error::GappedTags),
        Some(limits) => limits.apply(&modifier.tags, value).map(Some),
        None => Ok(Some(value)),
    }
}

/// Every tag type a branch of PoB's `EvalMod` names, in source order.
// Behaviour reference: Classes/ModStore.lua ModStoreClass:EvalMod (`tag.type == …`, lines
// 496-1037) @ 0ed218c5
#[cfg(test)]
const EVAL_MOD_TAG_TYPES: [&str; 21] = [
    "Multiplier",
    "MultiplierThreshold",
    "PerStat",
    "PercentStat",
    "StatThreshold",
    "DistanceRamp",
    "Limit",
    "Condition",
    "ActorCondition",
    "ItemCondition",
    "SocketedIn",
    "SkillName",
    "SkillId",
    "SkillPart",
    "SkillType",
    "GemTag",
    "BaseFlag",
    "SlotName",
    "ModFlagOr",
    "KeywordFlagAnd",
    "MonsterTag",
];

/// One tag kind's step of `EvalMod`.
trait Rule {
    /// The value after this tag, or `None` when the tag drops the mod (PoB's `return`).
    fn apply<'m>(
        &self,
        scope: &Scope<'_>,
        value: Cow<'m, ModValue>,
    ) -> Result<Option<Cow<'m, ModValue>>, Error>;
}

/// One tag's step of `EvalMod`: the value after it, or `None` when it drops the mod. A tag whose
/// type no branch of `EvalMod`'s `elseif` chain names leaves the value as it is: a type PoB does
/// not know, or a kind the model defers, none of which is a type in [`EVAL_MOD_TAG_TYPES`] (both
/// pinned by a test). A tag whose fields do not fit its kind is an error.
fn step<'m>(
    kind: &TagKind,
    scope: &Scope<'_>,
    value: Cow<'m, ModValue>,
) -> Result<Option<Cow<'m, ModValue>>, Error> {
    match kind {
        TagKind::Condition(tag) => tag.apply(scope, value),
        TagKind::ActorCondition(tag) => tag.apply(scope, value),
        TagKind::Multiplier(tag) => tag.apply(scope, value),
        TagKind::MultiplierThreshold(tag) => tag.apply(scope, value),
        TagKind::PerStat(tag) => tag.apply(scope, value),
        TagKind::PercentStat(tag) => tag.apply(scope, value),
        TagKind::StatThreshold(tag) => tag.apply(scope, value),
        TagKind::SkillType(tag) => tag.apply(scope, value),
        TagKind::SkillName(tag) => tag.apply(scope, value),
        TagKind::SkillId(tag) => tag.apply(scope, value),
        TagKind::SkillPart(tag) => skill::SkillPart(tag).apply(scope, value),
        TagKind::SlotName(tag) => skill::SlotName(tag).apply(scope, value),
        TagKind::GemTag(tag) => skill::GemTag(tag).apply(scope, value),
        TagKind::BaseFlag(tag) => tag.apply(scope, value),
        TagKind::ModFlagOr(tag) => tag.apply(scope, value),
        TagKind::KeywordFlagAnd(tag) => tag.apply(scope, value),
        TagKind::Limit(tag) => tag.apply(scope, value),
        TagKind::DistanceRamp(tag) => tag.apply(scope, value),
        TagKind::MonsterTag(tag) => gear::MonsterTag(tag).apply(scope, value),
        TagKind::SocketedIn(tag) => tag.apply(scope, value),
        TagKind::ItemCondition(tag) => tag.apply(scope, value),
        TagKind::Global | TagKind::GlobalEffect(_) | TagKind::IgnoreCond => Ok(Some(value)),
        TagKind::Unknown(raw) => match raw.reason {
            Fallback::UnrecognisedType | Fallback::Deferred => Ok(Some(value)),
            Fallback::UnexpectedShape { .. } => Err(Error::UnknownTag {
                problem: TagProblem::UnexpectedShape,
            }),
        },
    }
}

/// The value, kept when `matched` differs from `neg` (PoB's `if tag.neg then match = not
/// match end; if not match then return end`).
fn kept(matched: bool, neg: bool, value: Cow<'_, ModValue>) -> Option<Cow<'_, ModValue>> {
    (matched != neg).then_some(value)
}

/// Whether `key` is `text` with its ASCII letters in lower case, as Lua's `text:lower()` gives it.
fn lower_case_of(key: &str, text: &str) -> bool {
    key.len() == text.len()
        && (key.bytes().zip(text.bytes())).all(|(key, text)| key == text.to_ascii_lowercase())
}

/// The items of a one-or-list field, in PoB's order.
fn items<T>(list: &OneOrList<T>) -> &[T] {
    match list {
        OneOrList::One(item) => slice::from_ref(item),
        OneOrList::List(items) => items,
    }
}

/// What a tag reads from: the evaluating store (PoB's `self`) and its actor, the query's cfg,
/// and the depth that queries the tag makes run at.
struct Scope<'w> {
    world: &'w World,
    store: StoreId,
    actor: ActorId,
    cfg: &'w QueryCfg,
    depth: Depth<'w>,
}

/// The main store of the actor a tag names (`actor.modDB`): `None` for an actor without one,
/// which PoB fails on only when the tag reads through it.
#[derive(Clone, Copy)]
struct Target(Option<StoreId>);

impl Scope<'_> {
    /// The store a tag's `link` field reads: the evaluating store without a link, the linked
    /// actor's main store through PoB's `getActor`, or `None` when the link does not resolve.
    fn target(&self, link: Option<ActorLink>) -> Option<Target> {
        let Some(link) = link else {
            return Some(Target(Some(self.store)));
        };
        let actor = self.world.resolve(self.actor, link)?;
        Some(Target(self.world.mod_db(actor)))
    }

    /// Whether `GetCondition(store, var, cfg)` is true.
    fn condition(&self, store: StoreId, var: &VarId) -> Result<bool, Error> {
        let lookup = ModLookup::VarsAndMods;
        let holds = self
            .world
            .condition_at(store, var, self.cfg, lookup, self.depth)?;
        Ok(holds == Some(true))
    }
}

/// Whether any of `names` passes `test`, trying them in order and stopping at the first.
fn any<T>(
    names: &OneOrList<T>,
    mut test: impl FnMut(&T) -> Result<bool, Error>,
) -> Result<bool, Error> {
    match names {
        OneOrList::One(name) => test(name),
        OneOrList::List(names) => {
            for name in names {
                if test(name)? {
                    return Ok(true);
                }
            }
            Ok(false)
        }
    }
}

// PoB passes over a negated var that a weapon counting as every one-handed type added
// (`countsAsAll1H`); actors here hold no weapons, so that branch never applies. The test
// `world::tests::actor_holds_no_weapon_data` stops compiling when an actor gains a field.
// PoB's `Condition` branch never reads the tag's `actor`, so the condition is read on the
// evaluating store whatever actor the tag names.
impl Rule for ConditionTag {
    fn apply<'m>(
        &self,
        scope: &Scope<'_>,
        value: Cow<'m, ModValue>,
    ) -> Result<Option<Cow<'m, ModValue>>, Error> {
        let matched = any(&self.vars, |var| {
            Ok(scope.condition(scope.store, var)? || scope.cfg.skill_condition(var))
        })?;
        Ok((matched != self.neg).then_some(value))
    }
}

impl Rule for ActorConditionTag {
    fn apply<'m>(
        &self,
        scope: &Scope<'_>,
        value: Cow<'m, ModValue>,
    ) -> Result<Option<Cow<'m, ModValue>>, Error> {
        let store = scope.target(self.actor).and_then(|target| target.0);
        let matched = match (store, &self.vars) {
            (Some(store), Some(vars)) => any(vars, |var| scope.condition(store, var))?,
            // No store to read, or no var: the tag names the actor the query is made for.
            _ => self.actor.is_some() && self.actor == scope.cfg.actor,
        };
        Ok((matched != self.neg).then_some(value))
    }
}

impl Target {
    fn store(self) -> Result<StoreId, Error> {
        self.0.ok_or(Error::StorelessActor)
    }
}

impl Scope<'_> {
    /// `GetMultiplier(store, var, cfg)`.
    fn multiplier(&self, store: StoreId, var: &VarId) -> Result<f64, Error> {
        let lookup = ModLookup::VarsAndMods;
        self.world
            .multiplier_at(store, var, self.cfg, lookup, self.depth)
    }

    /// `GetStat(store, stat, cfg)`.
    fn stat(&self, store: StoreId, stat: &OutputName) -> Result<f64, Error> {
        self.world.stat(store, stat, self.cfg)
    }

    /// A field or, for a var, `GetMultiplier(store, var, cfg)`. A numeral is converted, as PoB's
    /// arithmetic and `math.min` convert it.
    fn amount(&self, store: StoreId, amount: &Amount) -> Result<f64, Error> {
        match amount {
            Amount::Value(number) => Ok(number.value()),
            Amount::Var(var) => self.multiplier(store, var),
        }
    }

    /// The divisor `m_floor(base / div + 0.0001)` reads: `divVar`'s multiplier on the evaluating
    /// store, else `div`, else 1. PoB writes the `divVar` value into `div` first, so the stored
    /// `div` is never read when `divVar` is set.
    fn divisor(&self, div: Option<&Number>, div_var: Option<&VarId>) -> Result<f64, Error> {
        match div_var {
            Some(var) => self.multiplier(self.store, var),
            None => Ok(div.map_or(1.0, Number::value)),
        }
    }
}

/// The sum PoB reads over `var` or `varList` (and `stat` or `statList`): one name's value as
/// read, a list's values added to 0 in order (so a list never gives `-0`).
fn total<T>(
    names: &OneOrList<T>,
    mut read: impl FnMut(&T) -> Result<f64, Error>,
) -> Result<f64, Error> {
    match names {
        OneOrList::One(name) => read(name),
        OneOrList::List(names) => names
            .iter()
            .try_fold(0.0, |sum, name| Ok::<_, Error>(sum + read(name)?)),
    }
}

/// A threshold as Lua compares it with a number: a numeral string fails `<` and `>`, and `~=`
/// finds it unequal to every number.
#[derive(Clone, Copy)]
enum Threshold {
    Number(f64),
    Numeral(f64),
}

impl Threshold {
    fn of(number: &Number) -> Self {
        match number {
            Number::Value(x) => Self::Number(*x),
            Number::Numeral(numeral) => Self::Numeral(numeral.value()),
        }
    }

    /// The number arithmetic reads, a numeral converted.
    fn value(self) -> f64 {
        match self {
            Self::Number(x) | Self::Numeral(x) => x,
        }
    }

    fn comparable(self) -> Result<f64, Error> {
        match self {
            Self::Number(x) => Ok(x),
            Self::Numeral(_) => Err(Error::NotANumber {
                operation: Operation::Threshold,
            }),
        }
    }

    /// `x > threshold`.
    fn exceeded_by(self, x: f64) -> Result<bool, Error> {
        Ok(x > self.comparable()?)
    }

    /// `x < threshold`.
    fn not_reached_by(self, x: f64) -> Result<bool, Error> {
        Ok(x < self.comparable()?)
    }

    /// `x ~= threshold`.
    fn differs(self, x: f64) -> bool {
        match self {
            Self::Number(threshold) => !lua_eq(x, threshold),
            Self::Numeral(_) => true,
        }
    }
}

impl Rule for MultiplierThresholdTag {
    fn apply<'m>(
        &self,
        scope: &Scope<'_>,
        value: Cow<'m, ModValue>,
    ) -> Result<Option<Cow<'m, ModValue>>, Error> {
        let Some(threshold_target) = scope.target(self.threshold_actor) else {
            return Ok(None);
        };
        let Some(target) = scope.target(self.actor) else {
            return Ok(None);
        };
        let mult = total(&self.vars, |var| scope.multiplier(target.store()?, var))?;
        let threshold = match &self.threshold {
            Amount::Value(number) => Threshold::of(number),
            Amount::Var(var) => {
                // `tag.thresholdActor and thresholdTarget or target`: a threshold actor without a
                // main store reads the multiplier actor's store.
                let store = match (self.threshold_actor, threshold_target.0) {
                    (Some(_), Some(store)) => store,
                    _ => target.store()?,
                };
                Threshold::Number(scope.multiplier(store, var)?)
            }
        };
        let fails = (self.upper && threshold.exceeded_by(mult)?)
            || (self.equals && threshold.differs(mult))
            || (!self.upper && threshold.not_reached_by(mult)?);
        Ok((!fails).then_some(value))
    }
}

impl Rule for StatThresholdTag {
    fn apply<'m>(
        &self,
        scope: &Scope<'_>,
        value: Cow<'m, ModValue>,
    ) -> Result<Option<Cow<'m, ModValue>>, Error> {
        let stat = total(&self.stats, |stat| scope.stat(scope.store, stat))?;
        let mut threshold = match &self.threshold {
            StatAmount::Value(number) => Threshold::of(number),
            StatAmount::Stat(stat) => Threshold::Number(scope.stat(scope.store, stat)?),
        };
        if let Some(percent) = &self.threshold_percent {
            let percent = scope.amount(scope.store, percent)?;
            threshold = Threshold::Number(threshold.value() * (percent / 100.0));
        }
        let fails = if self.upper {
            threshold.exceeded_by(stat)?
        } else {
            threshold.not_reached_by(stat)?
        };
        Ok((!fails).then_some(value))
    }
}

/// `value` with the number a scaling tag rewrites replaced by `scale` of it: a nested mod's
/// value (`value.mod.value`), else a value table's `value` entry, else the value itself. A table
/// is copied, as PoB's `copyTable` does, so the stored mod is unchanged. Always kept, so `Some`.
fn rescale(
    value: &ModValue,
    scale: impl FnOnce(f64) -> f64,
) -> Result<Option<Cow<'static, ModValue>>, Error> {
    let number = |value: &ModValue| arithmetic(value, Operation::Tag);
    let not_a_number = Error::NotANumber {
        operation: Operation::Tag,
    };
    let ModValue::Table(table) = value else {
        return Ok(Some(Cow::Owned(ModValue::Number(scale(number(value)?)))));
    };
    let mut table = table.clone();
    if let Some(mut nested) = table.set_nested_mod(None) {
        nested.value = ModValue::Number(scale(number(&nested.value)?));
        table.set_nested_mod(Some(nested));
    } else {
        let key = TableKey::Str("value".into());
        let scaled = scale(number(table.get(&key).ok_or(not_a_number)?)?);
        table
            .insert(key, ModValue::Number(scaled))
            .map_err(|_| not_a_number)?;
    }
    Ok(Some(Cow::Owned(ModValue::Table(table))))
}

/// The caps a limit puts on the scaled value: `limitTotal` from above, `limitNegTotal` from below.
#[derive(Clone, Copy, Default)]
struct Caps {
    upper: Option<f64>,
    lower: Option<f64>,
}

impl Caps {
    fn apply(self, x: f64) -> f64 {
        let x = self.upper.map_or(x, |cap| lua_min(x, cap));
        self.lower.map_or(x, |cap| lua_max(x, cap))
    }
}

/// Applies a limit of `amount` in `mode`: [`LimitMode::Cap`] caps `mult` now, a total mode is
/// returned as a cap on the scaled value.
fn limited(mult: &mut f64, amount: f64, mode: LimitMode) -> Caps {
    match mode {
        LimitMode::Cap => {
            *mult = lua_min(*mult, amount);
            Caps::default()
        }
        LimitMode::Total => Caps {
            upper: Some(amount),
            lower: None,
        },
        LimitMode::NegTotal => Caps {
            upper: None,
            lower: Some(amount),
        },
    }
}

/// `x * mult + (tag.base or 0)`: `base` is always added, so a `-0` product becomes `0`.
fn scaled(x: f64, mult: f64, base: Option<&Number>) -> f64 {
    x * mult + base.map_or(0.0, Number::value)
}

impl Rule for MultiplierTag {
    fn apply<'m>(
        &self,
        scope: &Scope<'_>,
        value: Cow<'m, ModValue>,
    ) -> Result<Option<Cow<'m, ModValue>>, Error> {
        let Some(limit_target) = scope.target(self.limit_actor) else {
            return Ok(None);
        };
        let Some(target) = scope.target(self.actor) else {
            return Ok(None);
        };
        let base = total(&self.vars, |var| scope.multiplier(target.store()?, var))?;
        let div = scope.divisor(self.div.as_ref(), self.div_var.as_ref())?;
        let mut mult = (base / div + 0.0001).floor();
        let mut caps = Caps::default();
        if let Some(limit) = &self.limit {
            let amount = match &limit.amount {
                Amount::Value(number) => number.value(),
                Amount::Var(var) => scope.multiplier(limit_target.store()?, var)?,
            };
            caps = limited(&mut mult, amount, limit.mode);
        }
        if self.invert && !lua_eq(mult, 0.0) {
            mult = 1.0 / mult;
        }
        let base = self.base.as_ref();
        rescale(&value, |x| caps.apply(scaled(x, mult, base)))
    }
}

impl Rule for PerStatTag {
    fn apply<'m>(
        &self,
        scope: &Scope<'_>,
        value: Cow<'m, ModValue>,
    ) -> Result<Option<Cow<'m, ModValue>>, Error> {
        let target = stat_target(scope, self.actor);
        let base = total(&self.stats, |stat| scope.stat(target.store()?, stat))?;
        let div = scope.divisor(self.div.as_ref(), self.div_var.as_ref())?;
        let mut mult = (base / div + 0.0001).floor();
        let caps = stat_limit(scope, self.limit.as_ref(), &mut mult)?;
        let base = self.base.as_ref();
        rescale(&value, |x| caps.apply(scaled(x, mult, base)))
    }
}

impl Rule for PercentStatTag {
    fn apply<'m>(
        &self,
        scope: &Scope<'_>,
        value: Cow<'m, ModValue>,
    ) -> Result<Option<Cow<'m, ModValue>>, Error> {
        let target = stat_target(scope, self.actor);
        let base = total(&self.stats, |stat| scope.stat(target.store()?, stat))?;
        // Without `percent` or `percentVar`, PoB asks for the multiplier named nil and fails.
        let percent = self.percent.as_ref().ok_or(Error::MalformedTag)?;
        let mut mult = base * (scope.amount(scope.store, percent)? / 100.0);
        if self.floor {
            mult = mult.floor();
        }
        let caps = stat_limit(scope, self.limit.as_ref(), &mut mult)?;
        let base = self.base.as_ref();
        rescale(&value, |x| caps.apply(scaled(x, mult, base).ceil()))
    }
}

/// The store a `PerStat` or `PercentStat` tag reads stats from: the linked actor's, or the
/// evaluating store when the link does not resolve or the tag names no actor.
fn stat_target(scope: &Scope<'_>, actor: Option<ActorLink>) -> Target {
    scope.target(actor).unwrap_or(Target(Some(scope.store)))
}

/// A `PerStat` or `PercentStat` limit, read on the evaluating store: `limitTotal` caps the scaled
/// value, and any other mode caps `mult`.
fn stat_limit(scope: &Scope<'_>, limit: Option<&Limit>, mult: &mut f64) -> Result<Caps, Error> {
    let Some(limit) = limit else {
        return Ok(Caps::default());
    };
    let amount = scope.amount(scope.store, &limit.amount)?;
    let mode = match limit.mode {
        LimitMode::Total => LimitMode::Total,
        LimitMode::Cap | LimitMode::NegTotal => LimitMode::Cap,
    };
    Ok(limited(mult, amount, mode))
}

#[cfg(test)]
mod tests {
    use tc_core::canon;

    use super::*;

    #[test]
    fn model_never_classifies_a_type_eval_mod_handles_as_unrecognised_or_deferred() {
        for kind in EVAL_MOD_TAG_TYPES {
            let tag = format!(r#"{{"type":"{kind}"}}"#);
            let json = format!(
                r##"{{"#1":{tag},"flags":0,"keywordFlags":0,"name":"Life","type":"BASE","value":1}}"##
            );
            let modifier = Modifier::try_from(&canon::decode(json.as_bytes()).unwrap()).unwrap();
            let reason = match &modifier.tags[0].kind {
                TagKind::Unknown(raw) => Some(&raw.reason),
                _ => None,
            };
            assert_ne!(reason, Some(&Fallback::UnrecognisedType), "{kind}");
            assert_ne!(reason, Some(&Fallback::Deferred), "{kind}");
        }
    }

    #[test]
    #[ignore = "needs the PoB checkout: cargo xtask pob fetch"]
    fn eval_mod_tag_types_match_the_pinned_pob_source() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let lock: toml::Table = std::fs::read_to_string(root.join("harness/pob.lock.toml"))
            .unwrap()
            .parse()
            .unwrap();
        let commit = lock["commit"].as_str().unwrap();
        let path = format!(".cache/pob/{commit}/src/Classes/ModStore.lua");
        let source = std::fs::read_to_string(root.join(path)).unwrap();
        let start = source.find("function ModStoreClass:EvalMod(").unwrap();
        let body = &source[start..];
        let body = &body[..body[1..]
            .find("\nfunction ")
            .map_or(body.len(), |end| end + 1)];
        let marker = "tag.type == \"";
        let found: Vec<&str> = body
            .match_indices(marker)
            .map(|(at, _)| {
                let rest = &body[at + marker.len()..];
                &rest[..rest.find('"').unwrap()]
            })
            .collect();
        assert_eq!(found, EVAL_MOD_TAG_TYPES);
    }
}
