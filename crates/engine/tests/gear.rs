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
use tc_engine::{ActorRef, CalcEnv, DiagnosticKind, Envs, LineOrigin, LineProblem, PassEnv, State};

use common::{DATA, WITCH, Xml};

/// Answers `+<n> to maximum Life`, `+<n>% to <element> Resistance`, `+<n>% to all Elemental
/// Resistances`, `Allocates <name>`, the amulet bonus line and one line of each jewel mod
/// [`JEWEL_LINES`] names.
struct Lines;

impl ModSource for Lines {
    fn parse(
        &self,
        line: &str,
        _: &mut RequestBudget,
    ) -> Result<Option<ParseResult>, tc_core::Error> {
        let base = |name: &str, n: &str| {
            format!(r#"{{"flags":0,"keywordFlags":0,"name":"{name}","type":"BASE","value":{n}}}"#)
        };
        let number = |n: &&str| n.parse::<u32>().is_ok();
        let resist = line
            .strip_prefix('+')
            .and_then(|rest| rest.split_once("% to "))
            .filter(|(n, _)| number(n));
        let json = if let Some(n) = line
            .strip_prefix('+')
            .and_then(|rest| rest.strip_suffix(" to maximum Life"))
            .filter(number)
        {
            base("Life", n)
        } else if let Some((n, "all Elemental Resistances")) = resist {
            base("ElementalResist", n)
        } else if let Some((n, element)) =
            resist.and_then(|(n, rest)| Some((n, rest.strip_suffix(" Resistance")?)))
        {
            base(&format!("{element}Resist"), n)
        } else if let Some(name) = line.strip_prefix("Allocates ") {
            format!(
                r#"{{"flags":0,"keywordFlags":0,"name":"GrantedPassive","type":"LIST","value":"{name}"}}"#
            )
        } else if let Some((_, json)) = JEWEL_LINES.iter().find(|(text, _)| *text == line) {
            (*json).to_owned()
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

/// A line of each jewel mod `initEnv` and the tree read beyond the jewel's mod list, with PoB's
/// answer for it.
const JEWEL_LINES: [(&str, &str); 3] = [
    (
        "Small Passive Skills in Radius also grant +8 to maximum Life",
        r#"{"flags":0,"keywordFlags":0,"name":"JewelFunc","type":"LIST","value":{"type":"Other"}}"#,
    ),
    (
        "Only affects Passives in Medium Ring",
        r#"{"flags":0,"keywordFlags":0,"name":"JewelData","type":"LIST","value":{"key":"radiusIndex","value":9}}"#,
    ),
    (
        "Can Allocate Passive Skills from the Templar's starting point",
        r#"{"flags":0,"keywordFlags":0,"name":"AlternateClassStart","type":"LIST","value":"Templar"}"#,
    ),
];

/// The Witch's path from her start to the jewel socket 28544.
const TO_SOCKET: &str =
    "4739,22419,18407,47555,39886,56935,57710,40783,15358,10320,14548,3443,55180,28544";

/// A Lich's path from her ascendancy start to 17788, a node that contains a jewel socket.
const TO_CONTAINED: &str = "23710,58751,17788";

/// The unsupported mechanics of a Witch, a Lich when `lich`, with the nodes `nodes` allocated
/// and the jewel `text` in the socket `socket`, sorted, once its Life line is equipped. Any
/// build with items reports `skills.item_granted`.
fn socketed(text: &str, socket: u32, nodes: &str, lich: bool) -> Vec<&'static str> {
    let spec = if lich {
        format!(r#"classInternalId="1" ascendancyInternalId="Witch3" nodes="{nodes}""#)
    } else {
        format!(r#"{WITCH} nodes="{nodes}""#)
    };
    let rest =
        format!(r#"<Items activeItemSet="1"><Item id="1">{text}</Item><ItemSet id="1"/></Items>"#);
    let build = Xml {
        spec: &spec,
        spec_children: &format!(r#"<Sockets><Socket nodeId="{socket}" itemId="1"/></Sockets>"#),
        rest: &rest,
        ..Xml::default()
    }
    .build();
    let envs = set_up(&build);
    let state = envs.get(PassEnv::Main);
    assert_eq!(item_mods(state, "Life").len(), 1, "{text}");
    let mut mechanics = unsupported(state);
    mechanics.sort_unstable();
    mechanics
}

/// A witch whose items are `items`, each `(id, text)`, equipped as `slots`, each
/// `(slot, id)`, with `extra` added inside the `Items` element and `rest` after it.
fn build(items: &[(u32, &str)], slots: &[(&str, u32)], extra: &str, rest: &str) -> Build {
    build_in(items, slots, extra, rest, "")
}

/// As [`build`], with `set` the item set's other attributes.
fn build_in(
    items: &[(u32, &str)],
    slots: &[(&str, u32)],
    extra: &str,
    rest: &str,
    set: &str,
) -> Build {
    let items: String = items
        .iter()
        .map(|(id, text)| format!(r#"<Item id="{id}">{text}</Item>"#))
        .collect();
    let slots: String = slots
        .iter()
        .map(|(name, id)| format!(r#"<Slot name="{name}" itemId="{id}"/>"#))
        .collect();
    let rest = format!(
        r#"<Items activeItemSet="1">{items}{extra}<ItemSet id="1" {set}>{slots}</ItemSet></Items>{rest}"#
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
    let env = CalcEnv::new(build, &DATA, &setup).unwrap();
    let stages = SetupStages::new(build, &DATA, &setup, &env, &Lines);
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

#[test]
fn the_third_weapon_set_equips_its_weapons_when_active() {
    let bow = rare("B", "Crude Bow", "+10 to maximum Life");
    let slots = [("Weapon 1", 1), ("Weapon 1 Set 3", 1)];
    for (set, want) in [("weaponSet=\"3\"", 1), ("weaponSet=\"2\"", 0)] {
        let envs = set_up(&build_in(&[(1, &bow)], &slots[1..], "", "", set));
        let mods = item_mods(envs.get(PassEnv::Main), "Life");
        assert_eq!(mods.len(), want, "{set}");
        assert!(
            mods.iter()
                .all(|m| m.contains(r#""sourceSlot":"Weapon 1""#))
        );
    }
    let envs = set_up(&build_in(
        &[(1, &bow)],
        &slots[..1],
        "",
        "",
        "weaponSet=\"3\"",
    ));
    assert_eq!(
        item_mods(envs.get(PassEnv::Main), "Life"),
        Vec::<String>::new()
    );
}

#[test]
fn an_item_in_ring_3_or_a_coin_slot_is_reported_and_adds_nothing() {
    let ring = rare("A", "Ruby Ring", "+10 to maximum Life");
    let coin = rare("C", "Prospero's Coin", "+10 to maximum Life");
    for slot in ["Ring 3", "Prospero's Coin 1"] {
        let items = [(1, ring.as_str()), (2, coin.as_str())];
        let id = if slot == "Ring 3" { 1 } else { 2 };
        let envs = set_up(&build(&items, &[(slot, id)], "", ""));
        let state = envs.get(PassEnv::Main);
        assert_eq!(item_mods(state, "Life"), Vec::<String>::new(), "{slot}");
        assert!(unsupported(state).contains(&"items.extra_slots"), "{slot}");
    }
}

#[test]
fn a_granted_passive_is_reported() {
    let config = concat!(
        r#"<Config activeConfigSet="1"><ConfigSet id="1">"#,
        r#"<CustomModifierBlock enabled="true" title="A">Allocates Test</CustomModifierBlock>"#,
        r#"</ConfigSet></Config>"#,
    );
    let envs = set_up(&build(&[], &[], "", config));
    assert_eq!(unsupported(envs.get(PassEnv::Main)), ["tree.granted_nodes"]);
}

/// Each count `initEnv` keeps, derived by hand from the build below.
#[test]
fn equipped_items_set_the_counts_and_conditions_pob_sets() {
    // A corrupted rare ring with every elemental resistance through one line: an elemental
    // resistance mod for each element, none for chaos (CalcSetup.lua:721-735, :1777-1781).
    let ring = rare(
        "Blood Loop",
        "Ruby Ring",
        "+10% to all Elemental Resistances\nCorrupted",
    );
    // A rare body armour with two rune sockets and three runes: the third is past its sockets
    // and not counted (:1553-1556). The idol counts as an idol, the rune as another augment
    // (:1561-1576); the rune's fire resistance line is a rune line, not a resistance mod.
    let body = concat!(
        "Rarity: RARE\nGrim Shell\nGolden Mantle\nSockets: S S\nRune: Bear Idol\n",
        "Rune: Desert Rune\nRune: Glacial Rune\nImplicits: 0\n+10 to maximum Life",
    );
    // A corrupted unique helmet limited to a class, with an enchanted chaos resistance, which
    // is no implicit or explicit line (:1745-1746, :723).
    let helmet = concat!(
        "Rarity: UNIQUE\nTest Crown\nGolden Visage\nRequires Class: Witch\n",
        "{enchant}+10% to Chaos Resistance\nImplicits: 0\nCorrupted",
    );
    let items = [(1, ring.as_str()), (2, body), (3, helmet)];
    let slots = [("Ring 1", 1), ("Body Armour", 2), ("Helmet", 3)];
    let envs = set_up(&build(&items, &slots, "", ""));
    let state = envs.get(PassEnv::Main);
    let multipliers = [
        ("RareItem", 2.0),
        ("UniqueItem", 1.0),
        ("MagicItem", 0.0),
        ("NormalItem", 0.0),
        ("CorruptedItem", 2.0),
        ("NonCorruptedItem", 1.0),
        ("RingItem", 1.0),
        ("BodyArmourItem", 1.0),
        ("HelmetItem", 1.0),
        ("FireResistModItem", 1.0),
        ("ColdResistModItem", 1.0),
        ("LightningResistModItem", 1.0),
        ("ChaosResistModItem", 0.0),
        ("RunesSocketedInRing 1", 0.0),
        ("RunesSocketedInBody Armour", 2.0),
        ("RunesSocketedInHelmet", 0.0),
        ("IdolsInEquipment", 1.0),
        ("NonIdolAugmentsInEquipment", 1.0),
    ];
    let got: Vec<_> = multipliers
        .iter()
        .map(|(name, _)| {
            let value = state.multiplier(ActorRef::Player, &VarId::from_pob(name));
            (*name, value.unwrap())
        })
        .collect();
    assert_eq!(got, multipliers);
    for (condition, held) in [
        ("RareItemInRing 1", true),
        ("RareItemInBody Armour", true),
        ("UniqueItemInHelmet", true),
        ("TestCrown", true),
        ("UniqueItemInRing 1", false),
    ] {
        let var = VarId::from_pob(condition);
        assert_eq!(
            state.condition(ActorRef::Player, &var).unwrap(),
            held,
            "{condition}"
        );
    }
}

/// `IsItemValidForSlot`'s off-hand branches at load (ItemsTab.lua:2712-2738).
#[test]
fn an_off_hand_is_equipped_only_beside_a_main_hand_that_allows_it() {
    let rare_off = |base: &str| rare("O", base, "+10 to maximum Life");
    let unique_off =
        |base: &str| format!("Rarity: UNIQUE\nO\n{base}\nImplicits: 0\n+10 to maximum Life");
    let cases = [
        (
            Some("Changeling Talisman"),
            rare_off("Rattling Sceptre"),
            true,
        ),
        (
            Some("Changeling Talisman"),
            unique_off("Rattling Sceptre"),
            false,
        ),
        (Some("Changeling Talisman"), rare_off("Twig Focus"), false),
        (Some("Wrapped Quarterstaff"), rare_off("Twig Focus"), true),
        (
            Some("Wrapped Quarterstaff"),
            rare_off("Golden Shield"),
            false,
        ),
        (Some("Splitting Greataxe"), rare_off("Golden Shield"), true),
        (
            Some("Corroded Longsword"),
            rare_off("Felled Greatclub"),
            true,
        ),
        (Some("Felled Greatclub"), rare_off("Shortsword"), true),
        (Some("Makeshift Crossbow"), rare_off("Golden Shield"), false),
        (Some("Withered Wand"), rare_off("Ethereal Blade"), false),
        (Some("Withered Wand"), rare_off("Shortsword"), true),
        (Some("Rattling Sceptre"), rare_off("Ethereal Blade"), false),
        (Some("Rattling Sceptre"), rare_off("Golden Shield"), true),
        (Some("Wooden Club"), rare_off("Hardwood Spear"), false),
        (Some("Wooden Club"), rare_off("Ethereal Blade"), true),
        (Some("Crude Bow"), rare_off("Broadhead Quiver"), true),
        (Some("Crude Bow"), rare_off("Golden Shield"), false),
        (None, rare_off("Ethereal Blade"), true),
        (None, rare_off("Hardwood Spear"), false),
    ];
    for (main, off, want) in cases {
        let main_text = main.map(|base| rare("M", base, ""));
        let mut items = vec![(2, off.as_str())];
        let mut slots = vec![("Weapon 2", 2)];
        if let Some(text) = &main_text {
            items.push((1, text.as_str()));
            slots.push(("Weapon 1", 1));
        }
        let envs = set_up(&build(&items, &slots, "", ""));
        let equipped = item_mods(envs.get(PassEnv::Main), "Life")
            .iter()
            .any(|m| m.contains("Item:2:"));
        assert_eq!(equipped, want, "{main:?} + {off}");
    }
}

#[test]
fn a_socketed_jewel_with_a_radius_function_or_a_timeless_base_is_reported() {
    let lines = format!("+5 to maximum Life\n{}", JEWEL_LINES[0].0);
    let radius = rare("R", "Time-Lost Ruby\nRadius: Small", &lines);
    let timeless = rare("T", "Timeless Jewel", "+5 to maximum Life");
    let no_radius = rare("R", "Time-Lost Ruby", &lines);
    for (text, mechanic) in [
        (radius, "tree.radius_function"),
        (timeless, "tree.timeless_jewels"),
        (no_radius, "skills.item_granted"),
    ] {
        let mut want = vec!["skills.item_granted", mechanic];
        want.dedup();
        assert_eq!(socketed(&text, 28544, TO_SOCKET, false), want, "{text}");
    }
}

#[test]
fn a_socketed_jewel_with_jewel_data_or_a_class_start_is_reported() {
    for (line, _) in &JEWEL_LINES[1..] {
        let text = rare("D", "Ruby", &format!("+5 to maximum Life\n{line}"));
        assert_eq!(
            socketed(&text, 28544, TO_SOCKET, false),
            ["items.jewel_effects", "skills.item_granted"],
            "{line}"
        );
    }
}

#[test]
fn a_jewel_in_a_node_that_contains_a_socket_is_reported() {
    let text = "Rarity: NORMAL\nRuby\n+5 to maximum Life";
    assert_eq!(
        socketed(text, 17788, TO_CONTAINED, true),
        ["items.jewel_effects", "skills.item_granted"]
    );
}

#[test]
fn a_limited_jewel_without_a_title_is_reported_and_left_out() {
    let text = "Rarity: NORMAL\nRuby\nLimited to: 1\n+5 to maximum Life";
    let rest =
        format!(r#"<Items activeItemSet="1"><Item id="1">{text}</Item><ItemSet id="1"/></Items>"#);
    let build = Xml {
        spec: &format!(r#"{WITCH} nodes="{TO_SOCKET}""#),
        spec_children: r#"<Sockets><Socket nodeId="28544" itemId="1"/></Sockets>"#,
        rest: &rest,
        ..Xml::default()
    }
    .build();
    let envs = set_up(&build);
    let state = envs.get(PassEnv::Main);
    assert_eq!(item_mods(state, "Life"), Vec::<String>::new());
    let mut mechanics = unsupported(state);
    mechanics.sort_unstable();
    assert_eq!(mechanics, ["items.jewel_effects", "skills.item_granted"]);
}
