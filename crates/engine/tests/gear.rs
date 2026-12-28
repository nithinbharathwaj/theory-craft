//! The gear stages' own behaviour: the slots PoB leaves items out of, the reports, and the
//! bonus copies at an effect the goldens do not vary. The goldens check every item mod byte for
//! byte (`tc-crosscheck`'s `setup_mods` test).

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use tc_build::Build;
use tc_core::canon::{self, CanonKey, CanonValue};
use tc_core::model::{Modifier, VarId};
use tc_core::{ModSource, ParseResult, RequestBudget};
use tc_engine::setup::{SetupStages, new_state, resolve};
use tc_engine::{ActorRef, DiagnosticKind, Envs, LineOrigin, LineProblem, PassEnv, State};

use common::{DATA, WITCH, Xml};

/// Answers `+<n> to maximum Life` with a `Life` mod of `n`, and the amulet bonus line.
struct Lines;

impl ModSource for Lines {
    fn parse(
        &self,
        line: &str,
        _: &mut RequestBudget,
    ) -> Result<Option<ParseResult>, tc_core::Error> {
        let json = if let Some(n) = line
            .strip_prefix('+')
            .and_then(|rest| rest.strip_suffix(" to maximum Life"))
            .filter(|n| n.parse::<u32>().is_ok())
        {
            format!(r#"{{"flags":0,"keywordFlags":0,"name":"Life","type":"BASE","value":{n}}}"#)
        } else if line == "50% increased amulet bonuses" {
            r#"{"flags":0,"keywordFlags":0,"name":"EffectOfBonusesFromAmulet","type":"INC","value":50}"#.into()
        } else {
            return Ok(None);
        };
        let modifier = Modifier::try_from(&canon::decode(json.as_bytes()).unwrap()).unwrap();
        Ok(Some(ParseResult {
            mods: Some(vec![modifier]),
            extra: None,
        }))
    }
}

/// A witch whose items are `items`, each `(id, text)`, equipped as `slots`, each
/// `(slot, id)`, with `extra` added inside the `Items` element and `rest` after it.
fn build(items: &[(u32, &str)], slots: &[(&str, u32)], extra: &str, rest: &str) -> Build {
    let items: String = items
        .iter()
        .map(|(id, text)| format!(r#"<Item id="{id}">{text}</Item>"#))
        .collect();
    let slots: String = slots
        .iter()
        .map(|(name, id)| format!(r#"<Slot name="{name}" itemId="{id}"/>"#))
        .collect();
    let rest = format!(
        r#"<Items activeItemSet="1">{items}{extra}<ItemSet id="1">{slots}</ItemSet></Items>{rest}"#
    );
    Xml {
        spec: &format!(r#"{WITCH} nodes="""#),
        rest: &rest,
        ..Xml::default()
    }
    .build()
}

fn set_up(build: &Build) -> Envs {
    let mut budget = RequestBudget::default();
    let setup = resolve(build, &DATA, &mut budget).unwrap();
    let stages = SetupStages::new(build, &DATA, &setup, &Lines);
    let schedule = stages.schedule(&mut budget).unwrap();
    let mut envs = Envs::new(new_state(&DATA, &mut budget).unwrap());
    schedule.run(&mut envs, &mut budget).unwrap();
    envs
}

/// The player's mods named `name` whose source starts with `Item` or `Many`, in canon.
fn item_mods(state: &State, name: &str) -> Vec<String> {
    let snapshot = state.mods_snapshot(ActorRef::Player).unwrap();
    let field = |value: &CanonValue, key: &str| match value {
        CanonValue::Object(fields) => fields.get(&CanonKey::Str(key.into())).cloned(),
        _ => None,
    };
    let Some(CanonValue::Array(layers)) = field(&snapshot, "layers") else {
        panic!("{snapshot:?}");
    };
    let Some(CanonValue::Array(mods)) = field(&field(&layers[0], "mods").unwrap(), name) else {
        return Vec::new();
    };
    mods.iter()
        .filter(|m| {
            matches!(field(m, "source"), Some(CanonValue::Str(s)) if s.starts_with("Item") || s.starts_with("Many"))
        })
        .map(canon::encode)
        .collect()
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

fn rare(name: &str, base: &str, lines: &str) -> String {
    format!("Rarity: RARE\n{name}\n{base}\nImplicits: 0\n{lines}")
}

fn life(source: &str, slot: &str, value: u32) -> String {
    format!(
        r#"{{"flags":0,"keywordFlags":0,"name":"Life","source":"{source}","sourceSlot":"{slot}","type":"BASE","value":{value}}}"#
    )
}

#[test]
fn items_add_charm_slots_before_their_mods_and_set_rarity_conditions_per_slot() {
    let ring = rare("Blood Loop", "Ruby Ring", "+10 to maximum Life");
    let belt = rare("Grip Clasp", "Rawhide Belt", "+20 to maximum Life");
    let build = build(
        &[(1, &ring), (2, &belt)],
        &[("Ring 1", 1), ("Belt", 2)],
        "",
        "",
    );
    let envs = set_up(&build);
    let state = envs.get(PassEnv::Main);
    assert_eq!(
        item_mods(state, "Life"),
        [
            life("Item:1:Blood Loop, Ruby Ring", "Ring 1", 10),
            life("Item:2:Grip Clasp, Rawhide Belt", "Belt", 20),
        ]
    );
    assert_eq!(
        item_mods(state, "CharmLimit"),
        [
            r#"{"flags":0,"keywordFlags":0,"name":"CharmLimit","source":"Item:2:Grip Clasp, Rawhide Belt","type":"BASE","value":0}"#
        ]
    );
    for (condition, held) in [
        ("RareItemInRing 1", true),
        ("RareItemInBelt", true),
        ("MagicItemInBelt", false),
    ] {
        let var = VarId::from_pob(condition);
        assert_eq!(
            state.condition(ActorRef::Player, &var).unwrap(),
            held,
            "{condition}"
        );
    }
    assert_eq!(state.diagnostics().len(), 1);
    assert_eq!(unsupported(state), ["skills.item_granted"]);
}

#[test]
fn items_in_ring_3_another_weapon_set_or_an_off_hand_the_main_hand_forbids_add_nothing() {
    let line = "+10 to maximum Life";
    let items = [
        (1, rare("A", "Ruby Ring", line)),
        (2, rare("B", "Heavy Bow", line)),
        (3, rare("C", "Withered Wand", line)),
        (4, rare("D", "Leaden Greathammer", line)),
        (5, rare("E", "Splintered Tower Shield", line)),
    ];
    let items: Vec<(u32, &str)> = items
        .iter()
        .map(|(id, text)| (*id, text.as_str()))
        .collect();
    let bow = life("Item:2:B, Heavy Bow", "Weapon 1", 10);
    for (off_hand, swap) in [(3, 4), (5, 4)] {
        let slots = [
            ("Ring 3", 1),
            ("Weapon 1", 2),
            ("Weapon 2", off_hand),
            ("Weapon 1 Swap", swap),
        ];
        let envs = set_up(&build(&items, &slots, "", ""));
        let state = envs.get(PassEnv::Main);
        assert_eq!(
            item_mods(state, "Life"),
            std::slice::from_ref(&bow),
            "off hand {off_hand}"
        );
    }
}

#[test]
fn item_lines_the_source_cannot_answer_are_reported_with_the_slot_alone_and_joined() {
    let ring = rare("A", "Ruby Ring", "unknown line\n+10 to maximum Life");
    let envs = set_up(&build(&[(1, &ring)], &[("Ring 2", 1)], "", ""));
    let state = envs.get(PassEnv::Main);
    let lines: Vec<_> = state
        .diagnostics()
        .iter()
        .map(|diagnostic| diagnostic.kind.clone())
        .filter(|kind| matches!(kind, DiagnosticKind::ModLine { .. }))
        .collect();
    let line = |line: &str| DiagnosticKind::ModLine {
        origin: LineOrigin::Item { slot: "Ring 2" },
        line: line.into(),
        problem: LineProblem::NotInSource,
    };
    assert_eq!(
        lines,
        [
            line("unknown line"),
            line("unknown line +10 to maximum Life")
        ]
    );
    assert_eq!(
        item_mods(state, "Life"),
        [life("Item:1:A, Ruby Ring", "Ring 2", 10)]
    );
}

#[test]
fn the_amulet_adds_a_copy_of_its_mods_at_its_bonus_effect() {
    let amulet = rare("Soul Torc", "Jade Amulet", "+10 to maximum Life");
    let config = concat!(
        r#"<Config activeConfigSet="1"><ConfigSet id="1">"#,
        r#"<CustomModifierBlock enabled="true" title="A">50% increased amulet bonuses</CustomModifierBlock>"#,
        r#"</ConfigSet></Config>"#,
    );
    let envs = set_up(&build(&[(1, &amulet)], &[("Amulet", 1)], "", config));
    let state = envs.get(PassEnv::Main);
    assert_eq!(
        item_mods(state, "Life"),
        [
            life("Item:1:Soul Torc, Jade Amulet", "Amulet", 10),
            life("Many Sources:^x88FFFF50% Amulet Bonus Effect", "Amulet", 5),
        ]
    );
}

#[test]
fn flasks_socketed_jewels_and_saved_ranges_unlike_the_text_are_reported() {
    let flask = "Rarity: NORMAL\nLesser Life Flask";
    let ring = rare("A", "Ruby Ring", "{range:0.5}+(10-20) to maximum Life");
    let range = r#"<ModRange id="1" range="1"/>"#;
    let items = format!(r#"<Item id="3">{ring}{range}</Item>"#);
    let slots = [("Flask 1", 1), ("Jewel 61834", 2), ("Ring 1", 3)];
    let envs = set_up(&build(&[(1, flask)], &slots, &items, ""));
    let state = envs.get(PassEnv::Main);
    let mut mechanics = unsupported(state);
    mechanics.sort_unstable();
    assert_eq!(
        mechanics,
        [
            "items.flasks",
            "items.jewels",
            "items.mod_range",
            "skills.item_granted"
        ]
    );
}
