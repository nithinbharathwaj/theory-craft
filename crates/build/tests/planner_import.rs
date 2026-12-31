//! Importing BuildPlanner files against the committed game data, with hand-made allocations.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic)]
#![cfg(not(target_arch = "wasm32"))]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use tc_build::planner::{self, AscendancyWarning, Draft, PlannerImport};
use tc_build::{
    AscendancyId, Attribute, BuildError, ClassId, EffectId, Limits, NodeId, PlannerFault,
    VariantOverride, WeaponSet,
};
use tc_core::RequestBudget;
use tc_core::budget::{BudgetExceeded, BudgetLimits, Counter};
use tc_core::canon::{self, CanonKey, CanonValue};
use tc_data::{GameData, Manifest, NodeOptions};

fn data_dir() -> PathBuf {
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
    fs::read_dir(data)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| {
            path.file_name()
                .unwrap()
                .to_str()
                .unwrap()
                .starts_with("pob-")
        })
        .unwrap()
}

static DATA: LazyLock<GameData> = LazyLock::new(|| {
    let dir = data_dir();
    let manifest = fs::read(dir.join("manifest.json")).unwrap();
    let files: BTreeMap<String, Vec<u8>> = Manifest::parse(&manifest)
        .unwrap()
        .files
        .into_iter()
        .map(|entry| (entry.path.clone(), fs::read(dir.join(&entry.path)).unwrap()))
        .collect();
    GameData::load(&manifest, |path| files.get(path).map(Vec::as_slice)).unwrap()
});

fn try_draft(json: &[u8]) -> Result<Draft<'static>, BuildError> {
    let file = planner::read(json, &Limits::default(), &mut RequestBudget::default()).unwrap();
    planner::draft(&file, &DATA, &mut RequestBudget::default())
}

fn draft(json: &str) -> Draft<'static> {
    try_draft(json.as_bytes()).unwrap()
}

fn finish(draft: Draft<'static>, allocated: &[u32]) -> PlannerImport<'static> {
    draft
        .finish(
            &DATA,
            &ids(allocated),
            Vec::new(),
            &mut RequestBudget::default(),
        )
        .unwrap()
}

fn ids(ids: &[u32]) -> Vec<NodeId> {
    ids.iter().copied().map(NodeId).collect()
}

fn strings(texts: &[&str]) -> Vec<String> {
    texts.iter().map(|&text| text.to_owned()).collect()
}

#[test]
fn draft_known_passives_keep_first_occurrence_order_and_last_weapon_set() {
    let draft = draft(
        r#"{"name": "Plan", "ascendancy": "Witch2", "passives": [
            "energy_shield15", {"id": "intelligence21", "weapon_set": 1}, "nope", {}, {"id": 5},
            {"id": {}}, {"id": true}, "energy_shield15", {"id": "intelligence20", "weapon_set": "2"},
            {"id": "intelligence20"}]}"#,
    );
    let spec = draft.spec();
    assert_eq!(spec.class, ClassId(1));
    assert_eq!(spec.ascendancy, Some(AscendancyId("Witch2".to_owned())));
    assert_eq!(spec.nodes, ids(&[44871, 56216, 9485]));
    assert_eq!(
        spec.weapon_sets,
        BTreeMap::from([(NodeId(56216), WeaponSet::First)])
    );
    assert!(spec.attribute_overrides.is_empty() && spec.variant_overrides.is_empty());
    let import = finish(draft, &[]);
    assert_eq!(import.name.as_deref(), Some("Plan"));
    assert_eq!(
        import.warnings.unknown_passives,
        strings(&["nope", "nil", "5", "table", "true"])
    );
    assert_eq!(import.warnings.ascendancy, None);
    assert!(!import.warnings.replaced_invalid_utf8);
}

#[test]
fn draft_without_a_known_ascendancy_infers_the_class_of_a_new_build() {
    let cases = [
        (
            "no ascendancy, a witch node",
            r#""passives": ["energy_shield15"]"#,
            1,
            AscendancyWarning::Missing,
        ),
        (
            "ascendancy false",
            r#""ascendancy": false, "passives": ["energy_shield15"]"#,
            1,
            AscendancyWarning::Missing,
        ),
        (
            "unknown ascendancy",
            r#""ascendancy": "Witch9", "passives": ["energy_shield15"]"#,
            1,
            AscendancyWarning::Unknown {
                id: "Witch9".to_owned(),
            },
        ),
        (
            "number ascendancy",
            r#""ascendancy": 1, "passives": ["energy_shield15"]"#,
            1,
            AscendancyWarning::Unknown { id: "1".to_owned() },
        ),
        (
            "a start whose first name has no class",
            r#""passives": ["melee17"]"#,
            6,
            AscendancyWarning::Missing,
        ),
        (
            "the first class of a shared start",
            r#""passives": ["attack_speed25"]"#,
            4,
            AscendancyWarning::Missing,
        ),
        (
            "the default class over an earlier match",
            r#""passives": ["energy_shield15", "evasion11"]"#,
            2,
            AscendancyWarning::Missing,
        ),
        ("no passives", "", 2, AscendancyWarning::Missing),
    ];
    for (name, fields, class, warning) in cases {
        let draft = draft(&format!("{{{fields}}}"));
        assert_eq!(draft.spec().class, ClassId(class), "{name}");
        assert_eq!(draft.spec().ascendancy, None, "{name}");
        assert_eq!(
            finish(draft, &[]).warnings.ascendancy,
            Some(warning),
            "{name}"
        );
    }
}

#[test]
fn draft_weapon_set_outside_0_to_3_on_a_known_passive_last_entry_is_refused() {
    let passives = |entries: &str| format!(r#"{{"passives": [{entries}]}}"#);
    let refused = try_draft(passives(r#"{"id": "intelligence21", "weapon_set": 4}"#).as_bytes());
    assert!(matches!(
        refused,
        Err(BuildError::InvalidPlanner(PlannerFault::WeaponSet))
    ));
    let replaced = draft(&passives(
        r#"{"id": "intelligence21", "weapon_set": 4}, {"id": "intelligence21", "weapon_set": 3}"#,
    ));
    assert_eq!(
        replaced.spec().weapon_sets,
        BTreeMap::from([(NodeId(56216), WeaponSet::Third)])
    );
    let unknown = draft(&passives(r#"{"id": "nope", "weapon_set": 4}"#));
    assert!(unknown.spec().weapon_sets.is_empty());
}

#[test]
fn draft_skills_become_groups_of_known_gems_and_list_the_unknown() {
    let import = finish(
        draft(
            r#"{"skills": [
                {"id": "Metadata/Items/Gems/SkillGemArc", "support_skills": [
                    "Metadata/Items/Gems/SupportGemElementalFocus", "nosupport",
                    {"id": "Metadata/Items/Gems/SkillGemSpellTotem"}]},
                "Metadata/Items/Gems/SkillGemEarthquake",
                {"id": "unknown_active", "support_skills": ["also_unknown"]},
                {}]}"#,
        ),
        &[],
    );
    let groups: Vec<Vec<(&str, u32, u32)>> = import
        .groups
        .iter()
        .map(|group| {
            group
                .gems
                .iter()
                .map(|gem| (&*gem.gem.id, gem.level, gem.quality))
                .collect()
        })
        .collect();
    assert_eq!(
        groups,
        [
            vec![
                ("Metadata/Items/Gems/SkillGemArc", 20, 0),
                ("Metadata/Items/Gems/SkillGemElementalFocusSupport", 1, 0),
                ("Metadata/Items/Gems/SkillGemMetaSpellTotem", 20, 0),
            ],
            vec![("Metadata/Items/Gems/SkillGemEarthquake", 20, 0)],
        ]
    );
    assert_eq!(
        import.warnings.unknown_gems,
        strings(&["nosupport", "unknown_active", "nil"])
    );
}

#[test]
fn finish_switches_noted_and_allocated_attribute_nodes_and_keeps_every_note() {
    let draft = draft(
        r#"{"ascendancy": "Witch1", "passives": [
            {"id": "energy_shield15", "weapon_set": 2, "additional_text": "<rgb(200, 103, 110)>{Strength}"},
            {"id": "intelligence21", "additional_text": "<rgb(oops)><rgb(134, 189, 163)>{Dexterity}"},
            {"id": "intelligence20", "additional_text": "dexterity please"},
            {"id": "intelligence19", "additional_text": "Allocate Dexterity"},
            {"id": "intelligence9", "weapon_set": 1, "additional_text": "<rgb(162, 207, 251)>{Int}"},
            {"id": "intelligence5", "additional_text": "Allocate strength"}]}"#,
    );
    let variants = vec![VariantOverride {
        node: NodeId(1),
        effect: EffectId(2),
    }];
    let import = draft
        .finish(
            &DATA,
            &ids(&[54447, 32699, 44871, 56216, 9485, 60685]),
            variants.clone(),
            &mut RequestBudget::default(),
        )
        .unwrap();
    assert_eq!(
        import.spec.nodes,
        ids(&[9485, 32699, 44871, 54447, 56216, 60685])
    );
    assert_eq!(
        import.spec.weapon_sets,
        BTreeMap::from([(NodeId(44871), WeaponSet::Second)])
    );
    assert_eq!(
        import.spec.attribute_overrides,
        BTreeMap::from([
            (NodeId(8975), Attribute::Intelligence),
            (NodeId(9485), Attribute::Strength),
            (NodeId(56216), Attribute::Dexterity),
            (NodeId(60685), Attribute::Strength),
        ])
    );
    assert_eq!(import.spec.variant_overrides, variants);
    assert_eq!(
        import.notes,
        BTreeMap::from([
            (NodeId(8975), "Int".to_owned()),
            (NodeId(9485), "dexterity please".to_owned()),
            (NodeId(44871), "Strength".to_owned()),
            (NodeId(56216), "<rgb(oops)>Dexterity".to_owned()),
            (NodeId(60685), "Allocate Dexterity".to_owned()),
        ])
    );
    assert_eq!(import.warnings.disconnected, ids(&[8975, 53960]));
}

#[test]
fn draft_note_markup_is_stripped_and_a_later_entry_without_text_clears_it() {
    let import = finish(
        draft(
            r#"{"passives": [
                {"id": "energy_shield15", "additional_text": "Allocate nil"},
                {"id": "intelligence21", "additional_text": "dropped"}, "intelligence21",
                {"id": "intelligence20", "additional_text": "<rgb(1, 2, 3)>{<b>{Bold}}\r\n{a<b}"}]}"#,
        ),
        &[],
    );
    assert_eq!(
        import.notes,
        BTreeMap::from([(NodeId(9485), "Bold\na<b".to_owned())])
    );
    assert!(import.spec.attribute_overrides.is_empty());
}

#[test]
fn draft_invalid_utf8_is_replaced_and_reported() {
    let draft = try_draft(
        b"{\"name\": \"A\xffB\", \"passives\": [\"\xfe\", \
          {\"id\": \"energy_shield15\", \"additional_text\": \"n\xff\"}]}",
    )
    .unwrap();
    let import = finish(draft, &[]);
    assert_eq!(import.name.as_deref(), Some("A\u{FFFD}B"));
    assert_eq!(import.warnings.unknown_passives, strings(&["\u{FFFD}"]));
    assert_eq!(
        import.notes,
        BTreeMap::from([(NodeId(44871), "n\u{FFFD}".to_owned())])
    );
    assert!(import.warnings.replaced_invalid_utf8);
}

#[test]
fn draft_and_finish_out_of_budget_fail_in_the_import_stage() {
    let file = planner::read(
        br#"{"passives": ["energy_shield15"]}"#,
        &Limits::default(),
        &mut RequestBudget::default(),
    )
    .unwrap();
    let mut tight = RequestBudget::new(BudgetLimits::default().with(Counter::Iterations, 10));
    let want = BudgetExceeded {
        stage: "import.planner",
        counter: Counter::Iterations,
    };
    assert!(matches!(
        planner::draft(&file, &DATA, &mut tight),
        Err(BuildError::BudgetExceeded(exceeded)) if exceeded == want
    ));
    let draft = planner::draft(&file, &DATA, &mut RequestBudget::default()).unwrap();
    let mut tight = RequestBudget::new(BudgetLimits::default().with(Counter::Memory, 10));
    assert!(matches!(
        draft.finish(&DATA, &ids(&[44871]), Vec::new(), &mut tight),
        Err(BuildError::BudgetExceeded(exceeded))
            if exceeded == BudgetExceeded { counter: Counter::Memory, ..want }
    ));
}

#[test]
fn draft_known_ascendancy_gives_its_class_over_the_inferred_one() {
    let draft = draft(r#"{"ascendancy": "Warrior1", "passives": ["energy_shield15"]}"#);
    assert_eq!(draft.spec().class, ClassId(6));
    assert_eq!(
        draft.spec().ascendancy,
        Some(AscendancyId("Warrior1".to_owned()))
    );
    assert_eq!(finish(draft, &[]).warnings.ascendancy, None);
}

fn field<'a>(value: &'a CanonValue, key: &str) -> Option<&'a CanonValue> {
    match value {
        CanonValue::Object(fields) => fields.get(&CanonKey::Str(key.to_owned())),
        _ => None,
    }
}

#[test]
fn committed_attribute_nodes_offer_strength_dexterity_intelligence_first_unlocked() {
    for node in DATA.nodes().iter().filter(|node| node.is_attribute) {
        assert!(matches!(&node.options, NodeOptions::Choices(choices) if choices.len() >= 3));
    }
    let manifest = fs::read(data_dir().join("manifest.json")).unwrap();
    let nodes = Manifest::parse(&manifest)
        .unwrap()
        .files
        .into_iter()
        .find(|entry| entry.path.starts_with("nodes."))
        .unwrap();
    let mut checked = 0;
    for line in fs::read_to_string(data_dir().join(nodes.path))
        .unwrap()
        .lines()
    {
        let record = canon::decode(line.as_bytes()).unwrap();
        let tree = field(&record, "tree").unwrap();
        if field(tree, "isAttribute") != Some(&CanonValue::Bool(true)) {
            continue;
        }
        let Some(CanonValue::Array(options)) = field(tree, "options") else {
            panic!("attribute node without options");
        };
        for (option, name) in options
            .iter()
            .zip(["Strength", "Dexterity", "Intelligence"])
        {
            assert_eq!(
                field(option, "name"),
                Some(&CanonValue::Str(name.to_owned()))
            );
            assert_eq!(field(option, "unlockedBy"), None);
        }
        checked += 1;
    }
    assert!(checked > 0);
}
