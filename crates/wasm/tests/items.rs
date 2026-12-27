//! Item text read through `tc_wasm::read_items` and written by `items_json`, as the web worker
//! receives it, on native and on `wasm32` (Node).

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers, or
// `wasm_bindgen_test` functions, as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use tc_core::RequestBudget;
use tc_core::budget::{BudgetLimits, Counter};
use tc_wasm::{items_json, read_items};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

use common::DATA;

const GAME_COPY: &str = "Item Class: Rings
Rarity: Rare
Doom Spiral
Ruby Ring
--------
Item Level: 80
--------
+8% to Fire Resistance (implicit)
--------
+20 to maximum Life
Grants the wearer a sense of doom
--------
Corrupted";

const POB_TEXT: &str = "Rarity: MAGIC
Ruby Ring of the Whale
Implicits: 2
{enchant}+10% to Fire Resistance
{rune}+5% to Fire Resistance
{crafted}+20 to maximum Life";

fn json(texts: &[&str]) -> String {
    items_json(
        &read_items(&DATA, texts, &mut RequestBudget::default()),
        &DATA,
    )
}

#[test]
fn read_items_reads_a_game_copy_into_its_header_sections_and_line_support() {
    assert_eq!(
        json(&[GAME_COPY]),
        concat!(
            r#"[{"kind":"Item","rarity":"RARE","name":"Doom Spiral, Ruby Ring","#,
            r#""title":"Doom Spiral","baseName":"Ruby Ring","#,
            r#""base":{"type":"Ring","subType":null,"tags":["default","genesis_tree_caster","genesis_tree_minion","ring"]},"#,
            r#""quality":null,"itemLevel":80,"#,
            r#""corrupted":true,"doubleCorrupted":false,"mirrored":false,"sanctified":false,"#,
            r#""lines":[{"section":"Implicit","text":"+8% to Fire Resistance","#,
            r#""flags":["implicit"],"supported":true},"#,
            r#"{"section":"Explicit","text":"+20 to maximum Life","flags":[],"supported":true},"#,
            r#"{"section":"Explicit","text":"Grants the wearer a sense of doom","flags":[],"#,
            r#""supported":false}]}]"#,
        )
    );
}

#[test]
fn read_items_reads_pob_text_markers_into_enchant_rune_and_crafted_lines() {
    assert_eq!(
        json(&[POB_TEXT]),
        concat!(
            r#"[{"kind":"Item","rarity":"MAGIC","name":"Ruby Ring of the Whale","title":null,"#,
            r#""baseName":"Ruby Ring","#,
            r#""base":{"type":"Ring","subType":null,"tags":["default","genesis_tree_caster","genesis_tree_minion","ring"]},"#,
            r#""quality":null,"itemLevel":null,"corrupted":false,"#,
            r#""doubleCorrupted":false,"mirrored":false,"sanctified":false,"lines":["#,
            r#"{"section":"Enchant","text":"+10% to Fire Resistance","#,
            r#""flags":["enchant","implicit"],"supported":true},"#,
            r#"{"section":"Rune","text":"+5% to Fire Resistance","#,
            r#""flags":["enchant","implicit","rune"],"supported":true},"#,
            r#"{"section":"Explicit","text":"+20 to maximum Life","flags":["crafted"],"#,
            r#""supported":true}]}]"#,
        )
    );
}

#[test]
fn read_items_answers_text_that_names_no_base_as_unreadable_in_its_place() {
    let reads = json(&["Rarity: Rare\nNot an item\nat all", POB_TEXT]);
    assert!(
        reads.starts_with(r#"[{"kind":"Unreadable","reason":"NoBase"},{"kind":"Item","#),
        "{reads}"
    );
}

#[test]
fn read_items_of_no_texts_is_an_empty_array() {
    assert_eq!(json(&[]), "[]");
}

#[test]
fn read_items_meters_every_text_with_the_one_budget_it_is_given() {
    let mut one = RequestBudget::default();
    let _ = read_items(&DATA, &[POB_TEXT], &mut one);
    let one_text = BudgetLimits::default().with(Counter::Iterations, one.used(Counter::Iterations));

    let reads = items_json(
        &read_items(
            &DATA,
            &[POB_TEXT, POB_TEXT],
            &mut RequestBudget::new(one_text),
        ),
        &DATA,
    );

    assert!(reads.starts_with(r#"[{"kind":"Item","#), "{reads}");
    assert!(
        reads.ends_with(r#"},{"kind":"Unreadable","reason":"BudgetExceeded"}]"#),
        "{reads}"
    );
}
