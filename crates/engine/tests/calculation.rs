//! `calculate` and `calculate_with`: one request's schedule, from a build to the player's output
//! and the diagnostics.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use tc_build::WeaponSet;
use tc_core::budget::{BudgetLimits, Counter, RequestBudget};
use tc_core::canon::{CanonKey, CanonValue};
use tc_core::model::{ModName, ModValue};
use tc_engine::perform::PerformStages;
use tc_engine::{
    CalcError, DiagnosticKind, InvalidBuild, InvocationId, LineOrigin, LineProblem, OutFamily,
    OutStat, Stage, StageCtx, StageId, calculate, calculate_with,
};
use tc_moddb::{Precision, QueryCfg, Rounding, StoreClass, World};

use common::stage::number;
use common::{DATA, WITCH, Xml};

/// A stage that sets the player's `Str` to `value`, or does nothing.
struct Stub(&'static str, Option<f64>);

impl Stage for Stub {
    fn id(&self) -> StageId {
        StageId::new(self.0)
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[OutFamily::Attributes]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, _: &InvocationId) -> Result<(), CalcError> {
        self.1.map_or(Ok(()), |value| {
            ctx.set_stat(tc_engine::ActorRef::Player, OutStat::Str, value)
        })
    }
}

fn witch(rest: &str) -> tc_build::Build {
    Xml {
        spec: &format!(r#"{WITCH} nodes="""#),
        rest,
        ..Xml::default()
    }
    .build()
}

fn field<'v>(table: &'v CanonValue, key: &str) -> Option<&'v CanonValue> {
    match table {
        CanonValue::Object(table) => table.get(&CanonKey::Str(key.into())),
        _ => None,
    }
}

#[test]
fn calculate_with_projects_the_player_output_after_the_perform_stages() {
    let stubs = [
        Stub("perform.keystones", None),
        Stub("perform.attributes", None),
        Stub("perform.keystones_after_buffs", None),
        Stub("perform.charges", None),
        Stub("perform.misc_buffs", None),
        Stub("defence.pools", None),
        Stub("defence.resists", None),
        Stub("defence.base_defences", None),
        Stub("defence.speed", Some(3.0)),
    ];
    let perform = PerformStages {
        keystones: &stubs[0],
        attributes: &stubs[1],
        keystones_after_buffs: &stubs[2],
        charges: &stubs[3],
        misc_buffs: &stubs[4],
        pools: &stubs[5],
        resistances: &stubs[6],
        base_defences: &stubs[7],
        speed: &stubs[8],
    };
    let budget = &mut RequestBudget::default();
    let result = calculate_with(&witch(""), &DATA, DATA.oracle(), perform, budget).unwrap();
    assert_eq!(
        field(result.output(), "Str"),
        Some(&CanonValue::Number(3.0))
    );
    assert_eq!(result.diagnostics(), []);
}

fn fireball() -> tc_build::Build {
    let mut build = witch(concat!(
        r#"<Skills><SkillSet id="1"><Skill>"#,
        r#"<Gem skillId="FireballPlayer" level="1" quality="0"/></Skill></SkillSet></Skills>"#,
    ));
    build.main_socket_group = 1.0;
    build
}

fn flag_names(result: &tc_engine::Calculation) -> Vec<&str> {
    result.main_skill_flags().iter().collect()
}

#[test]
fn calculation_main_skill_flags_hold_the_flags_offence_sets() {
    let budget = &mut RequestBudget::default();
    let result = calculate(&fireball(), &DATA, DATA.oracle(), budget).unwrap();
    let flags = flag_names(&result);
    assert!(flags.contains(&"selfCast"), "{flags:?}");
    assert!(
        flags.contains(&"showAverage") != flags.contains(&"notAverage"),
        "{flags:?}"
    );
    assert!(flags.is_sorted(), "{flags:?}");
}

#[test]
fn calculate_with_main_skill_flags_are_the_skill_calc_flags_before_offence_sets_any() {
    let stubs = [
        Stub("perform.keystones", None),
        Stub("perform.attributes", None),
        Stub("perform.keystones_after_buffs", None),
        Stub("perform.charges", None),
        Stub("perform.misc_buffs", None),
        Stub("defence.pools", None),
        Stub("defence.resists", None),
        Stub("defence.base_defences", None),
        Stub("defence.speed", None),
    ];
    let perform = PerformStages {
        keystones: &stubs[0],
        attributes: &stubs[1],
        keystones_after_buffs: &stubs[2],
        charges: &stubs[3],
        misc_buffs: &stubs[4],
        pools: &stubs[5],
        resistances: &stubs[6],
        base_defences: &stubs[7],
        speed: &stubs[8],
    };
    let budget = &mut RequestBudget::default();
    let result = calculate_with(&fireball(), &DATA, DATA.oracle(), perform, budget).unwrap();
    let flags = flag_names(&result);
    assert!(flags.contains(&"selfCast"), "{flags:?}");
    assert!(
        !flags.contains(&"showAverage") && !flags.contains(&"notAverage"),
        "{flags:?}"
    );
}

#[test]
fn calculation_main_skill_flags_without_skills_are_the_default_attacks() {
    let budget = &mut RequestBudget::default();
    let result = calculate(&witch(""), &DATA, DATA.oracle(), budget).unwrap();
    let flags = flag_names(&result);
    assert!(flags.contains(&"weapon1Attack"), "{flags:?}");
}

#[test]
fn calculation_allocated_nodes_are_the_loads_nodes_by_ascending_id_with_their_weapon_set() {
    // As in `resolve_second_prune_drops_a_node_whose_path_the_first_pruned`, the load prunes
    // 60685 and 2254; 9999999 is no tree node, and the Witch start 54447 is allocated for both
    // sets.
    let build = Xml {
        spec: &format!(r#"{WITCH} nodes="2254,9485,9999999,44871,56216,60685""#),
        spec_children: r#"<WeaponSet1 nodes="2254,9485,44871,56216"/>"#,
        ..Xml::default()
    }
    .build();
    let budget = &mut RequestBudget::default();
    let result = calculate(&build, &DATA, DATA.oracle(), budget).unwrap();
    let nodes: Vec<(u32, Option<WeaponSet>)> = result
        .allocated_nodes()
        .iter()
        .map(|allocated| (allocated.node.get(), allocated.weapon_set))
        .collect();
    let first = Some(WeaponSet::First);
    assert_eq!(
        nodes,
        [(9485, first), (44871, first), (54447, None), (56216, first)]
    );
}

#[test]
fn calculate_line_not_in_the_source_is_a_diagnostic_of_the_result() {
    let config = concat!(
        r#"<Config activeConfigSet="1"><ConfigSet id="1">"#,
        r#"<CustomModifierBlock enabled="true" title="A">unknown</CustomModifierBlock>"#,
        r#"</ConfigSet></Config>"#,
    );
    let budget = &mut RequestBudget::default();
    let result = calculate(&witch(config), &DATA, DATA.oracle(), budget).unwrap();
    let kinds: Vec<&DiagnosticKind> = result.diagnostics().iter().map(|d| &d.kind).collect();
    let expected = DiagnosticKind::ModLine {
        origin: LineOrigin::Custom { block: 0 },
        line: "unknown".into(),
        problem: LineProblem::NotInSource,
    };
    assert_eq!(kinds, [&expected]);
    assert!(field(result.output(), "Life").is_some());
}

#[test]
fn calculate_merges_an_allocated_keystones_mods_before_the_pools() {
    let path = "44871,56216,9485,60685,42736,4203,49046,8569,46034,41029,25557,4059,10382,48736,\
        61403,56349";
    let build = Xml {
        spec: &format!(r#"{WITCH} nodes="{path}""#),
        ..Xml::default()
    }
    .build();
    let budget = &mut RequestBudget::default();
    let result = calculate(&build, &DATA, DATA.oracle(), budget).unwrap();
    assert_eq!(
        field(result.output(), "Life"),
        Some(&CanonValue::Number(1.0))
    );
    assert_eq!(
        field(result.output(), "ChaosInoculation"),
        Some(&CanonValue::Bool(true))
    );
    assert_eq!(result.diagnostics(), []);
}

#[test]
fn calculate_class_not_in_the_tree_returns_invalid_build() {
    let build = Xml {
        spec: r#"classInternalId="5" ascendancyInternalId="" nodes="""#,
        ..Xml::default()
    }
    .build();
    let err = calculate(&build, &DATA, DATA.oracle(), &mut RequestBudget::default()).unwrap_err();
    assert!(
        matches!(
            err,
            CalcError::InvalidBuild(InvalidBuild::UnknownClass { class: 5 })
        ),
        "{err:?}"
    );
}

#[test]
fn calculate_over_the_schedule_step_budget_returns_budget_exceeded() {
    let limits = BudgetLimits::default().with(Counter::ScheduleSteps, 1);
    let budget = &mut RequestBudget::new(limits);
    let err = calculate(&witch(""), &DATA, DATA.oracle(), budget).unwrap_err();
    assert!(
        matches!(&err, CalcError::BudgetExceeded(exceeded) if exceeded.counter == Counter::ScheduleSteps),
        "{err:?}"
    );
}

/// A stage that adds a `ReservationMultiplier` `MORE` mod of `33.33333` to the player and writes
/// the player's `More` of it as `Str`.
struct ReservationMore;

impl Stage for ReservationMore {
    fn id(&self) -> StageId {
        StageId::new("perform.attributes")
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[OutFamily::Attributes]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, _: &InvocationId) -> Result<(), CalcError> {
        let player = tc_engine::ActorRef::Player;
        ctx.add_mod(player, number("ReservationMultiplier", "MORE", 33.333_33))?;
        let store = ctx.state().mod_db(player)?;
        let names = [ModName::from_pob("ReservationMultiplier")];
        let cfg = QueryCfg::default();
        let more = ctx.query(|world, budget| world.more(store, &cfg, &names, budget))?;
        ctx.set_stat(player, OutStat::Str, more)
    }
}

#[test]
fn calculate_with_floors_a_reservation_multiplier_more_to_its_four_data_digits() {
    let stubs = [
        Stub("perform.keystones", None),
        Stub("perform.keystones_after_buffs", None),
        Stub("perform.charges", None),
        Stub("perform.misc_buffs", None),
        Stub("defence.pools", None),
        Stub("defence.resists", None),
        Stub("defence.base_defences", None),
        Stub("defence.speed", None),
    ];
    let perform = PerformStages {
        keystones: &stubs[0],
        attributes: &ReservationMore,
        keystones_after_buffs: &stubs[1],
        charges: &stubs[2],
        misc_buffs: &stubs[3],
        pools: &stubs[4],
        resistances: &stubs[5],
        base_defences: &stubs[6],
        speed: &stubs[7],
    };
    let budget = &mut RequestBudget::default();
    let result = calculate_with(&witch(""), &DATA, DATA.oracle(), perform, budget).unwrap();
    assert_eq!(
        field(result.output(), "Str"),
        Some(&CanonValue::Number(1.3333))
    );
}

#[test]
fn data_precision_floors_a_scaled_fractional_value_to_its_default_digit() {
    let budget = &mut RequestBudget::default();
    let mut world = World::new(Precision::from_table(DATA.high_precision_mods()).unwrap());
    let actor = world.add_actor(budget).unwrap();
    let store = world.add_store(actor, StoreClass::ModDb, budget).unwrap();
    let life = number("Life", "BASE", 0.3);
    let stored = world.scale_add_mod(store, life, 1.5, Rounding::Truncate, budget);
    assert_eq!(stored.unwrap().value, ModValue::Number(0.4));
}
