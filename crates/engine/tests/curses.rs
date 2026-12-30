//! The debuffs and curses of `perform.buffs`, run after setup on Witch builds with curse, mark
//! and debuff gems, custom mod lines, and enemy mods added before the stage.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use tc_build::{Build, Party, PartyImport, PartyList};
use tc_core::canon::{CanonKey, CanonValue};
use tc_core::model::{Modifier, VarId};
use tc_core::{ModSource, ParseResult, RequestBudget};
use tc_engine::offence::BuffMode;
use tc_engine::perform::Buffs;
use tc_engine::setup::{SetupStages, new_state, resolve};
use tc_engine::{
    ActorRef, CalcEnv, CalcError, DiagnosticKind, Envs, InvocationId, OutFamily, PassEnv, PassKind,
    Progress, Schedule, Scope, Stage, StageCtx, StageId, State,
};

use common::stage::{modifier, number};
use common::{DATA, WITCH, Xml};

const DESPAIR: &str = r#"<Gem skillId="DespairPlayer" level="1" quality="0"/>"#;
const ENFEEBLE: &str = r#"<Gem skillId="EnfeeblePlayer" level="1" quality="0"/>"#;
const SNIPERS_MARK: &str = r#"<Gem skillId="SnipersMarkPlayer" level="1" quality="0"/>"#;
const CONTAGION: &str = r#"<Gem skillId="ContagionPlayer" level="1" quality="0"/>"#;
const FIREBALL: &str = r#"<Gem skillId="FireballPlayer" level="1" quality="0"/>"#;
const PURITY_OF_FIRE: &str = r#"<Gem skillId="PurityOfFirePlayer" level="1" quality="0"/>"#;

struct Json;

impl ModSource for Json {
    fn parse(
        &self,
        line: &str,
        _: &mut RequestBudget,
    ) -> Result<Option<ParseResult>, tc_core::Error> {
        let modifier = Modifier::try_from(&tc_core::canon::decode(line.as_bytes()).unwrap())?;
        Ok(Some(ParseResult {
            mods: Some(vec![modifier]),
            extra: None,
        }))
    }
}

struct EnemyMods(Vec<Modifier>);

impl Stage for EnemyMods {
    fn id(&self) -> StageId {
        StageId::new("test.enemy_mods")
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, _: &InvocationId) -> Result<(), CalcError> {
        for modifier in &self.0 {
            ctx.add_mod(ActorRef::Enemy, modifier.clone())?;
        }
        Ok(())
    }
}

fn line(name: &str, kind: &str, value: &str) -> String {
    format!(r#"{{"flags":0,"keywordFlags":0,"name":"{name}","type":"{kind}","value":{value}}}"#)
}

fn effect(value: u8, fields: &str) -> String {
    effect_mod("EffectTest", "BASE", value, fields)
}

fn effect_mod(name: &str, kind: &str, value: u8, fields: &str) -> String {
    format!(
        r##"{{"flags":0,"keywordFlags":0,"name":"ExtraSkillMod","type":"LIST","value":{{"mod":{{"#1":{{{fields},"type":"GlobalEffect"}},"flags":0,"keywordFlags":0,"name":"{name}","type":"{kind}","value":{value}}}}}}}"##
    )
}

fn witch(gems: &[&str], lines: &[String]) -> Build {
    let rest = format!(
        r#"<Skills><SkillSet id="1"><Skill>{}</Skill></SkillSet></Skills><Config activeConfigSet="1"><ConfigSet id="1"><CustomModifierBlock enabled="true" title="T">{}</CustomModifierBlock></ConfigSet></Config>"#,
        gems.concat(),
        lines.join("\n")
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

fn run(build: &Build, mode: BuffMode, enemy: Vec<Modifier>) -> Envs {
    let budget = &mut RequestBudget::default();
    let setup = resolve(build, &DATA, budget).unwrap();
    let env = CalcEnv::new(build, &DATA, &setup).unwrap();
    let stages = SetupStages::new(build, &DATA, &setup, &env, &Json);
    let buffs = Buffs::new(&DATA, mode);
    let enemy = EnemyMods(enemy);
    let mut envs = Envs::new(new_state(&DATA, budget).unwrap());
    let mut schedule = Schedule::new();
    let mut progress = Progress::new();
    schedule
        .begin_pass(PassKind::Main, PassEnv::Main, budget)
        .unwrap();
    stages.push(&mut schedule, budget).unwrap();
    schedule
        .run_pending(&mut progress, &mut envs, budget)
        .unwrap();
    let state = envs.get(PassEnv::Main);
    let main = state.main_skill(ActorRef::Player).unwrap().unwrap().clone();
    let scope = Scope::in_perform(ActorRef::Player, main);
    schedule.invoke(&enemy, scope.clone(), budget).unwrap();
    schedule.invoke(&buffs, scope, budget).unwrap();
    schedule.end_pass(budget).unwrap();
    schedule
        .run_pending(&mut progress, &mut envs, budget)
        .unwrap();
    envs
}

fn main_state(gems: &[&str], lines: &[String], mode: BuffMode, enemy: Vec<Modifier>) -> Envs {
    run(&witch(gems, lines), mode, enemy)
}

fn values(state: &State, actor: ActorRef, name: &str) -> Vec<CanonValue> {
    let snapshot = state.mods_snapshot(actor).unwrap();
    let key = |k: &str| CanonKey::Str(k.into());
    let CanonValue::Object(top) = snapshot else {
        panic!("{snapshot:?}")
    };
    let CanonValue::Array(layers) = &top[&key("layers")] else {
        panic!()
    };
    let CanonValue::Object(layer) = &layers[0] else {
        panic!()
    };
    let Some(CanonValue::Object(mods)) = layer.get(&key("mods")) else {
        return Vec::new();
    };
    let Some(CanonValue::Array(list)) = mods.get(&key(name)) else {
        return Vec::new();
    };
    list.iter()
        .map(|m| match m {
            CanonValue::Object(fields) => fields[&key("value")].clone(),
            other => panic!("{other:?}"),
        })
        .collect()
}

fn numbers(values: &[f64]) -> Vec<CanonValue> {
    values.iter().map(|&x| CanonValue::Number(x)).collect()
}

fn condition(state: &State, actor: ActorRef, name: &str) -> bool {
    state.condition(actor, &VarId::from_pob(name)).unwrap()
}

fn curses_on_enemy(state: &State) -> f64 {
    let var = VarId::from_pob("CurseOnEnemy");
    state.multiplier(ActorRef::Player, &var).unwrap()
}

fn unsupported(state: &State) -> Vec<&'static str> {
    (state.diagnostics().iter())
        .filter(|d| d.invocation.stage.name() == "perform.buffs")
        .map(|d| match d.kind {
            DiagnosticKind::Unsupported { mechanic } => mechanic,
            ref other => panic!("{other:?}"),
        })
        .collect()
}

const ENEMY: ActorRef = ActorRef::Enemy;
const PLAYER: ActorRef = ActorRef::Player;

#[test]
fn curses_despair_scaled_by_curse_effect_and_the_bosss_curse_effect_on_self() {
    let lines = [line("CurseEffect", "INC", "50")];
    let envs = main_state(
        &[DESPAIR, FIREBALL],
        &lines,
        BuffMode::Effective,
        Vec::new(),
    );
    let state = envs.get(PassEnv::Main);
    assert_eq!(values(state, ENEMY, "ChaosResist"), numbers(&[0.0, -26.0]));
    assert!(condition(state, ENEMY, "Cursed"));
    assert!(!condition(state, ENEMY, "Marked"));
    assert!(condition(state, PLAYER, "SelfCastDespair"));
    assert_eq!(curses_on_enemy(state), 1.0);
    assert_eq!(unsupported(state), Vec::<&str>::new());
}

#[test]
fn curses_enemy_more_curse_effect_on_self_spares_a_mark() {
    let enemy = vec![
        number("CurseEffectOnSelf", "INC", 100.0),
        number("CurseEffectOnSelf", "MORE", -50.0),
    ];
    let envs = main_state(
        &[DESPAIR, SNIPERS_MARK, FIREBALL],
        &[],
        BuffMode::Effective,
        enemy,
    );
    let state = envs.get(PassEnv::Main);
    assert_eq!(values(state, ENEMY, "ChaosResist"), numbers(&[0.0, -18.0]));
    assert_eq!(values(state, ENEMY, "SelfCritMultiplier"), numbers(&[40.0]));
    assert!(condition(state, ENEMY, "Marked"));
    assert_eq!(curses_on_enemy(state), 1.0);
}

#[test]
fn curses_outside_effective_mode_apply_only_marks() {
    let envs = main_state(
        &[DESPAIR, SNIPERS_MARK, FIREBALL],
        &[],
        BuffMode::Unbuffed,
        Vec::new(),
    );
    let state = envs.get(PassEnv::Main);
    assert_eq!(values(state, ENEMY, "ChaosResist"), numbers(&[0.0]));
    assert_eq!(values(state, ENEMY, "SelfCritMultiplier"), numbers(&[20.0]));
    assert!(condition(state, ENEMY, "Cursed"));
    assert!(condition(state, PLAYER, "SelfCastDespair"));
    assert_eq!(curses_on_enemy(state), 0.0);
}

#[test]
fn curses_hexproof_enemy_takes_no_curse_unless_curses_ignore_it() {
    let hexproof = || vec![modifier("Hexproof", "FLAG", "true", "")];
    let gems = [DESPAIR, FIREBALL];
    let envs = main_state(&gems, &[], BuffMode::Effective, hexproof());
    let state = envs.get(PassEnv::Main);
    assert_eq!(values(state, ENEMY, "ChaosResist"), numbers(&[0.0]));
    assert!(!condition(state, ENEMY, "Cursed"));
    let lines = [line("CursesIgnoreHexproof", "FLAG", "true")];
    let envs = main_state(&gems, &lines, BuffMode::Effective, hexproof());
    let state = envs.get(PassEnv::Main);
    assert_eq!(values(state, ENEMY, "ChaosResist"), numbers(&[0.0, -18.0]));
}

#[test]
fn curses_over_the_limit_need_curse_priority_and_a_higher_limit_takes_both() {
    let gems = [DESPAIR, ENFEEBLE, FIREBALL];
    let envs = main_state(&gems, &[], BuffMode::Effective, Vec::new());
    let state = envs.get(PassEnv::Main);
    assert_eq!(unsupported(state), ["perform.curse_priority"]);
    assert_eq!(curses_on_enemy(state), 1.0);
    let lines = [line("EnemyCurseLimit", "BASE", "1")];
    let envs = main_state(&gems, &lines, BuffMode::Effective, Vec::new());
    let state = envs.get(PassEnv::Main);
    assert_eq!(unsupported(state), Vec::<&str>::new());
    assert_eq!(curses_on_enemy(state), 2.0);
    assert_eq!(values(state, ENEMY, "ChaosResist"), numbers(&[0.0, -18.0]));
}

#[test]
fn curses_curse_buff_goes_to_the_player_rounded_to_nearest_by_curse_then_buff_effect() {
    let lines = [
        effect(10, r#""effectType":"CurseBuff","effectName":"Test Curse""#),
        line("CurseEffect", "INC", "50"),
        line("BuffEffectOnSelf", "INC", "50"),
    ];
    let envs = main_state(&[FIREBALL], &lines, BuffMode::Effective, Vec::new());
    let state = envs.get(PassEnv::Main);
    assert_eq!(values(state, PLAYER, "EffectTest"), numbers(&[12.0]));
    assert_eq!(values(state, ENEMY, "EffectTest"), Vec::new());
    assert!(condition(state, ENEMY, "Cursed"));
    assert_eq!(curses_on_enemy(state), 1.0);
}

#[test]
fn curses_extra_curse_and_power_charge_limit_are_unsupported() {
    let extra = line(
        "ExtraCurse",
        "LIST",
        r#"{"skillId":"DespairPlayer","level":1}"#,
    );
    let envs = main_state(&[FIREBALL], &[extra], BuffMode::Effective, Vec::new());
    let state = envs.get(PassEnv::Main);
    assert_eq!(unsupported(state), ["perform.extra_curses"]);
    let power = line("CurseLimitIsMaximumPowerCharges", "FLAG", "true");
    let envs = main_state(
        &[DESPAIR, FIREBALL],
        &[power],
        BuffMode::Effective,
        Vec::new(),
    );
    let state = envs.get(PassEnv::Main);
    assert_eq!(unsupported(state), ["perform.charges_misc_buffs"]);
}

#[test]
fn debuffs_contagion_goes_to_the_enemy_scaled_by_debuff_effect_in_effective_mode() {
    let lines = [line("DebuffEffect", "INC", "150")];
    let envs = main_state(&[CONTAGION], &lines, BuffMode::Effective, Vec::new());
    let state = envs.get(PassEnv::Main);
    assert_eq!(
        values(state, ENEMY, "Multiplier:ChaosDebuff"),
        numbers(&[2.0])
    );
    assert!(condition(state, ENEMY, "AffectedByContagion"));
    assert!(condition(state, PLAYER, "AffectedByContagion"));
    assert!(!condition(state, ENEMY, "Cursed"));
    assert_eq!(unsupported(state), Vec::<&str>::new());
    let envs = main_state(&[CONTAGION], &lines, BuffMode::Combat, Vec::new());
    let state = envs.get(PassEnv::Main);
    assert_eq!(values(state, ENEMY, "Multiplier:ChaosDebuff"), Vec::new());
}

#[test]
fn debuffs_stack_count_caps_at_its_limit_and_adds_the_stack_multiplier() {
    let lines = [
        effect(
            10,
            r#""effectType":"Debuff","effectName":"Test Debuff","effectStackVar":"TestStacks","effectStackLimit":2"#,
        ),
        line("Multiplier:TestStacks", "BASE", "3"),
    ];
    let envs = main_state(&[FIREBALL], &lines, BuffMode::Effective, Vec::new());
    let state = envs.get(PassEnv::Main);
    assert_eq!(values(state, ENEMY, "EffectTest"), numbers(&[20.0]));
    assert_eq!(
        values(state, ENEMY, "Multiplier:Test DebuffStack"),
        numbers(&[2.0])
    );
}

#[test]
fn debuffs_aura_without_aura_debuff_adds_its_extra_debuff_mods_unscaled() {
    let extra = line(
        "ExtraAuraDebuffEffect",
        "LIST",
        r#"{"mod":{"flags":0,"keywordFlags":0,"name":"EffectTest","type":"BASE","value":10}}"#,
    );
    let lines = [extra, line("AuraEffect", "INC", "100")];
    let envs = main_state(&[PURITY_OF_FIRE], &lines, BuffMode::Effective, Vec::new());
    let state = envs.get(PassEnv::Main);
    assert_eq!(values(state, ENEMY, "EffectTest"), numbers(&[10.0]));
    assert_eq!(unsupported(state), Vec::<&str>::new());
}

#[test]
fn debuffs_debuff_is_truncated_after_its_own_magnitude_and_the_skills_magnitude() {
    let lines = [
        effect_mod(
            "DamageTaken",
            "MORE",
            10,
            r#""effectType":"Debuff","effectName":"Parry Debuff""#,
        ),
        line("ParryDebuffMagnitude", "INC", "50"),
        line("Magnitude", "INC", "50"),
    ];
    let envs = main_state(&[FIREBALL], &lines, BuffMode::Effective, Vec::new());
    let state = envs.get(PassEnv::Main);
    let taken = values(state, ENEMY, "DamageTaken");
    assert_eq!(taken.last(), Some(&CanonValue::Number(22.0)), "{taken:?}");
    assert!(condition(state, ENEMY, "AffectedByParryDebuff"));
    assert_eq!(unsupported(state), Vec::<&str>::new());
}

#[test]
fn debuffs_aura_debuff_is_scaled_by_aura_buff_and_debuff_effect_unless_auras_only_affect_you() {
    let lines = |only_you: bool| {
        let mut lines = vec![
            effect(
                10,
                r#""effectType":"AuraDebuff","effectName":"Test Aura Debuff""#,
            ),
            line("AuraEffect", "INC", "20"),
            line("BuffEffect", "INC", "10"),
            line("DebuffEffect", "INC", "20"),
            line("DebuffEffect", "MORE", "50"),
            line("Magnitude", "INC", "50"),
        ];
        if only_you {
            lines.push(line("SelfAurasOnlyAffectYou", "FLAG", "true"));
        }
        lines
    };
    for (only_you, want) in [(false, 33.0), (true, 0.0)] {
        let envs = main_state(
            &[FIREBALL],
            &lines(only_you),
            BuffMode::Effective,
            Vec::new(),
        );
        let state = envs.get(PassEnv::Main);
        assert_eq!(
            values(state, ENEMY, "EffectTest"),
            numbers(&[want]),
            "{only_you}"
        );
        assert!(condition(state, ENEMY, "AffectedByTestAuraDebuff"));
    }
}

fn with_party_curses(mut build: Build, text: &str) -> Build {
    build.party = Party {
        imports: vec![PartyImport {
            list: PartyList::Curses,
            text: text.to_owned(),
        }],
    };
    build
}

const ALLY_CURSE: &str = "type=GlobalEffect/effectType=Curse";

#[test]
fn curses_an_allys_curse_and_mark_take_the_free_slots_scaled_by_their_effect() {
    let text = format!(
        "--- Curse Limit ---\n1\nTemporal Chains\n150\nfalse\n7|Skill:X|ChaosResist|BASE|-|-|{ALLY_CURSE}\n---\nA Mark\n100\ntrue\n3|S|SelfCritMultiplier|BASE|-|-|{ALLY_CURSE}"
    );
    let build = with_party_curses(witch(&[FIREBALL], &[]), &text);
    let enemy = vec![
        number("CurseEffectOnSelf", "INC", 100.0),
        number("CurseEffectOnSelf", "MORE", -50.0),
    ];
    let envs = run(&build, BuffMode::Effective, enemy);
    let state = envs.get(PassEnv::Main);
    assert_eq!(values(state, ENEMY, "ChaosResist"), numbers(&[0.0, 3.0]));
    assert_eq!(values(state, ENEMY, "SelfCritMultiplier"), numbers(&[3.0]));
    assert!(condition(state, ENEMY, "Cursed"));
    assert!(condition(state, ENEMY, "Marked"));
    assert_eq!(curses_on_enemy(state), 1.0);
    assert_eq!(unsupported(state), Vec::<&str>::new());
}

#[test]
fn curses_an_allys_curse_named_as_the_players_is_left_out() {
    let text = format!("1\nDespair\n200\nfalse\n-50|S|ChaosResist|BASE|-|-|{ALLY_CURSE}");
    let build = with_party_curses(witch(&[DESPAIR, FIREBALL], &[]), &text);
    let envs = run(&build, BuffMode::Effective, Vec::new());
    let state = envs.get(PassEnv::Main);
    assert_eq!(values(state, ENEMY, "ChaosResist"), numbers(&[0.0, -18.0]));
    assert_eq!(unsupported(state), Vec::<&str>::new());
}

#[test]
fn curses_allys_curses_over_the_free_slots_report_the_party_order() {
    let text = format!(
        "1\nA\n100\nfalse\n-5|S|ChaosResist|BASE|-|-|{ALLY_CURSE}\n---\nB\n100\nfalse\n-7|S|ChaosResist|BASE|-|-|{ALLY_CURSE}"
    );
    let build = with_party_curses(witch(&[FIREBALL], &[]), &text);
    let envs = run(&build, BuffMode::Effective, Vec::new());
    let state = envs.get(PassEnv::Main);
    assert_eq!(values(state, ENEMY, "ChaosResist"), numbers(&[0.0, -3.0]));
    assert_eq!(unsupported(state), ["party.order"]);
}
