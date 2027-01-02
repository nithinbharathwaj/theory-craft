//! The attribute stage on hand-built ModDbs (design note 0004 §5). The slice goldens check it on
//! real builds (`tc-crosscheck`'s `m1_slices` test).

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use std::num::NonZeroU32;

use tc_core::RequestBudget;
use tc_core::budget::{BudgetLimits, Counter};
use tc_core::canon::{self, CanonKey, CanonValue};
use tc_core::model::{Modifier, Source, VarId};
use tc_engine::perform::Attributes;
use tc_engine::setup::new_state;
use tc_engine::{
    ActorRef, CalcError, DiagnosticKind, EnvSetup, InvocationId, OutStat, PassKind, Stage,
    StageCtx, State,
};

use common::DATA;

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

fn stat(state: &State, stat: OutStat) -> Option<f64> {
    state.stats(PLAYER).unwrap().get(stat)
}

fn condition(state: &State, var: &str) -> bool {
    state.condition(PLAYER, &VarId::from_pob(var)).unwrap()
}

/// The player's mods named `name`, in canon.
fn mods(state: &State, name: &str) -> Option<String> {
    let field = |value: &CanonValue, key: &str| match value {
        CanonValue::Object(fields) => fields.get(&CanonKey::Str(key.into())).cloned(),
        _ => None,
    };
    let snapshot = state.mods_snapshot(PLAYER).unwrap();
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
