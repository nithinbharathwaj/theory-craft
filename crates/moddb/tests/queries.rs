//! Query semantics the L0 corpus pins only in aggregate: traversal and rounding order, the
//! store-class differences, crash cases and PoB's `nil` results.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

use tc_core::canon;
use tc_core::model::{KeywordFlags, ModFlags, ModKind, ModName, ModValue, Modifier};
use tc_moddb::{Error, KindFilter, Operation, Precision, QueryCfg, StoreClass, StoreId, World};

use StoreClass::{ModDb, ModList};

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
        let actor = world.add_actor();
        let mut stores = vec![world.add_store(actor, classes[0]).unwrap()];
        for &class in &classes[1..] {
            stores.push(
                world
                    .add_child_store(*stores.last().unwrap(), class)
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
            .add_mod(self.stores[index], new_mod(spec))
            .unwrap();
        self
    }

    fn sum(&self, cfg: &QueryCfg, names: &[&str]) -> Result<f64, Error> {
        self.world
            .sum(self.leaf(), ModKind::Base, cfg, &mod_names(names))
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
fn more_keeps_the_highest_precision_for_later_names() {
    let mut chain = Chain::new(&[ModDb]);
    chain
        .add(0, "Reservation MORE 33")
        .add(0, "Damage MORE 0.4");
    let more = |names| chain.world.more(chain.leaf(), &none(), &mod_names(names));
    assert_eq!(more(&["Reservation", "Damage"]), Ok(1.3353));
    assert_eq!(more(&["Damage", "Reservation"]), Ok(1.33));
}

#[test]
fn more_reads_false_as_zero_only_in_a_mod_db() {
    for (class, want) in [
        (ModDb, Ok(1.0)),
        (ModList, Err(not_a_number(Operation::More))),
    ] {
        let mut chain = Chain::new(&[class]);
        chain.add(0, "Damage MORE false");
        let more = chain
            .world
            .more(chain.leaf(), &none(), &mod_names(&["Damage"]));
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
    );
    let kept: Vec<_> = rows
        .unwrap()
        .iter()
        .map(|row| (row.modifier.kind, row.value.clone()))
        .collect();
    let want = [
        (ModKind::Override, ModValue::Number(0.0)),
        (ModKind::Base, ModValue::Str("0".into())),
    ];
    assert_eq!(kept, want);
}

#[test]
fn flags_drop_bit_53_and_keywords_honour_match_all() {
    let cases = [
        ("bit 53 never matches", 1 << 53, 0, 1 << 53, 0, false),
        ("mod flags within the query's", 0x3, 0, 0x1, 0, true),
        ("any keyword matches", 0, 0x10, 0, 0x30, true),
        (
            "match all needs every keyword",
            0,
            0x10,
            0,
            0x4000_0030,
            false,
        ),
        (
            "match all with every keyword",
            0,
            0x30,
            0,
            0x4000_0030,
            true,
        ),
    ];
    for (case, cfg_flags, cfg_keywords, mod_flags, mod_keywords, want) in cases {
        let mut chain = Chain::new(&[ModDb]);
        let mut modifier = new_mod("Life BASE 1");
        modifier.flags = ModFlags::from_bits_retain(mod_flags);
        modifier.keyword_flags = KeywordFlags::from_bits_retain(mod_keywords);
        chain.world.add_mod(chain.leaf(), modifier).unwrap();
        let mut cfg = none();
        cfg.flags = ModFlags::from_bits_retain(cfg_flags);
        cfg.keyword_flags = KeywordFlags::from_bits_retain(cfg_keywords);
        assert_eq!(
            chain.sum(&cfg, &["Life"]),
            Ok(if want { 1.0 } else { 0.0 }),
            "{case}"
        );
    }
}
