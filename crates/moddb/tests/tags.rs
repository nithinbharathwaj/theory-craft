//! Tag evaluation cases the L0 corpus does not draw: numeral fields, value tables, actors without
//! a main store, unbounded recursion, unevaluated and unknown tags, global limits and NaN limits.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use tc_core::canon;
use tc_core::model::{
    ActorLink, Fallback, ModKind, ModName, ModValue, Modifier, OutputName, TagKind, VarId,
};
use tc_moddb::{
    ActorId, Error, KindFilter, Operation, Precision, QueryCfg, StoreClass, StoreId, TagProblem,
    World,
};

/// A player with a main ModDB, linked to an enemy that has no main store.
struct Fixture {
    world: World,
    player: ActorId,
    store: StoreId,
}

impl Fixture {
    fn new() -> Self {
        let mut world = World::new(Precision::new(1).unwrap());
        let player = world.add_actor();
        let enemy = world.add_actor();
        let store = world.add_store(player, StoreClass::ModDb).unwrap();
        world.set_mod_db(player, store).unwrap();
        world.link(player, ActorLink::Enemy, enemy).unwrap();
        Self {
            world,
            player,
            store,
        }
    }

    fn multiplier(&mut self, var: &str, value: f64) -> &mut Self {
        let var = VarId::from_pob(var);
        self.world.set_multiplier(self.store, var, value).unwrap();
        self
    }

    fn stat(&mut self, stat: &str, value: f64) -> &mut Self {
        let stat = OutputName::from_pob(stat);
        self.world.set_stat(self.player, stat, value).unwrap();
        self
    }

    fn eval(&self, modifier: &Modifier, cfg: &QueryCfg) -> Result<Option<ModValue>, Error> {
        let value = self.world.eval_mod(self.store, modifier, cfg)?;
        Ok(value.map(std::borrow::Cow::into_owned))
    }
}

/// A `Life` mod of `kind` with the canon `value` and the canon `tags`, in order.
fn tagged(kind: &str, value: &str, tags: &[&str]) -> Modifier {
    let tags: String = tags
        .iter()
        .enumerate()
        .map(|(index, tag)| format!(r##""#{}":{tag},"##, index + 1))
        .collect();
    let json = format!(
        r#"{{{tags}"flags":0,"keywordFlags":0,"name":"Life","type":"{kind}","value":{value}}}"#
    );
    Modifier::try_from(&canon::decode(json.as_bytes()).unwrap()).unwrap()
}

fn base(value: &str, tags: &[&str]) -> Modifier {
    tagged("BASE", value, tags)
}

fn number(x: f64) -> Result<Option<ModValue>, Error> {
    Ok(Some(ModValue::Number(x)))
}

fn value_of(json: &str) -> ModValue {
    base(json, &[]).value
}

const POWER: &str = r#"{"type":"Multiplier","var":"Power"}"#;

#[test]
fn eval_mod_converts_numeral_tag_fields_and_values_where_pob_does_arithmetic() {
    let mut fixture = Fixture::new();
    fixture.multiplier("Power", 5.0).stat("Str", 30.0);
    let cases = [
        (
            "numeral div and base",
            base(
                "10",
                &[r#"{"type":"Multiplier","var":"Power","div":"2","base":"3"}"#],
            ),
            number(23.0),
        ),
        (
            "numeral limit caps the multiplier",
            base(
                "10",
                &[r#"{"type":"Multiplier","var":"Power","limit":"1"}"#],
            ),
            number(10.0),
        ),
        (
            "numeral percent",
            base(
                "10",
                &[r#"{"type":"PercentStat","stat":"Str","percent":"50"}"#],
            ),
            number(150.0),
        ),
        (
            "numeral value becomes a number when scaled",
            base(r#""4""#, &[POWER]),
            number(20.0),
        ),
        (
            "numeral value stays a string through a condition",
            base(
                r#""4""#,
                &[r#"{"type":"Condition","var":"Unset","neg":true}"#],
            ),
            Ok(Some(ModValue::Str("4".into()))),
        ),
    ];
    for (case, modifier, want) in cases {
        assert_eq!(
            fixture.eval(&modifier, &QueryCfg::default()),
            want,
            "{case}"
        );
    }
}

#[test]
fn eval_mod_numeral_threshold_fails_only_where_lua_orders_it() {
    let mut fixture = Fixture::new();
    fixture.multiplier("Power", 5.0).stat("Str", 30.0);
    let unordered = || {
        Err(Error::NotANumber {
            operation: Operation::Threshold,
        })
    };
    let threshold = |fields: &str| {
        base(
            "1",
            &[&format!(
                r#"{{"type":"MultiplierThreshold","var":"Power",{fields}}}"#
            )],
        )
    };
    let stat_threshold = |fields: &str| {
        base(
            "1",
            &[&format!(
                r#"{{"type":"StatThreshold","stat":"Str",{fields}}}"#
            )],
        )
    };
    let cases = [
        (
            "upper compares with >",
            threshold(r#""threshold":"2","upper":true"#),
            unordered(),
        ),
        (
            "lower compares with <",
            threshold(r#""threshold":"2""#),
            unordered(),
        ),
        (
            "equals finds a string unequal",
            threshold(r#""threshold":"5","equals":true"#),
            Ok(None),
        ),
        (
            "stat threshold compares with <",
            stat_threshold(r#""threshold":"2""#),
            unordered(),
        ),
        (
            "a percent converts the stat threshold first",
            stat_threshold(r#""threshold":"40","thresholdPercent":50"#),
            number(1.0),
        ),
    ];
    for (case, modifier, want) in cases {
        assert_eq!(
            fixture.eval(&modifier, &QueryCfg::default()),
            want,
            "{case}"
        );
    }
}

#[test]
fn eval_mod_scales_the_number_a_value_table_holds() {
    let mut fixture = Fixture::new();
    fixture.multiplier("Power", 5.0);
    let nested = r#"{"flags":0,"keywordFlags":0,"name":"Life","type":"BASE","value":2}"#;
    let scaled_nested = r#"{"flags":0,"keywordFlags":0,"name":"Life","type":"BASE","value":10}"#;
    let cases = [
        (
            "a table's value entry",
            r#"{"key":"k","value":2}"#,
            Ok(Some(value_of(r#"{"key":"k","value":10}"#))),
        ),
        (
            "a nested mod's value",
            &*format!(r#"{{"mod":{nested}}}"#),
            Ok(Some(value_of(&format!(r#"{{"mod":{scaled_nested}}}"#)))),
        ),
        (
            "a table without a value entry",
            r#"{"key":"k"}"#,
            Err(Error::NotANumber {
                operation: Operation::Tag,
            }),
        ),
        (
            "a boolean",
            "true",
            Err(Error::NotANumber {
                operation: Operation::Tag,
            }),
        ),
    ];
    for (case, value, want) in cases {
        let modifier = tagged("LIST", value, &[POWER]);
        assert_eq!(
            fixture.eval(&modifier, &QueryCfg::default()),
            want,
            "{case}"
        );
    }
}

#[test]
fn eval_mod_percent_stat_without_a_percent_is_malformed() {
    let fixture = Fixture::new();
    let modifier = base("1", &[r#"{"type":"PercentStat","stat":"Str"}"#]);
    let got = fixture.eval(&modifier, &QueryCfg::default());
    assert_eq!(got, Err(Error::MalformedTag));
}

#[test]
fn eval_mod_actor_without_a_main_store_fails_only_where_pob_reads_through_it() {
    let mut fixture = Fixture::new();
    fixture.multiplier("Power", 5.0).stat("Str", 30.0);
    let mut enemy_cfg = QueryCfg::default();
    enemy_cfg.actor = Some(ActorLink::Enemy);
    let none = QueryCfg::default();
    let storeless = || Err(Error::StorelessActor);
    let cases = [
        (
            "multiplier actor",
            r#"{"type":"Multiplier","var":"Power","actor":"enemy"}"#,
            &none,
            storeless(),
        ),
        (
            "limit actor with a fixed limit is never read",
            r#"{"type":"Multiplier","var":"Power","limitActor":"enemy","limit":3}"#,
            &none,
            number(3.0),
        ),
        (
            "limit actor with a limit var",
            r#"{"type":"Multiplier","var":"Power","limitActor":"enemy","limitVar":"Power"}"#,
            &none,
            storeless(),
        ),
        (
            "threshold actor falls back to the multiplier's store",
            r#"{"type":"MultiplierThreshold","var":"Power","thresholdActor":"enemy","thresholdVar":"Power","equals":true}"#,
            &none,
            number(1.0),
        ),
        (
            "per stat actor",
            r#"{"type":"PerStat","stat":"Str","actor":"enemy"}"#,
            &none,
            storeless(),
        ),
        (
            "actor condition does not match",
            r#"{"type":"ActorCondition","var":"X","actor":"enemy"}"#,
            &none,
            Ok(None),
        ),
        (
            "actor condition matches the query's actor instead",
            r#"{"type":"ActorCondition","var":"X","actor":"enemy"}"#,
            &enemy_cfg,
            number(1.0),
        ),
    ];
    for (case, tag, cfg, want) in cases {
        assert_eq!(fixture.eval(&base("1", &[tag]), cfg), want, "{case}");
    }
}

#[test]
fn queries_fail_too_deep_on_a_tag_that_reads_its_own_mod() {
    let mut fixture = Fixture::new();
    let power = tagged("BASE", "1", &[POWER]);
    let power = Modifier {
        name: ModName::from_pob("Multiplier:Power"),
        ..power
    };
    let condition = tagged("FLAG", "true", &[r#"{"type":"Condition","var":"X"}"#]);
    let condition = Modifier {
        name: ModName::from_pob("Condition:X"),
        ..condition
    };
    let (world, store) = (&mut fixture.world, fixture.store);
    world.add_mod(store, power).unwrap();
    world.add_mod(store, condition).unwrap();
    let cfg = QueryCfg::default();
    let lookup = tc_moddb::ModLookup::VarsAndMods;
    let multiplier = world.multiplier(store, &VarId::from_pob("Power"), &cfg, lookup);
    assert_eq!(multiplier, Err(Error::TooDeep));
    let condition = world.condition(store, &VarId::from_pob("X"), &cfg, lookup);
    assert_eq!(condition, Err(Error::TooDeep));
}

#[test]
fn eval_mod_unevaluated_tag_fails_only_when_evaluation_reaches_it() {
    let fixture = Fixture::new();
    let drops = r#"{"type":"Condition","var":"Unset"}"#;
    let deferred = r#"{"type":"SkillName","skillName":"X"}"#;
    let misshapen = r#"{"type":"Condition","var":"X","extra":1}"#;
    let error = |problem| Err(Error::UnknownTag { problem });
    let cases = [
        (
            "a deferred kind reached",
            vec![deferred],
            error(TagProblem::Deferred),
        ),
        (
            "a misshapen tag reached",
            vec![misshapen],
            error(TagProblem::UnexpectedShape),
        ),
        (
            "a deferred kind after a drop",
            vec![drops, deferred],
            Ok(None),
        ),
        (
            "a misshapen tag after a drop",
            vec![drops, misshapen],
            Ok(None),
        ),
    ];
    for (case, tags, want) in cases {
        let got = fixture.eval(&base("1", &tags), &QueryCfg::default());
        assert_eq!(got, want, "{case}");
    }
}

#[test]
fn eval_mod_passes_over_a_type_pob_does_not_know() {
    let mut fixture = Fixture::new();
    fixture.multiplier("Power", 5.0);
    let cases = [
        ("an unknown type", vec![r#"{"type":"Nope"}"#], number(1.0)),
        ("no type", vec![r#"{"var":"X"}"#], number(1.0)),
        (
            "a type that is not a string",
            vec![r#"{"type":3}"#],
            number(1.0),
        ),
        (
            "later tags still apply",
            vec![r#"{"type":"Nope"}"#, POWER],
            number(5.0),
        ),
    ];
    for (case, tags, want) in cases {
        let got = fixture.eval(&base("1", &tags), &QueryCfg::default());
        assert_eq!(got, want, "{case}");
    }
}

/// Every tag type a branch of PoB's `EvalMod` names, in source order.
// Behaviour reference: Classes/ModStore.lua ModStoreClass:EvalMod (`tag.type == …`, lines
// 496-1037) @ 0ed218c5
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

#[test]
fn model_never_classifies_a_type_eval_mod_handles_as_unrecognised() {
    for kind in EVAL_MOD_TAG_TYPES {
        let tag = format!(r#"{{"type":"{kind}"}}"#);
        let modifier = base("1", &[&tag]);
        let reason = match &modifier.tags[0].kind {
            TagKind::Unknown(raw) => Some(&raw.reason),
            _ => None,
        };
        assert_ne!(reason, Some(&Fallback::UnrecognisedType), "{kind}");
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

#[test]
fn global_limit_caps_the_running_total_of_one_mod_db_level() {
    let limited =
        r#"{"type":"Condition","var":"Unset","neg":true,"globalLimit":10,"globalLimitKey":"Cap"}"#;
    let cfg = QueryCfg::default();
    let life = [ModName::from_pob("Life")];
    let mut sums = Vec::new();
    for class in [StoreClass::ModDb, StoreClass::ModList] {
        let mut world = World::new(Precision::new(1).unwrap());
        let actor = world.add_actor();
        let store = world.add_store(actor, class).unwrap();
        for _ in 0..3 {
            world.add_mod(store, base("4", &[limited])).unwrap();
        }
        world
            .add_mod(store, tagged("OVERRIDE", "false", &[limited]))
            .unwrap();
        sums.push(world.sum(store, ModKind::Base, &cfg, &life).unwrap());
        if class == StoreClass::ModDb {
            let rows = world.tabulate(store, KindFilter::Any, &cfg, &life).unwrap();
            let values: Vec<ModValue> =
                rows.into_iter().map(|row| row.value.into_owned()).collect();
            let want = [4.0, 4.0, 2.0, 0.0].map(ModValue::Number);
            assert_eq!(
                values, want,
                "a false value counts as 0 and comes back as 0"
            );
        }
    }
    assert_eq!(sums, [10.0, 12.0], "a ModList keeps no global limits");
}

#[test]
fn eval_mod_limits_follow_luajit_min_on_nan() {
    let mut fixture = Fixture::new();
    fixture
        .multiplier("Power", 5.0)
        .multiplier("Rage", f64::NAN);
    let nan_limit = base(
        "10",
        &[r#"{"type":"Multiplier","var":"Power","limitVar":"Rage"}"#],
    );
    let got = fixture.eval(&nan_limit, &QueryCfg::default()).unwrap();
    assert!(
        matches!(got, Some(ModValue::Number(x)) if x.is_nan()),
        "math.min(mult, NaN) is NaN: {got:?}"
    );
    let nan_mult = base(
        "10",
        &[r#"{"type":"Multiplier","var":"Zero","div":0,"limit":3}"#],
    );
    let got = fixture.eval(&nan_mult, &QueryCfg::default());
    assert_eq!(got, number(30.0), "math.min(NaN, limit) is the limit");
}
