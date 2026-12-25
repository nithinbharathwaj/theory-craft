//! `Calculation::explain`: the mods behind an output stat, with their sources.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use tc_core::budget::RequestBudget;
use tc_core::canon::{CanonKey, CanonValue};
use tc_core::model::Source;
use tc_engine::{Calculation, Contribution, ContributionKind, calculate};

use common::{DATA, WITCH, Xml};

fn calculation(lines: &str) -> Calculation {
    let config = format!(
        r#"<Config activeConfigSet="1"><ConfigSet id="1"><CustomModifierBlock enabled="true" title="A">{lines}</CustomModifierBlock></ConfigSet></Config>"#
    );
    let build = Xml {
        spec: &format!(r#"{WITCH} nodes="""#),
        rest: &config,
        ..Xml::default()
    }
    .build();
    calculate(&build, &DATA, DATA.oracle(), &mut RequestBudget::default()).unwrap()
}

fn explain(calculation: &Calculation, stat: &str) -> Option<Vec<Contribution>> {
    calculation
        .explain(stat, &mut RequestBudget::default())
        .unwrap()
}

fn custom(kind: ContributionKind, value: f64, tags: &[&'static str]) -> Contribution {
    Contribution {
        kind,
        value,
        source: Some(Source::new("Custom:A")),
        tags: tags.into(),
    }
}

fn output(calculation: &Calculation, stat: &str) -> f64 {
    match calculation.output() {
        CanonValue::Object(table) => match table.get(&CanonKey::Str(stat.into())) {
            Some(CanonValue::Number(value)) => *value,
            other => panic!("{stat}: {other:?}"),
        },
        other => panic!("{other:?}"),
    }
}

fn total(rows: &[Contribution], kind: ContributionKind) -> f64 {
    rows.iter()
        .filter(|row| row.kind == kind)
        .map(|row| row.value)
        .sum()
}

#[test]
fn explain_life_lists_every_base_and_inc_mod_that_makes_up_the_output() {
    let calculation = calculation("+200 to maximum Life\n20% increased maximum Life");
    let rows = explain(&calculation, "Life").unwrap();
    assert!(rows.contains(&custom(ContributionKind::Base, 200.0, &[])));
    assert!(rows.contains(&custom(ContributionKind::Inc, 20.0, &[])));
    assert!(
        rows.iter()
            .any(|row| row.source == Some(Source::new("Base")))
    );
    let life =
        total(&rows, ContributionKind::Base) * (1.0 + total(&rows, ContributionKind::Inc) / 100.0);
    assert_eq!(life.round(), output(&calculation, "Life"));
}

#[test]
fn explain_fire_resist_includes_elemental_resist_mods_with_their_tag_types() {
    let calculation =
        calculation("+15% to all Elemental Resistances\nDoubles Elemental Resistances");
    let rows = explain(&calculation, "FireResist").unwrap();
    assert!(rows.contains(&custom(ContributionKind::Base, 15.0, &[])));
    assert!(rows.contains(&custom(ContributionKind::More, 100.0, &["Multiplier"])));
}

#[test]
fn explain_zero_override_keeps_the_override() {
    let calculation = calculation("You have no Mana");
    let rows = explain(&calculation, "Mana").unwrap();
    assert!(rows.contains(&custom(ContributionKind::Override, 0.0, &[])));
}

#[test]
fn explain_stat_without_a_breakdown_gives_none() {
    assert_eq!(explain(&calculation(""), "Armour"), None);
}
