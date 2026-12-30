//! The setup schedule's own behaviour: what the golden fixtures do not vary, such as the config
//! diagnostics, the weapon set, the allocated counts, the actor links and custom mod lines PoB
//! drops. The goldens check
//! every mod byte for byte (`tc-crosscheck`'s `setup_mods` test).

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use std::collections::BTreeMap;

use tc_build::Build;
use tc_core::budget::{BudgetLimits, Counter};
use tc_core::canon::{self, CanonKey, CanonValue};
use tc_core::model::ActorLink;
use tc_core::model::{Modifier, VarId};
use tc_core::{ModSource, ParseResult, RequestBudget};
use tc_data::{FileName, GameData};
use tc_engine::setup::{SetupStages, new_state, resolve};
use tc_engine::{
    ActorRef, CalcEnv, CalcError, CheckpointId, DiagnosticKind, Envs, LineOrigin, LineProblem,
    PassEnv, PassKind, Schedule, ScheduleProblem, Scope, State,
};

use common::{DATA, WITCH, Xml, data_with, data_with_each};

/// Runs setup on `build` within `limits`, and gives the envs.
fn run(build: &Build, limits: BudgetLimits) -> Result<Envs, CalcError> {
    run_with(build, limits, DATA.oracle())
}

/// Runs setup on `build` within `limits`, parsing with `source`.
fn run_with(
    build: &Build,
    limits: BudgetLimits,
    source: &dyn ModSource,
) -> Result<Envs, CalcError> {
    run_on(build, limits, &DATA, source)
}

/// Runs setup on `build` against `data` within `limits`, parsing with `source`.
fn run_on(
    build: &Build,
    limits: BudgetLimits,
    data: &GameData,
    source: &dyn ModSource,
) -> Result<Envs, CalcError> {
    let mut budget = RequestBudget::new(limits);
    let setup = resolve(build, data, &mut budget)?;
    let env = CalcEnv::new(build, data, &setup)?;
    let stages = SetupStages::new(build, data, &setup, &env, source);
    let schedule = stages.schedule(&mut budget)?;
    let mut envs = Envs::new(new_state(data, &mut budget)?);
    schedule.run(&mut envs, &mut budget)?;
    Ok(envs)
}

/// The main state after setup of `build`, with no budget limits.
fn set_up(build: &Build) -> Envs {
    run(build, BudgetLimits::default()).unwrap()
}

fn witch(nodes: &str, rest: &str) -> Build {
    let spec = format!(r#"{WITCH} nodes="{nodes}""#);
    Xml {
        spec: &spec,
        rest,
        ..Xml::default()
    }
    .build()
}

/// The player's mods named `name`, in canon.
fn player_mods(state: &State, name: &str) -> Option<String> {
    actor_mods(state, ActorRef::Player, name)
}

fn actor_mods(state: &State, actor: ActorRef, name: &str) -> Option<String> {
    let snapshot = state.mods_snapshot(actor).unwrap();
    let CanonValue::Object(actor) = snapshot else {
        panic!("{snapshot:?}");
    };
    let CanonValue::Array(layers) = &actor[&CanonKey::Str("layers".into())] else {
        panic!("{actor:?}");
    };
    let CanonValue::Object(layer) = &layers[0] else {
        panic!("{layers:?}");
    };
    let CanonValue::Object(mods) = &layer[&CanonKey::Str("mods".into())] else {
        panic!("{layer:?}");
    };
    mods.get(&CanonKey::Str(name.into())).map(canon::encode)
}

fn unsupported(state: &State) -> Vec<&'static str> {
    state
        .diagnostics()
        .iter()
        .filter_map(|diagnostic| match diagnostic.kind {
            DiagnosticKind::Unsupported { mechanic } => Some(mechanic),
            _ => None,
        })
        .collect()
}

#[test]
fn setup_links_each_actor_to_the_other_as_enemy_and_both_to_the_player() {
    let state = new_state(&DATA, &mut RequestBudget::default()).unwrap();
    let (player, enemy) = (ActorRef::Player, ActorRef::Enemy);
    let links = [
        state.resolve(player, ActorLink::Enemy),
        state.resolve(enemy, ActorLink::Enemy),
        state.resolve(enemy, ActorLink::Player),
        state.resolve(player, ActorLink::Player),
    ];
    assert_eq!(
        links,
        [Some(enemy), Some(player), Some(player), Some(player)]
    );
}

/// The player's `Multiplier:AllocatedNotable` and `Multiplier:AllocatedConnectedNotable` mods
/// after setup against `data` of a Smith of Kitava with three distinct notables, two of them
/// ascendancy notables next to Smith's Masterwork (9988), and one saved twice.
fn smith_notable_counts(data: &GameData) -> [Option<String>; 2] {
    let build = Xml {
        spec: r#"classInternalId="6" ascendancyInternalId="Warrior3" nodes="9988,110,8525,110,55""#,
        ..Xml::default()
    }
    .build();
    let envs = run_on(&build, BudgetLimits::default(), data, data.oracle()).unwrap();
    let state = envs.get(PassEnv::Main);
    [
        "Multiplier:AllocatedNotable",
        "Multiplier:AllocatedConnectedNotable",
    ]
    .map(|name| player_mods(state, name))
}

fn notable_count(name: &str, value: u32) -> String {
    format!(r#"[{{"flags":0,"keywordFlags":0,"name":"{name}","type":"BASE","value":{value}}}]"#)
}

#[test]
fn setup_counts_allocated_notables_and_none_apply_to_armour_on_tree_1_0() {
    let [all, armour] = smith_notable_counts(&DATA);
    assert_eq!(all, Some(notable_count("Multiplier:AllocatedNotable", 3)));
    // Tree 1_0 marks no node `applyToArmour`, so PoB adds no connected-notable count.
    assert_eq!(armour, None);
}

#[test]
fn setup_counts_allocated_notables_that_apply_to_armour() {
    let data = data_with_each(FileName::Nodes, |node| {
        let CanonValue::Object(fields) = node else {
            panic!("{node:?}");
        };
        let id = fields.get(&CanonKey::Str("id".into()));
        if !matches!(id, Some(CanonValue::Number(id)) if [110.0, 8525.0].contains(id)) {
            return;
        }
        let Some(CanonValue::Object(tree)) = fields.get_mut(&CanonKey::Str("tree".into())) else {
            panic!("{fields:?}");
        };
        tree.insert(
            CanonKey::Str("applyToArmour".into()),
            CanonValue::Bool(true),
        );
    });
    let [all, armour] = smith_notable_counts(&data);
    assert_eq!(all, Some(notable_count("Multiplier:AllocatedNotable", 3)));
    assert_eq!(
        armour,
        Some(notable_count("Multiplier:AllocatedConnectedNotable", 2))
    );
}

#[test]
fn setup_without_notables_adds_no_counts() {
    let envs = set_up(&witch("", ""));
    let state = envs.get(PassEnv::Main);
    assert_eq!(player_mods(state, "Multiplier:AllocatedNotable"), None);
    assert_eq!(
        player_mods(state, "Multiplier:AllocatedConnectedNotable"),
        None
    );
}

#[test]
fn setup_weapon_set_follows_the_active_item_set() {
    let cases = [
        ("", "WeaponSet1"),
        (
            r#"<Items activeItemSet="2"><ItemSet id="1"/><ItemSet id="2" useSecondWeaponSet="true"/></Items>"#,
            "WeaponSet2",
        ),
        (
            r#"<Items activeItemSet="1"><ItemSet id="1"/><ItemSet id="2" useSecondWeaponSet="true"/></Items>"#,
            "WeaponSet1",
        ),
        (
            r#"<Items activeItemSet="9"><ItemSet id="2" useSecondWeaponSet="true"/></Items>"#,
            "WeaponSet2",
        ),
        (r#"<Items useSecondWeaponSet="true"/>"#, "WeaponSet2"),
        (
            r#"<Items activeItemSet=" 0x2 "><ItemSet id="1"/><ItemSet id="2" useSecondWeaponSet="true"/></Items>"#,
            "WeaponSet2",
        ),
    ];
    for (items, set) in cases {
        let envs = set_up(&witch("", items));
        let state = envs.get(PassEnv::Main);
        let name = format!("Condition:{set}");
        let want = format!(
            r#"[{{"flags":0,"keywordFlags":0,"name":"{name}","source":"Weapon Set","type":"FLAG","value":true}}]"#
        );
        assert_eq!(player_mods(state, &name), Some(want), "{items}");
    }
}

#[test]
fn setup_resist_penalty_takes_the_saved_input() {
    let config = |value: &str| {
        format!(
            r#"<Config activeConfigSet="1"><ConfigSet id="1"><Input name="resistancePenalty" {value}/></ConfigSet></Config>"#
        )
    };
    for (input, want) in [
        (config(r#"number="-30""#), "-30"),
        (config(r#"boolean="false""#), "-60"),
        (String::new(), "-60"),
    ] {
        let envs = set_up(&witch("", &input));
        let state = envs.get(PassEnv::Main);
        let fire = player_mods(state, "FireResist").unwrap();
        let want = format!(
            r#"[{{"flags":0,"keywordFlags":0,"name":"FireResist","source":"Base","type":"BASE","value":{want}}},"#
        );
        assert!(fire.starts_with(&want), "{input}: {fire}");
        assert_eq!(unsupported(state), Vec::<&str>::new(), "{input}");
    }
}

/// The base `ActiveTrapLimit` and `ActiveMineLimit` mods after setup against `data`.
fn trap_and_mine_limits(data: &GameData) -> [String; 2] {
    let build = witch("", "");
    let envs = run_on(&build, BudgetLimits::default(), data, data.oracle()).unwrap();
    let state = envs.get(PassEnv::Main);
    ["ActiveTrapLimit", "ActiveMineLimit"].map(|name| player_mods(state, name).unwrap())
}

/// The committed data with the character constants changed by `edit`.
fn with_character_constants(edit: impl FnOnce(&mut BTreeMap<CanonKey, CanonValue>)) -> GameData {
    data_with(FileName::Constants, |record| {
        let CanonValue::Object(tables) = record else {
            panic!("{record:?}");
        };
        let Some(CanonValue::Object(character)) =
            tables.get_mut(&CanonKey::Str("characterConstants".into()))
        else {
            panic!("{tables:?}");
        };
        edit(character);
    })
}

#[test]
fn setup_trap_and_mine_limits_fall_back_as_pob_does_when_the_constants_are_gone() {
    let limit = |name: &str, value: u32| {
        format!(
            r#"[{{"flags":0,"keywordFlags":0,"name":"{name}","source":"Base","type":"BASE","value":{value}}}]"#
        )
    };
    let present = with_character_constants(|character| {
        for key in [
            "base_number_of_traps_allowed",
            "base_number_of_remote_mines_allowed",
        ] {
            character.insert(CanonKey::Str(key.into()), CanonValue::Number(15.0));
        }
    });
    let trap_base = with_character_constants(|character| {
        character.insert(
            CanonKey::Str("TrapBaseLimit".into()),
            CanonValue::Number(5.0),
        );
    });
    for (case, data, trap, mine) in [
        (
            "committed data: both constants gone, as in PoE2 1.0",
            &*DATA,
            0,
            0,
        ),
        (
            "both constants present, as before PoE2 1.0",
            &present,
            15,
            15,
        ),
        ("TrapBaseLimit a character constant", &trap_base, 5, 0),
    ] {
        let want = [
            limit("ActiveTrapLimit", trap),
            limit("ActiveMineLimit", mine),
        ];
        assert_eq!(trap_and_mine_limits(data), want, "{case}");
    }
}

#[test]
fn setup_with_a_trap_limit_constant_that_is_not_a_number_is_missing_data() {
    let data = with_character_constants(|character| {
        character.insert(
            CanonKey::Str("base_number_of_traps_allowed".into()),
            CanonValue::Str("x".into()),
        );
    });
    let build = witch("", "");
    let err = run_on(&build, BudgetLimits::default(), &data, data.oracle()).unwrap_err();
    assert!(
        matches!(
            err,
            CalcError::MissingData {
                table: "characterConstants",
                key: "base_number_of_traps_allowed"
            }
        ),
        "{err:?}"
    );
}

#[test]
fn setup_reports_config_options_and_item_skills_it_does_not_read() {
    let changed = [
        r#"<Config activeConfigSet="1"><ConfigSet id="1"><Input name="conditionStationary" boolean="true"/></ConfigSet></Config>"#,
        r#"<Config activeConfigSet="1"><ConfigSet id="1"><Placeholder name="enemyLevel" number="1"/></ConfigSet></Config>"#,
    ];
    for config in changed {
        let envs = set_up(&witch("", config));
        let state = envs.get(PassEnv::Main);
        assert_eq!(unsupported(state), ["config.options"], "{config}");
    }
    let defaults = r#"<Config activeConfigSet="1"><ConfigSet id="1"><Placeholder name="enemyLevel" number="82"/></ConfigSet></Config>"#;
    let envs = set_up(&witch("", defaults));
    let state = envs.get(PassEnv::Main);
    assert_eq!(unsupported(state), Vec::<&str>::new());
    let used = concat!(
        r#"<Items><Item id="1">Rarity: NORMAL</Item></Items><Skills><SkillSet id="1"><Skill/></SkillSet></Skills>"#,
        r#"<Party><ImportedBuffs name="Aura">Wrath</ImportedBuffs></Party>"#,
    );
    let envs = set_up(&witch("", used));
    let state = envs.get(PassEnv::Main);
    assert_eq!(unsupported(state), ["skills.item_granted"]);
    let ignored = concat!(
        r#"<Party><ImportedBuffs name="Aura"></ImportedBuffs>"#,
        r#"<ImportedBuffs name="EnemyMods">Condition:Blinded</ImportedBuffs>"#,
        r#"<ImportedBuffs name="Unknown">Condition:Blinded</ImportedBuffs>"#,
        r#"<ImportedBuffs>Condition:Blinded</ImportedBuffs></Party>"#,
    );
    let envs = set_up(&witch("", ignored));
    let state = envs.get(PassEnv::Main);
    assert_eq!(unsupported(state), Vec::<&str>::new());
}

#[test]
fn setup_config_options_skips_inputs_only_offence_reads_and_reports_applied_ones() {
    let reported: &[&str] = &["config.options"];
    let cases = [
        (
            r#"<Input name="ruthlessSupportMode" string="MAX"/>"#,
            &[][..],
        ),
        (r#"<Input name="EEIgnoreHitDamage" boolean="true"/>"#, &[]),
        (
            r#"<Input name="ChanceToIgnoreEnemyPhysicalDamageReductionMode" string="MAX"/>"#,
            &[],
        ),
        (r#"<Input name="PvpScaling" boolean="true"/>"#, &[]),
        (r#"<Input name="resistancePenalty" number="0"/>"#, &[]),
        (r#"<Input name="repeatMode" string="FINAL"/>"#, reported),
        (r#"<Input name="enemyFireResist" number="50"/>"#, reported),
        (r#"<Input name="enemyLevel" number="70"/>"#, reported),
    ];
    for (input, want) in cases {
        let config = format!(
            r#"<Config activeConfigSet="1"><ConfigSet id="1">{input}</ConfigSet></Config>"#
        );
        let envs = set_up(&witch("", &config));
        assert_eq!(unsupported(envs.get(PassEnv::Main)), want, "{input}");
    }
}

#[test]
fn setup_conditions_buffed_combat_and_effective_hold_for_both_actors() {
    let envs = set_up(&witch("", ""));
    let state = envs.get(PassEnv::Main);
    for actor in [ActorRef::Player, ActorRef::Enemy] {
        for name in ["Buffed", "Combat", "Effective"] {
            let held = state.condition(actor, &VarId::from_pob(name)).unwrap();
            assert!(held, "{actor:?} {name}");
        }
        assert!(
            !state
                .condition(actor, &VarId::from_pob("FullLife"))
                .unwrap()
        );
    }
}

#[test]
fn setup_over_the_memory_budget_stops_with_budget_exceeded() {
    let limits = BudgetLimits::default().with(Counter::Memory, 4096);
    let err = run(&witch("", ""), limits).unwrap_err();
    assert!(
        matches!(&err, CalcError::BudgetExceeded(exceeded) if exceeded.counter == Counter::Memory),
        "{err:?}"
    );
}

#[test]
fn setup_runs_identically_twice() {
    let build = witch("110,55", "");
    let snapshot = |envs: Envs| {
        let state = envs.get(PassEnv::Main);
        let actors = [ActorRef::Player, ActorRef::Enemy];
        let mods = actors.map(|actor| canon::encode(&state.mods_snapshot(actor).unwrap()));
        (mods, state.diagnostics().to_vec())
    };
    let (first, second) = (snapshot(set_up(&build)), snapshot(set_up(&build)));
    assert_eq!(first, second);
}

const LIFE: &str = r#"{"flags":0,"keywordFlags":0,"name":"Life","type":"BASE","value":1}"#;
const MINION_LIFE: &str = r#"{"flags":0,"keywordFlags":0,"name":"MinionModifier","type":"LIST","value":{"mod":{"flags":0,"keywordFlags":0,"name":"Life","type":"MORE","value":10}}}"#;
const EXTRA_SUPPORT: &str = r#"{"flags":0,"keywordFlags":0,"name":"ExtraSupport","type":"LIST","value":{"level":1,"skillId":"SupportManaFlarePlayer"}}"#;
const GEM_CORRUPTION: &str = r#"{"flags":0,"keywordFlags":0,"name":"GemProperty","type":"LIST","value":{"key":"corruptLevel","keyword":"all","value":1}}"#;

fn decode(json: &str) -> Modifier {
    Modifier::try_from(&canon::decode(json.as_bytes()).unwrap()).unwrap()
}

/// A mod source that knows six lines: four that parse, one PoB cannot parse, and one it parses
/// in part.
struct Fake;

impl ModSource for Fake {
    fn parse(
        &self,
        line: &str,
        _: &mut RequestBudget,
    ) -> Result<Option<ParseResult>, tc_core::Error> {
        let answer = |mods: Option<Vec<Modifier>>, extra: Option<&str>| ParseResult {
            mods,
            extra: extra.map(Into::into),
        };
        Ok(match line {
            "life" => Some(answer(Some(vec![decode(LIFE)]), None)),
            "minion life" => Some(answer(Some(vec![decode(MINION_LIFE)]), None)),
            "nonsense" => Some(answer(None, Some("nonsense"))),
            "life and more" => Some(answer(Some(vec![decode(LIFE)]), Some("and more"))),
            "extra support" => Some(answer(Some(vec![decode(EXTRA_SUPPORT)]), None)),
            "gem corruption" => Some(answer(Some(vec![decode(GEM_CORRUPTION)]), None)),
            _ => None,
        })
    }
}

#[test]
fn skills_report_item_supports_and_gem_properties_they_cannot_apply() {
    let blocks = custom(concat!(
        r#"<CustomModifierBlock enabled="true" title="A">extra support"#,
        "\n",
        r#"gem corruption</CustomModifierBlock>"#,
    ));
    let envs = run_with(&witch("", &blocks), BudgetLimits::default(), &Fake).unwrap();
    let state = envs.get(PassEnv::Main);
    assert_eq!(
        unsupported(state),
        ["skills.gem_property", "skills.item_granted"]
    );
}

fn custom(blocks: &str) -> String {
    format!(r#"<Config activeConfigSet="1"><ConfigSet id="1">{blocks}</ConfigSet></Config>"#)
}

#[test]
fn custom_mods_of_enabled_blocks_are_added_with_the_block_title_as_source() {
    let blocks = custom(concat!(
        r#"<CustomModifierBlock enabled="true" title="Gear">life"#,
        "\n",
        r#"minion life</CustomModifierBlock>"#,
        r#"<CustomModifierBlock enabled="false" title="Off">life</CustomModifierBlock>"#,
        r#"<CustomModifierBlock enabled="true" title="Empty"></CustomModifierBlock>"#,
        r#"<CustomModifierBlock enabled="true" title="More">life</CustomModifierBlock>"#,
    ));
    let envs = run_with(&witch("", &blocks), BudgetLimits::default(), &Fake).unwrap();
    let state = envs.get(PassEnv::Main);
    let sourced = |json: &str, source: &str| {
        json.replace(r#""name""#, &format!(r#""source":"{source}","name""#))
    };
    let life = |source| canon::encode(&canon::decode(sourced(LIFE, source).as_bytes()).unwrap());
    let custom_life: Vec<String> = ["Custom:Gear", "Custom:More"].map(life).to_vec();
    let all_life = player_mods(state, "Life").unwrap();
    assert!(
        all_life.ends_with(&format!("{}]", custom_life.join(","))),
        "{all_life}"
    );
    let minion = canon::decode(sourced(MINION_LIFE, "Custom:Gear").as_bytes()).unwrap();
    let minion = canon::encode(&minion);
    let all_minion = player_mods(state, "MinionModifier").unwrap();
    assert!(all_minion.ends_with(&format!(",{minion}]")), "{all_minion}");
    assert_eq!(state.diagnostics(), []);
}

#[test]
fn custom_mod_lines_without_mods_are_diagnosed_by_why() {
    let blocks = custom(concat!(
        r#"<CustomModifierBlock enabled="true" title="A">nonsense"#,
        "\n",
        r#"life and more</CustomModifierBlock>"#,
        r#"<CustomModifierBlock enabled="true" title="B">unknown</CustomModifierBlock>"#,
    ));
    let envs = run_with(&witch("", &blocks), BudgetLimits::default(), &Fake).unwrap();
    let state = envs.get(PassEnv::Main);
    let diagnostics: Vec<_> = state
        .diagnostics()
        .iter()
        .map(|diagnostic| diagnostic.kind.clone())
        .collect();
    let line = |block, line: &str, problem| DiagnosticKind::ModLine {
        origin: LineOrigin::Custom { block },
        line: line.into(),
        problem,
    };
    assert_eq!(
        diagnostics,
        [
            line(0, "nonsense", LineProblem::NotParsed),
            line(0, "life and more", LineProblem::PartlyParsed),
            line(1, "unknown", LineProblem::NotInSource),
        ]
    );
    assert!(!player_mods(state, "Life").unwrap().contains("Custom"));
}

#[test]
fn custom_mods_over_the_iteration_budget_stop_before_parsing() {
    let text = vec!["unknown"; 10_000].join("\n");
    let blocks = custom(&format!(
        r#"<CustomModifierBlock enabled="true" title="Many">{text}</CustomModifierBlock>"#
    ));
    let build = witch("", &blocks);
    let limits = BudgetLimits::default().with(Counter::Iterations, 9_000);
    let err = run_with(&build, limits, &Fake).unwrap_err();
    assert!(
        matches!(&err, CalcError::BudgetExceeded(exceeded)
            if exceeded.counter == Counter::Iterations && exceeded.stage == "setup.custom_mods"),
        "{err:?}"
    );
}

#[test]
fn tree_keystone_adds_only_its_keystone_mod() {
    let path = "44871,56216,9485,60685,1826,39037,57710,8616,46819,14543,49512,15885,42680";
    let envs = set_up(&witch(path, ""));
    let state = envs.get(PassEnv::Main);
    assert_eq!(unsupported(state), [] as [&str; 0]);
    let want = r#"[{"flags":0,"keywordFlags":0,"name":"Keystone","source":"Tree42680","type":"LIST","value":"Blackflame Covenant"}]"#;
    assert_eq!(player_mods(state, "Keystone").as_deref(), Some(want));
    assert_eq!(player_mods(state, "FireDamageConvertToChaos"), None);
}

#[test]
fn tree_node_mods_carry_its_source_its_connected_flags_and_its_weapon_set() {
    let build = Xml {
        spec: &format!(r#"{WITCH} nodes="44871""#),
        spec_children: r#"<WeaponSet2 nodes="44871"/>"#,
        ..Xml::default()
    }
    .build();
    let envs = set_up(&build);
    let state = envs.get(PassEnv::Main);
    let tag = r##""#1":{"type":"Condition","var":"WeaponSet2"},"##;
    let energy_shield = format!(
        r#"[{{{tag}"flags":0,"keywordFlags":0,"name":"EnergyShield","source":"Tree:44871","type":"BASE","value":10}}]"#
    );
    assert_eq!(player_mods(state, "EnergyShield"), Some(energy_shield));
    let flag = |class| {
        format!(
            r#"[{{{tag}"flags":0,"keywordFlags":0,"name":"Condition:ConnectedTo{class}Start","source":"Tree:44871","type":"FLAG","value":true}}]"#
        )
    };
    for class in ["Witch", "Sorceress"] {
        let name = format!("Condition:ConnectedTo{class}Start");
        assert_eq!(player_mods(state, &name), Some(flag(class)));
    }
}

#[test]
fn tree_node_of_the_third_weapon_set_takes_its_condition() {
    let build = Xml {
        spec: &format!(r#"{WITCH} nodes="44871""#),
        spec_children: r#"<WeaponSet3 nodes="44871"/>"#,
        ..Xml::default()
    }
    .build();
    let envs = set_up(&build);
    let state = envs.get(PassEnv::Main);
    let want = r##"[{"#1":{"type":"Condition","var":"WeaponSet3"},"flags":0,"keywordFlags":0,"name":"EnergyShield","source":"Tree:44871","type":"BASE","value":10}]"##;
    assert_eq!(player_mods(state, "EnergyShield").as_deref(), Some(want));
    assert_eq!(unsupported(state), [] as [&str; 0]);
}

#[test]
fn tree_variant_node_adds_its_chosen_variants_mods_with_its_own_source() {
    // Deadeye: 61461, then Projectile Proximity Specialisation (42416) with Point Blank (41875).
    let build = Xml {
        spec: r#"classInternalId="2" ascendancyInternalId="Ranger1" nodes="61461,42416""#,
        spec_children: r#"<Overrides><VariantOverride nodeId="42416" effectId="41875"/></Overrides>"#,
        ..Xml::default()
    }
    .build();
    let envs = set_up(&build);
    let state = envs.get(PassEnv::Main);
    let point_blank = r##"{"#1":{"ramp":[[35,0.20000000000000001],[70,0]],"type":"DistanceRamp"},"flags":1028,"keywordFlags":0,"name":"Damage","source":"Tree:42416","type":"MORE","value":100}]"##;
    let damage = player_mods(state, "Damage").unwrap();
    assert!(damage.ends_with(point_blank), "{damage}");
    assert_eq!(damage.matches("Tree:").count(), 1, "{damage}");
    assert_eq!(unsupported(state), [] as [&str; 0]);
}

#[test]
fn tree_node_with_a_line_missing_from_the_source_is_dropped_and_diagnosed() {
    let envs = run_with(&witch("44871", ""), BudgetLimits::default(), &Fake).unwrap();
    let state = envs.get(PassEnv::Main);
    let kinds: Vec<_> = state
        .diagnostics()
        .iter()
        .map(|diagnostic| diagnostic.kind.clone())
        .collect();
    let line = DiagnosticKind::ModLine {
        origin: LineOrigin::TreeNode { node: 44871 },
        line: "+10 to maximum Energy Shield".into(),
        problem: LineProblem::NotInSource,
    };
    assert_eq!(kinds, [line]);
    assert_eq!(player_mods(state, "Condition:ConnectedToWitchStart"), None);
}

/// A mod source that parses a node's line into a mod whose tag sits past an empty slot 1.
struct Gapped;

const GAPPED_ES: &str = r##"{"#2":{"type":"Condition","var":"X"},"flags":0,"keywordFlags":0,"name":"EnergyShield","type":"BASE","value":10}"##;

impl ModSource for Gapped {
    fn parse(
        &self,
        line: &str,
        _: &mut RequestBudget,
    ) -> Result<Option<ParseResult>, tc_core::Error> {
        Ok(
            (line == "+10 to maximum Energy Shield").then(|| ParseResult {
                mods: Some(vec![decode(GAPPED_ES)]),
                extra: None,
            }),
        )
    }
}

#[test]
fn tree_node_with_a_gapped_mod_keeps_its_slots_and_reports_weapon_set_tagging() {
    let envs = run_with(&witch("44871", ""), BudgetLimits::default(), &Gapped).unwrap();
    let state = envs.get(PassEnv::Main);
    assert_eq!(unsupported(state), ["tree.gapped_tags"]);
    let energy_shield = r##"[{"#2":{"type":"Condition","var":"X"},"flags":0,"keywordFlags":0,"name":"EnergyShield","source":"Tree:44871","type":"BASE","value":10}]"##;
    assert_eq!(
        player_mods(state, "EnergyShield").as_deref(),
        Some(energy_shield)
    );
}

#[test]
fn tree_reports_cluster_nodes_and_node_effects_once() {
    let build = Xml {
        spec: r#"classInternalId="10" ascendancyInternalId="Monk1" nodes="70000,36643,1739,34081,19370,57449,17356,70001""#,
        ..Xml::default()
    }
    .build();
    let envs = set_up(&build);
    let state = envs.get(PassEnv::Main);
    assert_eq!(unsupported(state), ["tree.cluster_nodes"]);
}

#[test]
fn tree_with_every_node_allocated_runs_out_of_iterations_while_resolving() {
    let ids: Vec<String> = DATA
        .nodes()
        .iter()
        .map(|node| node.id.get().to_string())
        .collect();
    let build = witch(&ids.join(","), "");
    let count = u64::try_from(ids.len()).unwrap();
    let limits = BudgetLimits::default().with(Counter::Iterations, 3 * count);
    let err = run(&build, limits).unwrap_err();
    assert!(
        matches!(&err, CalcError::BudgetExceeded(exceeded)
            if exceeded.counter == Counter::Iterations && exceeded.stage == "request"),
        "{err:?}"
    );
}

#[test]
fn tree_prunes_saved_nodes_no_allocated_path_connects_and_reports_them() {
    let build = Xml {
        spec: &format!(r#"{WITCH} nodes="38646,44871,30346""#),
        spec_children: r#"<WeaponSet1 nodes="44871"/><WeaponSet2 nodes="30346"/>"#,
        ..Xml::default()
    }
    .build();
    let envs = set_up(&build);
    let state = envs.get(PassEnv::Main);
    let pruned: Vec<_> = state
        .diagnostics()
        .iter()
        .filter_map(|diagnostic| match &diagnostic.kind {
            DiagnosticKind::PrunedNodes { nodes } => Some(nodes.to_vec()),
            _ => None,
        })
        .collect();
    assert_eq!(pruned, [vec![30346, 38646]]);
    assert_eq!(player_mods(state, "Armour"), None);
    let energy_shield = player_mods(state, "EnergyShield").unwrap();
    assert!(energy_shield.contains("Tree:44871"), "{energy_shield}");
    assert!(!energy_shield.contains("Tree:30346"), "{energy_shield}");
}

#[test]
fn setup_pushes_into_the_open_pass_of_a_callers_schedule() {
    let build = witch("", "");
    let mut budget = RequestBudget::default();
    let setup = resolve(&build, &DATA, &mut budget).unwrap();
    let env = CalcEnv::new(&build, &DATA, &setup).unwrap();
    let stages = SetupStages::new(&build, &DATA, &setup, &env, DATA.oracle());
    let mut schedule = Schedule::new();
    let outside = stages.push(&mut schedule, &mut budget);
    assert!(
        matches!(
            outside,
            Err(CalcError::Schedule {
                problem: ScheduleProblem::RunOutsidePass
            })
        ),
        "{outside:?}"
    );
    schedule
        .begin_pass(PassKind::Main, PassEnv::Main, &mut budget)
        .unwrap();
    stages.push(&mut schedule, &mut budget).unwrap();
    let after = CheckpointId::new("AfterSetup");
    let player = Scope::actor(ActorRef::Player);
    schedule.checkpoint(after, player, &mut budget).unwrap();
    schedule.end_pass(&mut budget).unwrap();
    let instances: Vec<_> = schedule.checkpoints().map(ToString::to_string).collect();
    let want = [
        "SetupModDb|player|-|-|main|1",
        "SetupModDb|enemy|-|-|main|1",
        "AfterSetup|player|-|-|main|1",
    ];
    assert_eq!(instances, want);
    let alone = stages.schedule(&mut budget).unwrap();
    let invocations = |schedule: &Schedule<'_>| schedule.invocations().count();
    assert_eq!(invocations(&alone), invocations(&schedule));
}

fn party(lists: &[(&str, &str)]) -> Build {
    let lists: String = lists
        .iter()
        .map(|(name, text)| format!(r#"<ImportedBuffs name="{name}">{text}</ImportedBuffs>"#))
        .collect();
    witch("", &format!("<Party>{lists}</Party>"))
}

#[test]
fn setup_adds_the_party_enemy_list_to_the_enemy_after_the_config() {
    let build = party(&[
        ("EnemyMods", "Exposure\n-10|Skill:X|FireResist|BASE|-|-|-"),
        ("EnemyConditions", "Condition:Intimidated"),
    ]);
    let envs = set_up(&build);
    let state = envs.get(PassEnv::Main);
    assert_eq!(unsupported(state), Vec::<&str>::new());
    let enemy = |name| actor_mods(state, ActorRef::Enemy, name);
    assert_eq!(
        enemy("Condition:Party:Intimidated").as_deref(),
        Some(
            r#"[{"flags":0,"keywordFlags":0,"name":"Condition:Party:Intimidated","source":"Party","type":"FLAG","value":true}]"#
        )
    );
    let fire = enemy("FireResist").unwrap();
    let party_mod = r#"{"flags":0,"keywordFlags":0,"name":"FireResist","source":"PartySkill:X","type":"BASE","value":-10}]"#;
    assert!(fire.ends_with(party_mod), "{fire}");
    assert!(fire.len() > party_mod.len() + 1, "{fire}");
}

#[test]
fn setup_reports_a_party_list_pob_fails_to_load_and_adds_none_of_it() {
    let lists = [
        ("EnemyMods", "-10|Skill:X|FireResist|BASE|-|-|-"),
        ("PartyMemberStats", "Rate|percent=x"),
    ];
    for list in lists {
        let build = party(&[("EnemyConditions", "Condition:Intimidated"), list]);
        let envs = set_up(&build);
        let state = envs.get(PassEnv::Main);
        assert_eq!(unsupported(state), ["party.unreadable"], "{list:?}");
        let held = actor_mods(state, ActorRef::Enemy, "Condition:Party:Intimidated");
        assert_eq!(held, None, "{list:?}");
    }
}

#[test]
fn setup_reads_every_party_list_without_reporting_it() {
    let build = party(&[
        (
            "PartyMemberStats",
            "PartyMemberFortifyEqualToYours\nFortificationStacks=7",
        ),
        ("Aura", "Wrath\n100\n1|S|Life|BASE|-|-|-"),
        ("Curse", "1\nDespair\n100\nfalse\n1|S|Life|BASE|-|-|-"),
        ("Warcry Skills", "Cry\n100\n1|S|Life|BASE|-|-|-"),
        ("Link Skills", "Link\n100\n1|S|Life|BASE|-|-|-"),
    ]);
    let envs = set_up(&build);
    let state = envs.get(PassEnv::Main);
    assert_eq!(unsupported(state), Vec::<&str>::new());
}

#[test]
fn setup_reports_a_party_enemy_mod_the_model_cannot_hold_and_adds_the_rest() {
    let build = party(&[(
        "EnemyMods",
        "N\n1|s|Life|NOPE\n1|s|Life|BASE|-|-|type=SkillType/skillType=3\n2|s|EnemyTest|BASE",
    )]);
    let envs = set_up(&build);
    let state = envs.get(PassEnv::Main);
    assert_eq!(unsupported(state), ["party.mod_text"]);
    assert_eq!(actor_mods(state, ActorRef::Enemy, "Life"), None);
    assert!(actor_mods(state, ActorRef::Enemy, "EnemyTest").is_some());
}
