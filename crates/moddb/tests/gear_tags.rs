//! The tags that match the gear and the minion a mod is evaluated for: `SocketedIn`,
//! `ItemCondition` and `MonsterTag`, read through fake items.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::sync::Arc;

use tc_core::budget::RequestBudget;
use tc_core::canon;
use tc_core::model::Modifier;
use tc_moddb::{
    ActorId, EquippedItem, Error, Gem, ItemList, Precision, QueryCfg, StoreClass, StoreId, World,
};

fn budget() -> RequestBudget {
    RequestBudget::default()
}

/// A world of one actor with one ModDB.
fn world() -> (World, ActorId, StoreId) {
    let mut world = World::new(Precision::new(1).unwrap());
    let actor = world.add_actor(&mut budget()).unwrap();
    let store = world
        .add_store(actor, StoreClass::ModDb, &mut budget())
        .unwrap();
    world.set_mod_db(actor, store).unwrap();
    (world, actor, store)
}

/// Whether a BASE `Life` mod with the canon `tag` is kept under `cfg`.
fn kept(world: &World, store: StoreId, tag: &str, cfg: &QueryCfg) -> Result<bool, Error> {
    let json = format!(
        r##"{{"#1":{tag},"flags":0,"keywordFlags":0,"name":"Life","type":"BASE","value":1}}"##
    );
    let modifier = Modifier::try_from(&canon::decode(json.as_bytes()).unwrap()).unwrap();
    Ok(world
        .eval_mod(store, &modifier, cfg, &mut budget())?
        .is_some())
}

/// Runs each `(case, tag, cfg, kept)` row.
fn assert_kept(world: &World, store: StoreId, cases: &[(&str, &str, &QueryCfg, bool)]) {
    for &(case, tag, cfg, want) in cases {
        assert_eq!(kept(world, store, tag, cfg).unwrap(), want, "{case}");
    }
}

/// An item with a mod line naming each `"<text>@<slot>"` of `mods`, matched exactly: the tag
/// passes both normalised.
#[derive(Debug, Default)]
struct FakeItem {
    name: &'static str,
    rarity: Option<&'static str>,
    corrupted: bool,
    jewel: bool,
    mods: &'static [&'static str],
}

impl EquippedItem for FakeItem {
    fn name(&self) -> &str {
        self.name
    }

    fn rarity(&self) -> Option<&str> {
        self.rarity
    }

    fn is_corrupted(&self) -> bool {
        self.corrupted
    }

    fn is_jewel(&self) -> bool {
        self.jewel
    }

    fn has_mod_text(&self, text: &str, slot: &str) -> bool {
        self.mods.contains(&format!("{text}@{slot}").as_str())
    }
}

fn items(entries: Vec<(&str, FakeItem)>) -> ItemList {
    let mut list = ItemList::default();
    for (slot, item) in entries {
        list.insert(slot.into(), Arc::new(item));
    }
    list
}

fn table(edit: impl FnOnce(&mut QueryCfg)) -> QueryCfg {
    let mut cfg = QueryCfg::table();
    edit(&mut cfg);
    cfg
}

#[test]
fn eval_mod_socketed_in_needs_a_cfg_table_and_one_field_it_reads() {
    let (world, _, store) = world();
    let nil = QueryCfg::default();
    let weapon = table(|cfg| cfg.skill.slot_name = Some("Weapon 1".into()));
    assert_kept(
        &world,
        store,
        &[
            (
                "nil cfg, neg",
                r#"{"type":"SocketedIn","slotName":"Weapon 1","neg":true}"#,
                &nil,
                false,
            ),
            (
                "sockets alone",
                r#"{"type":"SocketedIn","sockets":"all"}"#,
                &weapon,
                false,
            ),
            (
                "slot name",
                r#"{"type":"SocketedIn","slotName":"Weapon 1"}"#,
                &weapon,
                true,
            ),
            (
                "other slot",
                r#"{"type":"SocketedIn","slotName":"Weapon 2"}"#,
                &weapon,
                false,
            ),
            (
                "slot type matches whatever the name",
                r#"{"type":"SocketedIn","slotType":"Ring","slotName":"Weapon 2"}"#,
                &weapon,
                true,
            ),
        ],
    );
}

/// Runs each `(case, fields, cfg, kept)` row on a tag of `kind` with the canon `fields`.
fn assert_rows(world: &World, store: StoreId, kind: &str, rows: &[(&str, &str, &QueryCfg, bool)]) {
    for &(case, fields, cfg, want) in rows {
        let tag = format!(r#"{{"type":"{kind}",{fields}}}"#);
        assert_eq!(kept(world, store, &tag, cfg).unwrap(), want, "{case}");
    }
}

/// A cfg for a red gem in socket 2 of an item with two red gems; with `gem`, a Vaal Fireball.
fn red(gem: bool) -> QueryCfg {
    table(|cfg| {
        if gem {
            let mut fireball = Gem::default();
            fireball.name = "Vaal Fireball".into();
            fireball.tags = ["fire".into(), "grants_active_skill".into()].into();
            cfg.skill.gem = Some(fireball);
        }
        cfg.skill.socket_color = Some("R".into());
        cfg.skill.socket = Some(2.0);
        cfg.skill.strength_gems = 2.0;
    })
}

#[test]
fn eval_mod_socketed_in_keyword_reads_the_gem_type() {
    let (world, _, store) = world();
    let red = red(true);
    let none = QueryCfg::table();
    let rows = [
        ("name without vaal", r#""keyword":"fireball""#, &red, true),
        ("full name", r#""keyword":"vaal fireball""#, &red, true),
        ("elemental", r#""keyword":"elemental""#, &red, true),
        ("active skill", r#""keyword":"active skill""#, &red, true),
        ("missing tag", r#""keyword":"cold""#, &red, false),
        ("no gem", r#""keyword":"all""#, &none, false),
        (
            "keyword over colour",
            r#""keyword":"fire","socketColor":"G""#,
            &red,
            true,
        ),
    ];
    assert_rows(&world, store, "SocketedIn", &rows);
}

#[test]
fn eval_mod_socketed_in_reads_colour_and_sockets() {
    let (world, _, store) = world();
    let red = red(false);
    let mixed = table(|cfg| {
        cfg.skill.socket_color = Some("R".into());
        cfg.skill.strength_gems = 2.0;
        cfg.skill.dexterity_gems = 1.0;
    });
    let none = QueryCfg::table();
    let rows = [
        ("colour", r#""socketColor":"R""#, &red, true),
        ("other colour", r#""socketColor":"G""#, &red, false),
        (
            "all red",
            r#""socketColor":"R","sockets":"all""#,
            &red,
            true,
        ),
        (
            "not all red",
            r#""socketColor":"R","sockets":"all""#,
            &mixed,
            false,
        ),
        (
            "no gems",
            r#""socketColor":"R","sockets":"all""#,
            &none,
            false,
        ),
        (
            "socket listed",
            r#""socketColor":"R","sockets":[1,2]"#,
            &red,
            true,
        ),
        (
            "socket unlisted",
            r#""socketColor":"R","sockets":[3]"#,
            &red,
            false,
        ),
        (
            "no socket drops even negated",
            r#""socketColor":"R","sockets":[3],"neg":true"#,
            &mixed,
            false,
        ),
        ("fewer red", r#""socketColor":"R","sockets":3"#, &red, true),
        (
            "not fewer red",
            r#""socketColor":"R","sockets":2"#,
            &red,
            false,
        ),
        (
            "negated match",
            r#""socketColor":"R","sockets":3,"neg":true"#,
            &red,
            false,
        ),
        (
            "negated miss",
            r#""socketColor":"G","sockets":"all","neg":true"#,
            &red,
            true,
        ),
    ];
    assert_rows(&world, store, "SocketedIn", &rows);
}

#[test]
fn eval_mod_item_condition_without_an_item_list_keeps_only_a_negated_mod() {
    let (world, _, store) = world();
    let none = QueryCfg::default();
    let helmet = r#"{"type":"ItemCondition","itemSlot":"Helmet","rarityCond":"RARE"}"#;
    let no_helmet =
        r#"{"type":"ItemCondition","itemSlot":"Helmet","rarityCond":"RARE","neg":true}"#;
    assert_kept(
        &world,
        store,
        &[
            ("no item list", helmet, &none, false),
            ("no item list, neg", no_helmet, &none, true),
        ],
    );
}

/// A rare body armour with a life mod, a Kalandra's Touch in ring 1 and a corrupted magic ring 2.
fn equipped() -> ItemList {
    items(vec![
        (
            "Body Armour",
            FakeItem {
                name: "Doom Song",
                rarity: Some("RARE"),
                mods: &["life@body armour"],
                ..FakeItem::default()
            },
        ),
        (
            "Ring 1",
            FakeItem {
                name: "Kalandra's Touch",
                rarity: Some("UNIQUE"),
                ..FakeItem::default()
            },
        ),
        (
            "Ring 2",
            FakeItem {
                name: "Stone Ring",
                rarity: Some("MAGIC"),
                corrupted: true,
                mods: &["life@ring 1", "life@ring 2"],
                ..FakeItem::default()
            },
        ),
    ])
}

#[test]
fn eval_mod_item_condition_reads_one_slot_with_kalandra_and_cfg_fallback() {
    let (mut world, actor, store) = world();
    world.set_items(actor, equipped()).unwrap();
    let none = QueryCfg::default();
    let spare = table(|cfg| {
        cfg.item = Some(Arc::new(FakeItem {
            name: "Spare",
            rarity: Some("RARE"),
            ..FakeItem::default()
        }));
    });
    let rows = [
        (
            "slot normalised",
            r#""itemSlot":"  BODY armour ","searchCond":"LIFE""#,
            &none,
            true,
        ),
        (
            "rarity",
            r#""itemSlot":"Body Armour","rarityCond":"RARE""#,
            &none,
            true,
        ),
        (
            "empty slot",
            r#""itemSlot":"Helmet","rarityCond":"RARE""#,
            &none,
            false,
        ),
        (
            "empty slot, neg",
            r#""itemSlot":"Helmet","rarityCond":"MAGIC","neg":true"#,
            &none,
            true,
        ),
        (
            "cfg item",
            r#""itemSlot":"Helmet","rarityCond":"RARE""#,
            &spare,
            true,
        ),
        (
            "kalandra reads the other ring",
            r#""itemSlot":"Ring 1","rarityCond":"MAGIC""#,
            &none,
            true,
        ),
        (
            "both rings, kalandra copies the other",
            r#""itemSlot":"ring","bothSlots":true,"corruptedCond":true"#,
            &none,
            true,
        ),
        (
            "both rings searched under their slots in lower case",
            r#""itemSlot":"RING","bothSlots":true,"searchCond":"Life""#,
            &none,
            true,
        ),
        (
            "both amulets missing",
            r#""itemSlot":"Amulet","bothSlots":true,"neg":true"#,
            &none,
            true,
        ),
    ];
    assert_rows(&world, store, "ItemCondition", &rows);
}

#[test]
fn eval_mod_item_condition_all_slots_skips_self_and_jewels() {
    let (mut world, actor, store) = world();
    let all = r#"{"type":"ItemCondition","itemSlot":"Gloves","allSlots":true,"searchCond":"life","excludeSelf":true}"#;
    let cfg = QueryCfg::default();
    assert!(matches!(
        kept(&world, store, all, &cfg),
        Err(Error::NoItemList)
    ));
    let list = items(vec![
        (
            "Gloves",
            FakeItem {
                name: "Grip",
                ..FakeItem::default()
            },
        ),
        (
            "Boots",
            FakeItem {
                name: "Stride",
                mods: &["life@boots"],
                ..FakeItem::default()
            },
        ),
        (
            "Jewel 1",
            FakeItem {
                name: "Gloom",
                jewel: true,
                ..FakeItem::default()
            },
        ),
    ]);
    world.set_items(actor, list).unwrap();
    let with_self =
        r#"{"type":"ItemCondition","itemSlot":"Gloves","allSlots":true,"searchCond":"life"}"#;
    assert_kept(
        &world,
        store,
        &[
            ("self and jewel skipped", all, &cfg, true),
            ("self read", with_self, &cfg, false),
        ],
    );
}

#[test]
fn eval_mod_monster_tag_reads_the_actors_minion_tags() {
    let (mut world, actor, store) = world();
    let cfg = QueryCfg::default();
    let beast = r#"{"type":"MonsterTag","monsterTag":"BEAST"}"#;
    let not_demon = r#"{"type":"MonsterTag","monsterTagList":["Demon","Construct"],"neg":true}"#;
    assert_kept(
        &world,
        store,
        &[
            ("no minion data", beast, &cfg, false),
            ("no minion data, neg", not_demon, &cfg, false),
        ],
    );
    world
        .set_monster_tags(actor, ["Undead".into(), "beast".into()].into())
        .unwrap();
    let undead = r#"{"type":"MonsterTag","monsterTagList":["Demon","undead"]}"#;
    assert_kept(
        &world,
        store,
        &[
            ("case-insensitive", beast, &cfg, true),
            ("listed", undead, &cfg, true),
            ("negated miss", not_demon, &cfg, true),
        ],
    );
}
