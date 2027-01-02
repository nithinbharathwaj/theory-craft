//! `Item::slot_mods`: the mods an item adds in one slot, as PoB's `BuildModListForSlotNum`
//! leaves them.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::collections::BTreeMap;

use tc_core::canon;
use tc_core::model::Modifier;
use tc_core::{ModSource, ParseResult, RequestBudget};
use tc_data::{ItemBase, ModScalability};
use tc_item::{
    AffixCatalog, BaseCatalog, HighPrecision, Item, ItemData, ItemError, Limits, RuneCatalog,
    SlotMods, StatOrder,
};

const BASES: &str = r#"[
{"id":"Club1","name":"Wooden Club","req":{},"type":"One Hand Mace","quality":20,"weapon":{"AttackRateBase":1.45,"CritChanceBase":5,"PhysicalMax":10,"PhysicalMin":6,"Range":11}},
{"id":"Plate1","name":"Iron Plate","req":{},"type":"Body Armour","quality":20,"armour":{"Armour":100,"MovementPenalty":0.05}},
{"id":"Robe1","name":"Revered Vestments","req":{},"type":"Body Armour","quality":20,"armour":{"EnergyShield":50}},
{"id":"Ring1","name":"Iron Ring","req":{},"type":"Ring"},
{"id":"Sceptre1","name":"Rattling Sceptre","req":{},"type":"Sceptre","quality":20,"spirit":100},
{"id":"Belt1","name":"Rawhide Belt","req":{},"type":"Belt","charmLimit":1},
{"id":"Flask1","name":"Life Flask","req":{},"type":"Flask","flask":{"buff":[]}},
{"id":"Shield1","name":"Golden Shield","req":{},"type":"Shield","tags":{"shield":true},"armour":{"Armour":10,"BlockChance":25}},
{"id":"Buckler1","name":"Rawhide Buckler","req":{},"type":"Buckler","subType":"Evasion","tags":{"buckler":true,"shield":true},"armour":{"BlockChance":20,"Evasion":10}}
]"#;

/// Answers each line with the mods of its table entry, encoded in canon.
struct Table(BTreeMap<&'static str, &'static str>);

impl ModSource for Table {
    fn parse(
        &self,
        line: &str,
        _: &mut RequestBudget,
    ) -> Result<Option<ParseResult>, tc_core::Error> {
        Ok(self.0.get(line).map(|json| ParseResult {
            mods: Some(vec![decode(json)]),
            extra: None,
        }))
    }
}

fn decode(json: &str) -> Modifier {
    Modifier::try_from(&canon::decode(json.as_bytes()).unwrap()).unwrap()
}

fn with_data<T>(run: impl FnOnce(&ItemData<'_>) -> T) -> T {
    let bases: Vec<ItemBase> = serde_json::from_str(BASES).unwrap();
    let rules = ModScalability::default();
    let data = ItemData {
        bases: BaseCatalog::new(&bases),
        scalability: &rules,
        precision: HighPrecision::default(),
        stat_order: StatOrder::default(),
        affixes: AffixCatalog::default(),
        runes: RuneCatalog::new(&[]),
        displays: &[],
    };
    run(&data)
}

/// The item of `text`, whose lines are answered from `answers`.
fn parse(data: &ItemData<'_>, text: &str, answers: &[(&'static str, &'static str)]) -> Item {
    let source = Table(answers.iter().copied().collect());
    let budget = &mut RequestBudget::default();
    tc_item::parse(text, data, &source, &Limits::default(), budget).unwrap()
}

/// The slot's mods in canon, one per entry.
fn encoded(slot: &SlotMods) -> Vec<String> {
    slot.mods.iter().map(|m| canon::encode(&m.into())).collect()
}

fn slot_mods(text: &str, answers: &[(&'static str, &'static str)], slot: Option<u32>) -> SlotMods {
    with_data(|data| {
        parse(data, text, answers)
            .slot_mods(data, slot, "Item:7:Test")
            .unwrap()
            .unwrap()
    })
}

const LIFE: &str = r#"{"flags":0,"keywordFlags":0,"name":"Life","type":"BASE","value":20}"#;
const LOCAL_ARMOUR: &str =
    r#"{"flags":0,"keywordFlags":0,"name":"Armour","type":"INC","value":50}"#;

#[test]
fn armour_keeps_its_global_mods_drops_its_local_ones_and_adds_quality_and_movement() {
    let text = "Rarity: Rare\nName\nIron Plate\nQuality: 20\nImplicits: 0\n50% increased Armour\n+20 to maximum Life";
    let slot = slot_mods(
        text,
        &[
            ("50% increased Armour", LOCAL_ARMOUR),
            ("+20 to maximum Life", LIFE),
        ],
        None,
    );
    assert_eq!(
        encoded(&slot),
        [
            r#"{"flags":0,"keywordFlags":0,"name":"Life","source":"Item:7:Test","sourceSlot":"Body Armour","type":"BASE","value":20}"#,
            r#"{"flags":0,"keywordFlags":0,"name":"Multiplier:QualityOnBody Armour","source":"Quality","type":"BASE","value":20}"#,
            r##"{"#1":{"neg":true,"type":"Condition","var":"IgnoreMovementPenalties"},"flags":0,"keywordFlags":0,"name":"MovementSpeed","source":"Item:7:Test","type":"BASE","value":-0.050000000000000003}"##,
        ]
    );
    assert_eq!((slot.spirit, slot.charm_limit), (None, None));
}

#[test]
fn a_weapon_ties_untagged_accuracy_to_its_hand_and_names_each_slot() {
    let accuracy = r#"{"flags":0,"keywordFlags":0,"name":"Accuracy","type":"BASE","value":30}"#;
    let physical =
        r#"{"flags":0,"keywordFlags":0,"name":"PhysicalDamage","type":"INC","value":40}"#;
    let text = "Rarity: Rare\nName\nWooden Club\nImplicits: 0\n+30 to Accuracy Rating\n40% increased Physical Damage";
    let answers = [
        ("+30 to Accuracy Rating", accuracy),
        ("40% increased Physical Damage", physical),
    ];
    for (slot, hand, name) in [
        (1, "MainHandAttack", "Weapon 1"),
        (2, "OffHandAttack", "Weapon 2"),
    ] {
        let mods = encoded(&slot_mods(text, &answers, Some(slot)));
        assert_eq!(
            mods,
            [
                format!(
                    r##"{{"#1":{{"type":"Condition","var":"{hand}"}},"flags":0,"keywordFlags":0,"name":"Accuracy","source":"Item:7:Test","sourceSlot":"{name}","type":"BASE","value":30}}"##
                ),
                format!(
                    r#"{{"flags":0,"keywordFlags":0,"name":"Multiplier:QualityOn{name}","source":"Quality","type":"BASE","value":0}}"#
                ),
            ]
        );
    }
    with_data(|data| {
        let item = parse(data, text, &answers);
        for slot in [None, Some(3)] {
            assert_eq!(item.slot_mods(data, slot, "x").unwrap(), None, "{slot:?}");
        }
    });
}

#[test]
fn a_shield_of_the_old_or_a_new_shield_type_adds_its_mods_in_the_off_hand() {
    for base in ["Golden Shield", "Rawhide Buckler"] {
        let text = format!("Rarity: Rare\nName\n{base}\nImplicits: 0\n+20 to maximum Life");
        let mods = encoded(&slot_mods(&text, &[("+20 to maximum Life", LIFE)], None));
        let life = r#"{"flags":0,"keywordFlags":0,"name":"Life","source":"Item:7:Test","sourceSlot":"Weapon 2","type":"BASE","value":20}"#;
        assert_eq!(mods.first().map(String::as_str), Some(life), "{base}");
    }
}

#[test]
fn a_ring_keeps_slot_tagged_mods_to_their_slot_and_fills_slot_names() {
    let in_slot = r##"{"#1":{"num":2,"type":"InSlot"},"flags":0,"keywordFlags":0,"name":"Mana","type":"BASE","value":5}"##;
    let named = r##"{"#1":{"type":"Condition","var":"{Hand}Attack"},"flags":0,"keywordFlags":0,"name":"Damage","type":"INC","value":3}"##;
    let text = "Rarity: Rare\nName\nIron Ring\nImplicits: 0\nmana in slot 2\nhand damage";
    let answers = [("mana in slot 2", in_slot), ("hand damage", named)];
    let names = |slot| -> Vec<(String, String)> {
        slot_mods(text, &answers, Some(slot))
            .mods
            .iter()
            .map(|m| {
                let encoded = canon::encode(&m.into());
                let slot = m.source_slot.as_ref().unwrap().name.as_deref().unwrap();
                (m.name.to_pob(), format!("{slot}|{encoded}"))
            })
            .collect()
    };
    let first = names(1);
    assert_eq!(first.len(), 1);
    assert!(first[0].1.starts_with("Ring 1|") && first[0].1.contains("MainHandAttack"));
    let second = names(2);
    assert_eq!(
        second
            .iter()
            .map(|(name, _)| name.as_str())
            .collect::<Vec<_>>(),
        ["Mana", "Damage"]
    );
    assert!(second[1].1.starts_with("Ring 2|") && second[1].1.contains("OffHandAttack"));
    assert!(
        names(3)[0].1.starts_with("Ring 1|"),
        "slot 3 keeps slot 1's name"
    );
}

#[test]
fn a_sceptre_reads_its_spirit_from_its_base_and_local_spirit_mods() {
    let flat = r#"{"flags":0,"keywordFlags":0,"name":"Spirit","type":"BASE","value":20}"#;
    let more = r#"{"flags":0,"keywordFlags":0,"name":"Spirit","type":"INC","value":15}"#;
    let text =
        "Rarity: Rare\nName\nRattling Sceptre\nImplicits: 0\n+20 to Spirit\n15% increased Spirit";
    let slot = slot_mods(
        text,
        &[("+20 to Spirit", flat), ("15% increased Spirit", more)],
        Some(1),
    );
    assert_eq!(slot.spirit, Some(138.0));
    assert_eq!(
        encoded(&slot).len(),
        1,
        "only the quality multiplier is left"
    );
}

#[test]
fn a_sceptre_with_no_spirit_grants_none_and_keeps_its_spirit_mods() {
    let none = r#"{"flags":0,"keywordFlags":0,"name":"NoSpirit","type":"FLAG","value":true}"#;
    let flat = r#"{"flags":0,"keywordFlags":0,"name":"Spirit","type":"BASE","value":20}"#;
    let text = "Rarity: Unique\nName\nRattling Sceptre\nImplicits: 0\nHas No Spirit\n+20 to Spirit";
    let answers = [("Has No Spirit", none), ("+20 to Spirit", flat)];
    let names = |slot| {
        let slot = slot_mods(text, &answers, Some(slot));
        let names: Vec<String> = slot.mods.iter().map(|m| m.name.to_pob()).collect();
        (slot.spirit, names)
    };
    let quality = "Multiplier:QualityOnWeapon 1".to_owned();
    assert_eq!(names(1), (None, vec!["Spirit".to_owned(), quality]));
    let quality = "Multiplier:QualityOnWeapon 2".to_owned();
    assert_eq!(
        names(2),
        (None, vec!["NoSpirit".into(), "Spirit".into(), quality]),
        "slot 1 already took the item's spirit"
    );
}

#[test]
fn a_belt_adds_local_charm_slots_to_its_base() {
    let charm = r#"{"flags":0,"keywordFlags":0,"name":"CharmLimit","type":"BASE","value":2}"#;
    let text = "Rarity: Rare\nName\nRawhide Belt\nImplicits: 0\nHas 2 Charm Slots";
    let slot = slot_mods(text, &[("Has 2 Charm Slots", charm)], None);
    assert_eq!((slot.charm_limit, slot.mods.len()), (Some(3.0), 0));
}

#[test]
fn item_wide_local_mods_are_dropped_unless_requirements_are_removed() {
    let str_req = r#"{"flags":0,"keywordFlags":0,"name":"StrRequirement","type":"INC","value":10}"#;
    let none = r#"{"flags":0,"keywordFlags":0,"name":"NoAttributeRequirements","type":"FLAG","value":true}"#;
    let rune =
        r#"{"flags":0,"keywordFlags":0,"name":"SocketedRuneEffect","type":"INC","value":10}"#;
    let text = "Rarity: Rare\nName\nIron Ring\nImplicits: 0\nreq\nrune effect";
    let answers = [("req", str_req), ("rune effect", rune), ("none", none)];
    assert!(slot_mods(text, &answers, Some(1)).mods.is_empty());
    let kept = slot_mods(&format!("{text}\nnone"), &answers, Some(1));
    let names: Vec<String> = kept.mods.iter().map(|m| m.name.to_pob()).collect();
    assert_eq!(names, ["StrRequirement"]);
}

#[test]
fn geofris_sanctuary_loses_its_energy_shield_through_an_unsourced_armour_data_mod() {
    let text = "Rarity: Unique\nGeofri's Sanctuary\nRevered Vestments\nImplicits: 0";
    let mods = encoded(&slot_mods(text, &[], None));
    assert_eq!(
        mods[0],
        r#"{"flags":0,"keywordFlags":0,"name":"ArmourData","sourceSlot":"Body Armour","type":"LIST","value":{"key":"EnergyShield","value":0}}"#
    );
}

#[test]
fn flasks_and_unknown_bases_give_no_slot_list() {
    with_data(|data| {
        let flask = parse(data, "Rarity: Normal\nLife Flask", &[]);
        assert_eq!(flask.slot_mods(data, Some(1), "x").unwrap(), None);
        let bases: Vec<ItemBase> =
            serde_json::from_str(r#"[{"id":"Other","name":"Other","req":{},"type":"Ring"}]"#)
                .unwrap();
        let other = ItemData {
            bases: BaseCatalog::new(&bases),
            ..data.clone()
        };
        let ring = parse(data, "Rarity: Normal\nIron Ring", &[]);
        assert!(matches!(
            ring.slot_mods(&other, Some(1), "x"),
            Err(ItemError::NoBase)
        ));
    });
}

#[test]
fn an_item_that_allows_duplicate_variants_adds_a_line_once_per_selected_variant() {
    let text = |allow: &str| {
        format!(
            "Rarity: Unique\nDouble\nIron Ring\nVariant: A\nVariant: B\nSelected Variant: 1\n\
             Has Alt Variant: true\nSelected Alt Variant: 1\n{allow}Implicits: 0\n\
             {{variant:1}}+20 to maximum Life\n{{variant:2}}+20 to maximum Life"
        )
    };
    let answers = [("+20 to maximum Life", LIFE)];
    for (allow, copies) in [("Allow Duplicate Variants: true\n", 2), ("", 1)] {
        let slot = slot_mods(&text(allow), &answers, Some(1));
        let names: Vec<_> = slot.mods.iter().map(|m| m.name.to_pob()).collect();
        assert_eq!(names, vec!["Life"; copies], "{allow:?}");
    }
}

#[test]
fn weapon_in_slot_keeps_slot_tagged_local_damage_to_its_slot() {
    let main = r##"{"#1":{"num":1,"type":"InSlot"},"flags":0,"keywordFlags":0,"name":"PhysicalDamage","type":"INC","value":50}"##;
    let off = r##"{"#1":{"num":2,"type":"InSlot"},"flags":0,"keywordFlags":0,"name":"PhysicalMax","type":"BASE","value":4}"##;
    let text = "Rarity: Rare\nName\nWooden Club\nImplicits: 0\nmain\noff";
    with_data(|data| {
        let item = parse(data, text, &[("main", main), ("off", off)]);
        let hit = |slot| {
            let physical = item.weapon_in_slot(data, slot).unwrap().unwrap().damage[0];
            (physical.min, physical.max)
        };
        assert_eq!(hit(1), (Some(9.0), Some(15.0)));
        assert_eq!(item.weapon_in_slot(data, 1).unwrap(), item.weapon);
        assert_eq!(hit(2), (Some(6.0), Some(14.0)));
    });
}

#[test]
fn weapon_in_slot_is_none_for_an_item_that_is_no_weapon() {
    with_data(|data| {
        let item = parse(data, "Rarity: Rare\nName\nIron Ring\nImplicits: 0", &[]);
        assert_eq!(item.weapon_in_slot(data, 2).unwrap(), None);
    });
}

#[test]
fn base_mods_keep_every_slot_s_mods_untied_to_a_hand() {
    let accuracy = r#"{"flags":0,"keywordFlags":0,"name":"Accuracy","type":"BASE","value":30}"#;
    let off = r##"{"#1":{"num":2,"type":"InSlot"},"flags":0,"keywordFlags":0,"name":"Accuracy","type":"BASE","value":5}"##;
    let text = "Rarity: Rare\nName\nWooden Club\nImplicits: 0\naccuracy\noff";
    with_data(|data| {
        let item = parse(data, text, &[("accuracy", accuracy), ("off", off)]);
        let mods: Vec<String> = item
            .base_mods(data, "Item:7:Test")
            .unwrap()
            .iter()
            .map(|m| canon::encode(&m.into()))
            .collect();
        assert_eq!(
            mods,
            [
                r#"{"flags":0,"keywordFlags":0,"name":"Accuracy","source":"Item:7:Test","type":"BASE","value":30}"#,
                r##"{"#1":{"num":2,"type":"InSlot"},"flags":0,"keywordFlags":0,"name":"Accuracy","source":"Item:7:Test","type":"BASE","value":5}"##,
            ]
        );
    });
}
