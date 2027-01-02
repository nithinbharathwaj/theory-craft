//! The attribute stage on hand-built ModDbs (design note 0004 §5). The slice goldens check it on
//! real builds (`tc-crosscheck`'s `m1_slices` test).

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use std::collections::BTreeMap;
use std::num::NonZeroU32;

use tc_core::RequestBudget;
use tc_core::budget::{BudgetLimits, Counter};
use tc_core::calc::damage::DamageType;
use tc_core::canon::{self, CanonKey, CanonValue};
use tc_core::model::{ModValue, Modifier, Source, VarId};
use tc_engine::perform::{Attributes, MiscBuffs};
use tc_engine::setup::new_state;
use tc_engine::testkit::set_loadout;
use tc_engine::{
    ActorRef, CalcError, DiagnosticKind, EnvSetup, Hand, InvocationId, OutStat, PassKind,
    SkillCalc, SkillData, SkillFlags, SkillId, Stage, StageCtx, State, WeaponSource,
};
use tc_moddb::QueryCfg;

use common::DATA;
use common::traced::{fixture_xml, player_entries, run_perform_xml, traced_fixtures};

const PLAYER: ActorRef = ActorRef::Player;

/// A mod: `name`, `kind` and `value` as canon JSON, and `tags` as `"#1":{…},` entries.
fn modifier(name: &str, kind: &str, value: &str, tags: &str) -> Modifier {
    let json = format!(
        r#"{{{tags}"flags":0,"keywordFlags":0,"name":"{name}","type":"{kind}","value":{value}}}"#
    );
    Modifier::try_from(&canon::decode(json.as_bytes()).unwrap()).unwrap()
}

fn base(name: &str, value: f64) -> Modifier {
    modifier(name, "BASE", &value.to_string(), "")
}

/// What the stage starts from: mods of each actor, and the player's true conditions.
#[derive(Default)]
struct Given {
    player: Vec<Modifier>,
    enemy: Vec<Modifier>,
    conditions: &'static [&'static str],
}

fn invocation(stage: &Attributes<'_>) -> InvocationId {
    InvocationId {
        stage: stage.id(),
        actor: PLAYER,
        skill: None,
        hand: None,
        pass: PassKind::Main,
        occurrence: NonZeroU32::MIN,
    }
}

/// Runs the stage for the player on `given` within `budget`.
fn run_in(given: Given, budget: &mut RequestBudget) -> (State, Result<(), CalcError>) {
    let mut state = new_state(&DATA, EnvSetup::MAIN, &mut RequestBudget::default()).unwrap();
    let stage = Attributes::new(&DATA);
    let invocation = invocation(&stage);
    let mut setup = RequestBudget::default();
    let mut ctx = StageCtx::new(&mut state, &mut setup, &stage, &invocation);
    for (actor, mods) in [(PLAYER, given.player), (ActorRef::Enemy, given.enemy)] {
        for modifier in mods {
            ctx.add_mod(actor, modifier).unwrap();
        }
    }
    for var in given.conditions {
        ctx.set_condition(PLAYER, VarId::from_pob(var), true)
            .unwrap();
    }
    let mut ctx = StageCtx::new(&mut state, budget, &stage, &invocation);
    let result = stage.run(&mut ctx, &invocation);
    (state, result)
}

fn run(given: Given) -> State {
    let (state, result) = run_in(given, &mut RequestBudget::default());
    result.unwrap();
    state
}

/// Runs the stage and then `perform.misc_buffs` for the player on `given`.
fn run_to_misc_buffs(given: Given) -> State {
    let mut state = run(given);
    let stage = MiscBuffs::new();
    let invocation = InvocationId {
        stage: stage.id(),
        ..invocation(&Attributes::new(&DATA))
    };
    let mut budget = RequestBudget::default();
    let mut ctx = StageCtx::new(&mut state, &mut budget, &stage, &invocation);
    stage.run(&mut ctx, &invocation).unwrap();
    state
}

fn stat(state: &State, stat: OutStat) -> Option<f64> {
    state.stats(PLAYER).unwrap().get(stat)
}

fn condition(state: &State, var: &str) -> bool {
    state.condition(PLAYER, &VarId::from_pob(var)).unwrap()
}

/// The player's mods named `name`, in canon.
fn mods(state: &State, name: &str) -> Option<String> {
    actor_mods(state, PLAYER, name)
}

/// `actor`'s mods named `name`, in canon.
fn actor_mods(state: &State, actor: ActorRef, name: &str) -> Option<String> {
    let field = |value: &CanonValue, key: &str| match value {
        CanonValue::Object(fields) => fields.get(&CanonKey::Str(key.into())).cloned(),
        _ => None,
    };
    let snapshot = state.mods_snapshot(actor).unwrap();
    let CanonValue::Array(layers) = field(&snapshot, "layers").unwrap() else {
        panic!("{snapshot:?}");
    };
    let mods = field(&layers[0], "mods").unwrap();
    field(&mods, name).map(|list| canon::encode(&list))
}

fn unsupported(state: &State) -> Vec<&'static str> {
    let kinds = state
        .diagnostics()
        .iter()
        .map(|diagnostic| &diagnostic.kind);
    kinds
        .map(|kind| match kind {
            DiagnosticKind::Unsupported { mechanic } => *mechanic,
            other => panic!("{other:?}"),
        })
        .collect()
}

#[test]
fn attributes_second_evaluation_counts_first_evaluation_conditions_and_no_third_runs() {
    let state = run(Given {
        player: vec![
            base("Str", 20.0),
            base("Int", 10.0),
            modifier(
                "Dex",
                "BASE",
                "15",
                r##""#1":{"type":"Condition","var":"StrHighestAttribute"},"##,
            ),
            modifier(
                "Str",
                "BASE",
                "100",
                r##""#1":{"type":"Condition","var":"DexHigherThanInt"},"##,
            ),
        ],
        ..Given::default()
    });
    assert_eq!(
        stat(&state, OutStat::Str),
        Some(20.0),
        "a third evaluation would add 100"
    );
    assert_eq!(stat(&state, OutStat::Dex), Some(15.0));
    assert!(condition(&state, "DexHigherThanInt"));
    assert!(!condition(&state, "DexHighestAttribute"));
}

#[test]
fn attributes_round_half_up_floor_at_zero_and_derive_lowest_total_and_conditions() {
    let state = run(Given {
        player: vec![
            base("Str", 10.0),
            modifier("Str", "INC", "15", ""),
            base("Dex", 12.0),
            base("Int", -5.0),
        ],
        ..Given::default()
    });
    let got = [
        OutStat::Str,
        OutStat::Dex,
        OutStat::Int,
        OutStat::LowestAttribute,
        OutStat::TotalAttr,
    ]
    .map(|out| stat(&state, out));
    assert_eq!(got, [12.0, 12.0, 0.0, 0.0, 24.0].map(Some));
    let conditions = [
        "TwoHighestAttributesEqual",
        "StrHighestAttribute",
        "DexHighestAttribute",
        "DexSingleHighestAttribute",
        "IntHigherThanDex",
    ]
    .map(|var| condition(&state, var));
    assert_eq!(conditions, [true, true, true, false, false]);
}

#[test]
fn attributes_per_stat_tags_read_this_evaluations_earlier_attributes_and_the_last_ones_later() {
    let per = |name: &str, stat: &str| {
        let tag = format!(r##""#1":{{"div":1,"stat":"{stat}","type":"PerStat"}},"##);
        modifier(name, "BASE", "1", &tag)
    };
    let state = run(Given {
        player: vec![
            base("Str", 10.0),
            per("Str", "Int"),
            per("Dex", "Str"),
            per("Int", "Dex"),
            per("Int", "TotalAttr"),
        ],
        ..Given::default()
    });
    let got =
        [OutStat::Str, OutStat::Dex, OutStat::Int, OutStat::TotalAttr].map(|out| stat(&state, out));
    assert_eq!(
        got,
        [20.0, 20.0, 20.0, 60.0].map(Some),
        "Str reads the first evaluation's Int (10), Dex and Int this evaluation's Str and Dex, \
         and TotalAttr is 0 until both evaluations end"
    );
}

#[test]
#[expect(clippy::too_many_lines, reason = "one table row per case")]
fn bonuses_add_life_accuracy_and_mana_unless_their_flags_change_them() {
    let flag = |name| modifier(name, "FLAG", "true", "");
    let bonus = |name, value, source| {
        format!(
            r#"[{{"flags":0,"keywordFlags":0,"name":"{name}","source":"{source}","type":"BASE","value":{value}}}]"#
        )
    };
    let cases = [
        (
            "no flag gives 2 life, 6 accuracy and 2 mana per point",
            vec![],
            [Some(20), Some(42), Some(6)],
        ),
        (
            "halved life and doubled bonuses",
            vec![
                flag("HalvesLifeFromStrength"),
                flag("DoubledInherentAttributeBonuses"),
            ],
            [Some(20), Some(84), Some(12)],
        ),
        (
            "no life bonus and an accuracy override",
            vec![
                flag("NoStrBonusToLife"),
                modifier("DexAccBonusOverride", "OVERRIDE", "3", ""),
            ],
            [None, Some(21), Some(6)],
        ),
        (
            "no strength bonuses",
            vec![flag("NoStrengthAttributeBonuses")],
            [None, Some(42), Some(6)],
        ),
        (
            "no dexterity bonuses",
            vec![flag("NoDexterityAttributeBonuses")],
            [Some(20), None, Some(6)],
        ),
        (
            "no accuracy from dexterity",
            vec![flag("NoDexBonusToAccuracy")],
            [Some(20), None, Some(6)],
        ),
        (
            "no intelligence bonuses",
            vec![flag("NoIntelligenceAttributeBonuses")],
            [Some(20), Some(42), None],
        ),
        (
            "no mana from intelligence",
            vec![flag("NoIntBonusToMana")],
            [Some(20), Some(42), None],
        ),
        (
            "a numeral string accuracy override",
            vec![modifier("DexAccBonusOverride", "OVERRIDE", r#""4""#, "")],
            [Some(20), Some(28), Some(6)],
        ),
        (
            "no attribute bonuses at all",
            vec![flag("NoAttributeBonuses")],
            [None, None, None],
        ),
    ];
    for (case, flags, want) in cases {
        let mut player = vec![base("Str", 10.0), base("Dex", 7.0), base("Int", 3.0)];
        player.extend(flags);
        let state = run(Given {
            player,
            ..Given::default()
        });
        let got = [
            ("Life", "Strength"),
            ("Accuracy", "Dexterity"),
            ("Mana", "Intelligence"),
        ]
        .map(|(name, _)| mods(&state, name));
        let want = [
            ("Life", "Strength"),
            ("Accuracy", "Dexterity"),
            ("Mana", "Intelligence"),
        ]
        .into_iter()
        .zip(want)
        .map(|((name, source), value)| value.map(|value| bonus(name, value, source)));
        assert_eq!(got.to_vec(), want.collect::<Vec<_>>(), "{case}");
    }
}

#[test]
fn buff_radius_scales_left_to_right_and_writes_the_ratio_only_when_modified() {
    let state = run(Given {
        player: vec![
            base("PresenceRadius", 40.0),
            base("SurroundedRadius", 30.0),
            modifier("SurroundedRadius", "INC", "1", ""),
            modifier("SurroundedRadius", "MORE", "-30", ""),
        ],
        ..Given::default()
    });
    assert_eq!(stat(&state, OutStat::PresenceRadius), Some(40.0));
    assert_eq!(stat(&state, OutStat::PresenceRadiusMetres), Some(4.0));
    assert_eq!(stat(&state, OutStat::PresenceMod), None);
    assert_eq!(stat(&state, OutStat::SurroundedRadius), Some(21.0));
    assert_eq!(stat(&state, OutStat::SurroundedRadiusMetres), Some(2.1));
    assert_eq!(
        stat(&state, OutStat::SurroundedMod).map(f64::to_bits),
        Some(0.707_000_000_000_000_1_f64.to_bits()),
        "(30 × 1.01) × 0.7 / 30, not 30 × (1.01 × 0.7) / 30"
    );
}

#[test]
fn buff_radius_override_replaces_the_scaling_and_a_zero_base_gives_a_nan_ratio() {
    let state = run(Given {
        player: vec![
            modifier("SurroundedRadius", "OVERRIDE", r#""25""#, ""),
            base("SurroundedRadius", 30.0),
        ],
        ..Given::default()
    });
    assert_eq!(stat(&state, OutStat::SurroundedRadius), Some(25.0));
    assert_eq!(stat(&state, OutStat::SurroundedMod), Some(25.0 / 30.0));
    assert_eq!(stat(&state, OutStat::PresenceRadius), Some(0.0));
    assert!(stat(&state, OutStat::PresenceMod).unwrap().is_nan());
}

#[test]
fn buff_radius_override_that_is_not_a_number_is_an_error() {
    let given = Given {
        player: vec![modifier("PresenceRadius", "OVERRIDE", "true", "")],
        ..Given::default()
    };
    let (_, result) = run_in(given, &mut RequestBudget::default());
    assert!(
        matches!(
            result,
            Err(CalcError::NotANumber {
                stat: "PresenceRadius",
                ..
            })
        ),
        "{result:?}"
    );
}

#[test]
#[expect(clippy::too_many_lines, reason = "one table row per case")]
fn buff_radius_area_mods_scale_the_area_before_the_radius_is_floored() {
    let area = |name: &str, kind: &str, value: &str| modifier(name, kind, value, "");
    let cases = [
        (
            "increased presence area",
            vec![area("PresenceArea", "INC", "50")],
            [48.0, 30.0],
            [true, false],
            true,
        ),
        (
            "less presence area",
            vec![area("PresenceArea", "MORE", "-50")],
            [28.0, 30.0],
            [false, false],
            true,
        ),
        (
            "overridden presence area",
            vec![area("PresenceArea", "OVERRIDE", "10000")],
            [56.0, 30.0],
            [true, false],
            true,
        ),
        (
            "increased presence radius and area",
            vec![
                area("PresenceRadius", "INC", "10"),
                area("PresenceArea", "INC", "20"),
            ],
            [48.0, 30.0],
            [true, false],
            false,
        ),
        (
            "overridden presence radius and increased area",
            vec![
                area("PresenceRadius", "OVERRIDE", "30"),
                area("PresenceArea", "INC", "30"),
            ],
            [34.0, 30.0],
            [false, false],
            false,
        ),
        (
            "more surrounded radius and increased area",
            vec![
                area("SurroundedRadius", "MORE", "20"),
                area("SurroundedArea", "INC", "100"),
            ],
            [40.0, 50.0],
            [false, true],
            true,
        ),
        (
            "reduced surrounded area",
            vec![area("SurroundedArea", "INC", "-50")],
            [40.0, 21.0],
            [false, false],
            true,
        ),
    ];
    for (case, mods, radii, conditions, presence_unmodified) in cases {
        let mut player = vec![
            base("PresenceRadius", 40.0),
            base("SurroundedRadius", 30.0),
            base("Multiplier:enemyDistance", 45.0),
        ];
        player.extend(mods);
        let state = run(Given {
            player,
            ..Given::default()
        });
        let got = [OutStat::PresenceRadius, OutStat::SurroundedRadius]
            .map(|out| stat(&state, out).map(f64::to_bits));
        assert_eq!(
            got,
            radii.map(|radius| Some(f64::to_bits(radius))),
            "{case}"
        );
        let got = ["EnemyInPresence", "Surrounded"].map(|var| condition(&state, var));
        assert_eq!(got, conditions, "{case}");
        let ratio = stat(&state, OutStat::PresenceMod);
        assert_eq!(ratio.is_none(), presence_unmodified, "{case}");
    }
}

#[test]
fn distance_conditions_compare_each_radius_with_the_enemy_distance() {
    let cases = [
        ("both radii reach the enemy", 30.0, 1.0, [true, true]),
        (
            "the enemy is beyond the surrounded radius",
            35.0,
            1.0,
            [true, false],
        ),
        (
            "surrounded needs more than one enemy",
            30.0,
            5.0,
            [true, false],
        ),
        ("the enemy is beyond both radii", 41.0, 1.0, [false, false]),
    ];
    for (case, distance, minimum, want) in cases {
        let state = run(Given {
            player: vec![
                base("PresenceRadius", 40.0),
                base("SurroundedRadius", 30.0),
                base("Multiplier:enemyDistance", distance),
                base("SurroundedMinimum", minimum),
            ],
            ..Given::default()
        });
        let got = ["EnemyInPresence", "Surrounded"].map(|var| condition(&state, var));
        assert_eq!(got, want, "{case}");
    }
}

#[test]
fn conditions_set_the_unarmed_loadout_and_the_ailments_and_exposures_the_mods_decide() {
    let state = run(Given {
        player: vec![
            base("EnemyScorchChance", 5.0),
            base("FireExposureChance", 10.0),
        ],
        conditions: &["Combat", "Effective"],
        ..Given::default()
    });
    let set = [
        "OffHandIsEmpty",
        "Unarmed",
        "Unencumbered",
        "CanInflictScorch",
        "CanInflictBrittle",
        "CanApplyFireExposure",
        "CanApplyColdExposure",
    ]
    .map(|var| condition(&state, var));
    assert_eq!(set, [true, true, true, true, false, true, false]);
    assert_eq!(
        mods(&state, "Condition:CanApplyFireExposure").as_deref(),
        Some(
            r#"[{"flags":0,"keywordFlags":0,"name":"Condition:CanApplyFireExposure","source":"Exposure","type":"FLAG","value":true}]"#
        )
    );
    assert_eq!(unsupported(&state), Vec::<&str>::new());
}

#[test]
#[expect(clippy::too_many_lines, reason = "one table row per case")]
fn conditions_undecided_by_the_mods_are_reported_once_when_a_tag_reads_them() {
    let reads = |var: &str| format!(r##""#1":{{"type":"Condition","var":"{var}"}},"##);
    let nested = |var: &str| {
        format!(
            r##"{{"mod":{{"#1":{{"type":"Condition","var":"{var}"}},"flags":0,"keywordFlags":0,"name":"Life","type":"BASE","value":1}}}}"##
        )
    };
    let enemy_reads =
        r##""#1":{"actor":"enemy","type":"ActorCondition","var":"AttackedRecently"},"##;
    let crit = modifier("CritAlwaysAltAilments", "FLAG", "true", "");
    let cases = [
        (
            "a player tag reads a main skill condition",
            &["Combat"][..],
            vec![
                modifier("Life", "BASE", "1", &reads("HitRecently")),
                modifier("Mana", "BASE", "1", &reads("AttackedRecently")),
            ],
            vec![],
            true,
        ),
        (
            "an enemy tag reads the player's condition",
            &["Combat"],
            vec![],
            vec![modifier("Life", "BASE", "1", enemy_reads)],
            true,
        ),
        (
            "out of combat the main skill decides nothing",
            &[],
            vec![modifier("Life", "BASE", "1", &reads("HitRecently"))],
            vec![],
            false,
        ),
        (
            "an exposure no mod gives",
            &["Effective"],
            vec![modifier(
                "Life",
                "BASE",
                "1",
                &reads("CanApplyColdExposure"),
            )],
            vec![],
            true,
        ),
        (
            "an ailment that depends on never crit",
            &["Combat"],
            vec![crit, modifier("Life", "BASE", "1", &reads("CanInflictSap"))],
            vec![],
            true,
        ),
        (
            "an ailment without the crit flag",
            &["Combat"],
            vec![modifier("Life", "BASE", "1", &reads("CanInflictSap"))],
            vec![],
            false,
        ),
        (
            "a tag reads a decided condition",
            &["Combat"],
            vec![modifier("Life", "BASE", "1", &reads("Unarmed"))],
            vec![],
            false,
        ),
        (
            "a varList names one main skill condition",
            &["Combat"],
            vec![modifier(
                "Life",
                "BASE",
                "1",
                r##""#1":{"type":"Condition","varList":["Unarmed","HitSpellRecently"]},"##,
            )],
            vec![],
            true,
        ),
        (
            "a varList names only decided conditions",
            &["Combat"],
            vec![modifier(
                "Life",
                "BASE",
                "1",
                r##""#1":{"type":"Condition","varList":["Unarmed","OffHandIsEmpty"]},"##,
            )],
            vec![],
            false,
        ),
        (
            "a nested mod carries the tag",
            &["Combat"],
            vec![modifier(
                "EnemyModifier",
                "LIST",
                &nested("HitRecently"),
                "",
            )],
            vec![],
            true,
        ),
        (
            "an enemy tag reads the enemy's own condition",
            &["Combat"],
            vec![],
            vec![modifier(
                "Life",
                "BASE",
                "1",
                &reads("TriggeredTrapsRecently"),
            )],
            false,
        ),
        (
            "a player tag reads the enemy's condition",
            &["Combat"],
            vec![modifier(
                "Life",
                "BASE",
                "1",
                r##""#1":{"actor":"enemy","type":"ActorCondition","var":"HitRecently"},"##,
            )],
            vec![],
            false,
        ),
        (
            "an enemy actor condition without a var",
            &["Combat"],
            vec![],
            vec![modifier(
                "Life",
                "BASE",
                "1",
                r##""#1":{"actor":"enemy","type":"ActorCondition"},"##,
            )],
            false,
        ),
        (
            "inflict exposure decides every exposure",
            &["Effective"],
            vec![
                modifier("InflictExposure", "FLAG", "true", ""),
                modifier("Life", "BASE", "1", &reads("CanApplyColdExposure")),
            ],
            vec![],
            false,
        ),
        (
            "ignite can scorch decides scorch despite the crit flag",
            &["Combat"],
            vec![
                modifier("IgniteCanScorch", "FLAG", "true", ""),
                modifier("CritAlwaysAltAilments", "FLAG", "true", ""),
                modifier("Life", "BASE", "1", &reads("CanInflictScorch")),
            ],
            vec![],
            false,
        ),
        (
            "a tag reads the glory skill condition",
            &["Combat"],
            vec![modifier(
                "Life",
                "BASE",
                "1",
                &reads("UsedGlorySkillInPast20Sec"),
            )],
            vec![],
            true,
        ),
        (
            "scorch from the crit flag alone",
            &["Combat"],
            vec![
                modifier("CritAlwaysAltAilments", "FLAG", "true", ""),
                modifier("Life", "BASE", "1", &reads("CanInflictScorch")),
            ],
            vec![],
            true,
        ),
    ];
    for (case, conditions, player, enemy, reported) in cases {
        let state = run(Given {
            player,
            enemy,
            conditions,
        });
        let want: &[&str] = if reported {
            &["perform.main_skill_conditions"]
        } else {
            &[]
        };
        assert_eq!(unsupported(&state), want, "{case}");
    }
}

#[test]
fn abyssal_wasting_conditions_are_reported_when_the_enemy_can_be_wasted() {
    let wasted =
        r#"{"mod":{"flags":4,"keywordFlags":0,"name":"AbyssalWasted","type":"FLAG","value":true}}"#;
    let implies = || {
        modifier(
            "AbyssalWastingImpliesCondition",
            "LIST",
            r#"{"condition":"NeverCrit","applyToEnemy":true}"#,
            "",
        )
    };
    let cases = [
        (
            "both",
            vec![implies(), modifier("EnemyModifier", "LIST", wasted, "")],
            true,
        ),
        (
            "no implied condition",
            vec![modifier("EnemyModifier", "LIST", wasted, "")],
            false,
        ),
        ("the enemy is never wasted", vec![implies()], false),
    ];
    for (case, player, reported) in cases {
        let state = run(Given {
            player,
            ..Given::default()
        });
        let want: &[&str] = if reported {
            &["perform.main_skill_conditions"]
        } else {
            &[]
        };
        assert_eq!(unsupported(&state), want, "{case}");
    }
}

#[test]
fn conditions_shrine_flag_is_reported_unsupported_in_combat() {
    let state = run(Given {
        player: vec![
            modifier("Gigantic", "FLAG", "true", ""),
            modifier("MassiveShrine", "FLAG", "true", ""),
        ],
        conditions: &["Combat"],
        ..Given::default()
    });
    assert_eq!(unsupported(&state), ["perform.shrines"]);
}

#[test]
fn conditions_read_scan_charges_a_mod_evaluation_per_mod() {
    let evals = |extra: usize| {
        let mut player: Vec<Modifier> = (0..extra)
            .map(|i| base(&format!("Scanned{i}"), 1.0))
            .collect();
        player.push(base("Life", 1.0));
        let mut budget = RequestBudget::default();
        let (_, result) = run_in(
            Given {
                player,
                conditions: &["Combat"],
                ..Given::default()
            },
            &mut budget,
        );
        result.unwrap();
        budget.used(Counter::ModEvals)
    };
    assert!(evals(100) >= evals(0) + 100);
    let limit = BudgetLimits::default().with(Counter::ModEvals, evals(0) - 1);
    let (_, result) = run_in(
        Given {
            conditions: &["Combat"],
            player: vec![base("Life", 1.0)],
            ..Given::default()
        },
        &mut RequestBudget::new(limit),
    );
    assert!(
        matches!(result, Err(CalcError::BudgetExceeded(exceeded)) if exceeded.counter == Counter::ModEvals),
        "{result:?}"
    );
}

#[test]
fn attribute_mod_reading_a_step_before_the_defences_is_reported_once() {
    let affected = r##""#1":{"type":"Condition","var":"AffectedByArcaneSurge"},"##;
    let cases = [
        ("attribute mod reading a buff condition", "Str", affected, 1),
        (
            "attribute mod reading a flask condition",
            "Dex",
            r##""#1":{"type":"Condition","var":"UsingFlask"},"##,
            1,
        ),
        (
            "attribute mod reading a charm condition",
            "Dex",
            r##""#1":{"type":"Condition","var":"UsingThawingCharm"},"##,
            1,
        ),
        (
            "attribute mod reading a weapon condition the loadout sets",
            "Str",
            r##""#1":{"type":"Condition","var":"UsingStaff"},"##,
            0,
        ),
        (
            "attribute mod reading an armour slot condition the loadout sets",
            "Int",
            r##""#1":{"type":"Condition","var":"UsingBody Armour"},"##,
            0,
        ),
        (
            "attribute mod reading a condition the stage sets",
            "Int",
            r##""#1":{"type":"Condition","var":"StrHighestAttribute"},"##,
            0,
        ),
        ("mod the stage does not read", "Armour", affected, 0),
    ];
    for (name, stat, tags, times) in cases {
        let state = run(Given {
            player: vec![
                modifier(stat, "BASE", "1", tags),
                modifier(stat, "BASE", "1", tags),
            ],
            ..Given::default()
        });
        let reported = unsupported(&state)
            .into_iter()
            .filter(|mechanic| *mechanic == "perform.charges_misc_buffs")
            .count();
        assert_eq!(reported, times, "{name}");
    }
}

/// The conditions `doActorAttribsConditions` sets from the loadout and the main skill.
const LOADOUT_AND_MAIN_SKILL: [&str; 38] = [
    "UsingShield",
    "UsingFocus",
    "OffHandIsEmpty",
    "Unarmed",
    "Unencumbered",
    "UsingAxe",
    "UsingBow",
    "UsingClaw",
    "UsingCrossbow",
    "UsingDagger",
    "UsingFlail",
    "UsingMace",
    "UsingSceptre",
    "UsingSpear",
    "UsingStaff",
    "UsingSword",
    "UsingWand",
    "UsingMeleeWeapon",
    "UsingOneHandedWeapon",
    "UsingTwoHandedWeapon",
    "UsingMartialWeapon",
    "UsingHelmet",
    "UsingBody Armour",
    "UsingGloves",
    "UsingBoots",
    "DualWielding",
    "DualWieldingClaws",
    "DualWieldingDaggers",
    "WieldingDifferentWeaponTypes",
    "AttackedRecently",
    "CastSpellRecently",
    "UsedMovementSkillRecently",
    "Channelling",
    "HitRecently",
    "HitSpellRecently",
    "HaveTotem",
    "DetonatedMinesRecently",
    "TriggeredTrapsRecently",
];

#[test]
fn conditions_of_the_loadout_and_main_skill_match_every_traced_offence_entry() {
    let mut failures = Vec::new();
    for id in traced_fixtures() {
        let envs = run_perform_xml(&fixture_xml(&id));
        let state = envs.main();
        let Some(entry) = player_entries(&id).into_iter().next() else {
            continue;
        };
        let player = entry.actors.iter().find(|actor| actor.actor == PLAYER);
        let pob = &player.unwrap().layers[0].conditions;
        for name in LOADOUT_AND_MAIN_SKILL {
            let var = VarId::from_pob(name);
            let want = pob.iter().any(|(held, value)| *held == var && *value);
            let got = state.condition(PLAYER, &var).unwrap();
            if got != want {
                failures.push(format!("{id} {name}: ours {got}, PoB {want}"));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Runs the stage for the player, whose main skill has `flags` and `data`.
fn run_with_main(flags: &[&str], data: &[(&str, ModValue)], given: Given) -> State {
    let mut state = new_state(&DATA, EnvSetup::MAIN, &mut RequestBudget::default()).unwrap();
    let stage = Attributes::new(&DATA);
    let mut budget = RequestBudget::default();
    let skill = state
        .add_skill(PLAYER, SkillId::new("Strike").unwrap(), &mut budget)
        .unwrap();
    let mut invocation = invocation(&stage);
    invocation.skill = Some(skill.clone());
    let mut ctx = StageCtx::new(&mut state, &mut budget, &stage, &invocation);
    let entries = data
        .iter()
        .map(|(key, value)| (Box::from(*key), value.clone()));
    let skill_data = SkillData::try_from(entries.collect::<BTreeMap<_, _>>()).unwrap();
    let calc = SkillCalc::new(
        SkillFlags::from_iter(flags.iter().copied()),
        skill_data,
        QueryCfg::table(),
        [None, None],
    );
    ctx.set_skill_calc(&skill, calc).unwrap();
    for modifier in given.player {
        ctx.add_mod(PLAYER, modifier).unwrap();
    }
    for var in given.conditions {
        ctx.set_condition(PLAYER, VarId::from_pob(var), true)
            .unwrap();
    }
    stage.run(&mut ctx, &invocation).unwrap();
    state
}

/// A case's name, the main skill's flags and data, and the conditions it should set.
type Case<'a> = (&'a str, &'a [&'a str], &'a [(&'a str, ModValue)], [bool; 7]);

#[test]
fn conditions_of_the_main_skill_follow_its_flags_unless_it_is_triggered_or_placed() {
    let combat = || Given {
        conditions: &["Combat"],
        ..Given::default()
    };
    let names = [
        "AttackedRecently",
        "CastSpellRecently",
        "HitRecently",
        "HitSpellRecently",
        "HaveTotem",
        "TotemsSpellHitRecently",
        "TriggeredTrapsRecently",
    ];
    let triggered = [("triggered", ModValue::Bool(true))];
    let cases: [Case<'_>; 4] = [
        (
            "an attack that hits",
            &["attack", "hit"],
            &[],
            [true, false, true, false, false, false, false],
        ),
        (
            "a spell that hits",
            &["spell", "hit"],
            &[],
            [false, true, true, true, false, false, false],
        ),
        (
            "a triggered spell",
            &["spell", "hit"],
            &triggered,
            [false, false, true, true, false, false, false],
        ),
        (
            "a spell totem",
            &["spell", "hit", "totem"],
            &[],
            [false, false, false, false, true, true, false],
        ),
    ];
    for (case, flags, data, want) in cases {
        let state = run_with_main(flags, data, combat());
        let got = names.map(|name| condition(&state, name));
        assert_eq!(got, want, "{case}");
        assert_eq!(unsupported(&state), Vec::<&str>::new(), "{case}");
    }
    let out_of_combat = run_with_main(&["attack", "hit"], &[], Given::default());
    assert!(!condition(&out_of_combat, "AttackedRecently"));
}

#[test]
fn conditions_ailment_from_crit_always_alt_ailments_is_decided_by_the_main_skills_never_crit() {
    let crit = || modifier("CritAlwaysAltAilments", "FLAG", "true", "");
    let never_crit = modifier("NeverCrit", "FLAG", "true", "");
    let can = run_with_main(
        &[],
        &[],
        Given {
            player: vec![crit()],
            conditions: &["Combat"],
            ..Given::default()
        },
    );
    assert!(condition(&can, "CanInflictSap"));
    let cannot = run_with_main(
        &[],
        &[],
        Given {
            player: vec![crit(), never_crit],
            conditions: &["Combat"],
            ..Given::default()
        },
    );
    assert!(!condition(&cannot, "CanInflictSap"));
    assert_eq!(unsupported(&cannot), Vec::<&str>::new());
}

/// An `EnemyModifier` mod from `source` whose nested mod is `nested`, and `tags` on the outer mod.
fn enemy_modifier(nested: &str, source: &str, tags: &str) -> Modifier {
    let json = format!(
        r#"{{{tags}"flags":0,"keywordFlags":0,"name":"EnemyModifier","source":"{source}","type":"LIST","value":{{"mod":{nested}}}}}"#
    );
    Modifier::try_from(&canon::decode(json.as_bytes()).unwrap()).unwrap()
}

#[test]
fn enemy_modifiers_of_each_side_are_added_to_its_enemy_with_the_nested_or_outer_source() {
    let less_evasion =
        r#"{"flags":0,"keywordFlags":0,"name":"Evasion","type":"MORE","value":-100}"#;
    let own_source =
        r#"{"flags":0,"keywordFlags":0,"name":"Armour","source":"Own","type":"MORE","value":-50}"#;
    let to_player = r#"{"flags":0,"keywordFlags":0,"name":"FireResist","type":"BASE","value":7}"#;
    let unmet = r##""#1":{"type":"Condition","var":"Never"},"##;
    let state = run(Given {
        player: vec![
            enemy_modifier(less_evasion, "Item:1:Bow", ""),
            enemy_modifier(own_source, "Item:1:Bow", ""),
            enemy_modifier(to_player, "Tree", unmet),
        ],
        enemy: vec![enemy_modifier(to_player, "Boss", "")],
        ..Given::default()
    });
    let enemy = |name| actor_mods(&state, ActorRef::Enemy, name);
    assert_eq!(
        enemy("Evasion").as_deref(),
        Some(
            r#"[{"flags":0,"keywordFlags":0,"name":"Evasion","source":"Item:1:Bow","type":"MORE","value":-100}]"#
        )
    );
    assert_eq!(
        enemy("Armour").as_deref(),
        Some(
            r#"[{"flags":0,"keywordFlags":0,"name":"Armour","source":"Own","type":"MORE","value":-50}]"#
        )
    );
    assert_eq!(enemy("FireResist"), None);
    assert_eq!(
        mods(&state, "FireResist").as_deref(),
        Some(
            r#"[{"flags":0,"keywordFlags":0,"name":"FireResist","source":"Boss","type":"BASE","value":7}]"#
        )
    );
}

/// A held weapon: its type and whether it counts as every one-handed weapon.
type Weapon = (&'static str, bool);

/// Runs the stage for the player with the equipped `items` and the weapons `held` in the main
/// and off hands.
fn run_loadout(items: &[(&'static str, &str, bool)], held: [Option<Weapon>; 2]) -> State {
    let items: Vec<_> = (items.iter())
        .map(|&(slot, kind, weapon)| (slot, kind, weapon, weapon.then_some(0.0)))
        .collect();
    let held = held.map(|held| {
        held.map(|(kind, all_one_handed)| {
            let mut weapon = WeaponSource::default();
            weapon.weapon_type = Some(kind.into());
            if all_one_handed {
                weapon
                    .extra
                    .insert("countsAsAll1H".into(), ModValue::Bool(true));
            }
            weapon
        })
    });
    run_weapons(&items, held, Vec::new())
}

/// Runs the stage for the player with the equipped `items`, the weapons `held` in the main and
/// off hands, and `mods`.
fn run_weapons(
    items: &[(&'static str, &str, bool, Option<f64>)],
    held: [Option<WeaponSource>; 2],
    mods: Vec<Modifier>,
) -> State {
    let mut state = new_state(&DATA, EnvSetup::MAIN, &mut RequestBudget::default()).unwrap();
    let stage = Attributes::new(&DATA);
    let invocation = invocation(&stage);
    let mut budget = RequestBudget::default();
    let mut ctx = StageCtx::new(&mut state, &mut budget, &stage, &invocation);
    set_loadout(&mut ctx, PLAYER, items).unwrap();
    for (hand, weapon) in Hand::ALL.into_iter().zip(held) {
        if let Some(weapon) = weapon {
            ctx.set_weapon(PLAYER, hand, weapon).unwrap();
        }
    }
    for modifier in mods {
        ctx.add_mod(PLAYER, modifier).unwrap();
    }
    stage.run(&mut ctx, &invocation).unwrap();
    state
}

#[test]
fn conditions_of_the_off_hand_item_follow_its_type() {
    let sword = Some(("One Hand Sword", false));
    let cases: [(&str, &str, [bool; 3]); 3] = [
        ("Shield", "Shield", [true, false, false]),
        ("Focus", "Focus", [false, true, false]),
        ("Quiver", "Quiver", [false, false, false]),
    ];
    for (name, kind, want) in cases {
        let items = [
            ("Weapon 1", "One Hand Sword", true),
            ("Weapon 2", kind, false),
        ];
        let state = run_loadout(&items, [sword, None]);
        let got = ["UsingShield", "UsingFocus", "OffHandIsEmpty"].map(|var| condition(&state, var));
        assert_eq!(got, want, "{name}");
    }
    let state = run_loadout(&[("Weapon 1", "One Hand Sword", true)], [sword, None]);
    assert!(condition(&state, "OffHandIsEmpty"));
}

#[test]
fn conditions_of_dual_wielding_compare_the_weapons_labels_and_count_all_one_handed_weapons() {
    let cases: [(&str, [Weapon; 2], [bool; 3]); 4] = [
        (
            "a sword and a mace",
            [("One Hand Sword", false), ("One Hand Mace", false)],
            [true, false, false],
        ),
        (
            "a thrusting sword, labelled a one hand sword, and a sword",
            [
                ("Thrusting One Hand Sword", false),
                ("One Hand Sword", false),
            ],
            [false, false, false],
        ),
        (
            "a claw and a weapon counting as every one-handed weapon",
            [("Claw", false), ("One Hand Mace", true)],
            [true, true, false],
        ),
        (
            "two claws",
            [("Claw", false), ("Claw", false)],
            [false, true, false],
        ),
    ];
    for (name, [main, off], want) in cases {
        let items = [("Weapon 1", main.0, true), ("Weapon 2", off.0, true)];
        let state = run_loadout(&items, [Some(main), Some(off)]);
        assert!(condition(&state, "DualWielding"), "{name}");
        let got = [
            "WieldingDifferentWeaponTypes",
            "DualWieldingClaws",
            "DualWieldingDaggers",
        ]
        .map(|var| condition(&state, var));
        assert_eq!(got, want, "{name}");
    }
}

#[test]
fn enemy_modifiers_whose_tags_hold_by_do_actor_misc_are_added_by_its_pass_and_only_then() {
    let hindered =
        r#"{"flags":0,"keywordFlags":0,"name":"Condition:Hindered","type":"FLAG","value":true}"#;
    let evasion = r#"{"flags":0,"keywordFlags":0,"name":"Evasion","type":"BASE","value":10}"#;
    let in_presence = r##""#1":{"type":"Condition","var":"EnemyInPresence"},"##;
    let per_level = r##""#1":{"type":"Multiplier","var":"Level"},"##;
    let cursed = r##""#1":{"type":"Condition","var":"Cursed"},"##;
    let count = |state: &State, name| {
        actor_mods(state, ActorRef::Enemy, name).map_or(0, |mods| mods.matches("\"name\"").count())
    };
    let reported = |state: &State| {
        (unsupported(state).into_iter())
            .filter(|mechanic| *mechanic == "perform.charges_misc_buffs")
            .count()
    };
    let presence = enemy_modifier(hindered, "Tree", in_presence);
    let set_by_the_stage = run_to_misc_buffs(Given {
        player: vec![presence.clone()],
        ..Given::default()
    });
    assert!(condition(&set_by_the_stage, "EnemyInPresence"));
    assert_eq!(count(&set_by_the_stage, "Condition:Hindered"), 1);
    assert_eq!(reported(&set_by_the_stage), 0);
    let held_at_the_first_pass = run_to_misc_buffs(Given {
        player: vec![presence],
        conditions: &["EnemyInPresence"],
        ..Given::default()
    });
    assert_eq!(count(&held_at_the_first_pass, "Condition:Hindered"), 1);
    let copied = run_to_misc_buffs(Given {
        player: vec![enemy_modifier(evasion, "Tree", per_level)],
        ..Given::default()
    });
    assert_eq!(count(&copied, "Evasion"), 2);
    let unmodelled = run_to_misc_buffs(Given {
        player: vec![enemy_modifier(evasion, "Tree", cursed)],
        ..Given::default()
    });
    assert_eq!(count(&unmodelled, "Evasion"), 0);
    assert_eq!(reported(&unmodelled), 2);
}

#[test]
fn warcry_power_is_written_before_the_attributes_read_it() {
    let per_power = r##""#1":{"type":"Multiplier","var":"WarcryPower"},"##;
    let cases = [
        (vec![base("WarcryPower", 20.0)], 20.0),
        (
            vec![
                base("WarcryPower", 5.0),
                modifier("CryWolfMinimumPower", "FLAG", "true", ""),
            ],
            10.0,
        ),
        (
            vec![modifier("WarcryInfinitePower", "FLAG", "true", "")],
            999_999.0,
        ),
    ];
    for (mut player, power) in cases {
        player.push(modifier("Str", "BASE", "1", per_power));
        let state = run(Given {
            player,
            ..Given::default()
        });
        assert_eq!(stat(&state, OutStat::WarcryPower), Some(power));
        assert_eq!(stat(&state, OutStat::Str), Some(power));
    }
}

#[test]
fn enemy_modifier_mods_are_added_to_the_enemy_with_their_source_or_the_wrappers() {
    let nested = |name: &str, source: &str| {
        let inner = format!(
            r#"{{"flags":0,"keywordFlags":0,"name":"{name}","type":"BASE","value":-10{source}}}"#
        );
        let mut wrapper = modifier(
            "EnemyModifier",
            "LIST",
            &format!(r#"{{"mod":{inner}}}"#),
            "",
        );
        wrapper.source = Some(Source::new("Tree:7"));
        wrapper
    };
    let state = run(Given {
        player: vec![
            nested("FireResist", ""),
            nested("ColdResist", r#","source":"Item:1""#),
        ],
        ..Given::default()
    });
    let enemy = |name| common::stage::mods(&state, ActorRef::Enemy, name).unwrap();
    assert!(
        enemy("FireResist").contains("Tree:7"),
        "{}",
        enemy("FireResist")
    );
    assert!(
        enemy("ColdResist").contains("Item:1"),
        "{}",
        enemy("ColdResist")
    );
}

#[test]
fn weapon_base_stats_give_each_weapon_items_damage_and_accuracy_to_stat_tags() {
    let percent_of = |attribute: &str, stat: &str| {
        let tag = format!(r##""#1":{{"type":"PercentStat","stat":"{stat}","percent":100}},"##);
        modifier(attribute, "BASE", "1", &tag)
    };
    let mods = || {
        vec![
            percent_of("Str", "AccuracyOnWeapon 1"),
            percent_of("Dex", "PhysicalMaxOnWeapon 2"),
            percent_of("Int", "FireMinOnWeapon 1"),
        ]
    };
    let mace = || {
        let mut weapon = WeaponSource::default();
        weapon.weapon_type = Some("One Hand Mace".into());
        weapon.damage[DamageType::Physical].max = Some(30.0);
        weapon
    };
    let attributes = |state: &State| {
        [OutStat::Str, OutStat::Dex, OutStat::Int].map(|attribute| stat(state, attribute))
    };
    let both = [
        ("Weapon 1", "One Hand Mace", true, Some(40.0)),
        ("Weapon 2", "One Hand Mace", true, Some(0.0)),
    ];
    let armed = run_weapons(&both, [Some(mace()), Some(mace())], mods());
    assert_eq!(attributes(&armed), [Some(40.0), Some(30.0), Some(0.0)]);
    assert_eq!(unsupported(&armed), Vec::<&str>::new());
    let unarmed = run_weapons(&[], [None, None], mods());
    assert_eq!(attributes(&unarmed), [Some(0.0); 3]);
    let tagged = [("Weapon 1", "One Hand Mace", true, None)];
    let unknown = run_weapons(&tagged, [Some(mace()), None], mods());
    assert_eq!(attributes(&unknown), [Some(0.0); 3]);
    assert_eq!(unsupported(&unknown), vec!["items.weapon_accuracy"]);
}
