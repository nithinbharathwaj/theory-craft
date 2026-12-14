//! The tags that match the skill, gem, slot or flags a query is for, and the `Limit` and
//! `DistanceRamp` tags: the branches the L0 corpus draws rarely, nil against table cfgs, and the
//! failures.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::borrow::Cow;

use tc_core::budget::RequestBudget;
use tc_core::canon;
use tc_core::model::{KeywordFlags, ModFlags, ModValue, Modifier, OutputName, SkillTypeId, VarId};
use tc_moddb::{
    CfgForm, Error, Gem, GemIds, Operation, Precision, QueryCfg, StoreClass, StoreId, World,
};

fn budget() -> RequestBudget {
    RequestBudget::default()
}

/// A world of one actor with one ModDB.
fn world() -> (World, StoreId) {
    let mut world = World::new(Precision::new(1).unwrap());
    let actor = world.add_actor(&mut budget()).unwrap();
    let store = world
        .add_store(actor, StoreClass::ModDb, &mut budget())
        .unwrap();
    world.set_mod_db(actor, store).unwrap();
    (world, store)
}

/// A BASE `Life` mod of the canon `value` with the canon `tag`.
fn tagged(value: &str, tag: &str) -> Modifier {
    let json = format!(
        r##"{{"#1":{tag},"flags":0,"keywordFlags":0,"name":"Life","type":"BASE","value":{value}}}"##
    );
    Modifier::try_from(&canon::decode(json.as_bytes()).unwrap()).unwrap()
}

/// The value of a mod of value 1 with `tag`, under `cfg`; `None` when the tag drops it.
fn eval(world: &World, store: StoreId, tag: &str, cfg: &QueryCfg) -> Option<f64> {
    let modifier = tagged("1", tag);
    match world
        .eval_mod(store, &modifier, cfg, &mut budget())
        .unwrap()
    {
        Some(Cow::Owned(ModValue::Number(x)) | Cow::Borrowed(&ModValue::Number(x))) => Some(x),
        None => None,
        Some(other) => panic!("not a number: {other:?}"),
    }
}

/// Runs each `(case, tag, cfg, kept)` row: whether the tag keeps the mod under the cfg.
fn assert_kept(world: &World, store: StoreId, cases: &[(&str, &str, &QueryCfg, bool)]) {
    for &(case, tag, cfg, kept) in cases {
        assert_eq!(eval(world, store, tag, cfg).is_some(), kept, "{case}");
    }
}

fn skill_cfg(edit: impl FnOnce(&mut QueryCfg)) -> QueryCfg {
    let mut cfg = QueryCfg::table();
    edit(&mut cfg);
    cfg
}

#[test]
fn eval_mod_skill_type_matches_any_listed_type_the_cfg_holds() {
    let (world, store) = world();
    let attack = skill_cfg(|cfg| {
        cfg.skill.types.insert(SkillTypeId::from_pob(1.0).unwrap());
    });
    let nil = QueryCfg::default();
    assert_kept(
        &world,
        store,
        &[
            (
                "held",
                r#"{"type":"SkillType","skillType":1}"#,
                &attack,
                true,
            ),
            (
                "not held",
                r#"{"type":"SkillType","skillType":2}"#,
                &attack,
                false,
            ),
            (
                "one of a list held",
                r#"{"type":"SkillType","skillTypeList":[2,1]}"#,
                &attack,
                true,
            ),
            (
                "neg, not held",
                r#"{"type":"SkillType","skillType":2,"neg":true}"#,
                &attack,
                true,
            ),
            (
                "an unknown type matches nothing",
                r#"{"type":"SkillType"}"#,
                &attack,
                false,
            ),
            (
                "neg on a nil cfg",
                r#"{"type":"SkillType","skillType":1,"neg":true}"#,
                &nil,
                true,
            ),
        ],
    );
}

#[test]
fn eval_mod_skill_name_matches_by_case_insensitive_name_part_or_game_id() {
    let (mut world, store) = world();
    let mut ids = GemIds::default();
    ids.insert("fireball".into(), "Metadata/Fireball".into());
    ids.insert("fireball of ash".into(), "Metadata/Fireball".into());
    world.set_gem_ids(ids);
    let fireball = skill_cfg(|cfg| {
        cfg.skill.name = Some("FireBall".into());
        cfg.skill.summon_name = Some("Raise Zombie".into());
    });
    let ash = skill_cfg(|cfg| cfg.skill.name = Some("Fireball of Ash".into()));
    let nil = QueryCfg::default();
    assert_kept(
        &world,
        store,
        &[
            (
                "equal ignoring case",
                r#"{"type":"SkillName","skillName":"fireBALL"}"#,
                &fireball,
                true,
            ),
            (
                "a part needs partialMatch",
                r#"{"type":"SkillName","skillName":"ball"}"#,
                &fireball,
                false,
            ),
            (
                "a part of a list",
                r#"{"type":"SkillName","skillNameList":["Spark","BALL"],"partialMatch":true}"#,
                &fireball,
                true,
            ),
            (
                "an empty part matches a nil cfg's empty name",
                r#"{"type":"SkillName","skillName":"","partialMatch":true}"#,
                &nil,
                true,
            ),
            (
                "the summoning skill",
                r#"{"type":"SkillName","skillName":"raise zombie","summonSkill":true}"#,
                &fireball,
                true,
            ),
            (
                "neg",
                r#"{"type":"SkillName","skillName":"Fireball","neg":true}"#,
                &fireball,
                false,
            ),
            (
                "a transfigured gem shares its base gem's game id",
                r#"{"type":"SkillName","skillName":"Fireball","includeTransfigured":true}"#,
                &ash,
                true,
            ),
            (
                "a name without a game id matches nothing",
                r#"{"type":"SkillName","skillNameList":["Spark"],"includeTransfigured":true}"#,
                &ash,
                false,
            ),
            (
                "a cfg name without a game id",
                r#"{"type":"SkillName","skillName":"Fireball","includeTransfigured":true}"#,
                &nil,
                false,
            ),
        ],
    );
}

#[test]
fn eval_mod_skill_id_part_and_slot_need_a_cfg_table() {
    let (world, store) = world();
    let skill = skill_cfg(|cfg| {
        cfg.skill.id = Some("Fireball".into());
        cfg.skill.part = Some(2.0);
        cfg.skill.slot_name = Some("Weapon 1".into());
    });
    let table = QueryCfg::table();
    let nil = QueryCfg::default();
    assert_kept(
        &world,
        store,
        &[
            (
                "same id",
                r#"{"type":"SkillId","skillId":"Fireball"}"#,
                &skill,
                true,
            ),
            (
                "other id",
                r#"{"type":"SkillId","skillId":"Spark"}"#,
                &skill,
                false,
            ),
            ("no id in the cfg", r#"{"type":"SkillId"}"#, &table, false),
            (
                "part listed",
                r#"{"type":"SkillPart","skillPartList":[1,2]}"#,
                &skill,
                true,
            ),
            (
                "other part",
                r#"{"type":"SkillPart","skillPart":1}"#,
                &skill,
                false,
            ),
            (
                "neg on a table without a part",
                r#"{"type":"SkillPart","skillPart":1,"neg":true}"#,
                &table,
                true,
            ),
            (
                "neg on a nil cfg",
                r#"{"type":"SkillPart","skillPart":1,"neg":true}"#,
                &nil,
                false,
            ),
            (
                "same slot",
                r#"{"type":"SlotName","slotName":"Weapon 1"}"#,
                &skill,
                true,
            ),
            (
                "slot names are case-sensitive",
                r#"{"type":"SlotName","slotName":"weapon 1"}"#,
                &skill,
                false,
            ),
            (
                "slot neg on a table without a slot",
                r#"{"type":"SlotName","slotNameList":["Ring 1"],"neg":true}"#,
                &table,
                true,
            ),
            (
                "slot neg on a nil cfg",
                r#"{"type":"SlotName","slotName":"Ring 1","neg":true}"#,
                &nil,
                false,
            ),
        ],
    );
}

#[test]
fn eval_mod_gem_tag_and_base_flag_read_the_gem_before_the_cfg() {
    let (world, store) = world();
    let mut gem = Gem::default();
    gem.tags.insert("fire".into());
    let tagged_gem = skill_cfg(|cfg| {
        cfg.skill.gem = Some(gem.clone());
        cfg.skill.base_flags.insert("spell".into());
    });
    gem.base_flags = Some(["attack".into()].into());
    let gem_flags = skill_cfg(|cfg| {
        cfg.skill.gem = Some(gem);
        cfg.skill.base_flags.insert("spell".into());
    });
    let nil = QueryCfg::default();
    assert_kept(
        &world,
        store,
        &[
            (
                "tag in any case",
                r#"{"type":"GemTag","gemTag":"FIRE"}"#,
                &tagged_gem,
                true,
            ),
            (
                "tag in a list",
                r#"{"type":"GemTag","gemTagList":["cold","Fire"]}"#,
                &tagged_gem,
                true,
            ),
            (
                "no gem, neg",
                r#"{"type":"GemTag","gemTag":"fire","neg":true}"#,
                &nil,
                true,
            ),
            (
                "the cfg's flags without a stat set",
                r#"{"type":"BaseFlag","baseFlag":"spell"}"#,
                &tagged_gem,
                true,
            ),
            (
                "the stat set's flags replace the cfg's",
                r#"{"type":"BaseFlag","baseFlag":"spell"}"#,
                &gem_flags,
                false,
            ),
            (
                "neg on the stat set's flags",
                r#"{"type":"BaseFlag","baseFlag":"attack","neg":true}"#,
                &gem_flags,
                false,
            ),
        ],
    );
}

#[test]
fn eval_mod_flag_tags_follow_pob_and64() {
    let (world, store) = world();
    let flags = |mod_flags: u64, keywords: Option<u64>| {
        skill_cfg(|cfg| {
            cfg.flags = ModFlags::from_bits_retain(mod_flags);
            cfg.keyword_flags = keywords.map(KeywordFlags::from_bits_retain);
        })
    };
    let bit_31 = flags(1 << 31, Some(1 << 31));
    let bit_53 = flags(1 << 53, Some(0x3));
    let none = flags(0x5, None);
    let zero = flags(0, Some(0));
    assert_kept(
        &world,
        store,
        &[
            (
                "a shared bit",
                r#"{"type":"ModFlagOr","modFlags":3}"#,
                &none,
                true,
            ),
            (
                "no shared bit",
                r#"{"type":"ModFlagOr","modFlags":2}"#,
                &bit_53,
                false,
            ),
            (
                "bit 31 is shared, though bit.band gives it back negative",
                r#"{"type":"ModFlagOr","modFlags":2147483648}"#,
                &bit_31,
                true,
            ),
            (
                "bit 53 is dropped",
                r#"{"type":"ModFlagOr","modFlags":9007199254740992}"#,
                &bit_53,
                false,
            ),
            (
                "every keyword bit",
                r#"{"type":"KeywordFlagAnd","keywordFlags":3}"#,
                &bit_53,
                true,
            ),
            (
                "some keyword bits",
                r#"{"type":"KeywordFlagAnd","keywordFlags":7}"#,
                &bit_53,
                false,
            ),
            (
                "keyword bit 31 never matches",
                r#"{"type":"KeywordFlagAnd","keywordFlags":2147483648}"#,
                &bit_31,
                false,
            ),
            (
                "no keyword flags in the cfg",
                r#"{"type":"KeywordFlagAnd","keywordFlags":0}"#,
                &none,
                false,
            ),
            (
                "zero keyword flags hold every bit of zero",
                r#"{"type":"KeywordFlagAnd","keywordFlags":0}"#,
                &zero,
                true,
            ),
        ],
    );
}

#[test]
fn eval_mod_limit_caps_or_floors_the_value_as_a_number() {
    let (mut world, store) = world();
    let rage = VarId::from_pob("Rage");
    world
        .set_multiplier(store, rage, 3.0, &mut budget())
        .unwrap();
    let cfg = QueryCfg::default();
    let limit = |value: &str, tag: &str| {
        let modifier = tagged(value, tag);
        let got = world.eval_mod(store, &modifier, &cfg, &mut budget());
        got.map(|value| value.map(Cow::into_owned))
    };
    let number = |x| Ok(Some(ModValue::Number(x)));
    let cases = [
        ("a cap", "10", r#"{"type":"Limit","limit":4}"#, number(4.0)),
        (
            "under the cap",
            "2",
            r#"{"type":"Limit","limit":4}"#,
            number(2.0),
        ),
        (
            "neg floors at minus the limit",
            "-10",
            r#"{"type":"Limit","limit":4,"neg":true}"#,
            number(-4.0),
        ),
        (
            "a limit var",
            "10",
            r#"{"type":"Limit","limitVar":"Rage"}"#,
            number(3.0),
        ),
        (
            "a numeral value",
            r#""2""#,
            r#"{"type":"Limit","limit":"5"}"#,
            number(2.0),
        ),
        (
            "a boolean value",
            "true",
            r#"{"type":"Limit","limit":4}"#,
            Err(Error::NotANumber {
                operation: Operation::Tag,
            }),
        ),
    ];
    for (case, value, tag, want) in cases {
        assert_eq!(limit(value, tag), want, "{case}");
    }
}

#[test]
fn eval_mod_distance_ramp_interpolates_between_points_in_order() {
    let (world, store) = world();
    let ramp = r#"{"type":"DistanceRamp","ramp":[[10,1],[30,0.5],[20,2]]}"#;
    let at = |distance| skill_cfg(|cfg| cfg.skill.distance = Some(distance));
    let cases = [
        ("before the first point", 5.0, Some(1.0)),
        ("past the last point", 25.0, Some(2.0)),
        ("between the first pair at or past it", 15.0, Some(0.875)),
        ("no distance", f64::NAN, None),
    ];
    for (case, distance, want) in cases {
        let cfg = if distance.is_nan() {
            QueryCfg::table()
        } else {
            at(distance)
        };
        assert_eq!(eval(&world, store, ramp, &cfg), want, "{case}");
    }
    let modifier = tagged("1", ramp);
    let nan = world.eval_mod(store, &modifier, &at(f64::NAN), &mut budget());
    let operation = Operation::Tag;
    assert_eq!(nan, Err(Error::NotANumber { operation }), "a NaN distance");
}

/// A cfg built from the nil default is a table once anything is set on it, as the PoB table that
/// holds the field would be.
#[test]
fn query_cfg_with_a_field_set_is_a_table_not_nil() {
    let (world, store) = world();
    let mut part = QueryCfg::default();
    part.skill.part = Some(1.0);
    let mut flagged = QueryCfg::default();
    flagged.flags = ModFlags::ATTACK;
    let mut stat = QueryCfg::default();
    stat.set_skill_stat(OutputName::from_pob("Life"), 1.0);
    for cfg in [&part, &flagged, &stat, &QueryCfg::table()] {
        assert_eq!(cfg.form(), CfgForm::Table);
    }
    assert_eq!(QueryCfg::default().form(), CfgForm::Nil);
    let skill_part = r#"{"type":"SkillPart","skillPart":1}"#;
    let not_slot = r#"{"type":"SlotName","slotName":"Ring 1","neg":true}"#;
    assert_kept(
        &world,
        store,
        &[
            ("part set on a default cfg", skill_part, &part, true),
            (
                "neg slot on a flagged default cfg",
                not_slot,
                &flagged,
                true,
            ),
            ("neg slot on nil", not_slot, &QueryCfg::default(), false),
        ],
    );
}
