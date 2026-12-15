//! The tags that match the skill, gem, slot or flags a query is for, and the `Limit` and
//! `DistanceRamp` tags: the branches the L0 corpus draws rarely, nil against table cfgs, and the
//! failures.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::borrow::Cow;

use tc_core::budget::RequestBudget;
use tc_core::canon;
use tc_core::model::{ModValue, Modifier, VarId};
use tc_moddb::{Error, Operation, Precision, QueryCfg, StoreClass, StoreId, World};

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

fn skill_cfg(edit: impl FnOnce(&mut QueryCfg)) -> QueryCfg {
    let mut cfg = QueryCfg::table();
    edit(&mut cfg);
    cfg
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
