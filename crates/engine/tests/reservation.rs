//! Skill reservation in the pool stage, on builds through `calculate` (design note 0023). The
//! slice goldens check it against PoB (`tc-crosscheck`'s `m1_slices` test).

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use tc_core::budget::{BudgetLimits, Counter, RequestBudget};
use tc_core::canon::{self, CanonKey, CanonValue};
use tc_core::model::Modifier;
use tc_core::{ModSource, ParseResult};
use tc_engine::{CalcError, Calculation, DiagnosticKind, calculate};

use common::{DATA, WITCH, Xml};

/// A level-1 Witch with the socket groups `groups`, the first one main, and the custom mod
/// lines `lines`.
fn witch(groups: &str, lines: &[&str]) -> tc_build::Build {
    let lines = lines.join("\n");
    let rest = format!(
        r#"<Skills activeSkillSet="1"><SkillSet id="1">{groups}</SkillSet></Skills><Config activeConfigSet="1"><ConfigSet id="1"><CustomModifierBlock enabled="true" title="T">{lines}</CustomModifierBlock></ConfigSet></Config>"#
    );
    let spec = format!(r#"{WITCH} nodes="""#);
    let mut build = Xml {
        spec: &spec,
        rest: &rest,
        ..Xml::default()
    }
    .build();
    build.main_socket_group = 1.0;
    build
}

/// A socket group of the gems `ids`, each at level 1.
fn group(ids: &[&str]) -> String {
    let gems: String = ids
        .iter()
        .map(|id| format!(r#"<Gem skillId="{id}" level="1" quality="0"/>"#))
        .collect();
    format!(r#"<Skill enabled="true">{gems}</Skill>"#)
}

fn run_in(
    groups: &[&[&str]],
    lines: &[&str],
    budget: &mut RequestBudget,
) -> Result<Calculation, CalcError> {
    let groups: String = groups.iter().map(|ids| group(ids)).collect();
    calculate(&witch(&groups, lines), &DATA, DATA.oracle(), budget)
}

fn run(groups: &[&[&str]], lines: &[&str]) -> Calculation {
    run_in(groups, lines, &mut RequestBudget::default()).unwrap()
}

/// Mod lines the oracle table does not hold, each with its one mod as canon JSON.
const SYNTHETIC: [(&str, &str); 6] = [
    (
        "Skills reserve Life instead of Mana",
        r#"{"flags":0,"keywordFlags":0,"name":"BloodMagicReserved","type":"FLAG","value":true}"#,
    ),
    (
        "Mana Reservation of Persistent Skills is always 45%",
        r##"{"#1":{"skillType":140,"type":"SkillType"},"flags":0,"keywordFlags":0,"name":"SkillData","type":"LIST","value":{"key":"ManaReservationPercentForced","value":45}}"##,
    ),
    (
        "10% increased Reservation Efficiency of Skills in your Main Hand",
        r##"{"#1":{"slotName":"Weapon 1","type":"SlotName"},"flags":0,"keywordFlags":0,"name":"ReservationEfficiency","type":"INC","value":10}"##,
    ),
    (
        "10% increased Reservation Efficiency while Fortified",
        r##"{"#1":{"type":"Condition","var":"Fortified"},"flags":0,"keywordFlags":0,"name":"ReservationEfficiency","type":"INC","value":10}"##,
    ),
    (
        "Skills have 10% increased Reservation Efficiency while Fortified",
        r##"{"flags":0,"keywordFlags":0,"name":"ExtraSkillMod","type":"LIST","value":{"mod":{"#1":{"type":"Condition","var":"Fortified"},"flags":0,"keywordFlags":0,"name":"ReservationEfficiency","type":"INC","value":10}}}"##,
    ),
    (
        "Skills have 10% increased Reservation Efficiency on Low Life",
        r##"{"flags":0,"keywordFlags":0,"name":"ExtraSkillMod","type":"LIST","value":{"mod":{"#1":{"type":"Condition","var":"LowLife"},"flags":0,"keywordFlags":0,"name":"ReservationEfficiency","type":"INC","value":10}}}"##,
    ),
];

/// The oracle, with the [`SYNTHETIC`] lines added.
struct Synthetic;

impl ModSource for Synthetic {
    fn parse(
        &self,
        line: &str,
        budget: &mut RequestBudget,
    ) -> Result<Option<ParseResult>, tc_core::Error> {
        let Some((_, json)) = SYNTHETIC.iter().find(|(known, _)| *known == line) else {
            return DATA.oracle().parse(line, budget);
        };
        let modifier = Modifier::try_from(&canon::decode(json.as_bytes()).unwrap()).unwrap();
        Ok(Some(ParseResult {
            mods: Some(vec![modifier]),
            extra: None,
        }))
    }
}

/// [`run`] with the [`SYNTHETIC`] lines parsed too.
fn run_synthetic(groups: &[&[&str]], lines: &[&str]) -> Calculation {
    let groups: String = groups.iter().map(|ids| group(ids)).collect();
    let budget = &mut RequestBudget::default();
    calculate(&witch(&groups, lines), &DATA, &Synthetic, budget).unwrap()
}

fn stat(result: &Calculation, key: &str) -> Option<f64> {
    let CanonValue::Object(table) = result.output() else {
        panic!("{:?}", result.output());
    };
    match table.get(&CanonKey::Str(key.into())) {
        Some(CanonValue::Number(number)) => Some(*number),
        other => panic!("{key}: {other:?}"),
    }
}

/// The `Unsupported` mechanics the pool stage reports.
fn pool_unsupported(result: &Calculation) -> Vec<&'static str> {
    let pools = result
        .diagnostics()
        .iter()
        .filter(|diagnostic| diagnostic.invocation.stage.name() == "defence.pools");
    pools
        .map(|diagnostic| match &diagnostic.kind {
            DiagnosticKind::Unsupported { mechanic } => *mechanic,
            other => panic!("{other:?}"),
        })
        .collect()
}

/// `[Reserved, Unreserved, ReservedPercent, UnreservedPercent]` of `pool`.
fn reserved(result: &Calculation, pool: &str) -> [Option<f64>; 4] {
    [
        "Reserved",
        "Unreserved",
        "ReservedPercent",
        "UnreservedPercent",
    ]
    .map(|suffix| stat(result, &format!("{pool}{suffix}")))
}

/// A persistent buff an unarmed Witch can use, reserving 30 spirit.
const BUFF: &str = "BerserkPlayer";

#[test]
fn buff_reserves_its_level_spirit_and_leaves_no_diagnostic() {
    let result = run(&[&[BUFF]], &[]);
    assert_eq!(stat(&result, "Spirit"), Some(100.0));
    assert_eq!(
        reserved(&result, "Spirit"),
        [Some(30.0), Some(70.0), Some(30.0), Some(70.0)]
    );
    assert_eq!(reserved(&result, "Mana")[0], Some(0.0));
    assert_eq!(pool_unsupported(&result), Vec::<&str>::new());
}

#[test]
fn skill_without_reservation_reserves_nothing_and_is_not_reported() {
    let result = run(&[&["FireballPlayer"]], &[]);
    assert_eq!(
        reserved(&result, "Spirit"),
        [Some(0.0), Some(100.0), Some(0.0), Some(100.0)]
    );
    assert_eq!(pool_unsupported(&result), Vec::<&str>::new());
}

#[test]
fn efficiency_rounds_the_flat_reservation_to_a_whole_number() {
    let lines = [
        "2% increased Spirit Reservation Efficiency of Skills",
        "20% less Reservation Efficiency of non-Companion Skills",
    ];
    let result = run(&[&[BUFF]], &lines);
    assert_eq!(
        stat(&result, "SpiritReserved"),
        Some(37.0),
        "30 / 1.02 / 0.8 is 36.76"
    );
}

#[test]
fn reserved_more_and_less_scale_the_reservation_before_rounding() {
    let lines = [
        "Persistent Buffs have 50% less Reservation",
        "Skills reserve 50% less Spirit",
    ];
    let result = run(&[&[BUFF]], &lines);
    assert_eq!(stat(&result, "SpiritReserved"), Some(8.0), "7.5 rounds up");
}

#[test]
fn supports_add_spirit_and_multiply_the_reservation() {
    let group = [
        BUFF,
        "SupportClarityPlayerTwo",
        "SupportDiallasDesirePlayer",
    ];
    let result = run(&[&group], &[]);
    assert_eq!(
        stat(&result, "SpiritReserved"),
        Some(45.0),
        "(30 + 20) × 0.9"
    );
}

#[test]
fn disabled_skill_reserves_its_level_spirit_without_its_supports() {
    let group = ["HeraldOfPlaguePlayer", "SupportDiallasDesirePlayer"];
    let result = run(&[&group], &[]);
    assert_eq!(
        stat(&result, "SpiritReserved"),
        Some(30.0),
        "the herald needs a weapon"
    );
}

#[test]
fn atziris_communion_reserves_life_per_spirit_instead() {
    let result = run(&[&[BUFF, "SupportAtzirisCommunionPlayer"]], &[]);
    let life = stat(&result, "Life").unwrap();
    assert_eq!(stat(&result, "SpiritReserved"), Some(0.0));
    let reserved = (life * 30.0 * 0.66 / 100.0).ceil();
    assert_eq!(stat(&result, "LifeReserved"), Some(reserved));
}

#[test]
fn skill_data_replaces_only_the_reservation_keys_it_sets() {
    let groups: &[&[&str]] = &[&["ArcticArmourPlayer"], &[BUFF]];
    let result = run(groups, &["Arctic Armour has no Reservation"]);
    assert_eq!(
        stat(&result, "SpiritReserved"),
        Some(60.0),
        "the line sets no spirit key"
    );
}

#[test]
fn reservations_of_several_skills_add_up_past_the_pool() {
    let groups: &[&[&str]] = &[
        &[BUFF, "SupportClarityPlayerTwo"],
        &["AttritionPlayer"],
        &["IronWardPlayer"],
    ];
    let result = run(groups, &[]);
    assert_eq!(
        reserved(&result, "Spirit"),
        [Some(100.0), Some(-10.0), Some(100.0), Some(-10.0)]
    );
}

#[test]
fn skill_life_reservation_adds_to_extra_life_reserved() {
    let result = run(
        &[&[BUFF, "SupportAtzirisCommunionPlayer"]],
        &["Reserves 33% of Life"],
    );
    let life = stat(&result, "Life").unwrap();
    let percent = 33.0 + 30.0 * 0.66;
    assert_eq!(
        stat(&result, "LifeReserved"),
        Some((life * percent / 100.0).ceil())
    );
}

#[test]
fn reservation_mod_reading_maximum_mana_is_not_feedback() {
    let result = run(
        &[&[BUFF]],
        &["Attacks cost an additional 6% of your maximum Mana"],
    );
    assert_eq!(pool_unsupported(&result), Vec::<&str>::new());
}

#[test]
fn skill_scan_is_charged_before_the_pools_are_written() {
    let groups: &[&[&str]] = &[&[BUFF]];
    let unlimited = &mut RequestBudget::default();
    run_in(groups, &[], unlimited).unwrap();
    let used = unlimited.used(Counter::Iterations);
    let limit = BudgetLimits::default().with(Counter::Iterations, used - 1);
    let err = run_in(groups, &[], &mut RequestBudget::new(limit)).unwrap_err();
    assert!(matches!(err, CalcError::BudgetExceeded(_)), "{err:?}");
}

#[test]
fn forced_mana_reservation_under_blood_magic_is_reported() {
    let lines = [
        "Skills reserve Life instead of Mana",
        "Mana Reservation of Persistent Skills is always 45%",
    ];
    let result = run_synthetic(&[&[BUFF]], &lines);
    assert_eq!(
        pool_unsupported(&result),
        ["defence.blood_magic_forced_reservation"]
    );
}

#[test]
fn blood_magic_without_a_forced_mana_value_is_not_reported() {
    let result = run_synthetic(&[&[BUFF]], &["Skills reserve Life instead of Mana"]);
    assert_eq!(pool_unsupported(&result), Vec::<&str>::new());
    assert_eq!(stat(&result, "SpiritReserved"), Some(30.0));
}

#[test]
fn unmodelled_reservation_counts_and_bases_are_reported() {
    let cases = [
        (
            "SummonSkeletalWarriorsPlayer",
            "defence.multiple_reservation",
        ),
        ("SummonBeastPlayer", "defence.minion_reservation"),
        ("BlasphemyPlayer", "defence.blasphemy_reservation"),
    ];
    for (skill, mechanic) in cases {
        let result = run(&[&[skill]], &[]);
        assert!(
            pool_unsupported(&result).contains(&mechanic),
            "{skill}: {:?}",
            pool_unsupported(&result)
        );
    }
}

#[test]
fn reservation_mod_reading_the_slot_name_is_reported() {
    let lines = ["10% increased Reservation Efficiency of Skills in your Main Hand"];
    let result = run_synthetic(&[&[BUFF]], &lines);
    assert_eq!(pool_unsupported(&result), ["defence.reservation_cfg"]);
}

#[test]
fn reservation_mod_reading_an_unmodelled_condition_is_reported() {
    let cases = [
        (
            "on the actor",
            "10% increased Reservation Efficiency while Fortified",
        ),
        (
            "on the skill's mod list",
            "Skills have 10% increased Reservation Efficiency while Fortified",
        ),
    ];
    for (name, line) in cases {
        let result = run_synthetic(&[&[BUFF]], &[line]);
        assert_eq!(
            pool_unsupported(&result),
            ["perform.charges_misc_buffs"],
            "{name}"
        );
        let unreserved = run_synthetic(&[&["FireballPlayer"]], &[line]);
        assert_eq!(pool_unsupported(&unreserved), Vec::<&str>::new(), "{name}");
    }
}

#[test]
fn skill_reservation_mod_reading_a_condition_the_stage_sets_is_feedback() {
    let lines = ["Skills have 10% increased Reservation Efficiency on Low Life"];
    let result = run_synthetic(&[&[BUFF]], &lines);
    assert_eq!(pool_unsupported(&result), ["defence.pool_feedback"]);
}
