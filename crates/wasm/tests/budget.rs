//! One request budget across a whole request through `tc_wasm::calculate`, on native and on
//! `wasm32` (Node), in aggregate (PLAN M1-28, ADR-0001 §6): each counter is charged and its limit
//! stops the request with a typed payload; requests made of many individually valid inputs run
//! out before the work; peak memory stays below the reservations plus a fixed overhead; and every
//! M1 fixture uses less than a tenth of each default limit.
//!
//! A counting global allocator measures peak memory. It counts only the thread inside `peak`, so
//! tests running in parallel do not disturb each other, and a reallocation counts its new block
//! before it frees the old one, as a moving `realloc` holds both.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers, or
// `wasm_bindgen_test` functions, as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::LazyLock;

use tc_core::budget::{BudgetLimits, Counter, RequestBudget};
use tc_engine::Calculation;
use tc_wasm::{BuildInput, Error, calculate};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

use common::{DATA, build_xml, text};

struct Counting;

#[derive(Clone, Copy, Default)]
struct Meter {
    current: usize,
    peak: usize,
}

thread_local! {
    static METER: Cell<Option<Meter>> = const { Cell::new(None) };
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

fn grew(bytes: usize) {
    let _ = METER.try_with(|meter| {
        if let Some(Meter { current, peak }) = meter.get() {
            let current = current.saturating_add(bytes);
            meter.set(Some(Meter {
                current,
                peak: peak.max(current),
            }));
        }
    });
}

fn shrank(bytes: usize) {
    let _ = METER.try_with(|meter| {
        if let Some(Meter { current, peak }) = meter.get() {
            let current = current.saturating_sub(bytes);
            meter.set(Some(Meter { current, peak }));
        }
    });
}

// SAFETY: every method forwards to `System` with the caller's arguments unchanged, so `System`'s
// guarantees are this allocator's; the meter only reads sizes and updates a `const`-initialised,
// drop-free thread local through `try_with`, which neither allocates nor panics.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: the caller upholds `alloc`'s contract for `layout`, which `System` takes as is.
        let block = unsafe { System.alloc(layout) };
        if !block.is_null() {
            grew(layout.size());
        }
        block
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        // SAFETY: as for `alloc`.
        let block = unsafe { System.alloc_zeroed(layout) };
        if !block.is_null() {
            grew(layout.size());
        }
        block
    }

    unsafe fn dealloc(&self, block: *mut u8, layout: Layout) {
        // SAFETY: the caller passes a block this allocator, and so `System`, allocated with
        // `layout`.
        unsafe { System.dealloc(block, layout) };
        shrank(layout.size());
    }

    unsafe fn realloc(&self, block: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        // SAFETY: the caller passes a block `System` allocated with `layout`, and a valid
        // `new_size` for it.
        let moved = unsafe { System.realloc(block, layout, new_size) };
        if !moved.is_null() {
            grew(new_size);
            shrank(layout.size());
        }
        moved
    }
}

/// Runs `f` and returns its result with the peak bytes allocated above the starting level.
fn peak<T>(f: impl FnOnce() -> T) -> (T, usize) {
    METER.set(Some(Meter::default()));
    let out = f();
    let meter = METER.take().unwrap();
    (out, meter.peak)
}

const KIB: usize = 1024;

/// What a request may allocate beyond its reservations, whatever the input: the inflater's
/// state, the stages' fixed tables and the per-line and per-node temporaries.
const OVERHEAD: usize = 256 * KIB;

/// A level-90 Witch build code: `nodes` allocated, and `lines` custom-mod lines that are each in
/// the oracle parse table, in a block titled `title`, which each of their mods' sources copies.
fn code(nodes: &str, lines: usize, title: &str) -> String {
    let lines = "+20 to maximum Life\n".repeat(lines);
    let xml = format!(
        concat!(
            r#"<PathOfBuilding2><Build level="90" targetVersion="0_1"/><Tree activeSpec="1">"#,
            r#"<Spec treeVersion="1_0" classInternalId="1" ascendancyInternalId="" "#,
            r#"nodes="{nodes}"/></Tree><Config activeConfigSet="1"><ConfigSet id="1">"#,
            r#"<CustomModifierBlock enabled="true" title="{title}">{lines}</CustomModifierBlock>"#,
            r#"</ConfigSet></Config></PathOfBuilding2>"#,
        ),
        nodes = nodes,
        lines = lines,
        title = title,
    );
    tc_build::encode(xml.as_bytes())
}

/// 10,000 custom-mod lines in a block with a 1 KiB title, so that their mods' sources hold 10 MiB.
static LINES: LazyLock<String> = LazyLock::new(|| code("", 10_000, &"T".repeat(KIB)));

/// Every node of the tree allocated.
static EVERY_NODE: LazyLock<String> = LazyLock::new(|| {
    let ids: Vec<String> = DATA
        .nodes()
        .iter()
        .map(|node| node.id.get().to_string())
        .collect();
    code(&ids.join(","), 0, "A")
});

/// `code` calculated within `limits`: the result and the budget it left.
fn run(code: &str, limits: BudgetLimits) -> (Result<Calculation, Error>, RequestBudget) {
    let mut budget = RequestBudget::new(limits);
    let result = calculate(&DATA, DATA.oracle(), BuildInput::Code(code), &mut budget);
    (result, budget)
}

/// The payload JavaScript receives for exhausting `counter` in `stage`.
fn exhausted(source: &str, stage: &str, counter: Counter) -> String {
    format!(
        r#"{{"source":"{source}","error":{{"kind":"BudgetExceeded","stage":"{stage}","counter":"{counter:?}"}}}}"#
    )
}

fn payload(result: Result<Calculation, Error>) -> String {
    match result {
        Ok(_) => "ok".to_owned(),
        Err(error) => error.to_json(),
    }
}

/// A tree build with custom mods and charms, as a code.
static FIXTURE: LazyLock<String> =
    LazyLock::new(|| tc_build::encode(build_xml("tree-charms-shaman-l90").as_bytes()));

#[test]
fn every_counter_is_charged_and_one_less_stops_the_request_with_its_payload() {
    let (result, budget) = run(&FIXTURE, BudgetLimits::default());
    assert!(result.is_ok());
    let rows = [
        (Counter::ScheduleSteps, "calc", "request"),
        (Counter::ModEvals, "calc", "offence.damaging_ailments"),
        (Counter::Iterations, "calc", "request"),
        (Counter::Memory, "calc", "request"),
        (Counter::InflateBytes, "build", "import.code"),
        (Counter::XmlNodes, "build", "import.xml"),
        (Counter::ParsedLines, "calc", "setup.tree"),
    ];
    assert_eq!(rows.map(|(counter, ..)| counter), Counter::ALL);
    for (counter, source, stage) in rows {
        let used = budget.used(counter);
        assert!(used > 0, "{counter:?}");
        let (result, _) = run(&FIXTURE, BudgetLimits::default().with(counter, used));
        assert!(result.is_ok(), "{counter:?}");
        let (result, left) = run(&FIXTURE, BudgetLimits::default().with(counter, used - 1));
        assert_eq!(payload(result), exhausted(source, stage, counter));
        assert!(left.used(counter) < used, "{counter:?}");
    }
}

#[test]
fn ten_thousand_custom_lines_stop_before_the_line_past_the_limit() {
    let (result, _) = run(&LINES, BudgetLimits::default());
    assert!(result.unwrap().diagnostics().is_empty());
    let limits = BudgetLimits::default().with(Counter::ParsedLines, 5000);
    let (result, budget) = run(&LINES, limits);
    let want = exhausted("calc", "setup.custom_mods", Counter::ParsedLines);
    assert_eq!(payload(result), want);
    assert_eq!(budget.used(Counter::ParsedLines), 5000);
    let limits = BudgetLimits::default().with(Counter::Iterations, 10_000);
    let (result, budget) = run(&LINES, limits);
    let want = exhausted("calc", "setup.custom_mods", Counter::Iterations);
    assert_eq!(payload(result), want);
    assert_eq!(budget.used(Counter::ParsedLines), 0);
}

#[test]
fn every_node_allocated_stops_before_the_work_past_the_limit() {
    let limits = BudgetLimits::default().with(Counter::Iterations, 1_000_000);
    let (result, budget) = run(&EVERY_NODE, limits);
    assert_eq!(
        payload(result),
        exhausted("calc", "request", Counter::Iterations)
    );
    assert!(budget.used(Counter::Iterations) <= 1_000_000);
    assert_eq!(budget.used(Counter::ParsedLines), 0);
}

#[test]
fn peak_memory_stays_below_the_reservations_plus_a_fixed_overhead() {
    LazyLock::force(&DATA);
    for (name, code) in [
        ("fixture", &*FIXTURE),
        ("10,000 lines", &*LINES),
        ("every node", &*EVERY_NODE),
    ] {
        let ((_, budget), bytes) = peak(|| run(code, BudgetLimits::default()));
        let reserved = usize::try_from(budget.used(Counter::Memory)).unwrap();
        assert!(
            bytes <= reserved + OVERHEAD,
            "{name}: peak {bytes}, reserved {reserved}"
        );
        for limit in [reserved / 2, reserved - 1] {
            let limits =
                BudgetLimits::default().with(Counter::Memory, u64::try_from(limit).unwrap());
            let ((result, _), bytes) = peak(|| run(code, limits));
            let payload = payload(result);
            assert!(
                payload.ends_with(r#""counter":"Memory"}}"#),
                "{name}: {payload}"
            );
            assert!(
                bytes <= limit + OVERHEAD,
                "{name}: peak {bytes}, limit {limit}"
            );
        }
    }
}

#[test]
fn every_m1_23_fixture_uses_under_a_tenth_of_each_default_limit() {
    let slice: toml::Table = toml::from_str(&text(
        "tests/crosscheck/fixtures-inventory/slices/M1-23.toml",
    ))
    .unwrap();
    let fixtures = slice["fixtures"].as_array().unwrap();
    assert!(fixtures.len() > 50, "{}", fixtures.len());
    let limits = BudgetLimits::default();
    for fixture in fixtures {
        let id = fixture.as_str().unwrap();
        let code = tc_build::encode(build_xml(id).as_bytes());
        let (result, budget) = run(&code, limits);
        assert!(result.is_ok(), "{id}");
        for counter in Counter::ALL {
            let used = budget.used(counter);
            assert!(
                used * 10 < limits.limit(counter),
                "{id}: {counter:?} {used}"
            );
        }
    }
}
