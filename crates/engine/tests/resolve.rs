//! `setup::resolve` against the committed game data: each rejection and its passing neighbour,
//! and the stats each allocated node takes.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use std::collections::BTreeMap;
use std::fs;
use std::sync::atomic::{AtomicUsize, Ordering};

use tc_build::{Build, WeaponSet};
use tc_core::budget::{BudgetLimits, Counter};
use tc_core::{ModSource, ParseResult, RequestBudget};
use tc_data::{EffectId, FileEntry, FileName, GameData, Manifest, NodeId, NodeOptions};
use tc_engine::setup::{AllocatedNode, Setup, resolve};
use tc_engine::{CalcError, InvalidBuild};

use common::{DATA, WITCH, Xml};

/// A build whose active spec has the attributes `spec` and the child elements `children`, after
/// the inactive specs `inactive`.
fn build(spec: &str, children: &str, inactive: &[&str]) -> Build {
    let spec_children = children;
    Xml {
        spec,
        spec_children,
        inactive,
        ..Xml::default()
    }
    .build()
}

fn resolved(build: &Build) -> Result<Setup<'static>, CalcError> {
    resolve(
        build,
        &DATA,
        DATA.oracle(),
        &mut RequestBudget::new(BudgetLimits::default()),
    )
}

fn rejection(build: &Build) -> InvalidBuild {
    match resolved(build) {
        Err(CalcError::InvalidBuild(invalid)) => invalid,
        other => panic!("{other:?}"),
    }
}

fn ids(setup: &Setup<'_>) -> Vec<u32> {
    setup
        .saved()
        .iter()
        .map(|node| node.node.id.get())
        .collect()
}

#[test]
fn resolve_witch_takes_her_start_node_and_the_saved_nodes_in_order() {
    let build = build(
        &format!(r#"{WITCH} nodes="1200,9999999,722,1200""#),
        "",
        &[],
    );
    let setup = resolved(&build).unwrap();
    assert_eq!(&*setup.class().name, "Witch");
    assert_eq!(setup.ascendancy().index, 0);
    assert_eq!(setup.class_start().node.id, NodeId::new(54447));
    assert!(setup.ascendancy_start().is_none());
    assert_eq!(ids(&setup), [1200, 722, 1200]);
    assert_eq!(setup.unknown(), [9_999_999]);
}

#[test]
fn resolve_ascendancy_takes_its_start_node() {
    let build = build(
        r#"classInternalId="1" ascendancyInternalId="Witch3b" nodes="""#,
        "",
        &[],
    );
    let setup = resolved(&build).unwrap();
    assert_eq!(&*setup.ascendancy().name, "Abyssal Lich");
    assert_eq!(
        setup.ascendancy_start().unwrap().node.id,
        NodeId::new(23710)
    );
}

#[test]
fn resolve_against_data_of_another_tree_version_is_rejected() {
    let dir = common::data_dir();
    let manifest = fs::read(dir.join("manifest.json")).unwrap();
    let mut files: BTreeMap<String, Vec<u8>> = Manifest::parse(&manifest)
        .unwrap()
        .files
        .into_iter()
        .map(|entry| (entry.path.clone(), fs::read(dir.join(&entry.path)).unwrap()))
        .collect();
    let old = Manifest::parse(&manifest)
        .unwrap()
        .files
        .into_iter()
        .find(|entry| entry.name == FileName::Tree)
        .unwrap();
    let tree = String::from_utf8(files.remove(&old.path).unwrap())
        .unwrap()
        .replacen(r#""treeVersion":"1_0""#, r#""treeVersion":"0_4""#, 1)
        .into_bytes();
    let new = FileEntry::new(FileName::Tree, &tree, old.records);
    let manifest = String::from_utf8(manifest)
        .unwrap()
        .replacen(r#""tree_version": "1_0""#, r#""tree_version": "0_4""#, 1)
        .replacen(&old.path, &new.path, 1)
        .replacen(&old.sha256, &new.sha256, 1);
    files.insert(new.path, tree);
    let data = GameData::load(manifest.as_bytes(), |path| {
        files.get(path).map(Vec::as_slice)
    })
    .unwrap();
    assert_eq!(data.manifest().tree_version, "0_4");
    let build = build(&format!(r#"{WITCH} nodes="""#), "", &[]);
    let err = resolve(&build, &data, data.oracle(), &mut RequestBudget::default()).unwrap_err();
    assert!(
        matches!(
            err,
            CalcError::InvalidBuild(InvalidBuild::TreeUnavailable { version: "1_0" })
        ),
        "{err:?}"
    );
}

#[test]
fn resolve_unknown_class_is_rejected() {
    let build = build(
        r#"classInternalId="5" ascendancyInternalId="" nodes="""#,
        "",
        &[],
    );
    assert_eq!(rejection(&build), InvalidBuild::UnknownClass { class: 5 });
}

#[test]
fn resolve_ascendancy_of_another_class_is_rejected() {
    let build = build(
        r#"classInternalId="1" ascendancyInternalId="Monk1" nodes="""#,
        "",
        &[],
    );
    assert_eq!(rejection(&build), InvalidBuild::UnknownAscendancy);
}

#[test]
fn resolve_inactive_spec_with_a_class_the_tree_lacks_is_rejected() {
    let inactive = [
        r#"treeVersion="1_0" classInternalId="1" ascendancyInternalId="""#,
        r#"treeVersion="1_0" classInternalId="5" classId="5" ascendancyInternalId="""#,
    ];
    let build = build(&format!(r#"{WITCH} nodes="""#), "", &inactive);
    assert_eq!(
        rejection(&build),
        InvalidBuild::InactiveSpecClass { index: 1 }
    );
}

#[test]
fn resolve_inactive_spec_whose_ascendancy_ends_absent_is_skipped() {
    let skipped =
        r#"treeVersion="1_0" classInternalId="5" classId="5" ascendancyInternalId="Nobody""#;
    let build = build(&format!(r#"{WITCH} nodes="""#), "", &[skipped]);
    assert!(resolved(&build).is_ok());
}

#[test]
fn resolve_inactive_spec_with_an_unreadable_legacy_class_is_rejected() {
    let unreadable = r#"treeVersion="1_0" classId="x" ascendClassId="0""#;
    let build = build(&format!(r#"{WITCH} nodes="""#), "", &[unreadable]);
    assert_eq!(
        rejection(&build),
        InvalidBuild::InactiveSpecClass { index: 0 }
    );
}

#[test]
fn resolve_inactive_spec_on_another_tree_is_rejected() {
    let old = r#"treeVersion="0_4" classInternalId="1" ascendancyInternalId="""#;
    let build = build(&format!(r#"{WITCH} nodes="""#), "", &[old]);
    assert_eq!(
        rejection(&build),
        InvalidBuild::InactiveSpecTree { index: 0 }
    );
}

#[test]
fn resolve_switchable_node_takes_the_option_of_the_class() {
    let build = build(&format!(r#"{WITCH} nodes="1755,1143""#), "", &[]);
    let setup = resolved(&build).unwrap();
    let [witch, druid] = setup.saved() else {
        panic!("{:?}", ids(&setup));
    };
    let option = witch.node.switched_to("Witch", None).unwrap();
    assert_eq!(witch.stats, &*option.stats);
    assert_eq!(witch.source, option.id.unwrap());
    assert_eq!(
        (druid.stats, druid.source),
        (&*druid.node.stats, druid.node.id)
    );
}

#[test]
fn resolve_attribute_override_takes_the_chosen_option_on_attribute_nodes_only() {
    let overrides = r#"<Overrides><AttributeOverride dexNodes="722,1143" intNodes="" strNodes=""/></Overrides>"#;
    let build = build(&format!(r#"{WITCH} nodes="722,1200,1143""#), overrides, &[]);
    let setup = resolved(&build).unwrap();
    let [chosen, plain, ignored] = setup.saved() else {
        panic!("{:?}", ids(&setup));
    };
    let NodeOptions::Choices(choices) = &chosen.node.options else {
        panic!("{:?}", chosen.node.options);
    };
    assert_eq!(chosen.stats, &*choices[1].stats);
    assert_eq!(chosen.source, NodeId::new(722));
    assert_eq!(plain.stats, &*plain.node.stats);
    assert_eq!(ignored.stats, &*ignored.node.stats);
}

#[test]
fn resolve_weapon_sets_apply_to_the_saved_nodes_they_name() {
    let sets = r#"<WeaponSet1 nodes="722,54447"/><WeaponSet2 nodes="1200"/>"#;
    let build = build(&format!(r#"{WITCH} nodes="722,1200,1140""#), sets, &[]);
    let setup = resolved(&build).unwrap();
    let sets: Vec<_> = setup.saved().iter().map(|node| node.weapon_set).collect();
    assert_eq!(
        sets,
        [Some(WeaponSet::First), Some(WeaponSet::Second), None]
    );
    assert_eq!(setup.class_start().weapon_set, None);
}

#[test]
fn resolve_charges_each_saved_node_before_reading_it() {
    let build = build(&format!(r#"{WITCH} nodes="722,1200,1140""#), "", &[]);
    let limits = BudgetLimits::default().with(Counter::Iterations, 2);
    let err = resolve(
        &build,
        &DATA,
        DATA.oracle(),
        &mut RequestBudget::new(limits),
    )
    .unwrap_err();
    assert!(
        matches!(&err, CalcError::BudgetExceeded(exceeded) if exceeded.counter == Counter::Iterations),
        "{err:?}"
    );
}

#[test]
fn resolve_second_prune_drops_a_node_whose_path_the_first_pruned() {
    // 44871-56216-9485 is a weapon set 1 path from the Witch start. 2254 (set 1) reaches it
    // through 60685 (both sets), which cannot path through set 1 nodes: the first prune keeps
    // 2254, visited before 60685, and drops 60685; the second drops 2254, and the last pass
    // counts the notables after it. The saved order is ascending, as PoB saves it.
    let build = build(
        &format!(r#"{WITCH} nodes="2254,9485,44871,56216,60685""#),
        r#"<WeaponSet1 nodes="2254,9485,44871,56216"/>"#,
        &[],
    );
    let setup = resolved(&build).unwrap();
    assert_eq!(setup.pruned(), [60685, 2254]);
    assert_eq!(setup.notables().all, 0);
    assert_eq!(setup.unsupported(), [] as [&str; 0]);
}

/// An Oracle with the saved nodes `nodes`.
fn oracle(nodes: &str) -> Build {
    build(
        &format!(r#"classInternalId="11" ascendancyInternalId="Druid1" nodes="{nodes}""#),
        "",
        &[],
    )
}

#[test]
fn resolve_with_an_allocate_from_radius_node_reports_the_prune_unsupported() {
    // Entwined Realities (32905), through Passive Points 11335 and 47190 and The Unseen Path
    // (5571) from the Oracle's start.
    let setup = resolved(&oracle("11335,5571,47190,32905")).unwrap();
    assert_eq!(setup.unsupported(), ["tree.allocate_from_radius"]);
    let setup = resolved(&oracle("11335,5571,47190")).unwrap();
    assert_eq!(setup.unsupported(), [] as [&str; 0]);
}

#[test]
fn resolve_prune_that_stores_nil_for_unallocated_unlocked_nodes_reports_it_unsupported() {
    // The Unseen Path (5571) with no path unlocks some 200 nodes, which its prune deallocates:
    // PoB creates their keys while it iterates the table.
    let setup = resolved(&oracle("5571")).unwrap();
    assert_eq!(setup.pruned(), [5571]);
    assert_eq!(setup.unsupported(), ["tree.unlock_constraint"]);
}

#[test]
fn resolve_prune_of_a_constraint_node_deallocates_what_it_unlocks() {
    // 42078 hangs off 59657, on a path from the Witch start, and is unlocked by 59657 and
    // 49356; 49356 is allocated with no path, so its prune takes 42078 with it.
    let path = "44871,56216,9485,60685,42736,4203,30555,53960,8975,61196,56045,11604,17088,16387,24958,41877,33463,58593,26556,59657";
    let build = build(&format!(r#"{WITCH} nodes="{path},42078,49356""#), "", &[]);
    let setup = resolved(&build).unwrap();
    let mut pruned = setup.pruned().to_vec();
    pruned.sort_unstable();
    assert_eq!(pruned, [42078, 49356]);
    assert_eq!(setup.unsupported(), [] as [&str; 0]);
}

#[test]
fn resolve_free_node_stays_without_a_path() {
    // Smith's Masterwork (9988) is free; a Warrior without the ascendancy keeps it.
    let build = build(
        r#"classInternalId="6" ascendancyInternalId="" nodes="9988""#,
        "",
        &[],
    );
    let setup = resolved(&build).unwrap();
    assert_eq!(setup.pruned(), [] as [u32; 0]);
    assert!(
        setup
            .allocated()
            .iter()
            .any(|node| node.node.id.get() == 9988)
    );
}

/// A Master at Arms with the saved nodes `nodes` and the spec children `children`. 42459 links
/// the ascendancy start to Lessons in War (635), whose variants the nodes linked to it require:
/// 9029 and 5252 Brinerot (20051), 52449 Redblade (19007), and the Warband nodes 2714, 36093,
/// 56149 and 65349 none.
fn master_at_arms(nodes: &str, children: &str) -> Setup<'static> {
    let spec = format!(r#"classInternalId="3" ascendancyInternalId="Duelist1" nodes="{nodes}""#);
    resolved(&build(&spec, children, &[])).unwrap()
}

/// Spec children with a `VariantOverride` of each `(node, effect)`.
fn overrides(pairs: &[(u32, u32)]) -> String {
    let overrides: String = pairs
        .iter()
        .map(|(node, effect)| format!(r#"<VariantOverride nodeId="{node}" effectId="{effect}"/>"#))
        .collect();
    format!("<Overrides>{overrides}</Overrides>")
}

fn variants(setup: &Setup<'_>) -> Vec<(u32, u32)> {
    setup
        .variants()
        .iter()
        .map(|(node, effect)| (node.get(), effect.get()))
        .collect()
}

fn allocated_node<'s>(setup: &'s Setup<'_>, id: u32) -> &'s AllocatedNode<'s> {
    setup
        .allocated()
        .iter()
        .find(|allocated| allocated.node.id.get() == id)
        .unwrap()
}

#[test]
fn resolve_variant_override_gives_the_node_its_variants_stats() {
    // Deadeye: Projectile Speed (61461), then Projectile Proximity Specialisation (42416) with
    // Point Blank (41875).
    let spec = r#"classInternalId="2" ascendancyInternalId="Ranger1" nodes="61461,42416""#;
    let setup = resolved(&build(spec, &overrides(&[(42416, 41875)]), &[])).unwrap();
    let node = allocated_node(&setup, 42416);
    let option = node.node.variant(EffectId::new(41875)).unwrap();
    assert_eq!((node.stats, node.mods()), (&*option.stats, &*option.mods));
    assert_eq!(node.source, NodeId::new(42416));
    assert!(node.keystone_mod.is_none());
    assert_eq!(variants(&setup), [(42416, 41875)]);
    assert_eq!(setup.pruned(), [] as [u32; 0]);
    assert_eq!(setup.unsupported(), [] as [&str; 0]);
}

#[test]
fn resolve_variant_overrides_keep_the_last_valid_one_of_each_node_allocated_or_not() {
    let children = overrides(&[
        (42416, 41875),
        (42416, 59542),
        (42416, 1),
        (61461, 41875),
        (9_999_999, 41875),
    ]);
    let spec = r#"classInternalId="2" ascendancyInternalId="Ranger1" nodes="61461""#;
    let setup = resolved(&build(spec, &children, &[])).unwrap();
    assert_eq!(variants(&setup), [(42416, 59542)]);
}

#[test]
fn resolve_conflicting_requirement_nodes_choose_no_variant_and_are_deallocated() {
    let setup = master_at_arms("42459,635,9029,52449", "");
    assert_eq!(variants(&setup), []);
    let lessons = allocated_node(&setup, 635);
    assert_eq!(lessons.stats, &*lessons.node.variant_listing);
    assert_eq!(setup.pruned(), [9029, 52449]);
    assert_eq!(setup.notables().all, 1);
    assert_eq!(setup.unsupported(), [] as [&str; 0]);
}

#[test]
fn resolve_ascendancy_variant_node_without_a_variant_takes_every_variants_grant() {
    let setup = master_at_arms("42459,635,9029,52449", "");
    let lessons = allocated_node(&setup, 635);
    let skills: Vec<String> = lessons
        .mods()
        .iter()
        .filter(|modifier| modifier.name.to_pob() == "ExtraSkill")
        .map(|modifier| format!("{:?}", modifier.value))
        .collect();
    assert_eq!(skills.len(), 3, "{skills:?}");
    assert!(
        skills
            .iter()
            .any(|skill| skill.contains("RedbladeForgePlayer")),
        "{skills:?}"
    );
}

#[test]
fn resolve_chosen_variant_without_stats_takes_no_other_variants_grant() {
    // Infiltrator: The Grand Heist (42151) set to Maligaro's Perfection (15108), which has no
    // stats.
    let spec =
        r#"classInternalId="4" ascendancyInternalId="Shadow2" nodes="13317,15622,49902,42151""#;
    let setup = resolved(&build(spec, &overrides(&[(42151, 15108)]), &[])).unwrap();
    assert_eq!(variants(&setup), [(42151, 15108)]);
    let heist = allocated_node(&setup, 42151);
    assert_eq!(heist.stats, [] as [Box<str>; 0]);
    assert_eq!(heist.mods(), []);
}

#[test]
fn resolve_free_allocate_variant_node_without_a_variant_keeps_its_own_stats() {
    // Clan Relics (22820) is no ascendancy node, so the load never parses its listing.
    let setup = resolved(&build(&format!(r#"{WITCH} nodes="22820""#), "", &[])).unwrap();
    let relics = allocated_node(&setup, 22820);
    assert!(!relics.node.variant_listing.is_empty());
    assert_eq!(relics.stats, &*relics.node.stats);
    assert_eq!(relics.mods(), &*relics.node.mods);
}

/// The oracle, counting the lines it is asked to parse.
struct Counting(AtomicUsize);

impl ModSource for Counting {
    fn parse(
        &self,
        line: &str,
        budget: &mut RequestBudget,
    ) -> Result<Option<ParseResult>, tc_core::Error> {
        self.0.fetch_add(1, Ordering::Relaxed);
        DATA.oracle().parse(line, budget)
    }
}

#[test]
fn resolve_parses_a_repeated_variant_nodes_listing_once() {
    let parses = |repeats: usize| {
        let nodes = ["42459"]
            .into_iter()
            .chain(std::iter::repeat_n("635", repeats))
            .collect::<Vec<_>>()
            .join(",");
        let spec =
            format!(r#"classInternalId="3" ascendancyInternalId="Duelist1" nodes="{nodes}""#);
        let source = Counting(AtomicUsize::new(0));
        let budget = &mut RequestBudget::new(BudgetLimits::default());
        let setup = resolve(&build(&spec, "", &[]), &DATA, &source, budget).unwrap();
        assert_eq!(setup.saved().len(), repeats + 1);
        source.0.into_inner()
    };
    let once = parses(1);
    assert!(once > 0);
    assert_eq!(parses(200), once);
}

#[test]
fn resolve_agreeing_requirement_nodes_infer_their_variant() {
    let setup = master_at_arms("42459,635,9029,5252", "");
    assert_eq!(variants(&setup), [(635, 20051)]);
    let lessons = allocated_node(&setup, 635);
    let option = lessons.node.variant(EffectId::new(20051)).unwrap();
    assert_eq!(lessons.stats, &*option.stats);
    assert_eq!(setup.pruned(), [] as [u32; 0]);
    assert_eq!(setup.notables().all, 3);
}

#[test]
fn resolve_variant_override_beats_the_requirement_nodes_votes() {
    let setup = master_at_arms("42459,635,9029,52449", &overrides(&[(635, 20051)]));
    assert_eq!(variants(&setup), [(635, 20051)]);
    assert_eq!(setup.pruned(), [52449]);
    assert_eq!(setup.notables().all, 2);
}

#[test]
fn resolve_requirement_nodes_without_an_effect_never_vote_and_go_before_the_prune() {
    // The Warband nodes require no effect, so they are deallocated in the first pass, before
    // the prune drops 1200, which no path reaches.
    let setup = master_at_arms("42459,635,2714,36093,56149,65349,1200", "");
    assert_eq!(variants(&setup), []);
    let mut warband = setup.pruned().to_vec();
    assert_eq!(warband.pop(), Some(1200));
    warband.sort_unstable();
    assert_eq!(warband, [2714, 36093, 56149, 65349]);
}

#[test]
fn resolve_unmet_requirement_node_on_the_tables_first_key_is_deallocated() {
    // 5252 (Brinerot) is the first key of this spec's node table; 635 is set to Redblade.
    let setup = master_at_arms("42459,635,5252", &overrides(&[(635, 19007)]));
    assert_eq!(setup.pruned(), [5252]);
    assert_eq!(variants(&setup), [(635, 19007)]);
    assert_eq!(setup.notables().all, 1);
}

#[test]
fn resolve_requirement_node_without_its_variant_node_casts_no_vote() {
    let setup = master_at_arms("42459,9029", "");
    assert_eq!(variants(&setup), []);
    assert_eq!(setup.pruned(), [9029]);
}

#[test]
fn resolve_pruned_variant_node_takes_its_requirement_nodes_and_its_variant() {
    let setup = master_at_arms("635,9029", &overrides(&[(635, 20051)]));
    let mut pruned = setup.pruned().to_vec();
    pruned.sort_unstable();
    assert_eq!(pruned, [635, 9029]);
    assert_eq!(variants(&setup), []);
}

// Pathfinder: Passive Points (12183), then Path Seeker (16433), whose Path of the
// Sorceress (12795) allocates from the Sorceress's start.
const PATH_SEEKER: &str =
    r#"classInternalId="2" ascendancyInternalId="Ranger3" nodes="12183,16433""#;

#[test]
fn resolve_with_an_alternate_class_start_variant_reports_it_unsupported() {
    let setup = resolved(&build(PATH_SEEKER, &overrides(&[(16433, 12795)]), &[])).unwrap();
    assert_eq!(setup.unsupported(), ["tree.alternate_class_start"]);
}

#[test]
fn resolve_override_on_a_multiple_choice_parent_imports_its_option_after_the_saved_nodes() {
    let setup = resolved(&build(PATH_SEEKER, &overrides(&[(16433, 12795)]), &[])).unwrap();
    assert_eq!(ids(&setup), [12183, 16433, 12795]);
    assert!(
        allocated(&setup).contains(&12795),
        "{:?}",
        allocated(&setup)
    );
}

#[test]
fn resolve_override_imports_no_option_beside_an_allocated_one_or_off_its_parent() {
    let both = r#"classInternalId="2" ascendancyInternalId="Ranger3" nodes="12183,16433,57253""#;
    let cases = [
        (both, &[(16433, 12795)][..], &[12183, 16433, 57253][..]),
        (
            PATH_SEEKER,
            &[(16433, 12795), (16433, 57253)],
            &[12183, 16433, 12795],
        ),
        (PATH_SEEKER, &[(12183, 12795)], &[12183, 16433]),
        (PATH_SEEKER, &[(16433, 1583)], &[12183, 16433]),
        (
            r#"classInternalId="2" ascendancyInternalId="Ranger3" nodes="12183""#,
            &[(16433, 12795)],
            &[12183],
        ),
    ];
    for (spec, pairs, want) in cases {
        let setup = resolved(&build(spec, &overrides(pairs), &[])).unwrap();
        assert_eq!(ids(&setup), want, "{spec} {pairs:?}");
    }
}

fn allocated(setup: &Setup<'_>) -> Vec<u32> {
    setup
        .allocated()
        .iter()
        .map(|node| node.node.id.get())
        .collect()
}

/// The stats the Pathfinder spec `nodes` gives attribute node 722 with an `other` override
/// to its Damage option, which Traveller's Wisdom (46454) unlocks.
fn damage_attribute(nodes: &str) -> (Vec<String>, Vec<String>) {
    let spec = format!(r#"classInternalId="2" ascendancyInternalId="Ranger3" nodes="{nodes}""#);
    let children = r#"<Overrides><AttributeOverride strNodes="" dexNodes="" intNodes=""><other id="722" dn="Damage"/></AttributeOverride></Overrides>"#;
    let setup = resolved(&build(&spec, children, &[])).unwrap();
    let node = setup
        .saved()
        .iter()
        .find(|node| node.node.id.get() == 722)
        .unwrap();
    let NodeOptions::Choices(choices) = &node.node.options else {
        panic!("{:?}", node.node.options);
    };
    let damage = choices
        .iter()
        .find(|option| option.name.as_deref() == Some("Damage"))
        .unwrap();
    let lines = |stats: &[Box<str>]| stats.iter().map(ToString::to_string).collect();
    (lines(node.stats), lines(&damage.stats))
}

#[test]
fn resolve_attribute_override_takes_an_option_its_allocated_node_unlocks() {
    let (got, damage) = damage_attribute("12183,16433,36676,46454,722");
    assert_eq!(got, damage);
}

#[test]
fn resolve_attribute_override_keeps_the_node_when_its_option_is_locked() {
    for nodes in ["12183,16433,36676,722", "12183,46454,722"] {
        let (got, _) = damage_attribute(nodes);
        assert_eq!(got, ["+5 to any Attribute"], "{nodes}");
    }
}

#[test]
fn resolve_without_an_alternate_class_start_variant_reports_nothing_unsupported() {
    let setup = resolved(&build(PATH_SEEKER, "", &[])).unwrap();
    assert_eq!(setup.unsupported(), [] as [&str; 0]);
}
