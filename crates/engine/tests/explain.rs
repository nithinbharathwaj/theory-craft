//! `Calculation::explain`: the mods behind an output stat, by formula term, with their sources;
//! combined as the perform stage combines them, they give the stat's output.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use tc_core::budget::RequestBudget;
use tc_core::canon::{self, CanonKey, CanonValue};
use tc_core::model::{Modifier, Source};
use tc_core::{ModSource, ParseResult};
use tc_engine::{Calculation, Contribution, ContributionKind, Term, calculate};

use common::{DATA, WITCH, Xml};

/// Reads `<name> <TYPE> <value>` as one sourceless mod, and any other line from the oracle.
struct Lines;

impl ModSource for Lines {
    fn parse(
        &self,
        line: &str,
        budget: &mut RequestBudget,
    ) -> Result<Option<ParseResult>, tc_core::Error> {
        let parts: Vec<&str> = line.split(' ').collect();
        let [name, kind, value] = parts[..] else {
            return DATA.oracle().parse(line, budget);
        };
        let Ok(value) = value.parse::<f64>() else {
            return DATA.oracle().parse(line, budget);
        };
        let json = format!(
            r#"{{"flags":0,"keywordFlags":0,"name":"{name}","type":"{kind}","value":{value}}}"#
        );
        let modifier = Modifier::try_from(&canon::decode(json.as_bytes()).unwrap()).unwrap();
        Ok(Some(ParseResult {
            mods: Some(vec![modifier]),
            extra: None,
        }))
    }
}

fn calculation(lines: &[&str]) -> Calculation {
    let config = format!(
        r#"<Config activeConfigSet="1"><ConfigSet id="1"><CustomModifierBlock enabled="true" title="A">{}</CustomModifierBlock></ConfigSet></Config>"#,
        lines.join("\n")
    );
    let build = Xml {
        spec: &format!(r#"{WITCH} nodes="""#),
        rest: &config,
        ..Xml::default()
    }
    .build();
    calculate(&build, &DATA, &Lines, &mut RequestBudget::default()).unwrap()
}

fn explain(calculation: &Calculation, stat: &str) -> Option<Vec<Contribution>> {
    calculation
        .explain(stat, &mut RequestBudget::default())
        .unwrap()
}

fn custom(term: Term, kind: ContributionKind, value: f64, tags: &[&'static str]) -> Contribution {
    Contribution {
        term,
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

fn sum(rows: &[Contribution], term: Term, kind: ContributionKind) -> f64 {
    rows.iter()
        .filter(|row| row.term == term && row.kind == kind)
        .map(|row| row.value)
        .sum()
}

fn more(rows: &[Contribution], term: Term) -> f64 {
    rows.iter()
        .filter(|row| row.term == term && row.kind == ContributionKind::More)
        .map(|row| 1.0 + row.value / 100.0)
        .product()
}

#[test]
fn explain_life_terms_reproduce_the_pool_maximum() {
    let calculation = calculation(&[
        "+200 to maximum Life",
        "20% increased maximum Life",
        "ExtraLife BASE 50",
        "LifeTotal BASE 30",
        "Life MORE 10",
    ]);
    let rows = explain(&calculation, "Life").unwrap();
    use ContributionKind::{Base, Inc};
    assert!(rows.contains(&custom(Term::Value, Base, 200.0, &[])));
    assert!(rows.contains(&custom(Term::Extra, Base, 50.0, &[])));
    assert!(rows.contains(&custom(Term::Total, Base, 30.0, &[])));
    assert!(
        rows.iter()
            .any(|row| row.source == Some(Source::new("Base")))
    );
    let kept = sum(&rows, Term::Value, Base) + sum(&rows, Term::Extra, Base);
    let life = kept * (1.0 + sum(&rows, Term::Value, Inc) / 100.0) * more(&rows, Term::Value)
        + sum(&rows, Term::Total, Base);
    assert_eq!(life.round(), output(&calculation, "Life"));
}

#[test]
fn explain_life_lists_its_conversion_to_other_defences() {
    let rows = explain(&calculation(&["LifeConvertToArmour BASE 20"]), "Life").unwrap();
    let converted = custom(Term::Conversion, ContributionKind::Base, 20.0, &[]);
    assert!(rows.contains(&converted));
}

#[test]
fn explain_fire_resist_terms_reproduce_its_total_and_capped_value() {
    let calculation = calculation(&[
        "+15% to all Elemental Resistances",
        "FireResist BASE 100",
        "FireResistMax BASE 5",
        "ElementalResist OVERRIDE 10",
    ]);
    let rows = explain(&calculation, "FireResist").unwrap();
    use ContributionKind::{Base, Inc, Override};
    assert!(rows.contains(&custom(Term::Value, Base, 15.0, &[])));
    assert!(rows.contains(&custom(Term::Maximum, Base, 5.0, &[])));
    assert!(!rows.iter().any(|row| row.kind == Override));
    let factor = ((1.0 + sum(&rows, Term::Value, Inc) / 100.0) * more(&rows, Term::Value)).max(0.0);
    let total = (sum(&rows, Term::Value, Base) * factor).trunc();
    assert_eq!(total, output(&calculation, "FireResistTotal"));
    let max = sum(&rows, Term::Maximum, Base).min(90.0).trunc();
    assert_eq!(max, 80.0);
    assert_eq!(total.min(max), output(&calculation, "FireResist"));
}

#[test]
fn explain_lists_tag_types_and_keeps_a_zero_override_of_the_stat_itself() {
    let calculation = calculation(&["Doubles Elemental Resistances", "You have no Mana"]);
    use ContributionKind::{More, Override};
    let fire = explain(&calculation, "ColdResist").unwrap();
    assert!(fire.contains(&custom(Term::Value, More, 100.0, &["Multiplier"])));
    let mana = explain(&calculation, "Mana").unwrap();
    assert!(mana.contains(&custom(Term::Value, Override, 0.0, &[])));
}

#[test]
fn explain_attribute_lists_its_own_mods() {
    let rows = explain(&calculation(&["Str BASE 12"]), "Str").unwrap();
    assert!(rows.contains(&custom(Term::Value, ContributionKind::Base, 12.0, &[])));
}

#[test]
fn explain_stat_without_a_breakdown_gives_none() {
    assert_eq!(explain(&calculation(&[]), "Armour"), None);
}
