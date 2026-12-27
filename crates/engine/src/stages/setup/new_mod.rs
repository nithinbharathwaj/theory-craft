//! Mods built as PoB's `NewMod` builds them (`ModTools.lua` `createMod`), and the tags setup puts
//! on them.

// Behaviour reference: src/Modules/ModTools.lua modLib.createMod, modLib.setSource @ 0ed218c5

use tc_core::model::{
    ActorConditionTag, ActorLink, Amount, ConditionTag, KeywordFlags, Limit, LimitMode, LuaTable,
    ModFlags, ModKind, ModName, ModValue, Modifier, MultiplierTag, MultiplierThresholdTag, Number,
    OneOrList, OutputName, PerStatTag, PercentStatTag, SkillTypeId, SkillTypeTag, Source, TableKey,
    Tag, TagKind, VarId,
};
use tc_core::model::{Fallback, RawTag};

/// A mod under construction: `NewMod(name, type, value, source, flags, keywordFlags, tags...)`.
pub(in crate::stages) struct NewMod(Modifier);

impl NewMod {
    /// A mod with no source, flags or tags.
    pub(in crate::stages) fn new(name: &str, kind: ModKind, value: impl Into<Value>) -> Self {
        Self(Modifier {
            name: ModName::from_pob(name),
            kind,
            value: value.into().0,
            flags: ModFlags::empty(),
            keyword_flags: KeywordFlags::empty(),
            source: None,
            tags: Box::new([]),
            hidden_tags: Default::default(),
        })
    }

    /// A `BASE` mod from `Base`, the most common kind.
    pub(super) fn base(name: &str, value: f64) -> Self {
        Self::new(name, ModKind::Base, value).source("Base")
    }

    /// A `FLAG` mod set to `true` from `Base`.
    pub(super) fn flag(name: &str) -> Self {
        Self::new(name, ModKind::Flag, true).source("Base")
    }

    pub(in crate::stages) fn source(mut self, source: &str) -> Self {
        self.0.source = Some(Source::new(source));
        self
    }

    pub(in crate::stages) fn flags(mut self, flags: ModFlags) -> Self {
        self.0.flags = flags;
        self
    }

    pub(in crate::stages) fn keyword_flags(mut self, flags: KeywordFlags) -> Self {
        self.0.keyword_flags = flags;
        self
    }

    /// Appends tags, in order.
    pub(in crate::stages) fn tags(mut self, tags: impl IntoIterator<Item = TagKind>) -> Self {
        let mut all = Vec::from(std::mem::take(&mut self.0.tags));
        all.extend(tags.into_iter().map(|kind| Tag {
            kind,
            global_limit: None,
            unscalable: false,
        }));
        self.0.tags = all.into();
        self
    }

    pub(in crate::stages) fn tag(self, tag: TagKind) -> Self {
        self.tags([tag])
    }

    pub(in crate::stages) fn build(self) -> Modifier {
        self.0
    }
}

/// A mod value: a number or a boolean.
pub(in crate::stages) struct Value(ModValue);

impl From<f64> for Value {
    fn from(value: f64) -> Self {
        Self(ModValue::Number(value))
    }
}

impl From<bool> for Value {
    fn from(value: bool) -> Self {
        Self(ModValue::Bool(value))
    }
}

impl From<ModValue> for Value {
    fn from(value: ModValue) -> Self {
        Self(value)
    }
}

/// `modLib.setSource`: sets the mod's source, and that of the mod nested in its value, if any.
pub(in crate::stages) fn set_source(modifier: &mut Modifier, source: &str) {
    modifier.source = Some(Source::new(source));
    if let ModValue::Table(table) = &mut modifier.value
        && let Some(mut nested) = table.set_nested_mod(None)
    {
        nested.source = Some(Source::new(source));
        table.set_nested_mod(Some(nested));
    }
}

/// A Lua string value.
pub(super) fn text(value: &str) -> ModValue {
    ModValue::Str(value.into())
}

fn var(name: &str) -> VarId {
    VarId::from_pob(name)
}

/// `{ type = "Condition", var = name }`.
pub(in crate::stages) fn condition(name: &str) -> TagKind {
    TagKind::Condition(ConditionTag {
        actor: None,
        vars: OneOrList::One(var(name)),
        neg: false,
    })
}

/// `{ type = "Condition", var = name, neg = true }`.
pub(super) fn not_condition(name: &str) -> TagKind {
    TagKind::Condition(ConditionTag {
        actor: None,
        vars: OneOrList::One(var(name)),
        neg: true,
    })
}

/// `{ type = "ActorCondition", actor = actor, var = name }`, or `varList` for several names.
pub(super) fn actor_condition(actor: ActorLink, names: &[&str]) -> TagKind {
    let vars = match names {
        [name] => OneOrList::One(var(name)),
        names => OneOrList::List(names.iter().map(|name| var(name)).collect()),
    };
    TagKind::ActorCondition(ActorConditionTag {
        actor: Some(actor),
        vars: Some(vars),
        neg: false,
    })
}

/// `{ type = "Multiplier", var = name }`; its builder methods add the optional fields.
pub(in crate::stages) fn multiplier(name: &str) -> Multiplier {
    Multiplier(MultiplierTag {
        actor: None,
        limit_actor: None,
        vars: OneOrList::One(var(name)),
        div: None,
        div_var: None,
        limit: None,
        invert: false,
        base: None,
    })
}

/// A `Multiplier` tag under construction.
pub(in crate::stages) struct Multiplier(MultiplierTag);

impl Multiplier {
    pub(super) fn base(mut self, base: f64) -> Self {
        self.0.base = Some(Number::Value(base));
        self
    }

    pub(in crate::stages) fn limit(mut self, limit: f64) -> Self {
        self.0.limit = Some(Limit {
            amount: Amount::Value(Number::Value(limit)),
            mode: LimitMode::Cap,
        });
        self
    }

    pub(super) fn div(mut self, div: f64) -> Self {
        self.0.div = Some(Number::Value(div));
        self
    }

    pub(super) fn actor(mut self, actor: ActorLink) -> Self {
        self.0.actor = Some(actor);
        self
    }
}

impl From<Multiplier> for TagKind {
    fn from(tag: Multiplier) -> Self {
        Self::Multiplier(Box::new(tag.0))
    }
}

/// `{ type = "MultiplierThreshold", var = name, threshold = threshold }`.
pub(super) fn multiplier_threshold(name: &str, threshold: f64) -> TagKind {
    TagKind::MultiplierThreshold(Box::new(MultiplierThresholdTag {
        actor: None,
        threshold_actor: None,
        vars: OneOrList::One(var(name)),
        threshold: Amount::Value(Number::Value(threshold)),
        upper: false,
        equals: false,
    }))
}

/// `{ type = "PerStat", stat = stat, div = div }`.
pub(super) fn per_stat(stat: &str, div: f64) -> TagKind {
    TagKind::PerStat(Box::new(PerStatTag {
        actor: None,
        stats: OneOrList::One(OutputName::from_pob(stat)),
        div: Some(Number::Value(div)),
        div_var: None,
        limit: None,
        base: None,
    }))
}

/// `{ type = "PercentStat", stat = stat, percent = percent }`.
pub(super) fn percent_stat(stat: &str, percent: f64) -> TagKind {
    TagKind::PercentStat(Box::new(PercentStatTag {
        actor: None,
        stats: OneOrList::One(OutputName::from_pob(stat)),
        percent: Some(Amount::Value(Number::Value(percent))),
        floor: false,
        limit: None,
        base: None,
    }))
}

/// `{ type = "SkillType", skillType = id }`.
pub(super) fn skill_type(id: SkillTypeId) -> TagKind {
    TagKind::SkillType(SkillTypeTag {
        types: Some(OneOrList::One(id)),
        neg: false,
    })
}

/// `{ type = "SkillType", skillType = id, neg = true }`.
pub(super) fn not_skill_type(id: SkillTypeId) -> TagKind {
    TagKind::SkillType(SkillTypeTag {
        types: Some(OneOrList::One(id)),
        neg: true,
    })
}

/// A tag the model keeps raw, such as `IgnoreCond`, from its fields.
pub(super) fn raw(fields: &[(&str, ModValue)]) -> TagKind {
    let mut table = LuaTable::new();
    for (key, value) in fields {
        let inserted = table.insert(TableKey::Str((*key).into()), value.clone());
        debug_assert!(inserted.is_ok(), "only a nested mod is keyed `mod`");
    }
    TagKind::Unknown(RawTag {
        table,
        reason: Fallback::Deferred,
    })
}
