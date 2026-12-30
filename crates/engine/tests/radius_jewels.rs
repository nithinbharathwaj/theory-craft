//! The tree pass's radius jewels on a real build: which socketed jewels get a radius list entry,
//! the nodes their functions read and the mods they add. The goldens check the values the
//! fixtures reach byte for byte (`tc-crosscheck`'s `setup_mods` test).

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use tc_build::{Build, Limits};
use tc_core::canon::{self, CanonKey, CanonValue};
use tc_core::model::{
    HiddenTags, JewelFunc, JewelFuncKind, JewelFuncStage, KeywordFlags, ModFlags, ModKind, ModName,
    ModValue, Modifier,
};
use tc_core::{ModSource, ParseResult, RequestBudget};
use tc_data::{NodeId, NodeKind, RadiusIndex};
use tc_engine::setup::{SetupStages, new_state, resolve};
use tc_engine::{ActorRef, CalcEnv, DiagnosticKind, Envs, PassEnv, State};

use common::DATA;

const SOCKET: u32 = 15484;
const PER_STRENGTH: &str =
    "1% additional Physical Damage Reduction per 10 Strength on Allocated Passives in Radius";
const PER_UNALLOCATED_STRENGTH: &str =
    "+5% to Critical Strike Multiplier per 10 Strength on Unallocated Passives in Radius";
const CONVERSION: &str = "Strength from Passives in Radius is Transformed to Dexterity";
const SMALL_EFFECT: &str = "25% increased Effect of Small Passive Skills in Radius";
const NOTABLES_NOTHING: &str = "Notable Passive Skills in Radius grant nothing";
const NON_KEYSTONE: &str = "50% increased Effect of non-Keystone Passive Skills in Radius";
const ALSO_PARRY: &str = "Small Passive Skills in Radius also grant 2% increased Parry Damage";
const PARRY: &str = "2% increased parry damage";

/// PoB's answers from the oracle, and the `JewelFunc` mods of the two jewel lines, as the
/// parser gives them.
struct Lines;

impl ModSource for Lines {
    fn parse(
        &self,
        line: &str,
        budget: &mut RequestBudget,
    ) -> Result<Option<ParseResult>, tc_core::Error> {
        if line == PARRY {
            let json = r##"{"#1":{"type":"SkillName","skillName":"Parry","includeTransfigured":true},"flags":0,"keywordFlags":0,"name":"Damage","type":"INC","value":2}"##;
            let parry = Modifier::try_from(&canon::decode(json.as_bytes()).unwrap()).unwrap();
            let (mods, extra) = (Some(vec![parry]), None);
            return Ok(Some(ParseResult { mods, extra }));
        }
        let (kind, site) = match line {
            PER_STRENGTH => (JewelFuncKind::Itself, "Modules/ModParser.lua:7295"),
            PER_UNALLOCATED_STRENGTH => (
                JewelFuncKind::ItselfUnallocated,
                "Modules/ModParser.lua:7295",
            ),
            CONVERSION | NOTABLES_NOTHING => (JewelFuncKind::Other, "Modules/ModParser.lua:7450"),
            ALSO_PARRY => (JewelFuncKind::Other, "Modules/ModParser.lua:7212"),
            SMALL_EFFECT | NON_KEYSTONE => (JewelFuncKind::Other, "Modules/ModParser.lua:7456"),
            _ => return DATA.oracle().parse(line, budget),
        };
        let (stage, entry) = match line {
            SMALL_EFFECT => (
                JewelFuncStage::Called {
                    captures: [Some("25".into()), None, None, None, None],
                },
                "(%d+)%% increased effect of small passive skills in radius$".to_owned(),
            ),
            NON_KEYSTONE => (
                JewelFuncStage::Called {
                    captures: [Some("50".into()), None, None, None, None],
                },
                "(%d+)%% increased effect of non%-keystone passive skills in radius".to_owned(),
            ),
            ALSO_PARRY => (
                JewelFuncStage::Called {
                    captures: [Some("small".into()), Some(PARRY.into()), None, None, None],
                },
                "^(%w+) passive skills in radius also grant (.*)$".to_owned(),
            ),
            _ => (JewelFuncStage::Entry, line.to_lowercase()),
        };
        let value = JewelFunc {
            kind,
            stage,
            entry: entry.into(),
            site: site.into(),
        };
        Ok(Some(ParseResult {
            mods: Some(vec![Modifier {
                name: ModName::from_pob("JewelFunc"),
                kind: ModKind::List,
                value: ModValue::JewelFunc(Box::new(value)),
                flags: ModFlags::empty(),
                keyword_flags: KeywordFlags::empty(),
                source: None,
                tags: Box::default(),
                hidden_tags: HiddenTags::default(),
                source_slot: None,
                parsed_line: None,
            }]),
            extra: None,
        }))
    }
}

/// The golden build `fixture` with its jewel's mod lines replaced by `lines`.
fn build(fixture: &str, lines: &str) -> Build {
    build_edited(fixture, lines, |xml| xml)
}

/// [`build`] with its XML then changed by `edit`.
fn build_edited(fixture: &str, lines: &str, edit: impl Fn(String) -> String) -> Build {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/crosscheck/golden/L4")
        .join(fixture)
        .join("build.xml");
    let xml = fs::read_to_string(path).unwrap();
    let start = xml.find("Implicits: 0\n").unwrap() + "Implicits: 0\n".len();
    let end = xml.find("</Item>").unwrap();
    let xml = edit(format!("{}{lines}\n{}", &xml[..start], &xml[end..]));
    Build::from_xml(
        xml.as_bytes(),
        &Limits::default(),
        &mut RequestBudget::default(),
    )
    .unwrap()
}

fn set_up(build: &Build) -> Envs {
    let mut budget = RequestBudget::default();
    let setup = resolve(build, &DATA, &mut budget).unwrap();
    let env = CalcEnv::new(build, &DATA, &setup).unwrap();
    let stages = SetupStages::new(build, &DATA, &setup, &env, &Lines);
    let schedule = stages.schedule(&mut budget).unwrap();
    let mut envs = Envs::new(new_state(&DATA, &mut budget).unwrap());
    schedule.run(&mut envs, &mut budget).unwrap();
    envs
}

fn field<'v>(value: &'v CanonValue, key: &str) -> Option<&'v CanonValue> {
    match value {
        CanonValue::Object(fields) => fields.get(&CanonKey::Str(key.into())),
        _ => None,
    }
}

/// The player's mods named `name`, each as `(source, value)`, in order.
fn mods(state: &State, name: &str) -> Vec<(String, f64)> {
    let snapshot = state.mods_snapshot(ActorRef::Player).unwrap();
    let Some(CanonValue::Array(layers)) = field(&snapshot, "layers") else {
        panic!("{snapshot:?}");
    };
    let Some(CanonValue::Array(mods)) = field(field(&layers[0], "mods").unwrap(), name) else {
        return Vec::new();
    };
    mods.iter()
        .map(|m| match (field(m, "source"), field(m, "value")) {
            (Some(CanonValue::Str(source)), Some(CanonValue::Number(value))) => {
                (source.clone(), *value)
            }
            other => panic!("{other:?}"),
        })
        .collect()
}

fn unsupported(state: &State) -> Vec<&'static str> {
    (state.diagnostics().iter())
        .filter_map(|diagnostic| match diagnostic.kind {
            DiagnosticKind::Unsupported { mechanic } if mechanic != "skills.item_granted" => {
                Some(mechanic)
            }
            _ => None,
        })
        .collect()
}

/// The player's mods named `name` from the socket, as [`mods`] gives them.
fn jewel_mods(state: &State, name: &str) -> Vec<(String, f64)> {
    let source = format!("Tree:{SOCKET}");
    (mods(state, name).into_iter())
        .filter(|(from, _)| *from == source)
        .collect()
}

/// The player's mods, each as `(name, source, value)` with `value` `None` for a non-number.
fn all_mods(state: &State) -> Vec<(String, String, Option<f64>)> {
    let snapshot = state.mods_snapshot(ActorRef::Player).unwrap();
    let Some(CanonValue::Array(layers)) = field(&snapshot, "layers") else {
        panic!("{snapshot:?}");
    };
    let Some(CanonValue::Object(names)) = field(&layers[0], "mods") else {
        panic!("{snapshot:?}");
    };
    let mut all = Vec::new();
    for (name, mods) in names {
        let (CanonKey::Str(name), CanonValue::Array(mods)) = (name, mods) else {
            continue;
        };
        for m in mods {
            let Some(CanonValue::Str(source)) = field(m, "source") else {
                continue;
            };
            let value = match field(m, "value") {
                Some(CanonValue::Number(value)) => Some(*value),
                _ => None,
            };
            all.push((name.clone(), source.clone(), value));
        }
    }
    all
}

/// The sources of the player's mods.
fn sources(state: &State) -> BTreeSet<String> {
    all_mods(state)
        .into_iter()
        .map(|(_, source, _)| source)
        .collect()
}

/// The ids of the allocated nodes of `kind` in the socket's very large radius.
fn in_radius(state: &State, kind: NodeKind) -> Vec<String> {
    let socket = DATA.node(NodeId::new(SOCKET)).unwrap();
    let nodes = socket.in_radius(RadiusIndex::new(4)).unwrap();
    let sources = sources(state);
    (nodes.iter())
        .filter(|id| {
            DATA.node(**id)
                .is_some_and(|node| node.kind == kind && !node.is_attribute)
        })
        .map(|id| format!("Tree:{}", id.get()))
        .filter(|source| sources.contains(source))
        .collect()
}

/// The Strength the allocated nodes in the socket's very large radius add.
fn strength_in_radius(state: &State) -> f64 {
    let socket = DATA.node(NodeId::new(SOCKET)).unwrap();
    let nodes = socket.in_radius(RadiusIndex::new(4)).unwrap();
    (mods(state, "Str").into_iter())
        .filter(|(source, _)| {
            (source.strip_prefix("Tree:"))
                .and_then(|id| id.parse().ok())
                .is_some_and(|id| nodes.contains(&NodeId::new(id)))
        })
        .map(|(_, value)| value)
        .sum()
}

#[test]
fn a_per_stat_jewel_adds_its_bonus_from_the_allocated_nodes_in_its_radius() {
    let envs = set_up(&build(
        "jewel-rare-warrior-l50",
        &format!("Radius: Very Large\n{PER_STRENGTH}"),
    ));
    let state = envs.get(PassEnv::Main);
    let strength = strength_in_radius(state);
    assert!(strength >= 10.0, "{strength}");
    assert_eq!(
        jewel_mods(state, "PhysicalDamageReduction"),
        [(format!("Tree:{SOCKET}"), (strength / 10.0).floor())]
    );
    assert_eq!(unsupported(state), Vec::<&str>::new());
}

#[test]
fn a_per_unallocated_stat_jewel_reads_the_unallocated_nodes_in_its_radius() {
    let lines = format!("Radius: Medium\n{PER_UNALLOCATED_STRENGTH}");
    let envs = set_up(&build("jewel-rare-warrior-l50", &lines));
    let mods = jewel_mods(envs.get(PassEnv::Main), "CritMultiplier");
    assert!(matches!(mods[..], [(_, value)] if value > 0.0), "{mods:?}");
}

#[test]
fn small_passive_effect_scales_the_small_nodes_in_radius() {
    let plain = set_up(&build("jewel-rare-warrior-l50", "Radius: Very Large"));
    let plain = plain.get(PassEnv::Main);
    let lines = format!("Radius: Very Large\n{SMALL_EFFECT}");
    let envs = set_up(&build("jewel-rare-warrior-l50", &lines));
    let state = envs.get(PassEnv::Main);
    let smalls = in_radius(plain, NodeKind::Normal);
    assert!(smalls.len() >= 2, "{smalls:?}");
    let effects = mods(state, "JewelSmallPassiveSkillEffect");
    assert_eq!(effects.len(), smalls.len(), "{effects:?}");
    assert!(
        effects
            .iter()
            .all(|(_, value)| value.to_bits() == 25.0_f64.to_bits())
    );
    let of_smalls = |state| {
        (all_mods(state).into_iter())
            .filter(|(name, source, _)| {
                smalls.contains(source) && name != "JewelSmallPassiveSkillEffect"
            })
            .collect::<Vec<_>>()
    };
    let scaled: Vec<_> = (of_smalls(plain).into_iter())
        .map(|(name, source, value)| (name, source, value.map(|value| (value * 1.25).floor())))
        .collect();
    let after = of_smalls(state);
    assert!(
        scaled
            .iter()
            .any(|(_, _, value)| value.is_some_and(|value| value > 0.0))
    );
    assert_eq!(after, scaled);
    assert_eq!(unsupported(state), Vec::<&str>::new());
}

#[test]
fn passive_skill_effect_scales_every_node_in_radius_but_keystones() {
    let plain = set_up(&build("jewel-rare-warrior-l50", "Radius: Very Large"));
    let plain = plain.get(PassEnv::Main);
    let lines = format!("Radius: Very Large\n{NON_KEYSTONE}");
    let envs = set_up(&build("jewel-rare-warrior-l50", &lines));
    let state = envs.get(PassEnv::Main);
    let socket = DATA.node(NodeId::new(SOCKET)).unwrap();
    let sources = sources(plain);
    let nodes: Vec<String> = (socket.in_radius(RadiusIndex::new(4)).unwrap().iter())
        .filter(|id| {
            DATA.node(**id)
                .is_some_and(|node| node.kind != NodeKind::Keystone)
        })
        .map(|id| format!("Tree:{}", id.get()))
        .filter(|source| sources.contains(source))
        .collect();
    let of_nodes = |state| {
        (all_mods(state).into_iter())
            .filter(|(name, source, _)| nodes.contains(source) && name != "PassiveSkillEffect")
            .collect::<Vec<_>>()
    };
    let scaled: Vec<_> = (of_nodes(plain).into_iter())
        .map(|(name, source, value)| (name, source, value.map(|value| (value * 1.5).floor())))
        .collect();
    assert!(
        scaled
            .iter()
            .any(|(_, _, value)| value.is_some_and(|value| value > 0.0))
    );
    assert_eq!(of_nodes(state), scaled);
    assert_eq!(mods(state, "PassiveSkillEffect").len(), nodes.len());
    assert_eq!(unsupported(state), Vec::<&str>::new());
}

#[test]
fn notables_granting_nothing_lose_every_mod() {
    let plain = set_up(&build("jewel-rare-warrior-l50", "Radius: Very Large"));
    let notables = in_radius(plain.get(PassEnv::Main), NodeKind::Notable);
    assert!(!notables.is_empty());
    let lines = format!("Radius: Very Large\n{NOTABLES_NOTHING}");
    let envs = set_up(&build("jewel-rare-warrior-l50", &lines));
    let state = envs.get(PassEnv::Main);
    let sources = sources(state);
    assert!(
        notables.iter().all(|notable| !sources.contains(notable)),
        "{notables:?}"
    );
    assert_eq!(unsupported(state), Vec::<&str>::new());
}

#[test]
fn a_per_stat_jewel_leaves_out_the_stats_of_a_node_allocated_for_one_weapon_set() {
    let lines = format!("Radius: Medium\n{PER_STRENGTH}");
    let reduction = |weapon_set: &str| {
        let weapon_set = weapon_set.to_owned();
        let build = build_edited("jewel-rare-warrior-l50", &lines, move |xml| {
            let xml = xml.replace("53405,63470", "53405,63470,17468");
            let xml = xml.replace("38323,53405\"", "38323,53405,17468\"");
            xml.replace("</URL>", &format!("</URL>{weapon_set}"))
        });
        let envs = set_up(&build);
        let state = envs.get(PassEnv::Main);
        assert!(
            mods(state, "Str")
                .iter()
                .any(|(source, _)| source == "Tree:17468")
        );
        assert_eq!(unsupported(state), Vec::<&str>::new());
        jewel_mods(state, "PhysicalDamageReduction")
    };
    let source = format!("Tree:{SOCKET}");
    assert_eq!(reduction(""), [(source.clone(), 1.0)]);
    assert_eq!(reduction(r#"<WeaponSet1 nodes="17468"/>"#), [(source, 0.0)]);
}

#[test]
fn an_inner_line_whose_answer_reads_a_skill_name_grants_nothing_and_is_reported() {
    let envs = set_up(&build(
        "jewel-rare-warrior-l50",
        &format!("Radius: Medium\n{ALSO_PARRY}"),
    ));
    let state = envs.get(PassEnv::Main);
    assert_eq!(jewel_mods(state, "Damage"), []);
    assert_eq!(unsupported(state), ["tree.radius_function"]);
}

#[test]
fn a_jewel_without_a_radius_or_in_an_unallocated_socket_adds_nothing() {
    for (fixture, lines) in [
        ("jewel-rare-warrior-l50", PER_STRENGTH.to_owned()),
        (
            "jewel-unallocated-warrior-l50",
            format!("Radius: Small\n{PER_STRENGTH}"),
        ),
        (
            "jewel-rare-warrior-l50",
            format!("Radius: Variable\n{PER_STRENGTH}\n{PER_UNALLOCATED_STRENGTH}"),
        ),
    ] {
        let envs = set_up(&build(fixture, &lines));
        let state = envs.get(PassEnv::Main);
        for name in ["PhysicalDamageReduction", "CritMultiplier"] {
            assert_eq!(jewel_mods(state, name), [], "{fixture} {lines}");
        }
        assert_eq!(unsupported(state), Vec::<&str>::new(), "{fixture} {lines}");
    }
}

#[test]
fn a_function_the_engine_does_not_bind_is_reported() {
    let envs = set_up(&build(
        "jewel-rare-warrior-l50",
        &format!("Radius: Small\n{CONVERSION}"),
    ));
    assert_eq!(
        unsupported(envs.get(PassEnv::Main)),
        ["tree.radius_function"]
    );
}
