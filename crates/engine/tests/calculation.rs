//! `calculate` and `calculate_with`: one request's schedule, from a build to the player's output
//! and the diagnostics.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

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
        Stub("perform.attributes", None),
        Stub("defence.pools", None),
        Stub("defence.resists", None),
        Stub("defence.base_defences", Some(3.0)),
    ];
    let perform = PerformStages {
        attributes: &stubs[0],
        pools: &stubs[1],
        resistances: &stubs[2],
        base_defences: &stubs[3],
    };
    let budget = &mut RequestBudget::default();
    let result = calculate_with(&witch(""), &DATA, DATA.oracle(), perform, budget).unwrap();
    assert_eq!(
        field(result.output(), "Str"),
        Some(&CanonValue::Number(3.0))
    );
    assert_eq!(result.diagnostics(), []);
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
        Stub("defence.pools", None),
        Stub("defence.resists", None),
        Stub("defence.base_defences", None),
    ];
    let perform = PerformStages {
        attributes: &ReservationMore,
        pools: &stubs[0],
        resistances: &stubs[1],
        base_defences: &stubs[2],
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

fn main_skill_of(skills: &str) -> (Box<str>, Vec<String>) {
    let rest = format!(r#"<Skills><SkillSet id="1">{skills}</SkillSet></Skills>"#);
    let mut build = witch(&rest);
    build.main_socket_group = 1.0;
    let result = calculate(&build, &DATA, DATA.oracle(), &mut RequestBudget::default()).unwrap();
    let skill = result.main_skill().unwrap();
    (
        skill.id.clone(),
        skill.flags.iter().map(str::to_owned).collect(),
    )
}

#[test]
fn calculation_main_skill_is_the_main_groups_chosen_effect() {
    let cry = r#"<Skill mainActiveSkill="2"><Gem skillId="FortifyingCryPlayer" level="1" quality="0"/></Skill>"#;
    let (first, _) = main_skill_of(&cry.replace(r#"mainActiveSkill="2""#, ""));
    let (second, flags) = main_skill_of(cry);
    assert_ne!(first, second);
    assert_eq!(flags, ["disable"]);
}

#[test]
fn calculation_main_skill_of_a_spell_has_its_flags() {
    let (id, flags) =
        main_skill_of(r#"<Skill><Gem skillId="FireballPlayer" level="1" quality="0"/></Skill>"#);
    assert_eq!(&*id, "FireballPlayer");
    assert!(flags.iter().any(|flag| flag == "selfCast"), "{flags:?}");
}

#[test]
fn calculation_main_skill_without_skills_is_the_default_unarmed_skill() {
    let (id, flags) = main_skill_of("");
    assert_eq!(&*id, "MeleeUnarmedPlayer");
    assert!(
        flags.iter().any(|flag| flag == "weapon1Attack"),
        "{flags:?}"
    );
}
