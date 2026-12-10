//! Query semantics the L0 corpus pins only in aggregate: traversal and rounding order, the
//! store-class differences, crash cases and PoB's `nil` results.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::borrow::Cow;

use tc_core::budget::RequestBudget;
use tc_core::canon;
use tc_core::model::{
    KeywordFlags, ModFlags, ModKind, ModName, ModValue, Modifier, OutputName, VarId,
};
use tc_moddb::calc::calc_val;
use tc_moddb::{
    Combined, Error, KindFilter, ModLookup, Operation, Precision, QueryCfg, StoreClass, StoreId,
    TagProblem, World,
};

use StoreClass::{ModDb, ModList};

/// An unlimited-enough budget: these tests are not about metering.
fn budget() -> RequestBudget {
    RequestBudget::default()
}

/// A world with one chain of stores, root first, each the parent of the next.
struct Chain {
    world: World,
    stores: Vec<StoreId>,
}

impl Chain {
    /// `Reservation` MORE mods have a precision of 4 digits.
    fn new(classes: &[StoreClass]) -> Self {
        let mut precision = Precision::new(1).unwrap();
        precision
            .set(name("Reservation"), ModKind::More, 4)
            .unwrap();
        let mut world = World::new(precision);
        let actor = world.add_actor(&mut budget()).unwrap();
        let mut stores = vec![world.add_store(actor, classes[0], &mut budget()).unwrap()];
        for &class in &classes[1..] {
            stores.push(
                world
                    .add_child_store(*stores.last().unwrap(), class, &mut budget())
                    .unwrap(),
            );
        }
        Self { world, stores }
    }

    /// The last store: the one queries start from.
    fn leaf(&self) -> StoreId {
        *self.stores.last().unwrap()
    }

    /// Adds `"<name> <type> <canon value> [<source>]"` to the store at `index`.
    fn add(&mut self, index: usize, spec: &str) -> &mut Self {
        self.world
            .add_mod(self.stores[index], new_mod(spec), &mut budget())
            .unwrap();
        self
    }

    fn sum(&self, cfg: &QueryCfg, names: &[&str]) -> Result<f64, Error> {
        self.world.sum(
            self.leaf(),
            ModKind::Base,
            cfg,
            &mod_names(names),
            &mut budget(),
        )
    }
}

fn new_mod(spec: &str) -> Modifier {
    let parts: Vec<&str> = spec.split_whitespace().collect();
    let source = parts
        .get(3)
        .map_or(String::new(), |source| format!(r#","source":"{source}""#));
    let json = format!(
        r#"{{"flags":0,"keywordFlags":0,"name":"{}","type":"{}","value":{}{source}}}"#,
        parts[0], parts[1], parts[2]
    );
    Modifier::try_from(&canon::decode(json.as_bytes()).unwrap()).unwrap()
}

fn name(name: &str) -> ModName {
    ModName::from_pob(name)
}

fn mod_names(names: &[&str]) -> Vec<ModName> {
    names.iter().map(|n| name(n)).collect()
}

fn sourced(source: &str) -> QueryCfg {
    let mut cfg = QueryCfg::default();
    cfg.source = Some(source.to_owned());
    cfg
}

fn none() -> QueryCfg {
    QueryCfg::default()
}

fn not_a_number(operation: Operation) -> Error {
    Error::NotANumber { operation }
}

#[test]
fn sum_adds_the_parent_sum_last() {
    let mut chain = Chain::new(&[ModDb; 3]);
    chain
        .add(2, "Life BASE 1")
        .add(1, "Life BASE 1e16")
        .add(0, "Life BASE -1e16");
    assert_eq!(
        chain.sum(&none(), &["Life"]).unwrap().to_bits(),
        1.0_f64.to_bits()
    );
}

#[test]
fn sum_of_negative_zero_is_positive_zero() {
    let mut chain = Chain::new(&[ModDb]);
    chain.add(0, r#"Life BASE {"$f":"-0"}"#);
    assert_eq!(
        chain.sum(&none(), &["Life"]).unwrap().to_bits(),
        0.0_f64.to_bits()
    );
}

#[test]
fn sum_source_filter_differs_by_store_class() {
    let cases = [
        (
            "mod db matches a whole source",
            ModDb,
            "Life BASE 5 Item:1:Ring",
            Ok(5.0),
        ),
        (
            "mod db skips a sourceless mod",
            ModDb,
            "Life BASE 5",
            Ok(0.0),
        ),
        (
            "mod list matches categories only",
            ModList,
            "Life BASE 5 Item:1:Ring",
            Ok(0.0),
        ),
        (
            "mod list crashes on a sourceless mod",
            ModList,
            "Life BASE 5",
            Err(Error::SourcelessMod),
        ),
    ];
    for (case, class, spec, want) in cases {
        let mut chain = Chain::new(&[class]);
        chain.add(0, spec);
        assert_eq!(
            chain.sum(&sourced("Item:1:Ring"), &["Life"]),
            want,
            "{case}"
        );
    }
}

#[test]
fn sum_coerces_numeral_strings_and_rejects_other_values() {
    let cases = [
        ("numeral string", r#"Life BASE "2.5""#, Ok(2.5)),
        (
            "exponent string",
            r#"Life BASE "1e3""#,
            Err(not_a_number(Operation::Sum)),
        ),
        (
            "boolean",
            "Life BASE true",
            Err(not_a_number(Operation::Sum)),
        ),
    ];
    for (case, spec, want) in cases {
        let mut chain = Chain::new(&[ModDb]);
        chain.add(0, spec);
        assert_eq!(chain.sum(&none(), &["Life"]), want, "{case}");
    }
}

#[test]
fn flag_stops_at_the_first_true_value_before_a_crash_case() {
    let mut chain = Chain::new(&[ModList]);
    chain
        .add(0, "Onslaught FLAG false Tree:1")
        .add(0, "Onslaught FLAG true Tree:2");
    chain
        .add(0, "Onslaught FLAG true")
        .add(0, "Phasing FLAG true");
    let flag = |names| {
        chain.world.flag(
            chain.leaf(),
            &sourced("Tree"),
            &mod_names(names),
            &mut budget(),
        )
    };
    assert_eq!(flag(&["Onslaught"]), Ok(true));
    assert_eq!(flag(&["Phasing"]), Err(Error::SourcelessMod));
}

#[test]
fn flag_ignores_the_source_only_in_a_mod_db() {
    let mut chain = Chain::new(&[ModDb, ModList]);
    chain.add(0, "Onslaught FLAG true Item:1");
    let mut cfg = sourced("Tree");
    cfg.ignore_source_in_conditions = true;
    let flag = |chain: &Chain, at| {
        chain
            .world
            .flag(at, &cfg, &mod_names(&["Onslaught"]), &mut budget())
    };
    assert_eq!(flag(&chain, chain.stores[0]), Ok(true));
    chain
        .add(1, "Onslaught FLAG true Item:1")
        .add(1, "Onslaught FLAG true");
    assert_eq!(flag(&chain, chain.leaf()), Err(Error::SourcelessMod));
}

#[test]
fn more_keeps_the_highest_precision_for_later_names() {
    let mut chain = Chain::new(&[ModDb]);
    chain
        .add(0, "Reservation MORE 33")
        .add(0, "Damage MORE 0.4");
    let more = |names| {
        chain
            .world
            .more(chain.leaf(), &none(), &mod_names(names), &mut budget())
    };
    assert_eq!(more(&["Reservation", "Damage"]), Ok(1.3353));
    assert_eq!(more(&["Damage", "Reservation"]), Ok(1.33));
}

#[test]
fn more_starts_each_store_without_a_precision() {
    let mut chain = Chain::new(&[ModDb, ModList]);
    for index in 0..2 {
        chain
            .add(index, "Damage MORE 0.4")
            .add(index, "Reservation MORE 33");
    }
    let names = mod_names(&["Damage", "Reservation"]);
    let more = chain
        .world
        .more(chain.leaf(), &none(), &names, &mut budget());
    assert_eq!(more, Ok(1.33 * 1.33));
}

#[test]
fn more_reads_false_as_zero_only_in_a_mod_db() {
    for (class, want) in [
        (ModDb, Ok(1.0)),
        (ModList, Err(not_a_number(Operation::More))),
    ] {
        let mut chain = Chain::new(&[class]);
        chain.add(0, "Damage MORE false");
        let more = chain.world.more(
            chain.leaf(),
            &none(),
            &mod_names(&["Damage"]),
            &mut budget(),
        );
        assert_eq!(more, want, "{class:?}");
    }
}

#[test]
fn tabulate_drops_false_and_zero_values_except_zero_overrides() {
    let mut chain = Chain::new(&[ModDb]);
    chain
        .add(0, "Life BASE 0")
        .add(0, "Life FLAG false")
        .add(0, "Life OVERRIDE 0");
    chain.add(0, r#"Life BASE "0""#);
    let rows = chain.world.tabulate(
        chain.leaf(),
        KindFilter::Any,
        &none(),
        &mod_names(&["Life"]),
        &mut budget(),
    );
    let kept: Vec<_> = rows
        .unwrap()
        .iter()
        .map(|row| (row.modifier.kind, row.value.clone().into_owned()))
        .collect();
    let want = [
        (ModKind::Override, ModValue::Number(0.0)),
        (ModKind::Base, ModValue::Str("0".into())),
    ];
    assert_eq!(kept, want);
}

#[test]
fn list_keeps_true_values_in_traversal_order_through_the_parent() {
    let table = r#"Aura LIST {"skillId":"Arc"}"#;
    let mut chain = Chain::new(&[ModDb, ModList]);
    chain.add(1, r#"Aura LIST "a""#).add(1, "Aura LIST false");
    chain
        .add(0, table)
        .add(0, "Aura LIST 0")
        .add(0, "Other LIST true");
    let list = chain
        .world
        .list(chain.leaf(), &none(), &mod_names(&["Aura"]), &mut budget());
    let got: Vec<ModValue> = list.unwrap().into_iter().map(Cow::into_owned).collect();
    let want = [
        ModValue::Str("a".into()),
        new_mod(table).value,
        ModValue::Number(0.0),
    ];
    assert_eq!(got, want);
}

#[test]
fn max_ignores_non_positive_values_and_rejects_strings() {
    let mut chain = Chain::new(&[ModDb]);
    let max = |chain: &Chain| {
        chain
            .world
            .max(chain.leaf(), &none(), &mod_names(&["Cap"]), &mut budget())
    };
    chain.add(0, "Cap MAX -3");
    assert_eq!(max(&chain), Ok(None));
    chain.add(0, "Cap MAX 4").add(0, "Cap MAX 2");
    assert_eq!(max(&chain), Ok(Some(4.0)));
    chain.add(0, r#"Cap MAX "5""#);
    assert_eq!(max(&chain), Err(not_a_number(Operation::Max)));
}

#[test]
fn combine_runs_the_query_for_each_type() {
    let mut chain = Chain::new(&[ModDb]);
    for spec in [
        "BASE 2",
        "MORE 50",
        "FLAG true",
        "OVERRIDE 7",
        r#"LIST "a""#,
        "MAX 3",
    ] {
        chain.add(0, &format!("Life {spec}"));
    }
    let names = mod_names(&["Life"]);
    let combine = |kind| {
        chain
            .world
            .combine(chain.leaf(), kind, &none(), &names, &mut budget())
    };
    let seven = ModValue::Number(7.0);
    let a = ModValue::Str("a".into());
    let cases = [
        (ModKind::Base, Combined::Number(2.0)),
        (ModKind::Inc, Combined::Number(0.0)),
        (ModKind::More, Combined::Number(1.5)),
        (ModKind::Flag, Combined::Flag(true)),
        (
            ModKind::Override,
            Combined::Override(Some(Cow::Borrowed(&seven))),
        ),
        (ModKind::List, Combined::List(vec![Cow::Borrowed(&a)])),
        (ModKind::Max, Combined::Max(Some(3.0))),
    ];
    for (kind, want) in cases {
        assert_eq!(combine(kind), Ok(want), "{kind:?}");
    }
}

#[test]
fn sum_positive_and_negative_split_the_tabulated_values() {
    let mut chain = Chain::new(&[ModDb, ModList]);
    chain
        .add(1, "Life INC 10")
        .add(1, "Life INC -4")
        .add(1, "Life INC 0");
    chain
        .add(0, "Life INC 6")
        .add(0, "Life INC -2")
        .add(0, "Mana INC 9");
    let life = name("Life");
    let world = &chain.world;
    let leaf = chain.leaf();
    assert_eq!(
        world.sum_positive(leaf, ModKind::Inc, &none(), &life, &mut budget()),
        Ok(16.0)
    );
    assert_eq!(
        world.sum_negative(leaf, ModKind::Inc, &none(), &life, &mut budget()),
        Ok(-6.0)
    );
    chain.add(0, r#"Life INC "5""#);
    let world = &chain.world;
    let positive = world.sum_positive(chain.leaf(), ModKind::Inc, &none(), &life, &mut budget());
    assert_eq!(positive, Err(not_a_number(Operation::SumPositive)));
}

#[test]
fn condition_gives_true_false_or_nil_as_pob_does() {
    let mut chain = Chain::new(&[ModDb; 2]);
    let var = VarId::from_pob("Shocked");
    let condition = |chain: &Chain, cfg: &QueryCfg, lookup| {
        chain
            .world
            .condition(chain.leaf(), &var, cfg, lookup, &mut budget())
    };
    assert_eq!(condition(&chain, &none(), ModLookup::VarsAndMods), Ok(None));
    assert_eq!(
        condition(&chain, &none(), ModLookup::VarsOnly),
        Ok(Some(false))
    );
    chain.add(1, "Condition:Shocked FLAG true");
    assert_eq!(
        condition(&chain, &none(), ModLookup::VarsAndMods),
        Ok(Some(true))
    );
    assert_eq!(
        condition(&chain, &none(), ModLookup::VarsOnly),
        Ok(Some(false))
    );
    chain
        .world
        .set_condition(chain.stores[0], var.clone(), true, &mut budget())
        .unwrap();
    assert_eq!(
        condition(&chain, &none(), ModLookup::VarsOnly),
        Ok(Some(true))
    );
    let mut overridden = none();
    overridden.override_condition(var.clone(), false);
    assert_eq!(
        condition(&chain, &overridden, ModLookup::VarsOnly),
        Ok(Some(false))
    );
}

#[test]
fn multiplier_adds_own_inherited_and_mod_values_unless_overridden() {
    let mut chain = Chain::new(&[ModDb; 2]);
    let multiplier = |chain: &Chain, var: &str, lookup| {
        chain.world.multiplier(
            chain.leaf(),
            &VarId::from_pob(var),
            &none(),
            lookup,
            &mut budget(),
        )
    };
    chain
        .world
        .set_multiplier(
            chain.stores[1],
            VarId::from_pob("Frenzy"),
            1.0,
            &mut budget(),
        )
        .unwrap();
    chain
        .world
        .set_multiplier(
            chain.stores[0],
            VarId::from_pob("Frenzy"),
            2.0,
            &mut budget(),
        )
        .unwrap();
    chain.add(0, "Multiplier:Frenzy BASE 4");
    assert_eq!(
        multiplier(&chain, "Frenzy", ModLookup::VarsAndMods),
        Ok(7.0)
    );
    assert_eq!(multiplier(&chain, "Frenzy", ModLookup::VarsOnly), Ok(3.0));
    chain
        .add(1, "Multiplier:Frenzy OVERRIDE 9")
        .add(0, r#"Multiplier:Power OVERRIDE "9""#);
    assert_eq!(
        multiplier(&chain, "Frenzy", ModLookup::VarsAndMods),
        Ok(9.0)
    );
    let power = multiplier(&chain, "Power", ModLookup::VarsAndMods);
    assert_eq!(power, Err(not_a_number(Operation::Multiplier)));
}

#[test]
fn stat_reads_output_then_skill_stats_and_fails_on_skill_state_stats() {
    let mut world = World::new(Precision::new(1).unwrap());
    let actor = world.add_actor(&mut budget()).unwrap();
    let db = world.add_store(actor, ModDb, &mut budget()).unwrap();
    let stat = |name: &str| OutputName::from_pob(name);
    let mut cfg = none();
    cfg.set_skill_stat(stat("Str"), 5.0);
    world
        .set_stat(actor, stat("Life"), 80.0, &mut budget())
        .unwrap();
    let cases = [("Life", Ok(80.0)), ("Str", Ok(5.0)), ("Dex", Ok(0.0))];
    for (name, want) in cases
        .into_iter()
        .chain([("LifeReservedPercent", Err(Error::SkillStateStat))])
    {
        assert_eq!(world.stat(db, &stat(name), &cfg), want, "{name}");
    }
    world
        .set_stat(actor, stat("Mana"), 0.0, &mut budget())
        .unwrap();
    assert_eq!(world.stat(db, &stat("ManaReservedPercent"), &cfg), Ok(0.0));
}

#[test]
fn stat_gives_mana_for_a_nan_unreserved_mana() {
    let mut world = World::new(Precision::new(1).unwrap());
    let actor = world.add_actor(&mut budget()).unwrap();
    let db = world.add_store(actor, ModDb, &mut budget()).unwrap();
    let unreserved = OutputName::from_pob("ManaUnreserved");
    world
        .set_stat(actor, unreserved.clone(), f64::NAN, &mut budget())
        .unwrap();
    let stat = |world: &World| world.stat(db, &unreserved, &none());
    assert_eq!(stat(&world), Err(Error::SkillStateStat));
    world
        .set_stat(actor, OutputName::from_pob("Mana"), 50.0, &mut budget())
        .unwrap();
    assert_eq!(stat(&world), Ok(50.0));
}

#[test]
fn queries_fail_closed_on_tags_and_more_than_eight_names() {
    let mut chain = Chain::new(&[ModDb]);
    let tagged = r##"{"#1":{"type":"SkillName","skillName":"X"},"flags":0,"keywordFlags":0,"name":"Life","type":"BASE","value":1}"##;
    let tagged = Modifier::try_from(&canon::decode(tagged.as_bytes()).unwrap()).unwrap();
    chain
        .world
        .add_mod(chain.leaf(), tagged.clone(), &mut budget())
        .unwrap();
    let has_mod = |names: &[&str]| {
        chain.world.has_mod(
            chain.leaf(),
            ModKind::Base,
            &none(),
            &mod_names(names),
            &mut budget(),
        )
    };
    let deferred = Err(Error::UnknownTag {
        problem: TagProblem::Deferred,
    });
    assert_eq!(chain.sum(&none(), &["Life"]), deferred);
    let eval_mod = |modifier| {
        chain
            .world
            .eval_mod(chain.leaf(), modifier, &none(), &mut budget())
    };
    assert_eq!(eval_mod(&tagged), deferred.map(|_: f64| None));
    let untagged = new_mod("Life BASE 2");
    let want = Cow::Borrowed(&ModValue::Number(2.0));
    assert_eq!(eval_mod(&untagged), Ok(Some(want)));
    assert_eq!(has_mod(&["Life"]), Ok(true));
    assert_eq!(has_mod(&["Life"; 9]), Err(Error::TooManyNames { count: 9 }));
}

#[test]
fn flags_drop_bit_53_and_keywords_honour_match_all() {
    let bit_31 = 1 << 31;
    let cases = [
        ("bit 53 never matches", 1 << 53, 0, 1 << 53, 0, Ok(0.0)),
        ("mod flags within the query's", 0x3, 0, 0x1, 0, Ok(1.0)),
        ("flag bit 31 never matches", bit_31, 0, bit_31, 0, Ok(0.0)),
        ("any keyword matches", 0, 0x10, 0, 0x30, Ok(1.0)),
        (
            "match all needs every keyword",
            0,
            0x10,
            0,
            0x4000_0030,
            Ok(0.0),
        ),
        (
            "match all with every keyword",
            0,
            0x30,
            0,
            0x4000_0030,
            Ok(1.0),
        ),
        (
            "mod keyword bit 31",
            0,
            0x10,
            0,
            bit_31 | 0x10,
            Err(Error::KeywordBit31),
        ),
        (
            "query keyword bit 31",
            0,
            bit_31,
            0,
            0,
            Err(Error::KeywordBit31),
        ),
    ];
    for (case, cfg_flags, cfg_keywords, mod_flags, mod_keywords, want) in cases {
        let mut chain = Chain::new(&[ModDb]);
        let mut modifier = new_mod("Life BASE 1");
        modifier.flags = ModFlags::from_bits_retain(mod_flags);
        modifier.keyword_flags = KeywordFlags::from_bits_retain(mod_keywords);
        chain
            .world
            .add_mod(chain.leaf(), modifier, &mut budget())
            .unwrap();
        let mut cfg = none();
        cfg.flags = ModFlags::from_bits_retain(cfg_flags);
        cfg.keyword_flags = KeywordFlags::from_bits_retain(cfg_keywords);
        assert_eq!(chain.sum(&cfg, &["Life"]), want, "{case}");
    }
}

#[test]
fn calc_val_of_a_zero_base_is_positive_zero() {
    let mut chain = Chain::new(&[ModDb]);
    chain
        .add(0, r#"Life BASE {"$f":"-0"}"#)
        .add(0, "Life INC 50");
    let life = name("Life");
    let val = |chain: &Chain| calc_val(&chain.world, chain.leaf(), &life, &none(), &mut budget());
    assert_eq!(val(&chain).unwrap().to_bits(), 0);
    chain.add(0, "Life BASE 10");
    assert_eq!(val(&chain), Ok(15.0));
}
