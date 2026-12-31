//! Hostile item texts: each finishes in time linear in its length, and the budget either
//! covers it or stops it with `ItemError::Budget`.

// Tests may unwrap (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used)]

use tc_core::RequestBudget;
use tc_core::budget::Counter;
use tc_data::{ItemBase, ModScalability};
use tc_item::{
    AffixCatalog, BaseCatalog, HighPrecision, Item, ItemData, ItemError, Limits, StatOrder,
};

const BASES: &str = r#"[
{"id":"Hat1","name":"Iron Hat","req":{},"type":"Helmet","armour":{}},
{"id":"Belt1","name":"Fine Belt","req":{},"type":"Belt"},
{"id":"Ring1","name":"Iron Ring","req":{},"type":"Ring"}
]"#;

/// Parses every line into no mods.
struct Parsed;

impl tc_core::ModSource for Parsed {
    fn parse(
        &self,
        _: &str,
        _: &mut RequestBudget,
    ) -> Result<Option<tc_core::ParseResult>, tc_core::Error> {
        Ok(Some(tc_core::ParseResult {
            mods: Some(Vec::new()),
            extra: None,
        }))
    }
}

/// The item data of `bases`, with no value rules.
fn item_data<'a>(bases: &'a [ItemBase], rules: &'a ModScalability) -> ItemData<'a> {
    ItemData {
        bases: BaseCatalog::new(bases),
        scalability: rules,
        precision: HighPrecision::default(),
        stat_order: StatOrder::default(),
        affixes: AffixCatalog::default(),
        runes: tc_item::RuneCatalog::default(),
        displays: &[],
    }
}

/// Reads `text` with the default budget: the result and the iterations charged.
fn read(text: &str) -> (Result<Item, ItemError>, u64) {
    let bases: Vec<ItemBase> = serde_json::from_str(BASES).unwrap();
    read_with(text, &bases)
}

fn read_with(text: &str, bases: &[ItemBase]) -> (Result<Item, ItemError>, u64) {
    let rules = ModScalability::default();
    let catalog = item_data(bases, &rules);
    let budget = &mut RequestBudget::default();
    let result = tc_item::parse(text, &catalog, &Parsed, &Limits::default(), budget);
    (result, budget.used(Counter::Iterations))
}

/// 200 KB: under the text limit, large enough that quadratic work would take minutes.
const SIZE: usize = 200 * 1024;

#[test]
fn a_long_magic_name_is_searched_for_bases_once_and_charged() {
    // As many bases as the game data has, none inside the name.
    let many: String = (0..2000)
        .map(|i| format!(r#"{{"id":"B{i}","name":"Base {i}","req":{{}},"type":"Ring"}}"#))
        .collect::<Vec<_>>()
        .join(",");
    let bases: Vec<ItemBase> = serde_json::from_str(&format!("[{many}]")).unwrap();
    let body = "+1 to Strength\n".repeat(500);
    let name = "x".repeat(40 * 1024);
    let (result, _) = read_with(&format!("Rarity: MAGIC\n{name}\n{body}"), &bases);
    assert!(matches!(result, Err(ItemError::Budget(_))), "{result:?}");
    let short = format!("Rarity: MAGIC\nGrand {}\n{body}", "y".repeat(100));
    let (result, used) = read_with(&short, &bases);
    assert!(matches!(result, Err(ItemError::NoBase)), "{result:?}");
    assert!(used < 1_000_000, "{used}");
}

#[test]
fn unclosed_brackets_and_markup_are_scanned_once() {
    for unit in ["<", "(", "[", "{", "[a|", "<a>", "1", "-1.", "9(", "9 "] {
        let line = unit.repeat(SIZE / unit.len());
        let (result, used) = read(&format!("Rarity: RARE\nX\nFine Belt\n{line}\n"));
        assert!(result.is_ok(), "{unit:?}: {result:?}");
        // Every byte's scans are charged, and they stay a small multiple of the length.
        assert!(
            (u64::try_from(SIZE).unwrap()..20_000_000).contains(&used),
            "{unit:?}: {used}"
        );
    }
}

#[test]
fn a_catalysed_line_of_numbers_is_read_in_linear_time() {
    for unit in ["1", "9 ", "1.", "-1."] {
        let line = unit.repeat(SIZE / unit.len());
        let text = format!("Rarity: RARE\nX\nFine Belt\nCatalyst: Flesh\n{{tags:life}}{line}\n");
        let (result, used) = read(&text);
        assert!(result.is_ok(), "{unit:?}: {result:?}");
        assert!(used < 20_000_000, "{unit:?}: {used}");
    }
}

#[test]
fn many_selection_tags_on_one_line_are_read_once() {
    let variants: String = (1..=200).map(|v| format!("Variant: V{v}\n")).collect();
    let tags = "{variant:1,2,3,4,5,6,7,8,9,10}".repeat(5000);
    let text = format!(
        "Rarity: UNIQUE\nX\nFine Belt\n{variants}Selected Variant: 1\n{tags}+1 to Strength\n"
    );
    let (result, used) = read(&text);
    let item = result.unwrap();
    assert_eq!(item.lines.len(), 1);
    assert!(
        (u64::try_from(text.len()).unwrap()..20_000_000).contains(&used),
        "{used}"
    );
}

#[test]
fn variant_groups_times_variants_are_charged_before_they_are_built() {
    let variants: String = (1..=1000).map(|v| format!("Variant: V{v}\n")).collect();
    let ids: Vec<String> = (1..=1000).map(|v| v.to_string()).collect();
    let ids = ids.join(",");
    let lines: String = (0..10)
        .map(|_| format!("{{group:{ids}}}{{variant:{ids}}}+1 to Strength\n"))
        .collect();
    let text = format!("Rarity: UNIQUE\nX\nFine Belt\n{variants}{lines}");
    let (result, _) = read(&text);
    assert!(matches!(result, Err(ItemError::Budget(_))), "{result:?}");
}

/// An advanced copy with `n` modifier magnitude lines and `n` mod lines: `2n` lines each
/// magnitude scales.
fn magnitudes(n: usize) -> String {
    let magnitudes = "10% increased modifier magnitudes\n".repeat(n);
    let lines = "+(1-2) Str\n".repeat(n);
    format!("Rarity: RARE\nX\nFine Belt\n{{ Prefix Modifier }}\n{magnitudes}{lines}")
}

#[test]
fn magnitudes_times_lines_are_charged_whatever_the_source_charges() {
    let (result, _) = read(&magnitudes(2000));
    assert!(matches!(result, Err(ItemError::Budget(_))), "{result:?}");
    let (result, _) = read(&magnitudes(20));
    assert!(result.is_ok(), "{result:?}");
}
