//! `Modifier::heap_bytes` bounds the heap a mod owns: for every mod of the hand-made corpus, the
//! bytes still live after building it, measured by a counting global allocator, are at most its
//! bound. Names live in the process-wide interning tables, not in the mod, so the corpus is built
//! once before measuring and a name new to the tables does not count as the mod's.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use tc_core::canon::{self, CanonKey, CanonValue};
use tc_core::model::{
    HiddenTags, JewelFunc, JewelFuncKind, JewelFuncStage, KeywordFlags, ModFlags, ModKind, ModName,
    ModValue, Modifier,
};

const CORPUS: &str = include_str!("data/model_corpus.jsonl");

thread_local! {
    static LIVE: Cell<usize> = const { Cell::new(0) };
}

/// Counts the live heap bytes of each thread.
struct Counting;

fn count(grew: usize, shrank: usize) {
    // Nothing to count while the thread tears down its locals.
    let _ = LIVE.try_with(|live| live.set(live.get().saturating_add(grew).saturating_sub(shrank)));
}

// SAFETY: every method forwards to `System` with the caller's arguments unchanged, so `System`'s
// guarantees are this allocator's; counting only touches a thread-local `Cell` that never
// allocates.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: the caller upholds `alloc`'s contract for `layout`, which `System` takes as is.
        let block = unsafe { System.alloc(layout) };
        if !block.is_null() {
            count(layout.size(), 0);
        }
        block
    }

    unsafe fn dealloc(&self, block: *mut u8, layout: Layout) {
        // SAFETY: the caller passes a block this allocator, and so `System`, allocated with
        // `layout`.
        unsafe { System.dealloc(block, layout) };
        count(0, layout.size());
    }

    unsafe fn realloc(&self, block: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        // SAFETY: the caller passes a block `System` allocated with `layout`, and a valid
        // `new_size` for it.
        let moved = unsafe { System.realloc(block, layout, new_size) };
        if !moved.is_null() {
            count(new_size, layout.size());
        }
        moved
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

#[test]
fn heap_bytes_covers_what_building_each_corpus_mod_keeps() {
    let key = CanonKey::Str("mod".to_owned());
    for line in CORPUS.lines() {
        let CanonValue::Object(case) = canon::decode(line.as_bytes()).unwrap() else {
            panic!("not an object");
        };
        drop(Modifier::try_from(&case[&key]).unwrap());
    }
    for (at, line) in CORPUS.lines().enumerate() {
        let CanonValue::Object(case) = canon::decode(line.as_bytes()).unwrap() else {
            panic!("line {}: not an object", at + 1);
        };
        let canon = &case[&key];
        let before = LIVE.with(Cell::get);
        let modifier = Modifier::try_from(canon).unwrap();
        let kept = LIVE.with(Cell::get) - before;
        let bound = modifier.heap_bytes();
        assert!(kept <= bound, "line {}: kept {kept} over {bound}", at + 1);
    }
}

#[test]
fn heap_bytes_covers_what_building_a_jewel_func_mod_keeps() {
    let long = "2% increased damage ".repeat(20);
    let build = || Modifier {
        name: ModName::from_pob("JewelFunc"),
        kind: ModKind::List,
        value: ModValue::JewelFunc(Box::new(JewelFunc {
            kind: JewelFuncKind::Other,
            stage: JewelFuncStage::Called {
                captures: [
                    Some("small".into()),
                    Some(long.as_str().into()),
                    None,
                    None,
                    None,
                ],
            },
            entry: "^(%w+) passive skills in radius also grant (.*)$".into(),
            site: "Modules/ModParser.lua:7456".into(),
        })),
        flags: ModFlags::empty(),
        keyword_flags: KeywordFlags::empty(),
        source: None,
        tags: Box::new([]),
        hidden_tags: HiddenTags::default(),
        source_slot: None,
        parsed_line: None,
    };
    drop(build());
    let before = LIVE.with(Cell::get);
    let modifier = build();
    let kept = LIVE.with(Cell::get) - before;
    let bound = modifier.heap_bytes();
    assert!(kept <= bound, "kept {kept} over {bound}");
}

#[test]
fn heap_bytes_counts_the_scalar_of_a_multiplier_tag() {
    let heap = |tag: &str| {
        let json = format!(
            r##"{{"#1":{tag},"flags":0,"keywordFlags":0,"name":"Damage","type":"MORE","value":1}}"##
        );
        Modifier::try_from(&canon::decode(json.as_bytes()).unwrap())
            .unwrap()
            .heap_bytes()
    };
    let scalar = r#","scalar":"ConsumedPowerChargeEffect""#;
    for (kind, fields) in [
        ("Multiplier", ""),
        ("MultiplierThreshold", r#","threshold":1"#),
    ] {
        let plain = format!(r#"{{"type":"{kind}","var":"RemovablePowerCharge"{fields}}}"#);
        let scaled = format!(r#"{{"type":"{kind}","var":"RemovablePowerCharge"{fields}{scalar}}}"#);
        let grown = heap(&scaled) - heap(&plain);
        let want = "ConsumedPowerChargeEffect".len() + 2 * size_of::<usize>();
        assert!(grown >= want, "{kind}: grew {grown}, want at least {want}");
    }
}
