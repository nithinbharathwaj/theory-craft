//! `perform.minion_skills`: the main skill's minion and its skills, checked against PoB's
//! committed traces.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use std::fs;
use std::path::Path;

use tc_build::{Build, Limits};
use tc_core::RequestBudget;
use tc_core::canon::{self, CanonKey, CanonValue};
use tc_core::model::{ModFlags, ModValue, Modifier};
use tc_data::{FileName, GameData};
use tc_engine::perform::{DEFAULT_MAIN_SKILL, MinionSkills};
use tc_engine::setup::{SetupStages, new_state, resolve};
use tc_engine::{
    ActiveSkill, ActorRef, DiagnosticKind, Envs, PassEnv, PassKind, Schedule, Scope, SkillId,
    StageId, State,
};

use common::{DATA, WITCH, Xml, data_with_each};

/// The envs after the setup steps of `build` and `performs` runs of `perform.minion_skills`.
fn run(build: &Build, performs: usize) -> Envs {
    run_on(&DATA, build, performs)
}

/// [`run`] on `data`.
fn run_on(data: &GameData, build: &Build, performs: usize) -> Envs {
    let budget = &mut RequestBudget::default();
    let resolved = resolve(build, data, data.oracle(), budget).unwrap();
    let setup = SetupStages::new(build, data, &resolved, data.oracle());
    let stage = MinionSkills::new(data);
    let mut state = new_state(data, budget).unwrap();
    let id = SkillId::new(DEFAULT_MAIN_SKILL).unwrap();
    let main = state.add_skill(ActorRef::Player, id, budget).unwrap();
    let mut schedule = Schedule::new();
    schedule
        .begin_pass(PassKind::Main, PassEnv::Main, budget)
        .unwrap();
    setup.push(&mut schedule, budget).unwrap();
    for _ in 0..performs {
        let scope = Scope::in_perform(ActorRef::Player, main.clone());
        schedule.invoke(&stage, scope, budget).unwrap();
    }
    schedule.end_pass(budget).unwrap();
    let mut envs = Envs::new(state);
    schedule.run(&mut envs, budget).unwrap();
    envs
}

fn golden_dir(id: &str) -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../tests/crosscheck/golden/L4/{id}"))
}

fn fixture(id: &str) -> Build {
    let xml = fs::read(golden_dir(id).join("build.xml")).unwrap();
    Build::from_xml(&xml, &Limits::default(), &mut RequestBudget::default()).unwrap()
}

/// A level-1 Witch whose one group holds `gems`, its first gem the main skill.
fn witch(gems: &str) -> Build {
    let rest = format!(r#"<Skills><SkillSet id="1"><Skill>{gems}</Skill></SkillSet></Skills>"#);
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

fn minion_skill_ids(state: &State) -> Vec<&str> {
    state.minion_skills().iter().map(|s| &*s.id).collect()
}

/// The minion's main skill.
fn main_skill(state: &State) -> &ActiveSkill {
    let main = state.main_skill(ActorRef::Minion).unwrap().unwrap();
    let skills = state.minion_skills();
    skills.iter().find(|skill| skill.mod_list == *main).unwrap()
}

/// The value of the mod `name` of `skill`'s mod list.
fn mod_value(state: &State, skill: &ActiveSkill, name: &str) -> Option<ModValue> {
    let mods = state.skill_mods(&skill.mod_list).unwrap();
    let found = mods.iter().find(|m| m.name.to_pob() == name);
    found.map(|m| m.value.clone())
}

/// The minion's main skill at `offence.entry` in the trace of fixture `id`: its granted effect
/// id and the mods of its skill mod list, which the trace sorts by their canonical encoding.
fn traced_minion_main_skill(id: &str) -> (String, Vec<Modifier>) {
    let trace: serde_json::Value =
        serde_json::from_slice(&fs::read(golden_dir(id).join("trace.json")).unwrap()).unwrap();
    let capture = trace["captures"]
        .as_array()
        .unwrap()
        .iter()
        .find(|capture| capture["point"] == "offence.entry" && capture["actor"] == "minion");
    let refs = &capture.unwrap()["state"]["refs"];
    let skill = refs["/skill/cfg/skillGrantedEffect"].as_str().unwrap();
    let list = refs["/skill/modList"].as_str().unwrap();
    let list = &trace["objects"][list.strip_prefix("object:").unwrap()];
    assert_eq!(list["refs"]["/actor"], "actor:minion");
    let data = list["data"].as_object().unwrap();
    let mut slots: Vec<(usize, &serde_json::Value)> = data
        .iter()
        .filter_map(|(key, value)| Some((key.strip_prefix('#')?.parse().ok()?, value)))
        .collect();
    slots.sort_unstable_by_key(|&(slot, _)| slot);
    let decode = |value| canon::decode(&serde_json::to_vec(value).unwrap()).unwrap();
    let mods = (slots.into_iter())
        .map(|(_, value)| Modifier::try_from(&decode(value)).unwrap())
        .collect();
    (skill.strip_prefix("skill:").unwrap().to_owned(), mods)
}

/// The mods of `skill`'s mod list in the trace's order.
fn canon_sorted(state: &State, skill: &ActiveSkill) -> Vec<Modifier> {
    let mut mods = state.skill_mods(&skill.mod_list).unwrap().to_vec();
    mods.sort_by_cached_key(|m| canon::encode(&CanonValue::from(m)));
    mods
}

#[test]
fn minion_skills_main_skill_mod_list_on_the_zombie_fixture_matches_pob() {
    let id = "pass-minion-enemy-witch-l50";
    let envs = run(&fixture(id), 1);
    let state = envs.get(PassEnv::Main);
    let (skill, traced) = traced_minion_main_skill(id);
    let main = main_skill(state);
    assert_eq!(*main.id, *skill);
    assert_eq!(minion_skill_ids(state), [&*skill]);
    assert_eq!(canon_sorted(state, main), traced);
    let flags = ["haveMinion", "minion", "minionSkill"];
    assert!(
        flags.iter().all(|f| main.flags.contains(f)),
        "{:?}",
        main.flags
    );
    assert_eq!(main.disabled, None);
}

#[test]
fn minion_skills_main_skill_mod_list_on_the_supported_arsonist_fixture_matches_pob() {
    let id = "pass-minion-supports-witch-l50";
    let envs = run(&fixture(id), 1);
    let state = envs.get(PassEnv::Main);
    let (skill, traced) = traced_minion_main_skill(id);
    let main = main_skill(state);
    assert_eq!(*main.id, *skill);
    assert_eq!(
        minion_skill_ids(state),
        [
            "FireBombSkeletonMinion",
            "DestructiveLinkSkeletonBombadierMinion",
            "MinionInstability"
        ]
    );
    assert_eq!(canon_sorted(state, main), traced);
}

#[test]
fn minion_skills_take_the_level_the_minion_meets_the_saved_stat_sets_and_main_skill() {
    let lookup = concat!(
        r#"<MinionSkillIndexLookup grantedEffect="SummonSkeletalArsonistsPlayer">"#,
        r#"<MinionSkillIndexMap skillIndex="1" statSetIndex="2"/></MinionSkillIndexLookup>"#,
    );
    let gem = format!(
        r#"<Gem skillId="SummonSkeletalArsonistsPlayer" level="1" quality="0" skillMinionSkill="2">{lookup}</Gem>"#
    );
    let envs = run(&witch(&gem), 1);
    let state = envs.get(PassEnv::Main);
    assert_eq!(
        minion_skill_ids(state),
        [
            "FireBombSkeletonMinion",
            "DestructiveLinkSkeletonBombadierMinion"
        ]
    );
    let [bomb, link] = state.minion_skills() else {
        panic!("{:?}", minion_skill_ids(state));
    };
    let level = |skill| mod_value(state, skill, "GemLevel");
    assert_eq!(level(bomb), Some(ModValue::Number(1.0)));
    assert_eq!(level(link), Some(ModValue::Number(40.0)));
    assert_eq!(*main_skill(state).id, *link.id);
    let gem = gem.replace(lookup, "");
    let envs = run(&witch(&gem), 1);
    let first_set = &envs.get(PassEnv::Main).minion_skills()[0];
    assert_ne!(
        first_set.flags, bomb.flags,
        "stat set 2 has other base flags"
    );
}

#[test]
fn minion_skills_take_the_summoners_supports_and_their_extra_minion_skills() {
    let gems = concat!(
        r#"<Gem skillId="RaiseZombiePlayer" level="1" quality="0"/>"#,
        r#"<Gem skillId="SupportMinionInstabilityPlayer" level="1" quality="0"/>"#,
        r#"<Gem skillId="SupportAddedFireDamagePlayer" level="1" quality="0"/>"#,
    );
    let envs = run(&witch(gems), 1);
    let state = envs.get(PassEnv::Main);
    let ids = minion_skill_ids(state);
    assert_eq!(ids, ["MinionMeleeStep", "MinionInstability"]);
    let main = main_skill(state);
    assert_eq!(*main.supports, [0, 1], "both support the summoner's types");
    let mods = state.skill_mods(&main.mod_list).unwrap();
    let counts = (mods.iter())
        .filter(|m| m.name.to_pob() == "Multiplier:SupportCount")
        .map(|m| &m.value);
    assert_eq!(counts.collect::<Vec<_>>(), [&ModValue::Number(1.0); 2]);
    let gain = mod_value(state, main, "DamageGainAsFire");
    assert_eq!(gain, Some(ModValue::Number(25.0)));
    let extra = mod_value(state, main, "ExtraMinionSkill");
    assert!(
        extra.is_some(),
        "Instability's stats are on the minion skill"
    );
}

/// The `SkillData` value `key` of `skill`'s mod list.
fn skill_data(state: &State, skill: &ActiveSkill, key: &str) -> Option<ModValue> {
    let mods = state.skill_mods(&skill.mod_list).unwrap();
    mods.iter().find_map(|m| match &m.value {
        ModValue::Table(table) if m.name.to_pob() == "SkillData" => {
            let field = |name: &str| table.get(&tc_core::model::TableKey::Str(name.into()));
            (field("key") == Some(&ModValue::Str(key.into()))).then(|| field("value").cloned())?
        }
        _ => None,
    })
}

#[test]
fn minion_skills_scale_damage_by_the_minion_level_as_their_actor_level() {
    let gem = r#"<Gem skillId="SummonSkeletalStormMagesPlayer" level="20" quality="0"/>"#;
    let envs = run(&witch(gem), 1);
    let state = envs.get(PassEnv::Main);
    let minion = state.effects()[0].skill.minion.as_ref().unwrap();
    assert_eq!(minion.level, 40);
    let arc = &state.minion_skills()[0];
    assert_eq!(*arc.id, *"ArcSkeletonMageMinion");
    assert_eq!(
        skill_data(state, arc, "LightningMin"),
        Some(ModValue::Number(21.0))
    );
    assert_eq!(
        skill_data(state, arc, "LightningMax"),
        Some(ModValue::Number(408.0))
    );
}

#[test]
fn minion_skills_report_a_fractional_saved_main_skill_and_set_none() {
    let gem = concat!(
        r#"<Gem skillId="SummonSkeletalArsonistsPlayer" level="1" quality="0" "#,
        r#"skillMinionSkill="1.5"/>"#,
    );
    let envs = run(&witch(gem), 1);
    let state = envs.get(PassEnv::Main);
    assert_eq!(minion_skill_ids(state).len(), 2);
    assert_eq!(state.main_skill(ActorRef::Minion).unwrap(), None);
    let reported: Vec<&str> = (state.diagnostics().iter())
        .filter(|d| d.invocation.stage == StageId::new("perform.minion_skills"))
        .map(|d| match d.kind {
            DiagnosticKind::Unsupported { mechanic } => mechanic,
            ref other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(reported, ["minion.main_skill"]);
}

#[test]
fn minion_skills_make_a_fresh_minion_each_perform() {
    let gem = r#"<Gem skillId="RaiseZombiePlayer" level="1" quality="0"/>"#;
    let envs = run(&witch(gem), 2);
    let state = envs.get(PassEnv::Main);
    let minion_skills: Vec<_> = (state.skills().iter())
        .filter(|skill| skill.actor() == ActorRef::Minion)
        .collect();
    assert_eq!(minion_skills.len(), 2, "one skill per perform");
    let [skill] = state.minion_skills() else {
        panic!("{:?}", minion_skill_ids(state));
    };
    let list = state.skill(&skill.mod_list).unwrap();
    assert_eq!(list.mod_list(), minion_skills[1].mod_list());
}

#[test]
fn minion_skills_attack_unarmed_with_a_weapon_their_skill_cannot_use() {
    let key = |name: &str| CanonKey::Str(name.into());
    let data = data_with_each(FileName::Skills, |skill| {
        let CanonValue::Object(fields) = skill else {
            panic!("{skill:?}");
        };
        if fields.get(&key("id")) != Some(&CanonValue::Str("MinionMeleeStep".into())) {
            return;
        }
        let bow = [(key("Bow"), CanonValue::Bool(true))];
        fields.insert(key("weaponTypes"), CanonValue::Object(bow.into()));
    });
    let gem = r#"<Gem skillId="RaiseZombiePlayer" level="1" quality="0"/>"#;
    let envs = run_on(&data, &witch(gem), 1);
    let state = envs.get(PassEnv::Main);
    let main = main_skill(state);
    assert_eq!(main.disabled, None);
    assert_eq!(main.weapon_flags, [ModFlags::UNARMED, ModFlags::empty()]);
    assert!(main.flags.contains("weapon1Attack"), "{:?}", main.flags);
}
