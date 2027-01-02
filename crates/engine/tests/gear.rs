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
use tc_engine::{
    ActorRef, ArmourPiece, ArmourSlot, CalcEnv, DiagnosticKind, Envs, LineOrigin, LineProblem,
    PassEnv, State, calculate,
};

use common::{DATA, WITCH, Xml};

/// Answers `+<n> to maximum Life`, `+<n> to Spirit`, `+<n> to Spirit in Combat`,
/// `+<n>% to <element> Resistance`, `+<n>% to all Elemental Resistances`, `Allocates <name>`,
/// the Fox Idol's unlock and the amulet bonus line.
struct Lines;

const WILDWOOD: &str = "Grants Wildwood Empowerment Bonuses based on your Charms";

const CHARM_LINES: [(&str, &str); 3] = [
    (
        WILDWOOD,
        r#"{"flags":0,"keywordFlags":0,"name":"WildwoodEmpowermentsFromCharms","type":"FLAG","value":true}"#,
    ),
    (
        "35% less Damage over Time taken while Poisoned",
        r#"{"flags":0,"keywordFlags":0,"name":"DamageTakenOverTime","type":"MORE","value":-35}"#,
    ),
    (
        "75% reduced Poison Duration on you",
        r#"{"flags":0,"keywordFlags":0,"name":"SelfPoisonDuration","type":"INC","value":-75}"#,
    ),
];

impl ModSource for Lines {
    fn parse(
        &self,
        line: &str,
        _: &mut RequestBudget,
    ) -> Result<Option<ParseResult>, tc_core::Error> {
        let base = |name: &str, n: &str| {
            format!(r#"{{"flags":0,"keywordFlags":0,"name":"{name}","type":"BASE","value":{n}}}"#)
        };
        if line == "5% less Fire Damage taken" {
            let json =
                r#"{"flags":0,"keywordFlags":0,"name":"FireDamageTaken","type":"MORE","value":-5}"#;
            let modifier = Modifier::try_from(&canon::decode(json.as_bytes()).unwrap()).unwrap();
            return Ok(Some(ParseResult {
                mods: Some(vec![modifier]),
                extra: Some("Fire".into()),
            }));
        }
        let number = |n: &&str| n.parse::<u32>().is_ok();
        let resist = line
            .strip_prefix('+')
            .and_then(|rest| rest.split_once("% to "))
            .filter(|(n, _)| number(n));
        let json = if line.starts_with('{') {
            line.to_owned()
        } else if let Some(n) = line
            .strip_prefix('+')
            .and_then(|rest| rest.strip_suffix(" to maximum Life"))
            .filter(number)
        {
            base("Life", n)
        } else if let Some(n) = line
            .strip_prefix('+')
            .and_then(|rest| rest.strip_suffix(" to Spirit"))
            .filter(number)
        {
            base("Spirit", n)
        } else if let Some(n) = line
            .strip_prefix('+')
            .and_then(|rest| rest.strip_suffix(" to Spirit in Combat"))
            .filter(number)
        {
            format!(
                r##"{{"#1":{{"type":"Condition","var":"Combat"}},"flags":0,"keywordFlags":0,"name":"Spirit","type":"BASE","value":{n}}}"##
            )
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
        } else if let Some(n) = line
            .strip_prefix('+')
            .and_then(|rest| rest.strip_suffix(" to Accuracy Rating"))
            .filter(number)
        {
            base("Accuracy", n)
        } else if line == "+4 to maximum physical damage in off hand" {
            r##"{"#1":{"num":2,"type":"InSlot"},"flags":0,"keywordFlags":0,"name":"PhysicalMax","type":"BASE","value":4}"##.into()
        } else if line == "counts as dual wielding" {
            r#"{"flags":0,"keywordFlags":0,"name":"WeaponData","type":"LIST","value":{"key":"countsAsDualWielding","value":true}}"#.into()
        } else if line
            == "Other Idols socketed in this item gain the benefits of their Bonded modifiers"
        {
            r#"{"flags":0,"keywordFlags":0,"name":"SocketedIdolsUseBondedModifiers","type":"FLAG","value":true}"#.into()
        } else if line == "grants spark" {
            r#"{"flags":0,"keywordFlags":0,"name":"ExtraSkill","type":"LIST","value":{"level":5,"skillId":"SparkPlayer"}}"#.into()
        } else if line == "50% increased amulet bonuses" {
            r#"{"flags":0,"keywordFlags":0,"name":"EffectOfBonusesFromAmulet","type":"INC","value":50}"#.into()
        } else if let Some((_, json)) = CHARM_LINES.iter().find(|(known, _)| *known == line) {
            (*json).into()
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
    let setup = resolve(build, &DATA, &Lines, &mut budget).unwrap();
    let env = CalcEnv::new(build, &DATA, &setup);
    let stages = SetupStages::new(build, &DATA, &setup, &env, &Lines);
    let schedule = stages.schedule(&mut budget).unwrap();
    let mut envs = Envs::new(new_state(&DATA, &mut budget).unwrap());
    schedule.run(&mut envs, &mut budget).unwrap();
    envs
}

/// The player's mods named `name` whose source starts with `Item` or `Many`, in canon.
fn item_mods(state: &State, name: &str) -> Vec<String> {
    mods_from(state, name, &["Item", "Many"])
}

fn mods_from(state: &State, name: &str, sources: &[&str]) -> Vec<String> {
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
            matches!(field(m, "source"), Some(CanonValue::Str(s)) if sources.iter().any(|from| s.starts_with(from)))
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
fn items_add_charm_slots_and_set_rarity_conditions_per_slot() {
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
    assert!(state.diagnostics().is_empty());
}

#[test]
fn items_add_their_charm_slots_and_spirit_after_their_mods_item_by_item() {
    let sceptre = rare("Soul Torc", "Rattling Sceptre", "+30 to Spirit in Combat");
    let helmet = rare("Grave Song", "Golden Visage", "+30 to Spirit");
    let build = build(
        &[(1, &sceptre), (2, &helmet)],
        &[("Weapon 1", 1), ("Helmet", 2)],
        "",
        "",
    );
    let envs = set_up(&build);
    let got: Vec<(bool, String)> = item_mods(envs.get(PassEnv::Main), "Spirit")
        .iter()
        .map(|m| {
            let value = m.rsplit_once("\"value\":").unwrap().1.trim_end_matches('}');
            (m.contains("Soul Torc"), value.to_owned())
        })
        .collect();
    let want = [(true, "30"), (true, "100"), (false, "30")].map(|(s, v)| (s, v.to_owned()));
    assert_eq!(got, want);
}

#[test]
fn equipped_items_count_once_per_mod_tag_of_their_active_implicit_and_explicit_lines() {
    let ring = concat!(
        "Rarity: RARE\nBlood Loop\nRuby Ring\nVariant: One\nVariant: Two\nSelected Variant: 1\n",
        "Implicits: 1\n{tags:mana}+5 to maximum Life\n{tags:life}+5 to maximum Life\n",
        "{tags:life,fire}+10% to Fire Resistance\n{variant:2}{tags:cold}+10% to Cold Resistance",
    );
    let belt = rare(
        "Grip Clasp",
        "Rawhide Belt",
        "{enchant}{tags:cold}+10% to Cold Resistance\n{tags:life}+20 to maximum Life",
    );
    let items = [(1, ring), (2, belt.as_str())];
    let envs = set_up(&build(&items, &[("Ring 1", 1), ("Belt", 2)], "", ""));
    let state = envs.get(PassEnv::Main);
    let got = ["life", "fire", "mana", "cold"].map(|tag| {
        let var = VarId::from_pob(&format!("AffinityItem{tag}"));
        state.multiplier(ActorRef::Player, &var).unwrap()
    });
    assert_eq!(got, [2.0, 1.0, 1.0, 0.0]);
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
fn items_granting_skills_are_reported_and_other_items_are_not() {
    let granting = rare("A", "Ruby Ring", "grants spark");
    let envs = set_up(&build(&[(1, &granting)], &[("Ring 1", 1)], "", ""));
    assert_eq!(
        unsupported(envs.get(PassEnv::Main)),
        ["skills.item_granted"]
    );
    let plain = rare("A", "Ruby Ring", "+10 to maximum Life");
    let envs = set_up(&build(&[(1, &plain)], &[("Ring 1", 1)], "", ""));
    assert!(unsupported(envs.get(PassEnv::Main)).is_empty());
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
        ["items.flasks", "items.jewels", "items.mod_range"]
    );
}

#[test]
fn an_idol_unlocking_other_idols_bonded_mods_is_reported() {
    let reported = |runes: &str| {
        let plate = format!("Rarity: RARE\nA\nGolden Plate\nSockets: S S\n{runes}Implicits: 0");
        let envs = set_up(&build(&[(1, &plate)], &[("Body Armour", 1)], "", ""));
        unsupported(envs.get(PassEnv::Main)).contains(&"items.bonded_idols")
    };
    assert!(reported("Rune: Fox Idol\nRune: Hawk Idol\n"));
    assert!(!reported("Rune: Hawk Idol\n"), "nothing unlocks");
}

#[test]
fn the_third_weapon_set_equips_its_weapons_when_active() {
    let wand = rare("B", "Withered Wand", "+10 to maximum Life");
    let slots = [("Weapon 1", 1), ("Weapon 1 Set 3", 1)];
    for (set, want) in [("weaponSet=\"3\"", 1), ("weaponSet=\"2\"", 0)] {
        let envs = set_up(&build_in(&[(1, &wand)], &slots[1..], "", "", set));
        let mods = item_mods(envs.get(PassEnv::Main), "Life");
        assert_eq!(mods.len(), want, "{set}");
        assert!(
            mods.iter()
                .all(|m| m.contains(r#""sourceSlot":"Weapon 1""#))
        );
    }
    let envs = set_up(&build_in(
        &[(1, &wand)],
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

/// `IsItemValidForSlot`'s off-hand branches at load (ItemsTab.lua:2877-2904 @ 60e8e7c4).
#[test]
fn an_off_hand_is_equipped_only_beside_a_main_hand_that_allows_it() {
    let cases = [
        (
            Some("Changeling Talisman"),
            "RARE",
            "Rattling Sceptre",
            true,
        ),
        (
            Some("Changeling Talisman"),
            "UNIQUE",
            "Rattling Sceptre",
            false,
        ),
        (Some("Changeling Talisman"), "RARE", "Twig Focus", false),
        (Some("Ashen Staff"), "RARE", "Twig Focus", true),
        (Some("Ashen Staff"), "RARE", "Golden Shield", false),
        (Some("Wrapped Quarterstaff"), "RARE", "Twig Focus", false),
        (Some("Splitting Greataxe"), "RARE", "Golden Shield", true),
        (Some("Corroded Longsword"), "RARE", "Felled Greatclub", true),
        (Some("Felled Greatclub"), "RARE", "Shortsword", true),
        (Some("Makeshift Crossbow"), "RARE", "Golden Shield", false),
        (Some("Withered Wand"), "RARE", "Ethereal Blade", false),
        (Some("Withered Wand"), "RARE", "Shortsword", true),
        (Some("Rattling Sceptre"), "RARE", "Ethereal Blade", false),
        (Some("Rattling Sceptre"), "RARE", "Golden Shield", true),
        (Some("Wooden Club"), "RARE", "Hardwood Spear", false),
        (Some("Wooden Club"), "RARE", "Ethereal Blade", true),
        (Some("Crude Bow"), "RARE", "Broadhead Quiver", true),
        (Some("Crude Bow"), "RARE", "Golden Shield", false),
        (None, "RARE", "Ethereal Blade", true),
        (None, "RARE", "Hardwood Spear", false),
    ];
    let mut diverging = Vec::new();
    for (main, rarity, base, want) in cases {
        let off = format!("Rarity: {rarity}\nO\n{base}\nImplicits: 0\n+10 to maximum Life");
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
        if equipped != want {
            let main = main.unwrap_or("no main hand");
            diverging.push(format!("{main} + {rarity} {base}: equipped={equipped}"));
        }
    }
    let known = tc_crosscheck::pin_divergences::PinDivergences::committed().unwrap();
    if let Err(drift) = known.check("gear.off_hand").unwrap().verify(&diverging) {
        panic!("{drift}");
    }
}

fn mod_lines(state: &State) -> Vec<DiagnosticKind> {
    state
        .diagnostics()
        .iter()
        .map(|diagnostic| diagnostic.kind.clone())
        .filter(|kind| matches!(kind, DiagnosticKind::ModLine { .. }))
        .collect()
}

fn sourced(name: &str, kind: &str, value: i32, source: &str) -> String {
    format!(
        r#"{{"flags":0,"keywordFlags":0,"name":"{name}","source":"{source}","type":"{kind}","value":{value}}}"#
    )
}

#[test]
fn each_hand_writes_its_weapon_data_in_its_slot_and_its_own_items_accuracy() {
    let output = |main_lines: &str| {
        let main = rare("M", "Wooden Club", main_lines);
        let off = rare("O", "Wooden Club", "+7 to Accuracy Rating");
        let items = [(1, main.as_str()), (2, off.as_str())];
        let build = build(&items, &[("Weapon 1", 1), ("Weapon 2", 2)], "", "");
        let budget = &mut RequestBudget::default();
        let result = calculate(&build, &DATA, &Lines, budget).unwrap();
        let names = [
            "PhysicalMinOnWeapon 1",
            "PhysicalMaxOnWeapon 1",
            "AccuracyOnWeapon 1",
            "PhysicalMinOnWeapon 2",
            "PhysicalMaxOnWeapon 2",
            "AccuracyOnWeapon 2",
        ];
        names.map(|name| match result.output() {
            CanonValue::Object(table) => table.get(&CanonKey::Str(name.into())).cloned(),
            _ => None,
        })
    };
    let numbers = |values: [f64; 6]| values.map(|value| Some(CanonValue::Number(value)));
    let off_hand_line = "+30 to Accuracy Rating\n+4 to maximum physical damage in off hand";
    assert_eq!(
        output(off_hand_line),
        numbers([6.0, 10.0, 30.0, 6.0, 10.0, 7.0])
    );
    assert_eq!(
        output(&format!("{off_hand_line}\ncounts as dual wielding")),
        numbers([6.0, 10.0, 30.0, 6.0, 14.0, 7.0])
    );
}

#[test]
fn armour_items_of_the_active_weapon_set_give_the_player_their_armour_data() {
    let items = [
        (1, rare("A", "Rusted Greathelm", "")),
        (2, rare("B", "Splintered Tower Shield", "")),
        (3, rare("C", "Leather Buckler", "")),
        (4, rare("D", "Ruby Ring", "")),
    ];
    let items: Vec<(u32, &str)> = items
        .iter()
        .map(|(id, text)| (*id, text.as_str()))
        .collect();
    let slots = [
        ("Helmet", 1),
        ("Weapon 2", 2),
        ("Weapon 2 Swap", 3),
        ("Ring 1", 4),
    ];
    let envs = set_up(&build(&items, &slots, "", ""));
    let armour = envs.get(PassEnv::Main).armour(ActorRef::Player).unwrap();
    let pieces: Vec<(ArmourSlot, ArmourPiece)> = armour.iter().map(|(s, p)| (s, *p)).collect();
    let helmet = ArmourPiece {
        armour: 29.0,
        ..ArmourPiece::default()
    };
    let shield = ArmourPiece {
        armour: 18.0,
        block_chance: Some(26.0),
        ..ArmourPiece::default()
    };
    assert_eq!(
        pieces,
        [(ArmourSlot::Helmet, helmet), (ArmourSlot::OffHand, shield)]
    );
}

fn custom_mods(lines: &[String]) -> String {
    format!(
        r#"<Config activeConfigSet="1"><ConfigSet id="1"><CustomModifierBlock enabled="true" title="A">{}</CustomModifierBlock></ConfigSet></Config>"#,
        lines.join("\n")
    )
}

fn life_if(value: u32, tag: &str) -> String {
    format!(
        r##"{{"#1":{{"type":"ItemCondition",{tag}}},"flags":0,"keywordFlags":0,"name":"Life","type":"BASE","value":{value}}}"##
    )
}

#[test]
fn each_equipped_charm_name_grants_its_empowerments_once_from_the_wildwood_item() {
    let ruby = "Rarity: NORMAL\nRuby Charm";
    let gift = "Rarity: UNIQUE\nArakaali's Gift\nAntidote Charm";
    let slots = [
        ("Body Armour", 1),
        ("Charm 1", 2),
        ("Charm 2", 3),
        ("Charm 3", 4),
    ];
    let source = "Item:1:W, Maji Platemail";
    for (lines, granted) in [(WILDWOOD, true), ("+10 to maximum Life", false)] {
        let body = rare("W", "Maji Platemail", lines);
        let items = [(1, body.as_str()), (2, ruby), (3, gift), (4, ruby)];
        let envs = set_up(&build(&items, &slots, "", ""));
        let state = envs.get(PassEnv::Main);
        let want = |line: String| if granted { vec![line] } else { Vec::new() };
        assert_eq!(
            item_mods(state, "FireResist"),
            want(sourced("FireResist", "BASE", 20, source)),
            "{lines}"
        );
        assert_eq!(
            item_mods(state, "DamageTakenOverTime"),
            want(sourced("DamageTakenOverTime", "MORE", -35, source)),
            "{lines}"
        );
        for unused in ["SelfPoisonDuration", "FireDamageTaken"] {
            assert_eq!(item_mods(state, unused), Vec::<String>::new(), "{unused}");
        }
        assert_eq!(mod_lines(state), Vec::<DiagnosticKind>::new(), "{lines}");
    }
}

#[test]
fn empowerments_take_the_flag_items_source_else_the_other_flags() {
    let sapphire = "Rarity: NORMAL\nSapphire Charm";
    let config = format!(
        concat!(
            r#"<Config activeConfigSet="1"><ConfigSet id="1">"#,
            r#"<CustomModifierBlock enabled="true" title="A">{}</CustomModifierBlock>"#,
            r#"</ConfigSet></Config>"#,
        ),
        WILDWOOD
    );
    let body = rare("W", "Maji Platemail", WILDWOOD);
    let with_body = [(1, sapphire), (2, body.as_str())];
    for (items, source) in [
        (&with_body[..], "Item:2:W, Maji Platemail"),
        (&with_body[..1], "Custom:A"),
    ] {
        let slots = [("Charm 1", 1), ("Body Armour", 2)];
        let envs = set_up(&build(items, &slots[..items.len()], "", &config));
        let state = envs.get(PassEnv::Main);
        assert_eq!(
            mods_from(state, "ColdResist", &["Item", "Custom"]),
            [sourced("ColdResist", "BASE", 20, source)],
            "{source}"
        );
        assert_eq!(
            mod_lines(state),
            [DiagnosticKind::ModLine {
                origin: LineOrigin::Item { slot: "Charm 1" },
                line: "5% less Cold Damage taken".into(),
                problem: LineProblem::NotInSource,
            }],
            "{source}"
        );
    }
}

#[test]
fn item_conditions_read_the_listed_items_of_the_active_weapon_set_by_base_slot_name() {
    let body = "Rarity: NORMAL\nRusted Cuirass";
    let bow = rare("B", "Crude Bow", "");
    let ring = rare("R", "Ruby Ring", "Corrupted");
    let flask = "Rarity: NORMAL\nLesser Life Flask";
    let items = [(1, body), (2, bow.as_str()), (3, ring.as_str()), (4, flask)];
    let slots = [
        ("Body Armour", 1),
        ("Weapon 1 Swap", 2),
        ("Ring 1", 3),
        ("Flask 1", 4),
    ];
    let conditions = [
        (1, r#""itemSlot":"Body Armour","rarityCond":"NORMAL""#),
        (2, r#""itemSlot":" body ARMOUR ","rarityCond":"MAGIC""#),
        (4, r#""itemSlot":"Weapon 1","rarityCond":"RARE""#),
        (8, r#""itemSlot":"Weapon 1 Swap","rarityCond":"RARE""#),
        (
            16,
            r#""itemSlot":"Ring 1","allSlots":true,"corruptedCond":true"#,
        ),
        (32, r#""itemSlot":"Ring 1","corruptedCond":true"#),
        (64, r#""itemSlot":"Flask 1","rarityCond":"NORMAL""#),
        (
            128,
            r#""itemSlot":"Helmet","rarityCond":"NORMAL","neg":true"#,
        ),
        (256, r#""itemSlot":"Helmet","rarityCond":"NORMAL""#),
    ];
    let life = |lines: &[String]| {
        let build = build_in(&items, &slots, "", &custom_mods(lines), r#"weaponSet="2""#);
        let calculation = calculate(&build, &DATA, &Lines, &mut RequestBudget::default());
        match calculation.unwrap().output() {
            CanonValue::Object(output) => match output.get(&CanonKey::Str("Life".into())) {
                Some(CanonValue::Number(life)) => *life,
                other => panic!("{other:?}"),
            },
            other => panic!("{other:?}"),
        }
    };
    let tagged: Vec<String> = conditions
        .iter()
        .map(|(value, tag)| life_if(*value, tag))
        .collect();
    let kept = format!("+{} to maximum Life", 1 + 4 + 32 + 128);
    assert_eq!(life(&tagged), life(&[kept]));
}

#[test]
fn an_item_condition_search_is_reported_only_while_an_item_is_listed() {
    let search = life_if(
        3,
        r#""itemSlot":"Ring 1","allSlots":true,"searchCond":"life","excludeSelf":true,"neg":true"#,
    );
    let ring = rare("R", "Ruby Ring", "");
    let flask = "Rarity: NORMAL\nLesser Life Flask";
    for (item, slot, reported) in [(ring.as_str(), "Ring 1", true), (flask, "Flask 1", false)] {
        let config = custom_mods(std::slice::from_ref(&search));
        let envs = set_up(&build(&[(1, item)], &[(slot, 1)], "", &config));
        let mechanics = unsupported(envs.get(PassEnv::Main));
        assert_eq!(
            mechanics.contains(&"items.condition_search"),
            reported,
            "{slot}"
        );
    }
    let envs = set_up(&build(&[], &[], "", &custom_mods(&[search])));
    assert!(!unsupported(envs.get(PassEnv::Main)).contains(&"items.condition_search"));
}
