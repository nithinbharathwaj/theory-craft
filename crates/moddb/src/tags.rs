//! Tag evaluation: the step each tag kind takes in PoB's `EvalMod`, and the global limits applied
//! after every tag.
//!
//! Each kind is a [`Rule`]; adding a kind is one `impl Rule` and one arm in [`rule`].

// Behaviour reference: Classes/ModStore.lua getActor, ModStoreClass:EvalMod (Multiplier :496,
// MultiplierThreshold :574, PerStat :605, PercentStat :654, StatThreshold :704, Condition :742,
// ActorCondition :773, global limits :1071) @ 0ed218c5

use std::borrow::Cow;

use tc_core::model::{
    ActorConditionTag, ActorLink, ConditionTag, Fallback, ModValue, Modifier, OneOrList, Tag,
    TagKind, VarId,
};

use crate::store::Map;
use crate::value::{arithmetic, truthy};
use crate::{ActorId, Error, ModLookup, Operation, QueryCfg, StoreId, TagProblem, World};

/// How many tagged evaluations may nest, each inside a query an outer tag made.
const MAX_DEPTH: u8 = 32;

/// How many tagged evaluations enclose a query.
///
/// PoB recurses without a bound until Lua's stack overflows, as it does for a mod whose tag reads
/// the multiplier the mod itself adds to; this crate fails closed at [`MAX_DEPTH`] instead.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Depth(u8);

impl Depth {
    /// A query no tag made.
    pub(crate) const ROOT: Self = Self(0);

    fn nested(self) -> Result<Self, Error> {
        if self.0 >= MAX_DEPTH {
            return Err(Error::TooDeep);
        }
        Ok(Self(self.0 + 1))
    }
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

/// `context:EvalMod(modifier, cfg, limits)` for a tagged mod: each tag in order keeps or drops
/// (`None`) the value, then the global limits cap what is left. Every tag is checked to be
/// evaluable before any is evaluated.
pub(crate) fn evaluate<'m>(
    world: &World,
    context: StoreId,
    cfg: &QueryCfg,
    modifier: &'m Modifier,
    limits: Option<&mut GlobalLimits<'m>>,
    depth: Depth,
) -> Result<Option<Cow<'m, ModValue>>, Error> {
    for tag in &modifier.tags {
        rule(&tag.kind)?;
    }
    let scope = Scope {
        world,
        store: context,
        actor: world.store(context)?.actor,
        cfg,
        depth: depth.nested()?,
    };
    let mut value = Cow::Borrowed(&modifier.value);
    for tag in &modifier.tags {
        match rule(&tag.kind)?.apply(&scope, value)? {
            Some(next) => value = next,
            None => return Ok(None),
        }
    }
    match limits {
        Some(limits) => limits.apply(&modifier.tags, value).map(Some),
        None => Ok(Some(value)),
    }
}

/// One tag kind's step of `EvalMod`.
trait Rule {
    /// The value after this tag, or `None` when the tag drops the mod (PoB's `return`).
    fn apply<'m>(
        &self,
        scope: &Scope<'_>,
        value: Cow<'m, ModValue>,
    ) -> Result<Option<Cow<'m, ModValue>>, Error>;
}

/// The rule for a tag's kind; an error for a tag kept raw, or of a kind not evaluated yet.
fn rule(kind: &TagKind) -> Result<&dyn Rule, Error> {
    Ok(match kind {
        TagKind::Condition(tag) => tag,
        TagKind::ActorCondition(tag) => tag,
        TagKind::Multiplier(_)
        | TagKind::MultiplierThreshold(_)
        | TagKind::PerStat(_)
        | TagKind::PercentStat(_)
        | TagKind::StatThreshold(_) => {
            return Err(Error::UnknownTag {
                problem: TagProblem::Deferred,
            });
        }
        TagKind::Unknown(raw) => {
            let problem = match raw.reason {
                Fallback::UnrecognisedType => TagProblem::UnrecognisedType,
                Fallback::Deferred => TagProblem::Deferred,
                Fallback::UnexpectedShape { .. } => TagProblem::UnexpectedShape,
            };
            return Err(Error::UnknownTag { problem });
        }
    })
}

/// What a tag reads from: the evaluating store (PoB's `self`) and its actor, the query's cfg,
/// and the depth that queries the tag makes run at.
struct Scope<'w> {
    world: &'w World,
    store: StoreId,
    actor: ActorId,
    cfg: &'w QueryCfg,
    depth: Depth,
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
// (`countsAsAll1H`); actors here hold no weapons, so that branch never applies.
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
