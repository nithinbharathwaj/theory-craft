//! Tag evaluation cases the L0 corpus does not draw: numeral fields, value tables, actors without
//! a main store, unbounded recursion, unevaluated and unknown tags, global limits and NaN limits.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use tc_core::budget::RequestBudget;
use tc_core::canon;
use tc_core::model::{ActorLink, ModKind, ModName, ModValue, Modifier, OutputName, VarId};
use tc_moddb::{
    ActorId, Error, KindFilter, Operation, Precision, QueryCfg, StoreClass, StoreId, TagProblem,
    World,
};

/// An unlimited-enough budget: these tests are not about metering.
fn budget() -> RequestBudget {
    RequestBudget::default()
}

/// A player with a main ModDB, linked to an enemy that has no main store.
struct Fixture {
    world: World,
    player: ActorId,
    store: StoreId,
}

impl Fixture {
    fn new() -> Self {
        let mut world = World::new(Precision::new(1).unwrap());
        let player = world.add_actor(&mut budget()).unwrap();
        let enemy = world.add_actor(&mut budget()).unwrap();
        let store = world
            .add_store(player, StoreClass::ModDb, &mut budget())
            .unwrap();
        world.set_mod_db(player, store).unwrap();
        world
            .link(player, ActorLink::Enemy, enemy, &mut budget())
            .unwrap();
        Self {
            world,
            player,
            store,
        }
    }

    fn multiplier(&mut self, var: &str, value: f64) -> &mut Self {
        let var = VarId::from_pob(var);
        self.world
            .set_multiplier(self.store, var, value, &mut budget())
            .unwrap();
        self
    }

    fn stat(&mut self, stat: &str, value: f64) -> &mut Self {
        let stat = OutputName::from_pob(stat);
        self.world
            .set_stat(self.player, stat, value, &mut budget())
            .unwrap();
        self
    }

    fn eval(&self, modifier: &Modifier, cfg: &QueryCfg) -> Result<Option<ModValue>, Error> {
        let value = self
            .world
            .eval_mod(self.store, modifier, cfg, &mut budget())?;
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
fn eval_mod_converts_numeral_limits_and_thresholds() {
    let mut fixture = Fixture::new();
    fixture.multiplier("Power", 5.0).stat("Str", 30.0);
    let cases = [
        (
            "numeral limitTotal caps the scaled value",
            base(
                "10",
                &[r#"{"type":"Multiplier","var":"Power","limit":"30","limitTotal":true}"#],
            ),
            number(30.0),
        ),
        (
            "numeral limitNegTotal bounds the scaled value from below",
            base(
                "-10",
                &[r#"{"type":"Multiplier","var":"Power","limit":"20","limitNegTotal":true}"#],
            ),
            number(20.0),
        ),
        (
            "numeral thresholdPercent",
            base(
                "1",
                &[
                    r#"{"type":"StatThreshold","stat":"Str","threshold":40,"thresholdPercent":"50"}"#,
                ],
            ),
            number(1.0),
        ),
        (
            "numeral per stat div and limit",
            base(
                "10",
                &[r#"{"type":"PerStat","stat":"Str","div":"10","limit":"2"}"#],
            ),
            number(20.0),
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
fn eval_mod_condition_reads_the_evaluating_store_whatever_its_actor() {
    let mut fixture = Fixture::new();
    let enemy = fixture.world.add_actor(&mut budget()).unwrap();
    let enemy_store = fixture
        .world
        .add_store(enemy, StoreClass::ModDb, &mut budget())
        .unwrap();
    fixture.world.set_mod_db(enemy, enemy_store).unwrap();
    fixture
        .world
        .link(fixture.player, ActorLink::Enemy, enemy, &mut budget())
        .unwrap();
    let set = |fixture: &mut Fixture, store, var: &str| {
        let var = VarId::from_pob(var);
        fixture
            .world
            .set_condition(store, var, true, &mut budget())
            .unwrap();
    };
    let own = fixture.store;
    set(&mut fixture, own, "HaveTotem");
    set(&mut fixture, enemy_store, "Shocked");
    let cases = [
        (
            "the evaluating store's condition holds",
            r#"{"actor":"enemy","type":"Condition","var":"HaveTotem"}"#,
            number(1.0),
        ),
        (
            "the named actor's condition is not read",
            r#"{"actor":"enemy","type":"Condition","var":"Shocked"}"#,
            Ok(None),
        ),
        (
            "an actor condition does read the named actor",
            r#"{"actor":"enemy","type":"ActorCondition","var":"Shocked"}"#,
            number(1.0),
        ),
    ];
    for (case, tag, want) in cases {
        let got = fixture.eval(&base("1", &[tag]), &QueryCfg::default());
        assert_eq!(got, want, "{case}");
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
    world.add_mod(store, power, &mut budget()).unwrap();
    world.add_mod(store, condition, &mut budget()).unwrap();
    let cfg = QueryCfg::default();
    let lookup = tc_moddb::ModLookup::VarsAndMods;
    let multiplier = world.multiplier(
        store,
        &VarId::from_pob("Power"),
        &cfg,
        lookup,
        &mut budget(),
    );
    assert_eq!(multiplier, Err(Error::TooDeep));
    let condition = world.condition(store, &VarId::from_pob("X"), &cfg, lookup, &mut budget());
    assert_eq!(condition, Err(Error::TooDeep));
}

#[test]
fn eval_mod_unevaluated_tag_fails_only_when_evaluation_reaches_it() {
    let fixture = Fixture::new();
    let drops = r#"{"type":"Condition","var":"Unset"}"#;
    let nameless = r#"{"type":"SkillName"}"#;
    let misshapen = r#"{"type":"Condition","var":"X","neg":1}"#;
    let extra = r#"{"type":"Condition","var":"Unset","neg":true,"extra":1}"#;
    let error = |problem| Err(Error::UnknownTag { problem });
    let cases = [
        (
            "a kind without the field it reads",
            vec![nameless],
            error(TagProblem::UnexpectedShape),
        ),
        (
            "a read field the payload cannot hold",
            vec![misshapen],
            error(TagProblem::UnexpectedShape),
        ),
        (
            "an extra field PoB ignores still fails closed, as the model keeps the tag raw",
            vec![extra],
            error(TagProblem::UnexpectedShape),
        ),
        (
            "a kind without the field it reads after a drop",
            vec![drops, nameless],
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
fn eval_mod_passes_over_a_type_eval_mod_does_not_handle() {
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
            "Global, which EvalMod never reads",
            vec![r#"{"type":"Global"}"#],
            number(1.0),
        ),
        (
            "GlobalEffect",
            vec![r#"{"type":"GlobalEffect","effectType":"Buff"}"#],
            number(1.0),
        ),
        (
            "DisablesItem",
            vec![r#"{"type":"DisablesItem"}"#],
            number(1.0),
        ),
        ("IgnoreCond", vec![r#"{"type":"IgnoreCond"}"#], number(1.0)),
        (
            "InSlot",
            vec![r#"{"type":"InSlot","slotIndex":1}"#],
            number(1.0),
        ),
        (
            "SlotNumber",
            vec![r#"{"type":"SlotNumber","num":1}"#],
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

#[test]
fn global_limit_caps_the_running_total_of_one_mod_db_level() {
    let limited =
        r#"{"type":"Condition","var":"Unset","neg":true,"globalLimit":10,"globalLimitKey":"Cap"}"#;
    let cfg = QueryCfg::default();
    let life = [ModName::from_pob("Life")];
    let mut sums = Vec::new();
    for class in [StoreClass::ModDb, StoreClass::ModList] {
        let mut world = World::new(Precision::new(1).unwrap());
        let actor = world.add_actor(&mut budget()).unwrap();
        let store = world.add_store(actor, class, &mut budget()).unwrap();
        for _ in 0..3 {
            world
                .add_mod(store, base("4", &[limited]), &mut budget())
                .unwrap();
        }
        world
            .add_mod(
                store,
                tagged("OVERRIDE", "false", &[limited]),
                &mut budget(),
            )
            .unwrap();
        sums.push(
            world
                .sum(store, ModKind::Base, &cfg, &life, &mut budget())
                .unwrap(),
        );
        if class == StoreClass::ModDb {
            let rows = world
                .tabulate(store, KindFilter::Any, &cfg, &life, &mut budget())
                .unwrap();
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

#[test]
fn gapped_tags_are_not_evaluated_and_fail_closed_under_global_limits() {
    let unset = r#"{"type":"Condition","var":"Unset"}"#;
    let limited =
        r#"{"type":"Condition","var":"Unset","neg":true,"globalLimit":10,"globalLimitKey":"Cap"}"#;
    let gapped = |first: Option<&str>| {
        let first = first.map_or(String::new(), |tag| format!(r##""#1":{tag},"##));
        let json = format!(
            r##"{{{first}"#3":{unset},"flags":0,"keywordFlags":0,"name":"Life","type":"BASE","value":4}}"##
        );
        Modifier::try_from(&canon::decode(json.as_bytes()).unwrap()).unwrap()
    };
    let cfg = QueryCfg::default();
    let life = [ModName::from_pob("Life")];
    let sum = |class, modifier| {
        let mut world = World::new(Precision::new(1).unwrap());
        let actor = world.add_actor(&mut budget()).unwrap();
        let store = world.add_store(actor, class, &mut budget()).unwrap();
        world.add_mod(store, modifier, &mut budget()).unwrap();
        world.sum(store, ModKind::Base, &cfg, &life, &mut budget())
    };
    assert_eq!(sum(StoreClass::ModDb, gapped(None)), Ok(4.0));
    assert_eq!(
        sum(StoreClass::ModDb, gapped(Some(limited))),
        Err(Error::GappedTags)
    );
    assert_eq!(sum(StoreClass::ModList, gapped(Some(limited))), Ok(4.0));
}

#[test]
fn eval_mod_ignores_a_tag_scalar_as_pob_eval_mod_does() {
    let mut fixture = Fixture::new();
    fixture
        .multiplier("RemovableFrenzyCharge", 3.0)
        .multiplier("ConsumedFrenzyChargeEffect", 50.0);
    let cfg = QueryCfg::default();
    let cases = [
        (
            r#"{"type":"Multiplier","var":"RemovableFrenzyCharge","scalar":"ConsumedFrenzyChargeEffect"}"#,
            number(6.0),
        ),
        (
            r#"{"type":"MultiplierThreshold","var":"RemovableFrenzyCharge","threshold":1,"scalar":"ConsumedFrenzyChargeEffect"}"#,
            number(2.0),
        ),
        (
            r#"{"type":"MultiplierThreshold","var":"RemovableFrenzyCharge","threshold":4,"scalar":"ConsumedFrenzyChargeEffect"}"#,
            Ok(None),
        ),
    ];
    for (tag, want) in cases {
        assert_eq!(fixture.eval(&base("2", &[tag]), &cfg), want, "{tag}");
    }
}
