//! Unit cases for the modifier model: vocabularies, names, sources and every decode failure.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::collections::BTreeMap;

use bitflags::Flags;
use tc_core::budget::Counter;
use tc_core::canon::{CanonKey, CanonValue, IntKey};
use tc_core::model::{
    ActorConditionTag, ActorLink, Amount, AnyOfTag, BaseFlagTag, ConditionTag, DistanceRampTag,
    Fallback, GlobalLimit, ItemConditionTag, ItemSearch, ItemSlots, KeywordFlagAndTag,
    KeywordFlags, Limit, LimitMode, LimitTag, LuaTable, ModFlagOrTag, ModFlags, ModKind, ModName,
    ModTemplate, ModValue, Modifier, MultiplierTag, MultiplierThresholdTag, NameMatch, Number,
    Numeral, OneOrList, OutputName, PerStatTag, PercentStatTag, RampPoint, SkillIdTag,
    SkillNameTag, SkillTypeId, SkillTypeTag, SocketedInTag, Sockets, Source, SourceSlot,
    StatAmount, StatId, StatThresholdTag, TableKey, TagKind, TemplateValue, VarId,
};
use tc_core::{Error, ModProblem, ModSource, ParseResult, RequestBudget};

const TWO_53: f64 = 9_007_199_254_740_992.0;

fn key(name: &str) -> CanonKey {
    CanonKey::Str(name.to_owned())
}

fn int(index: i64) -> CanonKey {
    CanonKey::Int(IntKey::try_from(index).unwrap())
}

fn object(entries: Vec<(CanonKey, CanonValue)>) -> BTreeMap<CanonKey, CanonValue> {
    entries.into_iter().collect()
}

/// A valid `Life` BASE mod table, to break one field at a time.
fn life() -> BTreeMap<CanonKey, CanonValue> {
    object(vec![
        (key("name"), CanonValue::Str("Life".into())),
        (key("type"), CanonValue::Str("BASE".into())),
        (key("value"), CanonValue::Number(10.0)),
        (key("flags"), CanonValue::Number(0.0)),
        (key("keywordFlags"), CanonValue::Number(0.0)),
    ])
}

fn decode(table: BTreeMap<CanonKey, CanonValue>) -> Result<Modifier, Error> {
    Modifier::try_from(&CanonValue::Object(table))
}

fn failure(table: BTreeMap<CanonKey, CanonValue>) -> (String, ModProblem) {
    match decode(table) {
        Err(Error::InvalidMod { path, problem }) => (path.as_str().to_owned(), problem),
        other => panic!("expected InvalidMod, got {other:?}"),
    }
}

#[test]
fn mod_kinds_are_pobs_exact_type_strings() {
    for kind in ModKind::ALL {
        assert_eq!(ModKind::from_pob(kind.pob_name()), Some(kind));
    }
    assert_eq!(ModKind::from_pob("Flag"), Some(ModKind::ItemDisableFlag));
    assert_eq!(ModKind::from_pob("Base"), None);
    assert_eq!(ModKind::from_pob("flag"), None);
    let mut table = life();
    table.insert(key("type"), CanonValue::Str("flag".into()));
    assert_eq!(failure(table), ("/type".into(), ModProblem::UnknownModKind));
}

/// PoB `ModFlag`, copied from `Data/Global.lua` (lines 231-266) @ 0ed218c5, with `Trap` added
/// @ 868548716.
const POB_MOD_FLAGS: [(&str, u64); 34] = [
    ("ATTACK", 0x0000000000000001),
    ("SPELL", 0x0000000000000002),
    ("HIT", 0x0000000000000004),
    ("DOT", 0x0000000000000008),
    ("CAST", 0x0000000000000010),
    ("THORNS", 0x0000000000000020),
    ("MELEE", 0x0000000000000100),
    ("AREA", 0x0000000000000200),
    ("PROJECTILE", 0x0000000000000400),
    ("SOURCE_MASK", 0x0000000000000600),
    ("AILMENT", 0x0000000000000800),
    ("MELEE_HIT", 0x0000000000001000),
    ("WEAPON", 0x0000000000002000),
    ("AXE", 0x0000000000010000),
    ("BOW", 0x0000000000020000),
    ("CLAW", 0x0000000000040000),
    ("DAGGER", 0x0000000000080000),
    ("MACE", 0x0000000000100000),
    ("STAFF", 0x0000000000200000),
    ("SWORD", 0x0000000000400000),
    ("WAND", 0x0000000000800000),
    ("UNARMED", 0x0000000001000000),
    ("FISHING", 0x0000000002000000),
    ("CROSSBOW", 0x0000000004000000),
    ("FLAIL", 0x0000000008000000),
    ("SPEAR", 0x0000000010000000),
    ("WARSTAFF", 0x0000000020000000),
    ("TALISMAN", 0x0000000040000000),
    ("TRAP", 0x0000000080000000),
    ("WEAPON_MELEE", 0x0000000100000000),
    ("WEAPON_RANGED", 0x0000000200000000),
    ("WEAPON_1H", 0x0000000400000000),
    ("WEAPON_2H", 0x0000000800000000),
    ("WEAPON_MASK", 0x0000000F5FFF0000),
];

/// PoB `KeywordFlag`, copied from `Data/Global.lua` (lines 268-303) @ 0ed218c5.
const POB_KEYWORD_FLAGS: [(&str, u64); 30] = [
    ("AURA", 0x00000001),
    ("CURSE", 0x00000002),
    ("WARCRY", 0x00000004),
    ("MOVEMENT", 0x00000008),
    ("PHYSICAL", 0x00000010),
    ("FIRE", 0x00000020),
    ("COLD", 0x00000040),
    ("LIGHTNING", 0x00000080),
    ("CHAOS", 0x00000100),
    ("VAAL", 0x00000200),
    ("BOW", 0x00000400),
    ("ARROW", 0x00000800),
    ("TRAP", 0x00001000),
    ("MINE", 0x00002000),
    ("TOTEM", 0x00004000),
    ("MINION", 0x00008000),
    ("ATTACK", 0x00010000),
    ("SPELL", 0x00020000),
    ("HIT", 0x00040000),
    ("AILMENT", 0x00080000),
    ("BRAND", 0x00100000),
    ("POISON", 0x00200000),
    ("BLEED", 0x00400000),
    ("IGNITE", 0x00800000),
    ("PHYSICAL_DOT", 0x01000000),
    ("LIGHTNING_DOT", 0x02000000),
    ("COLD_DOT", 0x04000000),
    ("FIRE_DOT", 0x08000000),
    ("CHAOS_DOT", 0x10000000),
    ("MATCH_ALL", 0x40000000),
];

/// Each named constant has PoB's value, and every constant is in PoB's table.
fn assert_flags_match<F: Flags<Bits = u64>>(pob: &[(&str, u64)]) {
    assert_eq!(F::FLAGS.len(), pob.len(), "one constant per PoB flag");
    for &(name, bits) in pob {
        assert_eq!(
            F::from_name(name).map(|flag| flag.bits()),
            Some(bits),
            "{name}"
        );
    }
}

#[test]
fn flag_constants_are_pobs_values() {
    assert_flags_match::<ModFlags>(&POB_MOD_FLAGS);
    assert_flags_match::<KeywordFlags>(&POB_KEYWORD_FLAGS);
}

#[test]
fn flag_masks_are_the_union_of_their_members() {
    assert_eq!(ModFlags::SOURCE_MASK, ModFlags::AREA | ModFlags::PROJECTILE);
    // PoB's mask leaves out WARSTAFF.
    let weapon_types = ModFlags::AXE
        | ModFlags::BOW
        | ModFlags::CLAW
        | ModFlags::DAGGER
        | ModFlags::MACE
        | ModFlags::STAFF
        | ModFlags::SWORD
        | ModFlags::WAND
        | ModFlags::UNARMED
        | ModFlags::FISHING
        | ModFlags::CROSSBOW
        | ModFlags::FLAIL
        | ModFlags::SPEAR
        | ModFlags::TALISMAN;
    let weapon_classes = ModFlags::WEAPON_MELEE
        | ModFlags::WEAPON_RANGED
        | ModFlags::WEAPON_1H
        | ModFlags::WEAPON_2H;
    assert_eq!(ModFlags::WEAPON_MASK, weapon_types | weapon_classes);
}

#[test]
fn unknown_flag_bits_are_kept() {
    assert_eq!(ModFlags::from_bits_retain(0x80).bits(), 0x80);
}

#[test]
fn flags_decode_integers_up_to_2_pow_53_and_keep_unknown_bits() {
    let mut table = life();
    table.insert(key("flags"), CanonValue::Number(TWO_53));
    table.insert(key("keywordFlags"), CanonValue::Number(128.0 + 1.0));
    let modifier = decode(table).unwrap();
    assert_eq!(modifier.flags.bits(), 1 << 53);
    assert_eq!(modifier.keyword_flags, KeywordFlags::from_bits_retain(0x81));
}

#[test]
fn flags_outside_integers_in_range_are_rejected() {
    for field in ["flags", "keywordFlags"] {
        for bad in [TWO_53 + 2.0, -1.0, -0.0, 0.5, f64::NAN, f64::INFINITY] {
            let mut table = life();
            table.insert(key(field), CanonValue::Number(bad));
            assert_eq!(
                failure(table),
                (format!("/{field}"), ModProblem::InvalidFlags),
                "{field} = {bad}"
            );
        }
    }
    let mut table = life();
    table.insert(key("keywordFlags"), CanonValue::Str("0".into()));
    assert_eq!(
        failure(table),
        ("/keywordFlags".into(), ModProblem::WrongType)
    );
}

#[test]
fn source_category_is_the_first_run_without_colons() {
    let category = |source: &str| Source::new(source).category().map(str::to_owned);
    assert_eq!(category("Tree:1"), Some("Tree".into()));
    assert_eq!(category("Base"), Some("Base".into()));
    assert_eq!(category(":x"), Some("x".into()));
    assert_eq!(category("a::b"), Some("a".into()));
    assert_eq!(category(""), None);
    assert_eq!(category("::"), None);
}

#[test]
fn mod_name_splits_only_the_two_pob_prefixes() {
    let var = VarId::from_pob;
    assert_eq!(
        ModName::from_pob("Condition:X"),
        ModName::Condition(var("X"))
    );
    assert_eq!(
        ModName::from_pob("Multiplier:X"),
        ModName::Multiplier(var("X"))
    );
    assert_eq!(ModName::from_pob("Condition:"), ModName::Condition(var("")));
    let stat = ModName::from_pob("ConditionX");
    assert_eq!(stat, ModName::Stat(StatId::from_pob("ConditionX")));
    for name in [
        "Condition:X",
        "Multiplier:X",
        "Condition:",
        "ConditionX",
        "Life",
    ] {
        assert_eq!(ModName::from_pob(name).to_pob(), name);
    }
}

#[test]
fn intern_gives_the_from_pob_id_and_charges_every_call() {
    let mut budget = RequestBudget::default();
    let stat = StatId::intern("InternedStat", &mut budget).unwrap();
    assert_eq!(stat, StatId::from_pob("InternedStat"));
    assert_eq!(StatId::intern("Life", &mut budget).unwrap(), StatId::LIFE);
    let var = VarId::intern("InternedStat", &mut budget).unwrap();
    assert_eq!(var, VarId::from_pob("InternedStat"));
    let output = OutputName::intern("Life", &mut budget).unwrap();
    assert_eq!(output, OutputName::from_pob("Life"));
    assert_eq!(budget.used(Counter::Memory), 12 + 4 + 12 + 4);
}

#[test]
fn each_missing_field_is_reported_at_its_path() {
    for name in ["name", "type", "value", "flags", "keywordFlags"] {
        let mut table = life();
        table.remove(&key(name));
        assert_eq!(
            failure(table),
            (format!("/{name}"), ModProblem::MissingField)
        );
    }
}

#[test]
fn table_shape_errors_are_reported_at_their_paths() {
    let mut table = life();
    table.insert(key("converted"), CanonValue::Bool(true));
    assert_eq!(
        failure(table),
        ("/converted".into(), ModProblem::UnexpectedField)
    );

    let tag = || {
        CanonValue::Object(object(vec![(
            key("type"),
            CanonValue::Str("Global".into()),
        )]))
    };
    let mut table = life();
    table.extend([(int(1), tag()), (int(11), tag())]);
    assert_eq!(failure(table), ("/#11".into(), ModProblem::GappedTags));

    let mut table = life();
    table.insert(int(0), tag());
    assert_eq!(failure(table), ("/#0".into(), ModProblem::GappedTags));

    let mut table = life();
    table.insert(int(1), CanonValue::Number(1.0));
    assert_eq!(failure(table), ("/#1".into(), ModProblem::WrongType));

    let mut table = life();
    table.insert(key("name"), CanonValue::Bool(true));
    assert_eq!(failure(table), ("/name".into(), ModProblem::WrongType));

    let not_a_table = Modifier::try_from(&CanonValue::Array(vec![CanonValue::Bool(true)]));
    assert!(matches!(
        not_a_table,
        Err(Error::InvalidMod {
            problem: ModProblem::WrongType,
            ..
        })
    ));
}

#[test]
fn source_slot_and_its_number_round_trip_each_alone_or_together() {
    let slots = [
        (Some("Ring 2"), None),
        (None, Some(3.0)),
        (Some("Weapon 1"), Some(1.0)),
    ];
    for (name, num) in slots {
        let mut table = life();
        if let Some(name) = name {
            table.insert(key("sourceSlot"), CanonValue::Str(name.into()));
        }
        if let Some(num) = num {
            table.insert(key("sourceSlotNum"), CanonValue::Number(num));
        }
        let modifier = decode(table.clone()).unwrap();
        let want = SourceSlot {
            name: name.map(Into::into),
            num,
        };
        assert_eq!(modifier.source_slot.as_deref(), Some(&want));
        assert_eq!(CanonValue::from(&modifier), CanonValue::Object(table));
    }
    assert_eq!(decode(life()).unwrap().source_slot, None);
}

#[test]
fn parsed_line_round_trips() {
    let mut table = life();
    table.insert(
        key("parsedLine"),
        CanonValue::Str("10% increased Effect".into()),
    );
    let modifier = decode(table.clone()).unwrap();
    assert_eq!(
        modifier.parsed_line.as_deref().map(|line| &**line),
        Some("10% increased Effect")
    );
    assert_eq!(CanonValue::from(&modifier), CanonValue::Object(table));
    assert_eq!(decode(life()).unwrap().parsed_line, None);
}

#[test]
fn source_slot_of_the_wrong_type_is_rejected_at_its_path() {
    for (field, value) in [
        ("parsedLine", CanonValue::Bool(true)),
        ("sourceSlot", CanonValue::Number(1.0)),
        ("sourceSlotNum", CanonValue::Str("1".into())),
    ] {
        let mut table = life();
        table.insert(key(field), value);
        assert_eq!(failure(table), (format!("/{field}"), ModProblem::WrongType));
    }
}

#[test]
fn a_stat_map_template_rejects_a_source_slot() {
    for field in ["sourceSlot", "parsedLine"] {
        let mut table = life();
        table.insert(key(field), CanonValue::Str("Helmet".into()));
        let template = ModTemplate::try_from(&CanonValue::Object(table));
        assert!(matches!(
            template,
            Err(Error::InvalidMod {
                problem: ModProblem::UnexpectedField,
                ..
            })
        ));
    }
}

#[test]
fn set_source_sets_the_mod_and_its_nested_mod() {
    let nested = CanonValue::Object(object(vec![(key("mod"), CanonValue::Object(life()))]));
    let mut table = life();
    table.insert(key("value"), nested);
    let mut modifier = decode(table).unwrap();
    modifier.set_source("Item:1:Ring");
    assert_eq!(modifier.source, Some(Source::new("Item:1:Ring")));
    let ModValue::Table(value) = &mut modifier.value else {
        panic!("{:?}", modifier.value);
    };
    let inner = value.set_nested_mod(None).unwrap();
    assert_eq!(inner.source, Some(Source::new("Item:1:Ring")));
}

#[test]
fn a_nested_mod_is_decoded_strictly() {
    let mut inner = life();
    inner.insert(key("flags"), CanonValue::Number(-1.0));
    let mut table = life();
    let value = object(vec![(key("mod"), CanonValue::Object(inner))]);
    table.insert(key("value"), CanonValue::Object(value));
    let error = decode(table).unwrap_err();
    assert_eq!(
        error.to_string(),
        "invalid mod at path \"/value/mod/flags\": flags are not an integer in [0, 2^53]"
    );

    let mut table = life();
    let value = object(vec![(key("mod"), CanonValue::Number(5.0))]);
    table.insert(key("value"), CanonValue::Object(value));
    assert_eq!(failure(table), ("/value/mod".into(), ModProblem::WrongType));

    let mut table = life();
    let value = object(vec![(key("mod"), CanonValue::Object(life()))]);
    table.insert(key("value"), CanonValue::Object(value));
    let modifier = decode(table.clone()).unwrap();
    assert_eq!(CanonValue::from(&modifier), CanonValue::Object(table));
    let ModValue::Table(value) = modifier.value else {
        panic!("not a table");
    };
    assert_eq!(value.nested_mod().map(|m| m.kind), Some(ModKind::Base));
    assert_eq!(value.len(), 1);
}

fn template(table: BTreeMap<CanonKey, CanonValue>) -> Result<ModTemplate, Error> {
    ModTemplate::try_from(&CanonValue::Object(table))
}

#[test]
fn template_without_value_or_type_leaves_them_absent() {
    let mut table = life();
    table.remove(&key("value"));
    table.remove(&key("type"));
    table.insert(key("source"), CanonValue::Str("Skill:ArcPlayer".into()));
    table.insert(
        int(1),
        CanonValue::Object(object(vec![(
            key("type"),
            CanonValue::Str("Global".into()),
        )])),
    );
    let got = template(table).unwrap();
    assert_eq!(
        (got.name, got.kind, got.value, got.flags, got.keyword_flags),
        (
            ModName::from_pob("Life"),
            None,
            None,
            ModFlags::empty(),
            KeywordFlags::empty()
        )
    );
    assert_eq!(got.source, Some(Source::new("Skill:ArcPlayer")));
    assert_eq!(got.tags.len(), 1);
}

#[test]
fn template_with_an_empty_tag_slot_is_gapped_at_the_tag_after_it() {
    let tag = || {
        CanonValue::Object(object(vec![(
            key("type"),
            CanonValue::Str("Global".into()),
        )]))
    };
    let mut table = life();
    table.extend([(int(1), tag()), (int(3), tag())]);
    let Err(Error::InvalidMod { path, problem }) = template(table) else {
        panic!("expected InvalidMod");
    };
    assert_eq!((path.as_str(), problem), ("/#3", ModProblem::GappedTags));
}

#[test]
fn template_of_a_whole_mod_holds_its_kind_and_value() {
    let got = template(life()).unwrap();
    assert_eq!(
        (got.kind, got.value),
        (
            Some(ModKind::Base),
            Some(TemplateValue::Value(ModValue::Number(10.0)))
        )
    );
}

#[test]
fn template_table_value_with_key_mod_nests_a_template() {
    let mut inner = life();
    inner.remove(&key("value"));
    let mut table = life();
    let value = object(vec![
        (key("mod"), CanonValue::Object(inner)),
        (key("unscalable"), CanonValue::Bool(true)),
    ]);
    table.insert(key("value"), CanonValue::Object(value));
    let Some(TemplateValue::Nested {
        table,
        template: nested,
    }) = template(table).unwrap().value
    else {
        panic!("not nested");
    };
    assert_eq!(
        table.iter().collect::<Vec<_>>(),
        [(&TableKey::Str("unscalable".into()), &ModValue::Bool(true))]
    );
    assert_eq!((nested.kind, nested.value), (Some(ModKind::Base), None));

    let mut table = life();
    let value = object(vec![(key("key"), CanonValue::Str("radius".into()))]);
    table.insert(key("value"), CanonValue::Object(value));
    let Some(TemplateValue::Value(ModValue::Table(value))) = template(table).unwrap().value else {
        panic!("not a plain table");
    };
    assert_eq!(
        value.get(&TableKey::Str("key".into())),
        Some(&ModValue::Str("radius".into()))
    );
}

#[test]
fn template_problems_are_reported_at_their_paths() {
    let invalid = |table| match template(table) {
        Err(Error::InvalidMod { path, problem }) => (path.as_str().to_owned(), problem),
        other => panic!("expected InvalidMod, got {other:?}"),
    };
    for name in ["name", "flags", "keywordFlags"] {
        let mut table = life();
        table.remove(&key(name));
        assert_eq!(
            invalid(table),
            (format!("/{name}"), ModProblem::MissingField)
        );
    }
    let mut table = life();
    table.insert(key("div"), CanonValue::Number(1000.0));
    assert_eq!(invalid(table), ("/div".into(), ModProblem::UnexpectedField));
    let mut table = life();
    let flags_as_tag = object(vec![(key("type"), CanonValue::Str("Condition".into()))]);
    table.insert(key("flags"), CanonValue::Object(flags_as_tag));
    assert_eq!(invalid(table), ("/flags".into(), ModProblem::WrongType));
    let mut inner = life();
    inner.remove(&key("name"));
    let mut table = life();
    let value = object(vec![(key("mod"), CanonValue::Object(inner))]);
    table.insert(key("value"), CanonValue::Object(value));
    assert_eq!(
        invalid(table),
        ("/value/mod/name".into(), ModProblem::MissingField)
    );
    let mut table = life();
    let value = object(vec![
        (
            key("a"),
            CanonValue::Object(object(vec![(key("mod"), CanonValue::Number(1.0))])),
        ),
        (key("mod"), CanonValue::Object(life())),
    ]);
    table.insert(key("value"), CanonValue::Object(value));
    assert_eq!(
        invalid(table),
        ("/value/a/mod".into(), ModProblem::WrongType)
    );
}

#[test]
fn only_a_nested_mod_can_hold_key_mod() {
    let mut table = LuaTable::new();
    let reserved = TableKey::Str("mod".into());
    assert_eq!(
        table.insert(reserved.clone(), ModValue::Bool(true)),
        Err(ModValue::Bool(true))
    );
    assert!(table.is_empty());
    assert_eq!(table.get(&reserved), None);

    let inner = decode(life()).unwrap();
    assert_eq!(table.set_nested_mod(Some(inner.clone())), None);
    assert_eq!(table.nested_mod(), Some(&inner));
    assert_eq!(table.iter().count(), 0, "iter leaves the nested mod out");
    assert_eq!(table.set_nested_mod(None), Some(inner));
    assert!(table.is_empty());
}

#[test]
fn shared_tag_fields_move_into_the_tag() {
    let tag = object(vec![
        (key("type"), CanonValue::Str("DisablesItem".into())),
        (key("globalLimit"), CanonValue::Number(100.0)),
        (key("globalLimitKey"), CanonValue::Str("K".into())),
        (key("unscalable"), CanonValue::Bool(true)),
    ]);
    let mut table = life();
    table.insert(int(1), CanonValue::Object(tag));
    let modifier = decode(table.clone()).unwrap();
    let tag = &modifier.tags[0];
    let limit = GlobalLimit {
        limit: 100.0,
        key: "K".into(),
    };
    assert_eq!(tag.global_limit, Some(limit));
    assert!(tag.unscalable);
    let TagKind::Unknown(raw) = &tag.kind else {
        panic!("a deferred kind stays raw");
    };
    assert_eq!(raw.reason, Fallback::Deferred);
    assert_eq!(raw.table.len(), 1, "only `type` stays raw");
    assert_eq!(CanonValue::from(&modifier), CanonValue::Object(table));
}

#[test]
fn a_sequence_value_comes_back_as_an_array() {
    let mut table = life();
    let items = vec![CanonValue::Number(1.0), CanonValue::Str("a".into())];
    table.insert(key("value"), CanonValue::Array(items));
    let modifier = decode(table.clone()).unwrap();
    assert_eq!(CanonValue::from(&modifier), CanonValue::Object(table));
}

struct NoLines;

impl ModSource for NoLines {
    fn parse(&self, line: &str, _: &mut RequestBudget) -> Result<Option<ParseResult>, Error> {
        Ok((line == "known").then_some(ParseResult {
            mods: None,
            extra: Some(line.into()),
        }))
    }
}

#[test]
fn mod_source_is_usable_as_a_shared_trait_object() {
    let source: &(dyn ModSource + Send + Sync) = &NoLines;
    let mut budget = RequestBudget::default();
    assert_eq!(source.parse("other", &mut budget).unwrap(), None);
    let parsed = source.parse("known", &mut budget).unwrap().unwrap();
    assert_eq!(parsed.extra.as_deref(), Some("known"));
}

#[test]
#[cfg(target_pointer_width = "64")]
fn tag_and_modifier_sizes_are_pinned() {
    assert_eq!(size_of::<tc_core::model::Tag>(), 88);
    assert_eq!(size_of::<Modifier>(), 136);
}

#[test]
fn actor_links_are_pobs_actor_strings() {
    for link in ActorLink::ALL {
        assert_eq!(ActorLink::from_pob(link.pob_name()), Some(link));
    }
    assert_eq!(ActorLink::from_pob("Enemy"), None);
}

fn text(s: &str) -> CanonValue {
    CanonValue::Str(s.into())
}

fn texts(items: &[&str]) -> CanonValue {
    CanonValue::Array(items.iter().copied().map(text).collect())
}

/// The kind of a tag decoded from `fields`, after checking that the mod round-trips.
fn tag_kind(fields: Vec<(&str, CanonValue)>) -> TagKind {
    let tag = fields.into_iter().map(|(name, v)| (key(name), v)).collect();
    let mut table = life();
    table.insert(int(1), CanonValue::Object(tag));
    let modifier = decode(table.clone()).unwrap();
    assert_eq!(CanonValue::from(&modifier), CanonValue::Object(table));
    modifier.tags[0].kind.clone()
}

#[test]
fn condition_payloads_hold_each_field() {
    let kind = tag_kind(vec![
        ("type", text("Condition")),
        ("var", text("FullLife")),
        ("neg", CanonValue::Bool(true)),
    ]);
    let want = ConditionTag {
        actor: None,
        vars: OneOrList::One(VarId::from_pob("FullLife")),
        neg: true,
    };
    assert_eq!(kind, TagKind::Condition(want));

    let kind = tag_kind(vec![
        ("actor", text("enemy")),
        ("type", text("Condition")),
        ("var", text("HaveTotem")),
    ]);
    let want = ConditionTag {
        actor: Some(ActorLink::Enemy),
        vars: OneOrList::One(VarId::from_pob("HaveTotem")),
        neg: false,
    };
    assert_eq!(kind, TagKind::Condition(want));

    let kind = tag_kind(vec![
        ("type", text("ActorCondition")),
        ("actor", text("enemy")),
        ("varList", texts(&["Shocked", "Chilled"])),
        ("neg", CanonValue::Bool(true)),
    ]);
    let want = ActorConditionTag {
        actor: Some(ActorLink::Enemy),
        vars: Some(OneOrList::List(vec![
            VarId::from_pob("Shocked"),
            VarId::from_pob("Chilled"),
        ])),
        neg: true,
    };
    assert_eq!(kind, TagKind::ActorCondition(want));
}

fn num(x: f64) -> CanonValue {
    CanonValue::Number(x)
}

const ON: CanonValue = CanonValue::Bool(true);

#[test]
fn multiplier_payloads_hold_each_field() {
    let kind = tag_kind(vec![
        ("type", text("Multiplier")),
        ("actor", text("player")),
        ("limitActor", text("parent")),
        ("var", text("PowerCharge")),
        ("div", num(2.0)),
        ("divVar", text("D")),
        ("limit", num(5.0)),
        ("limitTotal", ON),
        ("invert", ON),
        ("base", num(1.5)),
        ("scalar", text("S")),
    ]);
    let want = MultiplierTag {
        actor: Some(ActorLink::Player),
        limit_actor: Some(ActorLink::Parent),
        vars: OneOrList::One(VarId::from_pob("PowerCharge")),
        div: Some(2.0.into()),
        div_var: Some(VarId::from_pob("D")),
        limit: Some(Limit {
            amount: Amount::Value(5.0.into()),
            mode: LimitMode::Total,
        }),
        invert: true,
        base: Some(1.5.into()),
        scalar: Some(VarId::from_pob("S")),
    };
    assert_eq!(kind, TagKind::Multiplier(Box::new(want)));

    let kind = tag_kind(vec![
        ("type", text("Multiplier")),
        ("varList", texts(&["A", "B"])),
        ("limitVar", text("L")),
        ("limitNegTotal", ON),
    ]);
    let TagKind::Multiplier(payload) = kind else {
        panic!("not a typed multiplier: {kind:?}");
    };
    let limit = Limit {
        amount: Amount::Var(VarId::from_pob("L")),
        mode: LimitMode::NegTotal,
    };
    assert_eq!(payload.limit, Some(limit));
}

#[test]
fn multiplier_threshold_payloads_hold_each_field() {
    let kind = tag_kind(vec![
        ("type", text("MultiplierThreshold")),
        ("actor", text("enemy")),
        ("thresholdActor", text("parent")),
        ("var", text("X")),
        ("threshold", num(3.0)),
        ("upper", ON),
        ("scalar", text("S")),
    ]);
    let want = MultiplierThresholdTag {
        actor: Some(ActorLink::Enemy),
        threshold_actor: Some(ActorLink::Parent),
        vars: OneOrList::One(VarId::from_pob("X")),
        threshold: Amount::Value(3.0.into()),
        upper: true,
        equals: false,
        scalar: Some(VarId::from_pob("S")),
    };
    assert_eq!(kind, TagKind::MultiplierThreshold(Box::new(want)));

    let kind = tag_kind(vec![
        ("type", text("MultiplierThreshold")),
        ("varList", texts(&["A", "B"])),
        ("thresholdVar", text("T")),
        ("equals", ON),
    ]);
    let want = MultiplierThresholdTag {
        actor: None,
        threshold_actor: None,
        vars: OneOrList::List(vec![VarId::from_pob("A"), VarId::from_pob("B")]),
        threshold: Amount::Var(VarId::from_pob("T")),
        upper: false,
        equals: true,
        scalar: None,
    };
    assert_eq!(kind, TagKind::MultiplierThreshold(Box::new(want)));
}

#[test]
fn stat_payloads_hold_each_field() {
    let kind = tag_kind(vec![
        ("type", text("PerStat")),
        ("actor", text("parent")),
        ("stat", text("Str")),
        ("div", num(5.0)),
        ("divVar", text("D")),
        ("limit", num(10.0)),
        ("limitTotal", ON),
        ("base", num(2.0)),
    ]);
    let want = PerStatTag {
        actor: Some(ActorLink::Parent),
        stats: OneOrList::One(OutputName::from_pob("Str")),
        div: Some(5.0.into()),
        div_var: Some(VarId::from_pob("D")),
        limit: Some(Limit {
            amount: Amount::Value(10.0.into()),
            mode: LimitMode::Total,
        }),
        base: Some(2.0.into()),
    };
    assert_eq!(kind, TagKind::PerStat(Box::new(want)));

    let kind = tag_kind(vec![
        ("type", text("PercentStat")),
        ("actor", text("enemy")),
        ("statList", texts(&["Life", "Mana"])),
        ("percent", num(10.0)),
        ("floor", ON),
        ("limitVar", text("L")),
        ("base", num(1.0)),
    ]);
    let want = PercentStatTag {
        actor: Some(ActorLink::Enemy),
        stats: OneOrList::List(vec![
            OutputName::from_pob("Life"),
            OutputName::from_pob("Mana"),
        ]),
        percent: Some(Amount::Value(10.0.into())),
        floor: true,
        limit: Some(Limit {
            amount: Amount::Var(VarId::from_pob("L")),
            mode: LimitMode::Cap,
        }),
        base: Some(1.0.into()),
    };
    assert_eq!(kind, TagKind::PercentStat(Box::new(want)));

    let kind = tag_kind(vec![
        ("type", text("StatThreshold")),
        ("stat", text("Str")),
        ("threshold", num(100.0)),
        ("thresholdPercent", num(50.0)),
        ("upper", ON),
    ]);
    let want = StatThresholdTag {
        stats: OneOrList::One(OutputName::from_pob("Str")),
        threshold: StatAmount::Value(100.0.into()),
        threshold_percent: Some(Amount::Value(50.0.into())),
        upper: true,
    };
    assert_eq!(kind, TagKind::StatThreshold(Box::new(want)));

    let kind = tag_kind(vec![
        ("type", text("StatThreshold")),
        ("statList", texts(&["Str", "Dex"])),
        ("thresholdStat", text("Int")),
        ("thresholdPercentVar", text("V")),
    ]);
    let want = StatThresholdTag {
        stats: OneOrList::List(vec![
            OutputName::from_pob("Str"),
            OutputName::from_pob("Dex"),
        ]),
        threshold: StatAmount::Stat(OutputName::from_pob("Int")),
        threshold_percent: Some(Amount::Var(VarId::from_pob("V"))),
        upper: false,
    };
    assert_eq!(kind, TagKind::StatThreshold(Box::new(want)));
}

#[test]
fn numeral_accepts_only_plain_decimals() {
    let cases = [
        ("0", Some(0.0)),
        ("08", Some(8.0)),
        ("12", Some(12.0)),
        ("1.5", Some(1.5)),
        ("0.1", Some(0.1)),
        ("", None),
        (".5", None),
        ("1.", None),
        ("1.2.3", None),
        ("1e3", None),
        ("-1", None),
        ("+1", None),
        (" 8", None),
        ("8 ", None),
        ("inf", None),
        ("\u{663}", None),
    ];
    for (text, want) in cases {
        let numeral = Numeral::new(text);
        assert_eq!(numeral.as_ref().map(Numeral::value), want, "{text:?}");
        assert!(
            numeral.is_none_or(|numeral| numeral.as_str() == text),
            "{text:?}"
        );
    }
}

#[test]
fn numeral_tag_fields_are_kept_as_text() {
    let numeral = |text| Number::Numeral(Numeral::new(text).unwrap());
    let kind = tag_kind(vec![
        ("type", text("PercentStat")),
        ("stat", text("EnergyShield")),
        ("percent", text("8")),
    ]);
    let want = PercentStatTag {
        actor: None,
        stats: OneOrList::One(OutputName::from_pob("EnergyShield")),
        percent: Some(Amount::Value(numeral("8"))),
        floor: false,
        limit: None,
        base: None,
    };
    assert_eq!(kind, TagKind::PercentStat(Box::new(want)));

    let kind = tag_kind(vec![
        ("type", text("Multiplier")),
        ("var", text("CurrentEnergyShield")),
        ("div", text("1")),
        ("limit", text("150")),
        ("base", text("2.5")),
    ]);
    let TagKind::Multiplier(payload) = kind else {
        panic!("not a typed multiplier: {kind:?}");
    };
    assert_eq!(payload.div, Some(numeral("1")));
    assert_eq!(
        payload.limit.map(|limit| limit.amount),
        Some(Amount::Value(numeral("150")))
    );
    assert_eq!(payload.base.as_ref().map(Number::value), Some(2.5));
}

#[test]
fn skill_type_id_accepts_only_whole_numbers_in_u32() {
    let cases = [
        (0.0, true),
        (93.0, true),
        (4_294_967_295.0, true),
        (4_294_967_296.0, false),
        (1.5, false),
        (-1.0, false),
        (-0.0, false),
        (f64::NAN, false),
        (f64::INFINITY, false),
    ];
    for (value, valid) in cases {
        let id = SkillTypeId::from_pob(value);
        assert_eq!(id.is_some(), valid, "{value:?}");
        if let Some(id) = id {
            assert_eq!(id.pob_value().to_bits(), value.to_bits(), "{value:?}");
        }
    }
}

fn skill_type(value: f64) -> SkillTypeId {
    SkillTypeId::from_pob(value).unwrap()
}

#[test]
fn skill_type_payloads_hold_each_field() {
    let kind = tag_kind(vec![
        ("type", text("SkillType")),
        ("skillType", num(52.0)),
        ("neg", ON),
    ]);
    let want = SkillTypeTag {
        types: Some(OneOrList::One(skill_type(52.0))),
        neg: true,
    };
    assert_eq!(kind, TagKind::SkillType(want));

    let list = CanonValue::Array(vec![num(29.0), num(28.0)]);
    let kind = tag_kind(vec![("type", text("SkillType")), ("skillTypeList", list)]);
    let want = SkillTypeTag {
        types: Some(OneOrList::List(vec![skill_type(29.0), skill_type(28.0)])),
        neg: false,
    };
    assert_eq!(kind, TagKind::SkillType(want));

    let kind = tag_kind(vec![("type", text("SkillType"))]);
    let want = SkillTypeTag {
        types: None,
        neg: false,
    };
    assert_eq!(kind, TagKind::SkillType(want));
}

#[test]
fn skill_name_payloads_hold_each_field() {
    let kind = tag_kind(vec![
        ("type", text("SkillName")),
        ("skillNameList", texts(&["Bone Offering", "Pain Offering"])),
        ("partialMatch", ON),
        ("summonSkill", ON),
        ("neg", ON),
    ]);
    let want = SkillNameTag {
        names: OneOrList::List(vec!["Bone Offering".into(), "Pain Offering".into()]),
        matching: NameMatch::Partial,
        summon: true,
        neg: true,
    };
    assert_eq!(kind, TagKind::SkillName(want));

    let kind = tag_kind(vec![
        ("type", text("SkillName")),
        ("skillName", text("Scapegoat")),
        ("includeTransfigured", ON),
    ]);
    let want = SkillNameTag {
        names: OneOrList::One("Scapegoat".into()),
        matching: NameMatch::Transfigured,
        summon: false,
        neg: false,
    };
    assert_eq!(kind, TagKind::SkillName(want));

    let kind = tag_kind(vec![("type", text("SkillName")), ("skillName", text("X"))]);
    let TagKind::SkillName(payload) = kind else {
        panic!("not a typed skill name: {kind:?}");
    };
    assert_eq!(payload.matching, NameMatch::Exact);
}

#[test]
fn skill_id_and_base_flag_payloads_hold_each_field() {
    let kind = tag_kind(vec![
        ("type", text("SkillId")),
        ("skillId", text("ElementalStormPlayer")),
    ]);
    let want = SkillIdTag {
        skill_id: Some("ElementalStormPlayer".into()),
    };
    assert_eq!(kind, TagKind::SkillId(want));
    let kind = tag_kind(vec![("type", text("SkillId"))]);
    assert_eq!(kind, TagKind::SkillId(SkillIdTag { skill_id: None }));

    let kind = tag_kind(vec![
        ("type", text("BaseFlag")),
        ("baseFlag", text("duration")),
        ("neg", ON),
    ]);
    let want = BaseFlagTag {
        flag: "duration".into(),
        neg: true,
    };
    assert_eq!(kind, TagKind::BaseFlag(want));
}

#[test]
fn any_of_payloads_hold_each_field() {
    let kind = tag_kind(vec![
        ("type", text("SkillPart")),
        ("skillPart", num(2.0)),
        ("neg", ON),
    ]);
    let want = AnyOfTag {
        items: OneOrList::One(2),
        neg: true,
    };
    assert_eq!(kind, TagKind::SkillPart(want));

    let list = CanonValue::Array(vec![num(1.0), num(3.0)]);
    let kind = tag_kind(vec![("type", text("SkillPart")), ("skillPartList", list)]);
    let want = AnyOfTag {
        items: OneOrList::List(vec![1, 3]),
        neg: false,
    };
    assert_eq!(kind, TagKind::SkillPart(want));

    let names = |items: &[&str]| OneOrList::List(items.iter().map(|&s| s.into()).collect());
    let cases = [
        ("SlotName", "slotName", "slotNameList"),
        ("GemTag", "gemTag", "gemTagList"),
        ("MonsterTag", "monsterTag", "monsterTagList"),
    ];
    for (kind_name, one, list) in cases {
        let one_kind = tag_kind(vec![("type", text(kind_name)), (one, text("A"))]);
        let list_kind = tag_kind(vec![
            ("type", text(kind_name)),
            (list, texts(&["A", "B"])),
            ("neg", ON),
        ]);
        let one_want = AnyOfTag {
            items: OneOrList::One("A".into()),
            neg: false,
        };
        let list_want = AnyOfTag {
            items: names(&["A", "B"]),
            neg: true,
        };
        let (one_want, list_want) = match kind_name {
            "SlotName" => (TagKind::SlotName(one_want), TagKind::SlotName(list_want)),
            "GemTag" => (TagKind::GemTag(one_want), TagKind::GemTag(list_want)),
            _ => (
                TagKind::MonsterTag(one_want),
                TagKind::MonsterTag(list_want),
            ),
        };
        assert_eq!(one_kind, one_want, "{kind_name}");
        assert_eq!(list_kind, list_want, "{kind_name}");
    }
}

#[test]
fn flag_tag_payloads_hold_each_field() {
    let kind = tag_kind(vec![("type", text("ModFlagOr")), ("modFlags", num(1024.0))]);
    let want = ModFlagOrTag {
        flags: ModFlags::from_bits_retain(1024),
    };
    assert_eq!(kind, TagKind::ModFlagOr(want));

    let kind = tag_kind(vec![
        ("type", text("KeywordFlagAnd")),
        ("keywordFlags", num(TWO_53)),
    ]);
    let want = KeywordFlagAndTag {
        flags: KeywordFlags::from_bits_retain(1 << 53),
    };
    assert_eq!(kind, TagKind::KeywordFlagAnd(want));
}

#[test]
fn scaling_tag_payloads_hold_each_field() {
    let kind = tag_kind(vec![
        ("type", text("Limit")),
        ("limit", num(90.0)),
        ("neg", ON),
    ]);
    let want = LimitTag {
        amount: Amount::Value(90.0.into()),
        neg: true,
    };
    assert_eq!(kind, TagKind::Limit(want));
    let kind = tag_kind(vec![("type", text("Limit")), ("limitVar", text("L"))]);
    let want = LimitTag {
        amount: Amount::Var(VarId::from_pob("L")),
        neg: false,
    };
    assert_eq!(kind, TagKind::Limit(want));

    let point =
        |distance: f64, multiplier: f64| CanonValue::Array(vec![num(distance), num(multiplier)]);
    let ramp = CanonValue::Array(vec![point(35.0, 0.2), point(70.0, 0.0)]);
    let kind = tag_kind(vec![("type", text("DistanceRamp")), ("ramp", ramp)]);
    let want = DistanceRampTag {
        ramp: vec![
            RampPoint {
                distance: 35.0,
                multiplier: 0.2,
            },
            RampPoint {
                distance: 70.0,
                multiplier: 0.0,
            },
        ],
    };
    assert_eq!(kind, TagKind::DistanceRamp(want));
}

#[test]
fn socketed_in_payloads_hold_each_field() {
    let kind = tag_kind(vec![
        ("type", text("SocketedIn")),
        ("slotName", text("{SlotName}")),
        ("slotType", text("Weapon")),
        ("keyword", text("strength")),
        ("socketColor", text("R")),
        ("sockets", CanonValue::Array(vec![num(1.0), num(2.0)])),
        ("neg", ON),
    ]);
    let want = SocketedInTag {
        slot_name: Some("{SlotName}".into()),
        slot_type: Some("Weapon".into()),
        keyword: Some("strength".into()),
        socket_color: Some("R".into()),
        sockets: Some(Sockets::Numbered(vec![1, 2])),
        neg: true,
    };
    assert_eq!(kind, TagKind::SocketedIn(Box::new(want)));

    for (value, want) in [(text("all"), Sockets::All), (num(3.0), Sockets::Fewer(3.0))] {
        let kind = tag_kind(vec![("type", text("SocketedIn")), ("sockets", value)]);
        let TagKind::SocketedIn(payload) = kind else {
            panic!("not a typed socketed-in tag: {kind:?}");
        };
        assert_eq!(payload.sockets, Some(want));
    }
}

#[test]
fn item_condition_payloads_hold_each_field() {
    let kind = tag_kind(vec![
        ("type", text("ItemCondition")),
        ("itemSlot", text("{SlotName}")),
        ("allSlots", ON),
        ("searchCond", text("chaos")),
        ("excludeSelf", ON),
        ("rarityCond", text("UNIQUE")),
        ("corruptedCond", ON),
        ("neg", ON),
    ]);
    let want = ItemConditionTag {
        item_slot: "{SlotName}".into(),
        slots: ItemSlots::All,
        search: Some(ItemSearch {
            text: "chaos".into(),
            exclude_self: true,
        }),
        rarity: Some("UNIQUE".into()),
        corrupted: true,
        neg: true,
    };
    assert_eq!(kind, TagKind::ItemCondition(Box::new(want)));

    let kind = tag_kind(vec![
        ("type", text("ItemCondition")),
        ("itemSlot", text("Ring")),
        ("bothSlots", ON),
    ]);
    let want = ItemConditionTag {
        item_slot: "Ring".into(),
        slots: ItemSlots::Both,
        search: None,
        rarity: None,
        corrupted: false,
        neg: false,
    };
    assert_eq!(kind, TagKind::ItemCondition(Box::new(want)));
}

fn condition(var: &str) -> CanonValue {
    CanonValue::Object(object(vec![
        (key("type"), text("Condition")),
        (key("var"), text(var)),
    ]))
}

/// A `Life` mod with a `Condition` tag named after each slot in `slots`.
fn slotted(slots: &[(i64, &str)]) -> Modifier {
    let mut table = life();
    table.extend(slots.iter().map(|&(slot, var)| (int(slot), condition(var))));
    decode(table).unwrap()
}

fn vars<'a>(
    tags: impl IntoIterator<Item = Option<&'a tc_core::model::Tag>>,
) -> Vec<Option<String>> {
    tags.into_iter()
        .map(|tag| match &tag?.kind {
            TagKind::Condition(condition) => Some(format!("{:?}", condition.vars)),
            other => panic!("unexpected tag {other:?}"),
        })
        .collect()
}

#[test]
fn gapped_tags_keep_every_slot_and_show_only_the_prefix_from_slot_1() {
    let doomfletch = slotted(&[(2, "A"), (3, "B")]);
    assert!(doomfletch.visible().is_empty() && doomfletch.is_gapped());
    assert_eq!(doomfletch.lua_len(), None);
    let slots = vars(doomfletch.slots());
    assert!(slots[0].is_none() && slots[1].is_some() && slots[2].is_some());

    let after_gap = slotted(&[(1, "A"), (3, "B")]);
    assert_eq!(after_gap.visible().len(), 1);
    assert_eq!(vars(after_gap.slots())[1], None);

    let two_empty = slotted(&[(3, "A")]);
    assert_eq!(vars(two_empty.slots()).len(), 3);
    assert!(two_empty.visible().is_empty());

    let ungapped = slotted(&[(1, "A"), (2, "B")]);
    assert!(!ungapped.is_gapped());
    assert_eq!(ungapped.lua_len(), Some(2));
    assert!(slotted(&[(9, "A")]).is_gapped());
}

#[test]
fn gapped_tags_round_trip_and_count_their_hidden_slots() {
    let mut table = life();
    table.extend([(int(2), condition("A")), (int(3), condition("B"))]);
    let modifier = decode(table.clone()).unwrap();
    assert_eq!(CanonValue::from(&modifier), CanonValue::Object(table));
    assert!(
        modifier.heap_bytes() > slotted(&[]).heap_bytes() + 2 * size_of::<tc_core::model::Tag>()
    );
}

#[test]
fn filling_slot_1_shows_the_slots_up_to_the_next_gap() {
    let filled = |slots: &[(i64, &str)]| {
        let mut modifier = slotted(slots);
        modifier.fill_first_slot(slotted(&[(1, "Fill")]).visible()[0].clone());
        modifier
    };
    let doomfletch = filled(&[(2, "A"), (3, "B")]);
    assert_eq!(doomfletch.visible().len(), 3);
    assert_eq!(doomfletch.lua_len(), Some(3));

    let two_empty = filled(&[(3, "A")]);
    assert_eq!(two_empty.visible().len(), 1);
    assert_eq!(vars(two_empty.slots()).len(), 3);

    let untagged = filled(&[]);
    assert_eq!(untagged.lua_len(), Some(1));
    let replaced = filled(&[(1, "A"), (2, "B")]);
    assert_eq!(replaced.lua_len(), Some(2));
    assert_eq!(vars(replaced.slots())[0], vars(untagged.slots())[0]);
}
