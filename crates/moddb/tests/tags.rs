//! Tag evaluation cases the L0 corpus does not draw: unbounded recursion, unevaluated tags and
//! global limits.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

use tc_core::canon;
use tc_core::model::{ModKind, ModName, ModValue, Modifier, VarId};
use tc_moddb::{Error, KindFilter, Precision, QueryCfg, StoreClass, StoreId, TagProblem, World};

/// A player with a main ModDB.
struct Fixture {
    world: World,
    store: StoreId,
}

impl Fixture {
    fn new() -> Self {
        let mut world = World::new(Precision::new(1).unwrap());
        let player = world.add_actor();
        let store = world.add_store(player, StoreClass::ModDb).unwrap();
        world.set_mod_db(player, store).unwrap();
        Self { world, store }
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

#[test]
fn queries_fail_too_deep_on_a_tag_that_reads_its_own_mod() {
    let mut fixture = Fixture::new();
    let condition = tagged("FLAG", "true", &[r#"{"type":"Condition","var":"X"}"#]);
    let condition = Modifier {
        name: ModName::from_pob("Condition:X"),
        ..condition
    };
    let (world, store) = (&mut fixture.world, fixture.store);
    world.add_mod(store, condition).unwrap();
    let cfg = QueryCfg::default();
    let lookup = tc_moddb::ModLookup::VarsAndMods;
    let condition = world.condition(store, &VarId::from_pob("X"), &cfg, lookup);
    assert_eq!(condition, Err(Error::TooDeep));
}

#[test]
fn eval_mod_unevaluated_tag_fails_before_an_earlier_tag_drops_the_mod() {
    let fixture = Fixture::new();
    let drops = r#"{"type":"Condition","var":"Unset"}"#;
    let cases = [
        (
            "a deferred kind",
            r#"{"type":"SkillName","skillName":"X"}"#,
            TagProblem::Deferred,
        ),
        (
            "an unknown type",
            r#"{"type":"Nope"}"#,
            TagProblem::UnrecognisedType,
        ),
        (
            "a field that does not fit",
            r#"{"type":"Condition","var":"X","extra":1}"#,
            TagProblem::UnexpectedShape,
        ),
    ];
    for (case, tag, problem) in cases {
        let got = fixture.eval(&base("1", &[drops, tag]), &QueryCfg::default());
        assert_eq!(got, Err(Error::UnknownTag { problem }), "{case}");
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
