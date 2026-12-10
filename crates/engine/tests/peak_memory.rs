//! The request's memory limit bounds the heap a stage can grow, measured by a counting global
//! allocator: the peak live bytes during a run stay within the limit plus a fixed overhead.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use tc_core::budget::{BudgetLimits, Counter, RequestBudget};
use tc_core::canon;
use tc_core::model::{Modifier, VarId};
use tc_engine::perform::AFTER_DEFENCE;
use tc_engine::{
    ActorRef, CalcError, CheckpointId, Envs, Hand, HandStat, InvocationId, OutFamily, OutStat,
    PassEnv, PassKind, Schedule, Scope, SkillDpsEntry, Stage, StageCtx, StageId, State,
};
use tc_moddb::Precision;

thread_local! {
    static LIVE: Cell<usize> = const { Cell::new(0) };
    static PEAK: Cell<usize> = const { Cell::new(0) };
}

/// Counts the live heap bytes of each thread, and their peak. A reallocation counts its new
/// block before it frees the old one, as a moving `realloc` holds both.
struct Counting;

fn grew(bytes: usize) {
    let _ = LIVE.try_with(|live| {
        let now = live.get().saturating_add(bytes);
        live.set(now);
        let _ = PEAK.try_with(|peak| peak.set(peak.get().max(now)));
    });
}

fn shrank(bytes: usize) {
    let _ = LIVE.try_with(|live| live.set(live.get().saturating_sub(bytes)));
}

// SAFETY: every method forwards to `System` with the caller's arguments unchanged, so `System`'s
// guarantees are this allocator's; the counters only read sizes and touch thread-local `Cell`s
// that never allocate.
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

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// The request's memory limit.
const LIMIT: usize = 256 * 1024;
/// What a run allocates outside the budget: nothing yet, with room for allocator rounding.
const OVERHEAD: usize = 4 * 1024;

/// A stage that grows the player's state one step at a time, `steps` times or until the budget
/// stops it.
struct Grow<F> {
    steps: usize,
    step: F,
}

impl<F> Stage for Grow<F>
where
    F: Fn(&mut StageCtx<'_>) -> Result<(), CalcError> + Send + Sync,
{
    fn id(&self) -> StageId {
        StageId::new("grow")
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, _: &InvocationId) -> Result<(), CalcError> {
        (0..self.steps).try_for_each(|_| (self.step)(ctx))
    }
}

/// A stage that grows until the budget stops it.
fn grow<F>(step: F) -> Grow<F> {
    Grow {
        steps: usize::MAX,
        step,
    }
}

/// What one run did.
struct Run {
    result: Result<(), CalcError>,
    /// Memory the run reserved.
    reserved: usize,
    /// Peak heap bytes the run held above what was live before it.
    peak: usize,
}

/// Runs `stage` once for the player with a memory limit of `limit` bytes.
fn run(stage: &dyn Stage, limit: usize) -> Run {
    let mut setup = RequestBudget::default();
    let mut state = State::new(Precision::new(2).unwrap());
    state.add_actor(ActorRef::Player, &mut setup).unwrap();
    let mut schedule = Schedule::new();
    schedule
        .begin_pass(PassKind::Main, PassEnv::Main, &mut setup)
        .unwrap();
    let scope = Scope::actor(ActorRef::Player);
    schedule.invoke(stage, scope, &mut setup).unwrap();
    schedule.end_pass(&mut setup).unwrap();
    let mut envs = Envs::new(state);
    let limits = BudgetLimits::default().with(Counter::Memory, u64::try_from(limit).unwrap());
    let mut budget = RequestBudget::new(limits);

    let start = LIVE.with(Cell::get);
    PEAK.with(|peak| peak.set(start));
    let result = schedule.run(&mut envs, &mut budget);
    let peak = PEAK.with(Cell::get) - start;
    let reserved = usize::try_from(budget.used(Counter::Memory)).unwrap();
    Run {
        result,
        reserved,
        peak,
    }
}

/// Runs `stage` until the budget stops it, and checks the peak stays within `limit` plus
/// [`OVERHEAD`] while growing at least to `limit / 4`.
fn assert_bounded(stage: &dyn Stage, limit: usize) {
    let Run { result, peak, .. } = run(stage, limit);
    let err = result.unwrap_err();
    assert!(
        matches!(err, CalcError::BudgetExceeded(exceeded) if exceeded.counter == Counter::Memory)
    );
    assert!(
        peak <= limit + OVERHEAD,
        "peak {peak} over {limit} + {OVERHEAD}"
    );
    assert!(
        peak >= limit / 4,
        "peak {peak}: the run grew too little to test the bound"
    );
}

fn decode(json: &str) -> Modifier {
    Modifier::try_from(&canon::decode(json.as_bytes()).unwrap()).unwrap()
}

#[test]
fn add_mod_loop_peaks_within_the_memory_limit() {
    let template = decode(r#"{"flags":0,"keywordFlags":0,"name":"Life","type":"BASE","value":1}"#);
    let stage = grow(move |ctx: &mut StageCtx<'_>| ctx.add_mod(ActorRef::Player, template.clone()));
    assert_bounded(&stage, LIMIT);
}

/// Mods with two tags and a source own heap of their own. The limit sits just above what 65 of
/// them reserve, the 65th having doubled the bucket to 128, so the run stops right after its
/// largest reallocation.
#[test]
fn tagged_add_mod_loop_peaks_within_a_limit_just_above_a_doubling() {
    let tagged = r##"{"#1":{"type":"Condition","varList":["Shocked","Chilled"]},"#2":{"type":"Multiplier","var":"PowerCharge","limit":3},"flags":0,"keywordFlags":0,"name":"Life","source":"Tree:12345","type":"BASE","value":7}"##;
    let template = decode(tagged);
    let step = move |ctx: &mut StageCtx<'_>| ctx.add_mod(ActorRef::Player, template.clone());
    let calibrate = Grow { steps: 65, step };
    let doubled = run(&calibrate, usize::MAX >> 1);
    doubled.result.unwrap();
    let limit = doubled.reserved + 1;
    assert_bounded(&grow(calibrate.step), limit);
}

#[test]
fn set_condition_loop_peaks_within_the_memory_limit() {
    let vars: Vec<_> = (0..1 << 16)
        .map(|i| VarId::from_pob(&format!("Var{i}")))
        .collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let stage = grow(move |ctx: &mut StageCtx<'_>| {
        let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        ctx.set_condition(ActorRef::Player, vars[i], true)
    });
    assert_bounded(&stage, LIMIT);
}

/// A stage that writes every number of the pools and attributes, every hand stat in the main
/// hand, and `entries` `SkillDPS` entries for the player, so the projection builds tables large
/// enough to sort on the heap.
struct Results {
    entries: usize,
}

impl Stage for Results {
    fn id(&self) -> StageId {
        StageId::new("results")
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[
            OutFamily::Attributes,
            OutFamily::Pools,
            OutFamily::HandOffence,
            OutFamily::SkillDps,
        ]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, _: &InvocationId) -> Result<(), CalcError> {
        let player = ActorRef::Player;
        let families = [OutFamily::Attributes, OutFamily::Pools];
        let numbers = OutStat::ALL.into_iter().filter(|stat| {
            families.contains(&stat.family()) && stat.kind() == tc_engine::ValueKind::Number
        });
        for stat in numbers {
            ctx.set_stat(player, stat, 82.0)?;
        }
        for stat in HandStat::ALL {
            ctx.set_hand_stat(player, Hand::MainHand, stat, 1.2)?;
        }
        (0..self.entries).try_for_each(|n| {
            let entry = SkillDpsEntry {
                name: format!("Skill number {n}"),
                dps: 1.5,
                count: 1.0,
                trigger: None,
                skill_part: Some("All".to_owned()),
                source: Some("Some source".to_owned()),
            };
            ctx.push_skill_dps(player, entry)
        })
    }
}

/// A main pass that runs `stage` for the player and then, if any, `checkpoint` for the player,
/// with envs holding the player.
fn one_pass(stage: &dyn Stage, checkpoint: Option<CheckpointId>) -> (Schedule<'_>, Envs) {
    let mut budget = RequestBudget::default();
    let mut state = State::new(Precision::new(2).unwrap());
    state.add_actor(ActorRef::Player, &mut budget).unwrap();
    let mut schedule = Schedule::new();
    schedule
        .begin_pass(PassKind::Main, PassEnv::Main, &mut budget)
        .unwrap();
    let scope = Scope::actor(ActorRef::Player);
    schedule.invoke(stage, scope.clone(), &mut budget).unwrap();
    if let Some(checkpoint) = checkpoint {
        schedule.checkpoint(checkpoint, scope, &mut budget).unwrap();
    }
    schedule.end_pass(&mut budget).unwrap();
    (schedule, Envs::new(state))
}

/// Envs whose player holds the results of `stage`, written with an unlimited budget.
fn written(stage: &dyn Stage) -> Envs {
    let (schedule, mut envs) = one_pass(stage, None);
    schedule
        .run(&mut envs, &mut RequestBudget::default())
        .unwrap();
    envs
}

/// Projecting reserves at least what it allocates: the `SkillDPS` copy, the table, and the
/// sort scratch of building it. The scalar and hand copies are small and fixed.
#[test]
fn project_peaks_within_what_it_reserves() {
    let envs = written(&Results { entries: 2000 });
    let store = envs.get(PassEnv::Main).stats(ActorRef::Player).unwrap();
    let mut budget = RequestBudget::default();
    let start = LIVE.with(Cell::get);
    PEAK.with(|peak| peak.set(start));
    let projected = store.project(&mut budget).unwrap();
    let peak = PEAK.with(Cell::get) - start;
    drop(projected);
    let reserved = usize::try_from(budget.used(Counter::Memory)).unwrap();
    assert!(
        peak <= reserved + OVERHEAD,
        "peak {peak} over {reserved} + {OVERHEAD}"
    );
    assert!(
        peak >= reserved / 8,
        "peak {peak}: the bound {reserved} is too loose to test"
    );
}

/// A captured run reserves at least what it allocates: the stage's results, then the
/// checkpoint's projection and its capture.
#[test]
fn run_captured_peaks_within_what_it_reserves() {
    let stage = Results { entries: 2000 };
    let (schedule, mut envs) = one_pass(&stage, Some(AFTER_DEFENCE));
    let mut budget = RequestBudget::default();
    let start = LIVE.with(Cell::get);
    PEAK.with(|peak| peak.set(start));
    let captures = schedule.run_captured(&mut envs, &mut budget).unwrap();
    let peak = PEAK.with(Cell::get) - start;
    assert_eq!(captures.len(), 1);
    drop(captures);
    let reserved = usize::try_from(budget.used(Counter::Memory)).unwrap();
    assert!(
        peak <= reserved + OVERHEAD,
        "peak {peak} over {reserved} + {OVERHEAD}"
    );
    assert!(
        peak >= reserved / 8,
        "peak {peak}: the bound {reserved} is too loose to test"
    );
}
