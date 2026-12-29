//! Property tests for the modifier model: lossless round trips, and no panic on any mod-shaped
//! canon value (native only).

#![cfg(not(target_arch = "wasm32"))]
// Tests may unwrap (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;

use proptest::collection::{btree_map, vec};
use proptest::prelude::*;
use proptest::test_runner::{Config, RngSeed};
use tc_core::canon::{self, CanonKey, CanonValue, IntKey};
use tc_core::model::{
    ActorConditionTag, ActorLink, Amount, AnyOfTag, BaseFlagTag, ConditionTag, DistanceRampTag,
    EffectStack, EffectType, Fallback, FnRef, GlobalEffectTag, GlobalLimit, ItemConditionTag,
    ItemSearch, ItemSlots, KeywordFlagAndTag, KeywordFlags, Limit, LimitMode, LimitTag, LuaTable,
    ModFlagOrTag, ModFlags, ModKind, ModName, ModValue, Modifier, MultiplierTag,
    MultiplierThresholdTag, NameMatch, Number, Numeral, OneOrList, OutputName, PerStatTag,
    PercentStatTag, RampPoint, RawTag, SkillIdTag, SkillNameTag, SkillTypeId, SkillTypeTag,
    SocketedInTag, Sockets, Source, StatAmount, StatId, StatThresholdTag, TableKey, Tag, TagKind,
    VarId,
};

const TWO_53: u64 = 1 << 53;

fn config() -> Config {
    Config {
        cases: 1000,
        rng_seed: RngSeed::Fixed(0x30de1),
        failure_persistence: None,
        ..Config::default()
    }
}

/// Every number but NaN, whose payload canon does not keep; biased to the edge cases.
fn number() -> impl Strategy<Value = f64> {
    prop_oneof![
        proptest::num::f64::ANY.prop_filter("NaN payloads are not kept", |x| !x.is_nan()),
        prop::sample::select(vec![-0.0, f64::INFINITY, f64::NEG_INFINITY, 5e-324, 9e15]),
    ]
}

fn text() -> impl Strategy<Value = Box<str>> + Clone {
    "[a-zA-Z:~/#$ ]{0,6}".prop_map(String::into_boxed_str)
}

fn table_key() -> impl Strategy<Value = TableKey> {
    prop_oneof![
        (-2_i64..6).prop_map(|k| TableKey::Int(IntKey::try_from(k).unwrap())),
        "[a-z#$/~]{1,5}"
            .prop_filter("`mod` holds a nested mod", |k| k != "mod")
            .prop_map(|k| TableKey::Str(k.into())),
    ]
}

fn value() -> impl Strategy<Value = ModValue> {
    let leaf = prop_oneof![
        number().prop_map(ModValue::Number),
        any::<bool>().prop_map(ModValue::Bool),
        text().prop_map(ModValue::Str),
        (text(), text()).prop_map(|(site, key)| ModValue::Function(FnRef { site, key })),
    ];
    leaf.prop_recursive(3, 32, 4, |inner| table(inner).prop_map(ModValue::Table))
}

/// A table of `values`, sometimes with a nested mod whose value is one of `values`.
fn table(values: BoxedStrategy<ModValue>) -> impl Strategy<Value = LuaTable> {
    let nested = proptest::option::of(modifier_with(values.clone()));
    (btree_map(table_key(), values, 0..4), nested).prop_map(|(entries, nested)| {
        let mut table = LuaTable::new();
        for (key, value) in entries {
            table.insert(key, value).unwrap();
        }
        table.set_nested_mod(nested);
        table
    })
}

fn name() -> impl Strategy<Value = ModName> {
    let var = "[A-Za-z]{0,5}".prop_map(|v| VarId::from_pob(&v));
    prop_oneof![
        "[A-Za-z]{0,8}"
            .prop_filter("prefixed names decode as conditions or multipliers", |n| {
                !n.starts_with("Condition:") && !n.starts_with("Multiplier:")
            })
            .prop_map(|n| ModName::Stat(StatId::from_pob(&n))),
        var.clone().prop_map(ModName::Condition),
        var.prop_map(ModName::Multiplier),
    ]
}

fn var() -> impl Strategy<Value = VarId> + Clone {
    "[A-Za-z]{0,4}".prop_map(|v| VarId::from_pob(&v))
}

fn output() -> impl Strategy<Value = OutputName> + Clone {
    "[A-Za-z]{0,4}".prop_map(|v| OutputName::from_pob(&v))
}

fn actor() -> impl Strategy<Value = Option<ActorLink>> {
    proptest::option::of(prop::sample::select(ActorLink::ALL.to_vec()))
}

fn one_or_list<T: Clone + std::fmt::Debug>(
    item: impl Strategy<Value = T> + Clone,
) -> impl Strategy<Value = OneOrList<T>> {
    prop_oneof![
        item.clone().prop_map(OneOrList::One),
        vec(item, 0..3).prop_map(OneOrList::List),
    ]
}

/// A numeric tag field: a Lua number or a numeral string.
fn tag_number() -> impl Strategy<Value = Number> {
    prop_oneof![
        number().prop_map(Number::Value),
        "[0-9]{1,4}(\\.[0-9]{1,3})?".prop_map(|text| Number::Numeral(Numeral::new(&text).unwrap())),
    ]
}

fn amount() -> impl Strategy<Value = Amount> {
    prop_oneof![
        tag_number().prop_map(Amount::Value),
        var().prop_map(Amount::Var)
    ]
}

/// A limit in one of `modes`.
fn limit(modes: Vec<LimitMode>) -> impl Strategy<Value = Option<Limit>> {
    let mode = prop::sample::select(modes);
    proptest::option::of((amount(), mode).prop_map(|(amount, mode)| Limit { amount, mode }))
}

fn upper_limit() -> impl Strategy<Value = Option<Limit>> {
    limit(vec![LimitMode::Cap, LimitMode::Total])
}

/// Every typed kind, with every field drawn independently.
fn typed_kind() -> impl Strategy<Value = TagKind> {
    prop_oneof![
        var_kind(),
        stat_kind(),
        skill_kind(),
        gear_kind(),
        effect_kind()
    ]
}

/// `GlobalEffect` and `IgnoreCond`, which `EvalMod` ignores.
fn effect_kind() -> impl Strategy<Value = TagKind> {
    let switches = [any::<bool>(), any::<bool>(), any::<bool>(), any::<bool>()];
    let maybe_var = || proptest::option::of(var());
    let kind = proptest::option::of(prop::sample::select(EffectType::ALL.to_vec()));
    let stack = proptest::option::of(
        (var(), proptest::option::of(amount())).prop_map(|(var, limit)| EffectStack { var, limit }),
    );
    let names = (
        kind,
        proptest::option::of(text()),
        maybe_var(),
        maybe_var(),
        maybe_var(),
    );
    let effect = (names, stack, switches).prop_map(
        |((effect_type, effect_name, cond, enemy_cond, mod_cond), stack, switches)| {
            let [allow_totem_buff, apply_not_player, apply_minions, remnant] = switches;
            TagKind::GlobalEffect(Box::new(GlobalEffectTag {
                effect_type,
                effect_name,
                cond,
                enemy_cond,
                mod_cond,
                stack,
                allow_totem_buff,
                apply_not_player,
                apply_minions,
                remnant,
            }))
        },
    );
    prop_oneof![effect, Just(TagKind::IgnoreCond)]
}

/// The typed kinds that read conditions and multipliers.
fn var_kind() -> impl Strategy<Value = TagKind> {
    let switch = any::<bool>;
    let base = || proptest::option::of(tag_number());
    let condition = (actor(), one_or_list(var()), switch())
        .prop_map(|(actor, vars, neg)| TagKind::Condition(ConditionTag { actor, vars, neg }));
    let actor_condition = (actor(), proptest::option::of(one_or_list(var())), switch()).prop_map(
        |(actor, vars, neg)| TagKind::ActorCondition(ActorConditionTag { actor, vars, neg }),
    );
    let all_modes = vec![LimitMode::Cap, LimitMode::Total, LimitMode::NegTotal];
    let multiplier = (
        (
            actor(),
            actor(),
            one_or_list(var()),
            proptest::option::of(var()),
        ),
        (
            base(),
            proptest::option::of(var()),
            limit(all_modes),
            switch(),
            base(),
        ),
    )
        .prop_map(
            |((actor, limit_actor, vars, scalar), (div, div_var, limit, invert, base))| {
                TagKind::Multiplier(Box::new(MultiplierTag {
                    actor,
                    limit_actor,
                    vars,
                    div,
                    div_var,
                    limit,
                    invert,
                    base,
                    scalar,
                }))
            },
        );
    let threshold = (
        actor(),
        actor(),
        one_or_list(var()),
        amount(),
        switch(),
        switch(),
        proptest::option::of(var()),
    )
        .prop_map(
            |(actor, threshold_actor, vars, threshold, upper, equals, scalar)| {
                TagKind::MultiplierThreshold(Box::new(MultiplierThresholdTag {
                    actor,
                    threshold_actor,
                    vars,
                    threshold,
                    upper,
                    equals,
                    scalar,
                }))
            },
        );
    prop_oneof![
        condition.boxed(),
        actor_condition.boxed(),
        multiplier.boxed(),
        threshold.boxed()
    ]
}

/// The typed kinds that read output stats.
fn stat_kind() -> impl Strategy<Value = TagKind> {
    let switch = any::<bool>;
    let base = || proptest::option::of(tag_number());
    let per_stat = (
        actor(),
        one_or_list(output()),
        base(),
        proptest::option::of(var()),
        upper_limit(),
        base(),
    )
        .prop_map(|(actor, stats, div, div_var, limit, base)| {
            TagKind::PerStat(Box::new(PerStatTag {
                actor,
                stats,
                div,
                div_var,
                limit,
                base,
            }))
        });
    let percent_stat = (
        actor(),
        one_or_list(output()),
        proptest::option::of(amount()),
        switch(),
        upper_limit(),
        base(),
    )
        .prop_map(|(actor, stats, percent, floor, limit, base)| {
            TagKind::PercentStat(Box::new(PercentStatTag {
                actor,
                stats,
                percent,
                floor,
                limit,
                base,
            }))
        });
    let stat_amount = prop_oneof![
        tag_number().prop_map(StatAmount::Value),
        output().prop_map(StatAmount::Stat),
    ];
    let stat_threshold = (
        one_or_list(output()),
        stat_amount,
        proptest::option::of(amount()),
        switch(),
    )
        .prop_map(|(stats, threshold, threshold_percent, upper)| {
            TagKind::StatThreshold(Box::new(StatThresholdTag {
                stats,
                threshold,
                threshold_percent,
                upper,
            }))
        });
    prop_oneof![
        per_stat.boxed(),
        percent_stat.boxed(),
        stat_threshold.boxed()
    ]
}

/// The typed kinds that match the skill, slot, minion or flags a query is for.
fn skill_kind() -> impl Strategy<Value = TagKind> {
    let switch = any::<bool>;
    let skill_type = (0..=u32::MAX).prop_map(|id| SkillTypeId::from_pob(f64::from(id)).unwrap());
    let skill_type = (proptest::option::of(one_or_list(skill_type)), switch())
        .prop_map(|(types, neg)| TagKind::SkillType(SkillTypeTag { types, neg }));
    let matching = prop::sample::select(vec![
        NameMatch::Exact,
        NameMatch::Partial,
        NameMatch::Transfigured,
    ]);
    let skill_name = (one_or_list(text()), matching, switch(), switch()).prop_map(
        |(names, matching, summon, neg)| {
            TagKind::SkillName(SkillNameTag {
                names,
                matching,
                summon,
                neg,
            })
        },
    );
    let skill_id =
        proptest::option::of(text()).prop_map(|skill_id| TagKind::SkillId(SkillIdTag { skill_id }));
    let base_flag =
        (text(), switch()).prop_map(|(flag, neg)| TagKind::BaseFlag(BaseFlagTag { flag, neg }));
    let skill_part = (one_or_list(any::<u32>()), switch())
        .prop_map(|(items, neg)| TagKind::SkillPart(AnyOfTag { items, neg }));
    let names = (one_or_list(text()), switch(), 0..3_u8).prop_map(|(items, neg, kind)| {
        let tag = AnyOfTag { items, neg };
        match kind {
            0 => TagKind::SlotName(tag),
            1 => TagKind::GemTag(tag),
            _ => TagKind::MonsterTag(tag),
        }
    });
    let flags = (0..=TWO_53, any::<bool>()).prop_map(|(bits, or)| {
        if or {
            TagKind::ModFlagOr(ModFlagOrTag {
                flags: ModFlags::from_bits_retain(bits),
            })
        } else {
            TagKind::KeywordFlagAnd(KeywordFlagAndTag {
                flags: KeywordFlags::from_bits_retain(bits),
            })
        }
    });
    prop_oneof![
        flags.boxed(),
        skill_type.boxed(),
        skill_name.boxed(),
        skill_id.boxed(),
        base_flag.boxed(),
        skill_part.boxed(),
        names.boxed()
    ]
}

/// The typed kinds that cap or scale the value, or match the items and sockets a mod is from.
fn gear_kind() -> impl Strategy<Value = TagKind> {
    let switch = any::<bool>;
    let name = || proptest::option::of(text());
    let limit =
        (amount(), switch()).prop_map(|(amount, neg)| TagKind::Limit(LimitTag { amount, neg }));
    let point = (number(), number()).prop_map(|(distance, multiplier)| RampPoint {
        distance,
        multiplier,
    });
    let ramp = vec(point, 1..4).prop_map(|ramp| TagKind::DistanceRamp(DistanceRampTag { ramp }));
    let sockets = prop_oneof![
        Just(Sockets::All),
        vec(any::<u32>(), 0..3).prop_map(Sockets::Numbered),
        number().prop_map(Sockets::Fewer),
    ];
    let socketed_in = (
        (name(), name(), name(), name()),
        proptest::option::of(sockets),
        switch(),
    )
        .prop_map(
            |((slot_name, slot_type, keyword, socket_color), sockets, neg)| {
                TagKind::SocketedIn(Box::new(SocketedInTag {
                    slot_name,
                    slot_type,
                    keyword,
                    socket_color,
                    sockets,
                    neg,
                }))
            },
        );
    let slots = prop::sample::select(vec![ItemSlots::One, ItemSlots::Both, ItemSlots::All]);
    let search = proptest::option::of(
        (text(), switch()).prop_map(|(text, exclude_self)| ItemSearch { text, exclude_self }),
    );
    let item_condition = ((text(), slots, search), (name(), switch(), switch())).prop_map(
        |((item_slot, slots, search), (rarity, corrupted, neg))| {
            TagKind::ItemCondition(Box::new(ItemConditionTag {
                item_slot,
                slots,
                search,
                rarity,
                corrupted,
                neg,
            }))
        },
    );
    prop_oneof![
        limit.boxed(),
        ramp.boxed(),
        socketed_in.boxed(),
        item_condition.boxed(),
        Just(TagKind::Global).boxed()
    ]
}

/// A raw tag as decoding leaves it: a deferred or unrecognised type, the reason matching it.
fn raw_kind() -> impl Strategy<Value = TagKind> {
    let kind = prop::sample::select(vec!["InSlot", "DisablesItem", "Bogus"]);
    (kind, text()).prop_map(|(kind, var)| {
        let mut table = LuaTable::new();
        let typ = ModValue::Str(kind.into());
        table.insert(TableKey::Str("type".into()), typ).unwrap();
        table
            .insert(TableKey::Str("var".into()), ModValue::Str(var))
            .unwrap();
        let reason = if kind == "Bogus" {
            Fallback::UnrecognisedType
        } else {
            Fallback::Deferred
        };
        TagKind::Unknown(RawTag { table, reason })
    })
}

/// A tag as decoding leaves it: shared fields moved out, the kind typed where it fits.
fn tag() -> impl Strategy<Value = Tag> {
    let limit = proptest::option::of(
        (number(), text()).prop_map(|(limit, key)| GlobalLimit { limit, key }),
    );
    let kind = prop_oneof![raw_kind(), typed_kind()];
    (kind, limit, any::<bool>()).prop_map(|(kind, global_limit, unscalable)| Tag {
        kind,
        global_limit,
        unscalable,
    })
}

fn modifier() -> impl Strategy<Value = Modifier> {
    modifier_with(value())
}

/// A mod whose value is one of `values`.
fn modifier_with(values: impl Strategy<Value = ModValue>) -> impl Strategy<Value = Modifier> {
    let flags = (0..=TWO_53, 0..=TWO_53);
    let source = proptest::option::of(text().prop_map(|s| Source::new(&s)));
    let kind = prop::sample::select(ModKind::ALL.to_vec());
    (name(), kind, values, flags, source, vec(tag(), 0..4)).prop_map(
        |(name, kind, value, (flags, keyword_flags), source, tags)| Modifier {
            name,
            kind,
            value,
            flags: ModFlags::from_bits_retain(flags),
            keyword_flags: KeywordFlags::from_bits_retain(keyword_flags),
            source,
            tags: tags.into_boxed_slice(),
            hidden_tags: Default::default(),
            source_slot: None,
            parsed_line: None,
        },
    )
}

/// The tag types with a typed payload.
const TYPED_TAGS: &[&str] = &[
    "Condition",
    "ActorCondition",
    "Multiplier",
    "MultiplierThreshold",
    "PerStat",
    "PercentStat",
    "StatThreshold",
    "SkillType",
    "SkillName",
    "SkillId",
    "SkillPart",
    "SlotName",
    "GemTag",
    "MonsterTag",
    "BaseFlag",
    "ModFlagOr",
    "KeywordFlagAnd",
    "Limit",
    "DistanceRamp",
    "SocketedIn",
    "ItemCondition",
];

/// The field names of the typed payloads.
const PAYLOAD_FIELDS: &[&str] = &[
    "varList",
    "actor",
    "neg",
    "limitActor",
    "div",
    "divVar",
    "limit",
    "limitVar",
    "limitTotal",
    "limitNegTotal",
    "invert",
    "base",
    "thresholdActor",
    "threshold",
    "thresholdVar",
    "upper",
    "equals",
    "stat",
    "statList",
    "percent",
    "percentVar",
    "floor",
    "thresholdStat",
    "thresholdPercent",
    "thresholdPercentVar",
    "skillTypeList",
    "skillNameList",
    "partialMatch",
    "includeTransfigured",
    "summonSkill",
    "skillPartList",
    "slotNameList",
    "gemTagList",
    "monsterTagList",
    "baseFlag",
    "modFlags",
    "ramp",
    "slotName",
    "slotType",
    "keyword",
    "socketColor",
    "sockets",
    "itemSlot",
    "allSlots",
    "bothSlots",
    "searchCond",
    "excludeSelf",
    "rarityCond",
    "corruptedCond",
];

/// Strings a payload field may hold.
const PAYLOAD_STRINGS: &[&str] = &["enemy", "parent", "A", "8"];

/// Any canon value, biased to the keys and leaves a mod table and its tags have.
fn canon_value() -> impl Strategy<Value = CanonValue> {
    let strings = ["BASE", "Flag", "Condition:X", "K", ""]
        .iter()
        .chain(TYPED_TAGS)
        .chain(PAYLOAD_STRINGS);
    let leaf = prop_oneof![
        proptest::num::f64::ANY.prop_map(CanonValue::Number),
        prop::sample::select(vec![0.0, 1.0, 9_007_199_254_740_992.0]).prop_map(CanonValue::Number),
        any::<bool>().prop_map(CanonValue::Bool),
        prop::sample::select(strings.copied().collect::<Vec<_>>())
            .prop_map(|s| CanonValue::Str(s.into())),
        Just(CanonValue::Empty),
    ];
    leaf.prop_recursive(3, 32, 5, |inner| {
        prop_oneof![
            vec(inner.clone(), 0..4).prop_map(CanonValue::Array),
            btree_map(canon_key(), inner, 0..5).prop_map(CanonValue::Object),
        ]
    })
}

fn canon_key() -> impl Strategy<Value = CanonKey> {
    let names = [
        "name",
        "type",
        "value",
        "flags",
        "keywordFlags",
        "source",
        "mod",
        "globalLimit",
        "globalLimitKey",
        "unscalable",
        "var",
    ];
    let names: Vec<_> = names.iter().chain(PAYLOAD_FIELDS).copied().collect();
    prop_oneof![
        (1_i64..4).prop_map(|k| CanonKey::Int(IntKey::try_from(k).unwrap())),
        prop::sample::select(names).prop_map(|k| CanonKey::Str(k.into())),
    ]
}

/// A value a payload field may hold, or anything else.
fn field_value() -> impl Strategy<Value = CanonValue> {
    let string = prop::sample::select(PAYLOAD_STRINGS).prop_map(|s| CanonValue::Str(s.into()));
    prop_oneof![
        4 => string.clone(),
        3 => Just(CanonValue::Bool(true)),
        1 => prop::sample::select(vec![0.0, 2.0, -1.5]).prop_map(CanonValue::Number),
        2 => vec(string, 0..3).prop_map(CanonValue::Array),
        1 => canon_value(),
    ]
}

/// A tag table of a typed kind, its keys drawn from the payload fields.
fn tag_shaped() -> impl Strategy<Value = CanonValue> {
    let kind = prop::sample::select(TYPED_TAGS);
    let names = ["globalLimit", "globalLimitKey", "unscalable"]
        .iter()
        .chain(PAYLOAD_FIELDS)
        .copied()
        .collect::<Vec<_>>();
    let key = prop_oneof![
        1 => Just(CanonKey::Int(IntKey::try_from(1).unwrap())),
        9 => prop::sample::select(names).prop_map(|k| CanonKey::Str(k.into())),
    ];
    // Most tags name what they read, so more of them fit a payload.
    let read = proptest::option::weighted(0.7, prop::sample::select(PAYLOAD_STRINGS));
    let fields = btree_map(key, field_value(), 0..3);
    (kind, read, fields).prop_map(|(kind, read, mut fields)| {
        fields.insert(CanonKey::Str("type".into()), CanonValue::Str(kind.into()));
        if let Some(read) = read {
            let (name, value) = read_field(kind, read);
            fields.insert(CanonKey::Str(name.into()), value);
        }
        CanonValue::Object(fields)
    })
}

/// The field a tag of `kind` names what it reads with, holding `read`, or a number for the kinds
/// that read numbers.
fn read_field(kind: &str, read: &str) -> (&'static str, CanonValue) {
    let name = |name| (name, CanonValue::Str(read.into()));
    match kind {
        "SkillType" => ("skillType", CanonValue::Number(2.0)),
        "SkillPart" => ("skillPart", CanonValue::Number(1.0)),
        "ModFlagOr" => ("modFlags", CanonValue::Number(4.0)),
        "KeywordFlagAnd" => ("keywordFlags", CanonValue::Number(4.0)),
        "Limit" => ("limit", CanonValue::Number(4.0)),
        "DistanceRamp" => {
            let point = CanonValue::Array(vec![CanonValue::Number(1.0), CanonValue::Number(2.0)]);
            ("ramp", CanonValue::Array(vec![point]))
        }
        "SocketedIn" => name("slotName"),
        "ItemCondition" => name("itemSlot"),
        "SkillName" => name("skillName"),
        "SkillId" => name("skillId"),
        "SlotName" => name("slotName"),
        "GemTag" => name("gemTag"),
        "MonsterTag" => name("monsterTag"),
        "BaseFlag" => name("baseFlag"),
        kind if kind.contains("Stat") => name("stat"),
        _ => name("var"),
    }
}

fn mod_shaped() -> impl Strategy<Value = CanonValue> {
    let base = BTreeMap::from([
        (CanonKey::Str("name".into()), CanonValue::Str("Life".into())),
        (CanonKey::Str("type".into()), CanonValue::Str("BASE".into())),
        (CanonKey::Str("value".into()), CanonValue::Number(1.0)),
        (CanonKey::Str("flags".into()), CanonValue::Number(0.0)),
        (
            CanonKey::Str("keywordFlags".into()),
            CanonValue::Number(0.0),
        ),
    ]);
    let changes = prop_oneof![
        Just(BTreeMap::new()),
        btree_map(canon_key(), canon_value(), 1..5),
    ];
    let tag = proptest::option::weighted(0.8, tag_shaped());
    (changes, tag).prop_map(move |(changes, tag)| {
        let mut table = base.clone();
        table.extend(changes);
        if let Some(tag) = tag {
            table.insert(CanonKey::Int(IntKey::try_from(1).unwrap()), tag);
        }
        CanonValue::Object(table)
    })
}

proptest! {
    #![proptest_config(config())]

    #[test]
    fn model_survives_canon_bytes_unchanged(modifier in modifier()) {
        let bytes = canon::encode(&CanonValue::from(&modifier));
        let decoded = Modifier::try_from(&canon::decode(bytes.as_bytes()).unwrap()).unwrap();
        prop_assert_eq!(canon::encode(&CanonValue::from(&decoded)), bytes);
        prop_assert_eq!(decoded, modifier);
    }

    #[test]
    fn mod_shaped_value_fails_or_reencodes_identically(value in mod_shaped()) {
        if let Ok(modifier) = Modifier::try_from(&value) {
            prop_assert_eq!(canon::encode(&CanonValue::from(&modifier)), canon::encode(&value));
        }
    }
}
