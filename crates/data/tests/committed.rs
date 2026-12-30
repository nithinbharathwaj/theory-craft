//! The committed data directory loads, holds what PLAN M1-01 and the manifest count, and the
//! loaded view matches the committed bytes.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use std::collections::BTreeMap;

use bitflags::Flags;

use tc_core::calc::damage::DamageType;
use tc_core::canon::{self, CanonKey, CanonValue};
use tc_core::model::{KeywordFlags, ModFlags, Modifier};
use tc_data::{
    Captured, ConfigEntry, ConfigInput, Control, Entry, FileName, GameData, MapPart, Node, NodeId,
    NodeKind, NodeOptions, ParserTables, PatternList, Skill,
};

#[test]
fn committed_lock_names_the_committed_data_directory() {
    let lock = std::fs::read_to_string(common::repo().join(tc_data::POB_LOCK)).unwrap();
    let path = tc_data::locked_data_path(&lock).unwrap();
    assert_eq!(common::repo().join(path), common::committed_dir());
}

fn files() -> BTreeMap<String, Vec<u8>> {
    common::read_files(&common::committed_dir())
}

fn load(files: &BTreeMap<String, Vec<u8>>) -> GameData {
    GameData::load(&files["manifest.json"], |path| {
        files.get(path).map(Vec::as_slice)
    })
    .unwrap()
}

fn count(data: &GameData, keep: impl Fn(&Node) -> bool) -> usize {
    data.nodes().iter().filter(|node| keep(node)).count()
}

fn encode(modifier: &Modifier) -> String {
    canon::encode(&CanonValue::from(modifier))
}

#[test]
fn committed_data_loads_with_the_counts_of_its_manifest() {
    let data = load(&files());
    let counts = data.manifest().counts;
    assert_eq!((counts.classes, counts.nodes), (10, 5422));
    assert_eq!((data.classes().len(), data.nodes().len()), (10, 5422));
    let dir = common::committed_dir();
    let name = dir.file_name().unwrap().to_str().unwrap();
    assert_eq!(name, format!("pob-{}", &data.manifest().pob_commit[..8]));
}

#[test]
fn committed_weapon_tables_hold_pobs_weapon_types_and_unarmed_weapons() {
    let data = load(&files());
    assert_eq!(data.weapon_types().len(), 20);
    let staff = data.weapon_type("Staff").unwrap();
    let staff = (
        staff.one_hand,
        staff.melee,
        &*staff.flag,
        staff.label.as_deref(),
    );
    assert_eq!(staff, (false, true, "Staff", Some("Quarterstaff")));
    assert_eq!(&*data.weapon_type("None").unwrap().flag, "Unarmed");
    assert!(data.weapon_type("Shield").is_none());
    let classes: Vec<_> = data.classes().iter().map(|class| class.id).collect();
    let unarmed: Vec<_> = classes
        .iter()
        .filter_map(|&id| data.unarmed_weapon(id))
        .collect();
    assert_eq!(unarmed.len(), classes.len());
    let warrior = data.unarmed_weapon(6).unwrap();
    let warrior = (
        &*warrior.weapon_type,
        warrior.attack_rate,
        warrior.crit_chance,
    );
    assert_eq!(warrior, ("None", 1.65, 5.0));
    let max = |class| data.unarmed_weapon(class).map(|weapon| weapon.physical_max);
    assert_eq!((max(6), max(1), max(5)), (Some(8.0), Some(5.0), None));
}

// Behaviour reference: src/Data/CharacterMeleeSkills.lua, src/Modules/Data.lua
// (lines 1130-1140) @ 868135ae
#[test]
fn committed_default_attacks_name_pobs_resolved_gems() {
    let data = load(&files());
    let gems = |main, off| {
        let attacks = data.default_attacks(main, off).unwrap();
        attacks
            .gems
            .iter()
            .map(Option::as_deref)
            .collect::<Vec<_>>()
    };
    let mace_mace = "Metadata/Items/Gems/SkillGemPlayerDefaultMaceMace";
    assert_eq!(gems("One Hand Mace", "One Hand Mace"), [Some(mace_mace)]);
    assert_eq!(gems("Two Hand Mace", "One Hand Mace"), [Some(mace_mace)]);
    assert_eq!(gems("Claw", "Claw"), [None]);
    assert_eq!(gems("Spear", "Unarmed").len(), 2);
    assert!(data.default_attacks("Unarmed", "Unarmed").is_none());
    assert_eq!(
        data.gem(mace_mace).map(|gem| &*gem.name),
        Some("Mace Strike")
    );
}

// Behaviour reference: src/Data/Minions.lua RaisedZombie and SummonedRagingSpirit,
// src/Data/Spectres.lua Cocoon3Spectre, src/Data/Skills/act_int.lua RaiseZombiePlayer @ 868135ae
#[test]
fn committed_minions_hold_pobs_minions_and_spectres() {
    let data = load(&files());
    assert_eq!(data.manifest().counts.minions, 641);
    assert_eq!(data.minions().len(), 641);
    let zombie = data.minion("RaisedZombie").unwrap();
    assert_eq!(
        (&*zombie.name, zombie.limit.as_deref()),
        ("Raised Zombie", Some("ActiveZombieLimit"))
    );
    assert_eq!(
        (
            zombie.life,
            zombie.damage,
            zombie.damage_spread,
            zombie.attack_time
        ),
        (0.7, 0.75, 0.3, 1.25)
    );
    assert_eq!(
        (zombie.energy_shield, zombie.armour, zombie.evasion),
        (None, None, None)
    );
    assert_eq!(zombie.main_hand.as_deref(), Some("One Hand Axe"));
    assert_eq!(&*zombie.skills, ["MinionMeleeStep".into()]);
    assert!(zombie.mods.is_empty());
    let spirit = data.minion("SummonedRagingSpirit").unwrap();
    let mods: Vec<String> = spirit.mods.iter().map(encode).collect();
    assert_eq!(
        mods,
        [
            r#"{"flags":1,"keywordFlags":0,"name":"Speed","source":"Minion:Raging Spirit","type":"MORE","value":40}"#
        ]
    );
    let cocoon = data
        .minion("Metadata/Monsters/LeagueAbyss/Lightless/Cocoon3Spectre")
        .unwrap();
    assert_eq!(
        (&*cocoon.name, cocoon.limit.as_deref()),
        ("Lightless Abomination", Some("ActiveSpectreLimit"))
    );
    assert_eq!(
        (cocoon.life, cocoon.armour, cocoon.damage),
        (2.2, Some(0.4), 2.2)
    );
    assert_eq!(
        (cocoon.resists.fire, cocoon.companion_resists.fire),
        (75.0, 50.0)
    );
    assert_eq!(cocoon.spectre_reservation, 90.0);
    let raise = data.skill("RaiseZombiePlayer").unwrap().unwrap();
    assert_eq!(&*raise.minion_list, ["RaisedZombie".into()]);
    let fireball = data.skill("FireballPlayer").unwrap().unwrap();
    assert!(fireball.minion_list.is_empty());
}

// Behaviour reference: src/Data/Costs.lua, src/Data/Misc.lua data.monsterLifeTable,
// src/Modules/Data.lua (lines 420-489) @ 868135ae
#[test]
fn committed_offence_tables_hold_pobs_costs_ailments_and_monster_life() {
    let data = load(&files());
    let costs: Vec<(&str, f64)> = data
        .costs()
        .iter()
        .map(|cost| (&*cost.resource, cost.divisor))
        .collect();
    assert_eq!(costs.len(), 19);
    assert_eq!(
        (costs[0], costs[9], costs[18]),
        (("Mana", 1.0), ("ManaPerMinute", 60.0), ("Soul", 1.0))
    );
    let life = data.cost("LifePercentPerMinute").unwrap();
    assert_eq!(
        (&*life.stat, life.divisor),
        ("base_life_cost_%_per_minute", 60.0)
    );
    let levels = [1, 2, 100, 101].map(|level| data.monster_life(level));
    assert_eq!(levels, [Some(15.0), Some(20.0), Some(56106.0), None]);
    let ailments = data.ailments();
    fn names(list: &[Box<str>]) -> Vec<&str> {
        list.iter().map(|name| &**name).collect()
    }
    assert_eq!(
        names(&ailments.types),
        ["Bleed", "Poison", "Ignite", "Chill", "Freeze", "Shock"]
    );
    assert_eq!(
        names(&ailments.elemental),
        ["Ignite", "Chill", "Freeze", "Shock"]
    );
    assert_eq!(names(&ailments.non_elemental), ["Bleed", "Poison"]);
    let chill = ailments.non_damaging("Chill").unwrap();
    assert_eq!(
        (
            chill.associated_type,
            chill.default,
            chill.min,
            chill.max,
            chill.duration
        ),
        (DamageType::Cold, Some(30.0), 30.0, 50.0, 8.0)
    );
    let freeze = ailments.non_damaging("Freeze").unwrap();
    assert_eq!(
        (freeze.default, freeze.min, freeze.max, freeze.precision),
        (None, 0.3, 3.0, 2)
    );
    assert_eq!(
        &*ailments.buildup("HeavyStun").unwrap().scales_from,
        DamageType::ALL
    );
    assert!(
        ailments
            .buildup("Electrocute")
            .unwrap()
            .scales_from
            .is_empty()
    );
    let poison = ailments.default_damage("Poison").unwrap();
    assert_eq!(
        (&*poison.scales_from, poison.damage_type),
        (
            &[DamageType::Physical, DamageType::Chaos][..],
            Some(DamageType::Chaos)
        )
    );
    assert_eq!(ailments.default_damage("Shock").unwrap().damage_type, None);
}

#[test]
fn committed_nodes_hold_the_dumped_kinds_options_and_flags() {
    let data = load(&files());
    let keystone = |node: &Node| node.kind == NodeKind::Keystone;
    assert_eq!(count(&data, keystone), 38);
    assert_eq!(
        count(&data, |node| keystone(node) && node.keystone_mod.is_some()),
        38
    );
    assert_eq!(count(&data, |node| node.ascendancy.is_some()), 506);
    let choices = |node: &Node| matches!(node.options, NodeOptions::Choices(_));
    assert_eq!(count(&data, |node| node.is_attribute), 305);
    assert_eq!(count(&data, |node| node.is_attribute && choices(node)), 305);
    let switchable = |node: &Node| matches!(node.options, NodeOptions::Switchable(_));
    assert_eq!(count(&data, switchable), 175);
    let variants = |node: &Node| matches!(node.options, NodeOptions::Variants(_));
    assert_eq!(count(&data, variants), 15);
    assert_eq!(count(&data, |node| node.options != NodeOptions::None), 495);
    let requirement = |node: &Node| node.variant_requirement;
    assert_eq!(count(&data, |node| requirement(node).is_some()), 16);
    let without_effect: Vec<u32> = data
        .nodes()
        .iter()
        .filter(|node| requirement(node).is_some_and(|req| req.effect.is_none()))
        .map(|node| node.id.get())
        .collect();
    assert_eq!(without_effect, [2714, 36093, 56149, 65349]);
    let free: Vec<u32> = data
        .nodes()
        .iter()
        .filter(|node| node.free_allocate)
        .map(|node| node.id.get())
        .collect();
    assert_eq!(
        free,
        [
            8415, 8478, 9988, 13437, 18262, 18378, 28254, 32805, 46444, 49122
        ]
    );
    let options: Vec<u32> = data
        .nodes()
        .iter()
        .filter(|node| node.multiple_choice_option)
        .map(|node| node.id.get())
        .collect();
    assert_eq!(options, [37, 1718, 49874]);
    let constrained = |node: &Node| !node.unlock_constraint.is_empty();
    assert_eq!(count(&data, constrained), 213);
    let hollowkeeper = data
        .nodes()
        .iter()
        .find(|node| node.id.get() == 42078)
        .unwrap();
    let constraint: Vec<u32> = hollowkeeper
        .unlock_constraint
        .iter()
        .map(|id| id.get())
        .collect();
    assert_eq!(constraint, [59657, 49356]);
}

#[test]
fn committed_nodes_have_their_string_ids_and_class_starts_their_classes() {
    let data = load(&files());
    assert_eq!(count(&data, |node| node.string_id.is_some()), 5422);
    let strength = data
        .nodes()
        .iter()
        .find(|node| node.string_id.as_deref() == Some("strength89"));
    assert_eq!(strength.map(|node| node.id.get()), Some(35426));
    let starts: Vec<(u32, &str, Vec<&str>)> = data
        .nodes()
        .iter()
        .filter(|node| !node.classes_start.is_empty())
        .map(|node| {
            let classes = node.classes_start.iter().map(|name| &**name).collect();
            (node.id.get(), node.string_id.as_deref().unwrap(), classes)
        })
        .collect();
    let want = [
        (44683, "six704", vec!["Shadow", "Monk"]),
        (47175, "marauder594", vec!["Marauder", "Warrior"]),
        (50459, "ranger596", vec!["Ranger", "Huntress"]),
        (50986, "duelist597", vec!["Duelist", "Mercenary"]),
        (54447, "witch595", vec!["Witch", "Sorceress"]),
        (61525, "templar598", vec!["Templar", "Druid"]),
    ];
    assert_eq!(starts, want);
    assert_eq!(count(&data, |node| node.kind == NodeKind::ClassStart), 6);
}

#[test]
fn committed_default_class_is_the_ranger_and_gems_are_found_by_game_id() {
    let data = load(&files());
    let id = data.default_class_id();
    let class = data.classes().iter().find(|class| class.id == id).unwrap();
    assert_eq!((id, &*class.name), (2, "Ranger"));
    let gem = |game_id| data.gem_by_game_id(game_id).map(|gem| &*gem.id);
    assert_eq!(
        gem("Metadata/Items/Gem/SupportGemAbidingHex"),
        Some("Metadata/Items/Gems/SkillGemAbidingHexSupport")
    );
    assert_eq!(gem("Metadata/Items/Gems/SkillGemAbidingHexSupport"), None);
    assert!(
        data.gems().iter().all(|g| gem(&g.game_id) == Some(&*g.id)),
        "a gem is not found by its own game id"
    );
}

#[test]
fn committed_switchable_nodes_are_keyed_by_class_or_ascendancy() {
    let data = load(&files());
    let node = data.node(NodeId::new(1755)).unwrap();
    let NodeOptions::Switchable(named) = &node.options else {
        panic!("node 1755 is not switchable");
    };
    let names: Vec<&str> = named.iter().map(|(name, _)| &**name).collect();
    assert_eq!(names, ["Witch"]);
    let witch = node.switched_to("Witch", Some("Abyssal Lich"));
    assert!(std::ptr::eq(witch.unwrap(), &named[0].1));
    assert!(node.switched_to("Sorceress", Some("Stormweaver")).is_none());
    let by_ascendancy = data.nodes().iter().find(|node| {
        matches!(&node.options, NodeOptions::Switchable(named) if named[0].0.as_ref() == "Abyssal Lich")
    });
    let lich = by_ascendancy.unwrap();
    assert!(lich.switched_to("Witch", Some("Abyssal Lich")).is_some());
    assert!(lich.switched_to("Witch", Some("Lich")).is_none());
}

#[test]
fn committed_node_mods_load_as_the_bytes_of_their_records() {
    let files = files();
    let data = load(&files);
    let path = &data.manifest().file(FileName::Nodes).unwrap().path;
    let text = std::str::from_utf8(&files[path]).unwrap();
    let field = |record: &CanonValue, name: &str| match record {
        CanonValue::Object(fields) => fields.get(&CanonKey::Str(name.to_owned())).cloned(),
        _ => None,
    };
    for (line, node) in text.lines().zip(data.nodes()) {
        let record = canon::decode(line.as_bytes()).unwrap();
        let mods: Vec<String> = match field(&record, "modList").unwrap() {
            CanonValue::Array(items) => items.iter().map(canon::encode).collect(),
            CanonValue::Empty => Vec::new(),
            other => panic!("node {}: modList is {other:?}", node.id),
        };
        let loaded: Vec<String> = node.mods.iter().map(encode).collect();
        assert_eq!(loaded, mods, "node {}", node.id);
        let keystone = field(&record, "keystoneMod").map(|value| canon::encode(&value));
        assert_eq!(
            node.keystone_mod.as_ref().map(encode),
            keystone,
            "node {}",
            node.id
        );
    }
}

#[test]
fn committed_config_defaults_hold_the_new_build_config() {
    let data = load(&files());
    let defaults = data.config_defaults();
    assert_eq!(defaults.enemy_level, 82);
    assert_eq!((defaults.player.len(), defaults.enemy.len()), (53, 21));
    assert_eq!(defaults.placeholders.get("enemyLevel"), Some(&82.0));
    assert!(!defaults.inputs.is_empty());
}

#[test]
fn committed_ascendancies_options_and_armour_flags_have_their_ids() {
    let data = load(&files());
    let ascendancies = data
        .classes()
        .iter()
        .flat_map(|class| class.ascendancies.iter());
    let internal: Vec<_> = ascendancies
        .filter_map(|a| a.internal_id.as_deref())
        .collect();
    assert!(internal.contains(&"Witch1"), "{internal:?}");
    assert_eq!(count(&data, |node| node.apply_to_armour), 0);
    let switch = data.node(NodeId::new(64299)).unwrap();
    let druid = switch.switched_to("Druid", None).unwrap();
    assert_eq!(druid.id, Some(NodeId::new(56845)));
    let options_without_ids = data
        .nodes()
        .iter()
        .flat_map(|node| node.options.iter())
        .filter(|option| option.id.is_none())
        .count();
    // The six Abyssal Lich options of node 59 and its kin change only the frame, and the 47
    // options of the 15 variant nodes take their node's id: none has an id of its own.
    assert_eq!(options_without_ids, 6 + 47);
}

/// The determinism argument of design note 0003 §3.3 holds for node ids of 3 and up: smaller
/// keys can land in a LuaJIT table's array part when it rehashes.
#[test]
fn committed_node_ids_are_at_least_3() {
    let data = load(&files());
    assert_eq!(count(&data, |node| node.id.get() < 3), 0);
}

#[test]
fn committed_item_data_loads_with_the_counts_of_its_manifest() {
    let data = load(&files());
    let counts = data.manifest().counts;
    let listed = (
        counts.bases,
        counts.uniques,
        counts.rares,
        counts.item_mods,
        counts.runes,
    );
    assert_eq!(listed, (1910, 443, 118, 10515, 318));
    let loaded = (
        data.item_bases().len(),
        data.uniques().len(),
        data.rares().len(),
        data.item_mods().len(),
        data.runes().len(),
    );
    assert_eq!(loaded, listed);
}

#[test]
fn committed_item_data_is_in_its_documented_order() {
    let data = load(&files());
    let ids: Vec<&str> = data.item_bases().iter().map(|base| &*base.id).collect();
    assert!(ids.is_sorted(), "item bases are not ascending by id");
    let lists: Vec<&str> = data.uniques().iter().map(|unique| &*unique.list).collect();
    assert!(lists.is_sorted(), "uniques are not grouped by list name");
    let generated = lists.iter().filter(|list| **list == "generated").count();
    assert_eq!(generated, 8);
    let mods: Vec<(&str, &str)> = data
        .item_mods()
        .iter()
        .map(|item_mod| (&*item_mod.set, &*item_mod.id))
        .collect();
    assert!(mods.is_sorted(), "item mods are not by set, then id");
    assert!(mods.iter().all(|(set, _)| *set != "Runes"));
    let names: Vec<&str> = data.runes().iter().map(|rune| &*rune.name).collect();
    assert!(names.is_sorted(), "runes are not ascending by name");
    assert!(names.contains(&"Adept Rune"), "{names:?}");
}

#[test]
fn committed_skill_data_loads_with_the_counts_of_its_manifest() {
    let data = load(&files());
    let counts = data.manifest().counts;
    let listed = (
        counts.skills,
        counts.gems,
        counts.skill_stat_map,
        counts.functions,
    );
    assert_eq!(listed, (1842, 1244, 1015, 15 + 553 + 1728));
    let loaded = (
        data.skill_ids().count(),
        data.gems().len(),
        data.skill_stat_map().len(),
        data.functions().len(),
    );
    assert_eq!(loaded, listed);
}

#[test]
fn committed_stat_map_has_two_invalid_mods_and_typed_templates() {
    let data = load(&files());
    let map = data.skill_stat_map();
    let invalid: Vec<(&str, &str)> = map
        .iter()
        .flat_map(|(stat, mapping)| mapping.parts.iter().map(move |part| (stat, part)))
        .filter_map(|(stat, part)| match part {
            MapPart::Invalid { path, .. } => Some((stat, path.as_str())),
            MapPart::Mod(_) | MapPart::Group { .. } => None,
        })
        .collect();
    assert_eq!(
        invalid,
        [
            ("cannot_be_stunned_while_leeching", "/flags"),
            ("spell_damage_+%_per_10_int", "/#1"),
        ]
    );
    let arrows = map.get("base_number_of_arrows").unwrap();
    assert_eq!(arrows.scale.base, Some(-1.0));
    let MapPart::Group { mods, scale } =
        &map.get("ancestral_slam_interval_duration").unwrap().parts[0]
    else {
        panic!("not a group");
    };
    assert_eq!((mods.len(), scale.div), (1, Some(1000.0)));
    assert_eq!(
        map.get("skill_can_fire_arrows")
            .unwrap()
            .skill_flag
            .as_deref(),
        Some("arrow")
    );
}

/// Every skill and stat set stat map is valid, and 30 skills take a global effect from the skill
/// stat map beside the 114 whose own mods have one (design note 0008 §2).
#[test]
fn committed_skill_stat_maps_are_valid_and_global_effects_include_inherited_ones() {
    let data = load(&files());
    let skills: Vec<Skill> = data
        .skill_ids()
        .map(|id| data.skill(id).unwrap().unwrap())
        .collect();
    let invalid: Vec<String> = skills
        .iter()
        .flat_map(|skill| {
            let sets = skill.stat_sets.iter().enumerate();
            [(String::from("-"), &skill.stat_map)]
                .into_iter()
                .chain(sets.map(|(i, set)| (i.to_string(), &set.stat_map)))
                .flat_map(move |(set, map)| {
                    map.iter()
                        .flat_map(|(stat, mapping)| mapping.parts.iter().map(move |p| (stat, p)))
                        .filter_map(move |(stat, part)| match part {
                            MapPart::Invalid { path, .. } => {
                                Some(format!("{} {set} {stat} {}", skill.id, path.as_str()))
                            }
                            MapPart::Mod(_) | MapPart::Group { .. } => None,
                        })
                })
        })
        .collect();
    assert_eq!(invalid, Vec::<String>::new());
    let global: Vec<&str> = skills
        .iter()
        .filter(|skill| skill.has_global_effect)
        .map(|skill| &*skill.id)
        .collect();
    assert_eq!(global.len(), 114 + 30);
    for id in [
        "PrimalStrikesPlayer",
        "StaffConsecratePlayer",
        "SupportRagePlayer",
    ] {
        assert!(global.contains(&id), "{id}");
    }
}

#[test]
fn committed_skills_read_gems_grant_known_skills_and_functions_are_skill_keys() {
    let data = load(&files());
    let skills: Vec<&str> = data.skill_ids().collect();
    let gems: Vec<&str> = data.gems().iter().map(|gem| &*gem.id).collect();
    assert!(gems.is_sorted(), "gems are not ascending by id");
    let unknown: Vec<&str> = data
        .gems()
        .iter()
        .flat_map(|gem| gem.skills.iter().chain([&gem.granted_effect]))
        .map(|id| &**id)
        .filter(|id| skills.binary_search(id).is_err())
        .collect();
    assert_eq!(unknown, Vec::<&str>::new());
    let additional = data
        .gems()
        .iter()
        .map(|gem| gem.additional_granted_effects.len());
    assert_eq!(additional.sum::<usize>(), 283);
    let cluster = data
        .gems()
        .iter()
        .find(|gem| &*gem.granted_effect == "ClusterTrapThrowPlayer");
    let cluster = &*cluster.unwrap().additional_granted_effects;
    assert_eq!(cluster, [Box::from("ClusterTrapPlayer")]);
    let supports = skills
        .iter()
        .filter(|id| data.skill(id).unwrap().unwrap().support)
        .count();
    assert_eq!(supports, 697);
    let stats: Vec<&str> = data.skill_stat_map().iter().map(|(stat, _)| stat).collect();
    assert!(stats.is_sorted(), "stat map is not ascending by stat");
    let keys: Vec<&str> = data.functions().iter().map(|f| &*f.key).collect();
    assert!(keys.is_sorted(), "functions are not ascending by key");
    let of_skills: Vec<_> = data
        .functions()
        .iter()
        .filter(|function| {
            !["parser:", "local:", "configOption:"]
                .iter()
                .any(|prefix| function.key.starts_with(prefix))
        })
        .collect();
    let skill_keys: Vec<&str> = of_skills.iter().map(|f| &*f.key).collect();
    let every_skill: Vec<Skill> = skills
        .iter()
        .map(|id| data.skill(id).unwrap().unwrap())
        .collect();
    let pre_damage: Vec<&str> = every_skill
        .iter()
        .filter_map(|skill| skill.pre_damage.as_ref().map(|f| &*f.key))
        .collect();
    assert_eq!(
        pre_damage, skill_keys,
        "every skill function is a skill's preDamageFunc"
    );
    for function in of_skills {
        let skill = function
            .key
            .strip_prefix("skill:")
            .and_then(|rest| rest.split_once('/'))
            .map(|(id, _)| id);
        assert!(
            skill.is_some_and(|id| skills.binary_search(&id).is_ok()),
            "{}",
            function.key
        );
        assert!(
            function.site.starts_with("Data/Skills/"),
            "{}",
            function.site
        );
    }
}

#[test]
fn committed_parser_files_hold_the_entries_their_manifest_counts() {
    let files = files();
    let data = load(&files);
    let parser = &data.manifest().parser;
    let patterns = data.manifest().file(FileName::ParserPatterns).unwrap();
    let mut found = BTreeMap::new();
    for line in std::str::from_utf8(&files[&patterns.path]).unwrap().lines() {
        let record: serde_json::Value = serde_json::from_str(line).unwrap();
        let list: PatternList = serde_json::from_value(record["list"].clone()).unwrap();
        *found.entry(list).or_insert(0) += 1;
    }
    assert_eq!(found, parser.counts);
    assert_eq!(parser.counts[&PatternList::Special], 2721);
    assert_eq!(found.values().sum::<usize>(), 7874);
    let parser_functions = data
        .functions()
        .iter()
        .filter(|f| f.key.starts_with("parser:"));
    assert!(
        parser_functions
            .clone()
            .all(|f| f.site.starts_with("Modules/ModParser.lua:"))
    );
    // The 1,678 functions of the tables and the 30 jewel closures they wrap; the 20 helpers they
    // share are keyed `local:`.
    assert_eq!(parser_functions.count(), 1708);
    let helpers = data
        .functions()
        .iter()
        .filter(|f| f.key.starts_with("local:"));
    assert_eq!(helpers.count(), 20);
}

#[test]
fn committed_parser_tables_load_with_every_function_bound_to_its_record() {
    let files = files();
    let data = load(&files);
    let tables =
        ParserTables::load(data.manifest(), |path| files.get(path).map(Vec::as_slice)).unwrap();
    assert_eq!(tables.specials.len(), 2721);
    assert_eq!(tables.forms.len(), 96);
    let tornado = "^tornado shot fires an additional secondary projectile$";
    let Some(Entry::Static(mods)) = tables.specials.get(tornado) else {
        panic!("{tornado}: {:?}", tables.specials.get(tornado));
    };
    let [tornado_mod] = &mods[..] else {
        panic!("{tornado}: {mods:?}");
    };
    assert!(tornado_mod.visible().is_empty());
    let slots: Vec<bool> = tornado_mod.slots().map(|slot| slot.is_some()).collect();
    assert_eq!(slots, [false, true]);
    let functions = (tables.specials.entries().iter().map(|(_, entry)| entry)).filter_map(
        |entry| match entry {
            Entry::Function(handler) => Some(handler),
            _ => None,
        },
    );
    let mut bound = 0;
    for handler in functions {
        assert!(
            handler.site.starts_with("Modules/ModParser.lua:"),
            "{}",
            handler.key
        );
        assert_eq!(handler.source_digest.len(), 16, "{}", handler.key);
        bound += 1;
    }
    assert_eq!(bound, 1385);
    assert_eq!(tables.functions.len(), 1728);
    let reached = (tables.functions.values()).flat_map(|function| {
        function
            .upvalues
            .iter()
            .filter_map(|upvalue| match &upvalue.value {
                Captured::Value(CanonValue::Function { key, .. }) => Some(key.as_str()),
                _ => None,
            })
    });
    for key in reached {
        assert!(tables.functions.contains_key(key), "{key}");
    }
    assert_eq!(tables.jewel_funcs.len(), 125);
    let closures = tables.jewel_funcs.entries().iter().filter(|(_, jewel)| {
        jewel.func.upvalues.iter().any(|upvalue| {
            matches!(&upvalue.value, Captured::Value(CanonValue::Function { key, .. })
                if key.ends_with("/upvalue:v"))
        })
    });
    assert_eq!(closures.count(), 30);
    assert_eq!(
        (
            tables.gem_id_lookup.len(),
            tables.triggered_gem_id_lookup.len(),
            tables.conquerors.len()
        ),
        (1228, 11, 8)
    );
    assert_eq!(tables.gem_for_base_name.len(), 658);
    let ailments: Vec<&str> = tables
        .non_damaging_ailment_types
        .iter()
        .map(AsRef::as_ref)
        .collect();
    assert_eq!(ailments, ["Chill", "Freeze", "Shock"]);
}

/// PoB's constant `name` as the model spells it: `MeleeHit` is `MELEE_HIT`, `Weapon1H` is
/// `WEAPON_1H`.
fn constant(name: &str) -> String {
    let mut constant = String::new();
    let mut previous: Option<char> = None;
    for c in name.chars() {
        if previous.is_some_and(|p| {
            (c.is_ascii_uppercase() && p.is_ascii_lowercase())
                || (c.is_ascii_digit() && p.is_ascii_alphabetic())
        }) {
            constant.push('_');
        }
        constant.push(c.to_ascii_uppercase());
        previous = Some(c);
    }
    constant
}

/// The model's constants of `F`, masks included.
fn constants<F: Flags<Bits = u64>>() -> BTreeMap<String, u64> {
    (F::FLAGS.iter())
        .map(|flag| (flag.name().to_owned(), flag.value().bits()))
        .collect()
}

#[test]
fn committed_flag_globals_equal_the_model_flag_constants() {
    let files = files();
    let data = load(&files);
    let tables =
        ParserTables::load(data.manifest(), |path| files.get(path).map(Vec::as_slice)).unwrap();
    let dumped = |table: &str| -> BTreeMap<String, u64> {
        (tables.enums[table].iter())
            .map(|(name, &value)| (constant(name), value))
            .collect()
    };
    assert_eq!(dumped("ModFlag"), constants::<ModFlags>());
    assert_eq!(dumped("KeywordFlag"), constants::<KeywordFlags>());
    assert_eq!(tables.enums["SkillType"].len(), 338);
}

#[test]
fn committed_config_options_are_pobs_sections_and_options_in_order() {
    let data = load(&files());
    let entries = data.config_options();
    assert_eq!(entries.len(), data.manifest().counts.config_options);
    assert_eq!(entries.len(), 675);
    let sections: Vec<(&str, u32)> = entries
        .iter()
        .filter_map(|entry| match entry {
            ConfigEntry::Section(section) => Some((&*section.title, section.column)),
            _ => None,
        })
        .collect();
    let want = [
        ("General", 1),
        ("Skill Options", 2),
        ("When In Combat", 1),
        ("For Effective DPS", 1),
        ("Enemy Stats", 2),
        ("Custom Modifiers", 1),
        ("Quest Rewards", 3),
    ];
    assert_eq!(sections, want);
    let labels = entries
        .iter()
        .filter(|e| matches!(e, ConfigEntry::Label(_)));
    assert_eq!(labels.count(), 92);
    let Some(ConfigEntry::Option(penalty)) = entries.get(1) else {
        panic!("{:?}", entries.get(1));
    };
    assert_eq!(&*penalty.var, "resistancePenalty");
    let Control::List {
        items,
        default_index: Some(7),
    } = &penalty.control
    else {
        panic!("{:?}", penalty.control);
    };
    assert_eq!(items[6].value, ConfigInput::Number(-60.0));
}

#[test]
fn committed_config_options_give_the_default_inputs_and_their_functions() {
    let data = load(&files());
    // A new config set holds each option's default state, or its list's default choice, and its
    // default placeholder; a later option of the same var overwrites an earlier one.
    let mut inputs = BTreeMap::new();
    let mut placeholders = BTreeMap::new();
    let mut applies = Vec::new();
    let mut repeats: BTreeMap<&str, usize> = BTreeMap::new();
    for entry in data.config_options() {
        let ConfigEntry::Option(option) = entry else {
            continue;
        };
        let state = match &option.control {
            Control::List {
                items,
                default_index: Some(index),
            } => Some(items[*index as usize - 1].value.clone()),
            _ => option.default_state.clone(),
        };
        match state {
            Some(state) => inputs.insert(&*option.var, state),
            None => inputs.remove(&*option.var),
        };
        match &option.default_placeholder {
            Some(ConfigInput::Number(n)) => placeholders.insert(&*option.var, *n),
            _ => placeholders.remove(&*option.var),
        };
        let repeat = repeats.entry(&option.var).or_default();
        *repeat += 1;
        let suffix = if *repeat > 1 {
            format!("#{repeat}")
        } else {
            String::new()
        };
        if let Some(apply) = &option.apply {
            let want = format!("configOption:{}{suffix}/apply", option.var);
            assert_eq!(&*apply.key, want);
            assert!(apply.site.starts_with("Modules/ConfigOptions.lua:"));
            applies.push(&*apply.key);
        }
    }
    let defaults = data.config_defaults();
    let want: BTreeMap<&str, ConfigInput> = (defaults.inputs.iter())
        .map(|(name, input)| (&**name, input.clone()))
        .collect();
    assert_eq!(inputs, want);
    // The default boss's apply function adds its enemy stats, overwriting one option's.
    for (name, n) in placeholders {
        let want = if name == "enemyPhysicalDamage" {
            965.0
        } else {
            n
        };
        assert_eq!(defaults.placeholders.get(name), Some(&want), "{name}");
    }
    assert_eq!(applies.len(), 550);
    let functions = data.functions().iter().map(|f| &*f.key);
    let keyed = functions.filter(|key| key.starts_with("configOption:"));
    assert_eq!(keyed.count(), 553);
    let repeated: Vec<_> = (repeats.into_iter()).filter(|(_, n)| *n > 1).collect();
    assert_eq!(repeated, [("conditionEnemyExitedPresenceRecently", 2)]);
}
