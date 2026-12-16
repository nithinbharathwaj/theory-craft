#![no_main]

use libfuzzer_sys::fuzz_target;
use tc_core::RequestBudget;
use tc_core::budget::{BudgetLimits, Counter};
use tc_data::ItemBase;
use tc_item::{BaseCatalog, Limits};

// A few bases of each kind the reader treats apart: shared names, a jewel, a socketable weapon,
// a base with a granted-skill implicit, and a flask and a charm with their buffs.
const BASES: &str = r#"[
{"id":"A","name":"Iron Hat","req":{"level":5},"type":"Helmet","armour":{},"quality":20},
{"id":"B","name":"Iron Hat","hidden":true,"req":{},"type":"Helmet","armour":{}},
{"id":"C","name":"Ruby","req":{},"type":"Jewel"},
{"id":"D","name":"Wooden Club","req":{},"type":"One Hand Mace","weapon":{"AttackRateBase":1.45,"CritChanceBase":5,"PhysicalMax":10,"PhysicalMin":6,"Range":13}},
{"id":"E","name":"Tower Shield","req":{},"type":"Shield","implicitLines":["Grants Skill: Raise Shield"]},
{"id":"F","name":"Grand Life Flask","req":{},"type":"Flask","quality":20,"flask":{"life":920,"buff":["Recovers 920 Life"]}},
{"id":"G","name":"Thawing Charm","req":{},"type":"Charm","quality":20,"charm":{"buff":["Immune to Freeze"]}}
]"#;

// The input is item text; invalid UTF-8 is replaced, as a caller decoding bytes would.
fuzz_target!(|data: &[u8]| {
    let Ok(bases) = serde_json::from_str::<Vec<ItemBase>>(BASES) else {
        return;
    };
    let catalog = BaseCatalog::new(&bases);
    let text = String::from_utf8_lossy(data);
    let limits = BudgetLimits::default().with(Counter::Iterations, 1 << 20);
    let budget = &mut RequestBudget::new(limits);
    let _ = tc_item::parse(&text, &catalog, &Limits::default(), budget);
});
