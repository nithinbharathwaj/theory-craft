use serde_json::json;

use super::*;
use crate::tolerance::ConfigErrorKind;

const LIFE: &str = r#"[{"flags":0,"keywordFlags":0,"name":"Life","type":"BASE","value":12}]"#;
const LIFE_13: &str = r#"[{"flags":0,"keywordFlags":0,"name":"Life","type":"BASE","value":13}]"#;

fn name(text: &str) -> SliceName {
    text.parse().unwrap()
}

fn item(text: &str) -> ItemId {
    text.parse().unwrap()
}

fn slice(text: &str) -> Slice {
    Slice::parse(&name("s"), text).unwrap().unwrap()
}

/// A fixture slice `s` over fixture `a` and the player, with `rest` appended.
fn player_slice(rest: &str) -> Slice {
    slice(&format!(
        "schema = \"slice.v1\"\nname = \"s\"\nmode = [\"oracle\"]\nfixtures = [\"a\"]\n\
         actors = [\"player\"]\n{rest}"
    ))
}

fn mods_entry(life: &str) -> String {
    format!(r#"{{"layers":[{{"mods":{{"Life":{life}}}}},{{"mods":{{"$t":"empty"}}}}]}}"#)
}

/// Goldens whose player output is the flattened `output`.
fn golden(output: &str) -> Golden {
    let golden = format!(
        r#"{{"schema":"golden-build.v1","actors":{{"player":{{"output":{output}}},"minion":null}}}}"#
    );
    let mods = format!(
        r#"{{"actors":{{"enemy":{},"player":{}}},"schema":"golden-mods.v1"}}"#,
        mods_entry(LIFE),
        mods_entry(LIFE)
    );
    Golden::parse(golden.as_bytes(), mods.as_bytes()).unwrap()
}

/// An answer with the nested `output` and both actors' mods, the player's Life mod `life`.
fn answer(output: &str, life: &str) -> serde_json::Value {
    let text = format!(
        r#"{{"mods":{{"enemy":{},"player":{}}},"output":{output}}}"#,
        mods_entry(LIFE),
        mods_entry(life)
    );
    serde_json::from_str(&text).unwrap()
}

fn tolerance() -> Tolerance {
    Tolerance::from_toml("schema = \"tolerance.v1\"\n[default]\nulps = 4\n").unwrap()
}

/// Scores fixture `a` under `slice` and the closed prefix `/SkillDPS`, as `(assertion, status)`.
fn scored(
    slice: &Slice,
    golden: &Golden,
    answer: Option<&serde_json::Value>,
) -> Result<Vec<(String, Status)>, Error> {
    let applicability = Applicability::of(&item("a"), [slice])?;
    let closed = ClosedPrefixes::new(&["/SkillDPS"]).unwrap();
    let tolerance = tolerance();
    let policy = Policy {
        tolerance: &tolerance,
        closed: &closed,
    };
    let records = score(&item("a"), &applicability, golden, answer, policy)?;
    Ok(records
        .iter()
        .map(|(key, status)| {
            assert_eq!(
                (key.mode, key.level, key.item.as_str()),
                (Mode::Oracle, Level::L4, "a")
            );
            assert_eq!(key.actor, Actor::Player);
            (key.assertion.as_str().to_owned(), status)
        })
        .collect())
}

fn statuses(list: &[(&str, Status)]) -> Vec<(String, Status)> {
    list.iter().map(|(a, s)| ((*a).to_owned(), *s)).collect()
}

#[test]
fn slice_parse_record_slice_or_non_oracle_slice_does_not_apply() {
    let record = "schema = \"slice.v1\"\nname = \"s\"\nmode = [\"oracle\"]\nlevel = \"L0\"\n\
                  records = [\"moddb#000001\"]\n";
    assert_eq!(Slice::parse(&name("s"), record).unwrap(), None);
    let parser = "schema = \"slice.v1\"\nname = \"s\"\nmode = [\"parser\"]\nfixtures = [\"a\"]\n\
                  actors = [\"player\"]\n";
    assert_eq!(Slice::parse(&name("s"), parser).unwrap(), None);
    let injected = "schema = \"slice.v1\"\nname = \"s\"\nmode = [\"injected\"]\n\
                    fixtures = [\"a\"]\nactors = [\"player\"]\n\
                    injected = { entry = \"offence.entry\", exit = [\"offence.exit\"], pass = \"main\" }\n";
    assert_eq!(Slice::parse(&name("s"), injected).unwrap(), None);
}

#[test]
fn slice_parse_injected_points_with_or_without_a_hand_parse() {
    let fixture = "schema = \"slice.v1\"\nname = \"s\"\nmode = [\"oracle\", \"injected\"]\n\
                   fixtures = [\"a\"]\nactors = [\"player\"]\n";
    let points = "entry = \"offence.entry\", exit = [\"offence.exit\"], pass = \"main\"";
    let bare = Slice::parse(&name("s"), &format!("{fixture}injected = {{ {points} }}\n")).unwrap();
    let handed = Slice::parse(
        &name("s"),
        &format!("{fixture}injected = {{ {points}, hand = \"main-hand\" }}\n"),
    )
    .unwrap();
    assert!(bare.is_some());
    assert_eq!(handed, bare);
    let unknown = format!("{fixture}injected = {{ {points}, side = \"main-hand\" }}\n");
    assert!(matches!(
        Slice::parse(&name("s"), &unknown),
        Err(Error::Schema { what: "slice", .. })
    ));
}

#[test]
fn slice_parse_malformed_slices_are_rejected() {
    let head = "schema = \"slice.v1\"\nname = \"s\"\nmode = [\"oracle\"]\n";
    let fixture = "fixtures = [\"a\"]\nactors = [\"player\"]\n";
    let cases = [
        (
            "slice name",
            "schema = \"slice.v1\"\nname = \"t\"\nmode = [\"oracle\"]\n".to_owned() + fixture,
        ),
        (
            "slice mode",
            "schema = \"slice.v1\"\nname = \"s\"\nmode = []\n".to_owned() + fixture,
        ),
        ("slice form", head.to_owned()),
        (
            "slice form",
            format!("{head}{fixture}level = \"L0\"\nrecords = [\"x\"]\n"),
        ),
        (
            "slice form",
            format!("{head}level = \"L0\"\nrecords = []\n"),
        ),
        ("slice form", format!("{head}records = [\"x\"]\n")),
        (
            "slice fixtures",
            format!("{head}fixtures = []\nactors = [\"player\"]\n"),
        ),
        (
            "slice actors",
            format!("{head}fixtures = [\"a\"]\nactors = [\"player\", \"player\"]\n"),
        ),
        (
            "applicable key",
            format!("{head}{fixture}keys = [\"Life\"]\n"),
        ),
        (
            "slice injected",
            format!(
                "{head}{fixture}injected = {{ entry = \"offence.entry\", exit = [\"offence.exit\"], pass = \"main\" }}\n"
            ),
        ),
        (
            "slice injected",
            "schema = \"slice.v1\"\nname = \"s\"\nmode = [\"injected\"]\n".to_owned() + fixture,
        ),
        (
            "repeated applicable key",
            format!("{head}{fixture}keys = [\"/Life\"]\nexact_keys = [\"/Life\"]\n"),
        ),
    ];
    for (field, text) in cases {
        let err = Slice::parse(&name("s"), &text).unwrap_err();
        assert!(
            matches!(err, Error::Invalid { field: f, .. } if f == field),
            "{field}: {err}"
        );
    }
    for text in [
        format!("{head}{fixture}extra = 1\n"),
        format!("{head}{fixture}actors = [\"enemy\"]\n"),
        "schema = \"slice.v2\"\nname = \"s\"\nmode = [\"oracle\"]\n".to_owned() + fixture,
    ] {
        let err = Slice::parse(&name("s"), &text).unwrap_err();
        assert!(
            matches!(err, Error::Schema { what: "slice", .. }),
            "{text}: {err}"
        );
    }
}

#[test]
fn applicability_of_merges_slices_and_rejects_a_key_in_two_classes() {
    let life = player_slice("keys = [\"/Life\"]\n");
    let again = player_slice("keys = [\"/Life\", \"/Mana\"]\nsetup_mods = true\n");
    let merged = Applicability::of(&item("a"), [&life, &again]).unwrap();
    let keys: Vec<String> = merged
        .record_keys(&item("a"))
        .iter()
        .map(|key| key.assertion.as_str().to_owned())
        .collect();
    assert_eq!(keys, ["/Life", "/Mana", "setup-mods"]);
    assert!(
        Applicability::of(&item("b"), [&life])
            .unwrap()
            .record_keys(&item("b"))
            .is_empty()
    );
    let exact = player_slice("exact_keys = [\"/Life\"]\n");
    let err = Applicability::of(&item("a"), [&life, &exact]).unwrap_err();
    assert!(matches!(
        err,
        Error::Invalid {
            field: "slice key class",
            ..
        }
    ));
    let absent = player_slice("absent_keys = [\"/Life\"]\n");
    let nested = player_slice("keys = [\"/Life/x\"]\n");
    let err = Applicability::of(&item("a"), [&absent, &nested]).unwrap_err();
    assert!(matches!(
        err,
        Error::Invalid {
            field: "applicable key under an absent key",
            ..
        }
    ));
}

#[test]
fn score_matching_answer_passes_every_applicable_record() {
    let slice = player_slice(
        "keys = [\"/Life\"]\nexact_keys = [\"/Name\"]\nabsent_keys = [\"/Minion\"]\n\
         setup_mods = true\n",
    );
    let golden = golden(r#"{"/Life":10.5,"/Name":"x","/Other":1}"#);
    let ours = answer(r#"{"Life":10.500000000000002,"Name":"x"}"#, LIFE);
    let records = scored(&slice, &golden, Some(&ours)).unwrap();
    let want = [
        ("/Life", Status::Pass),
        ("/Minion", Status::Pass),
        ("/Name", Status::Pass),
        ("setup-mods", Status::Pass),
    ];
    assert_eq!(records, statuses(&want));
}

#[test]
fn score_wrong_answer_records_each_failure() {
    let slice = player_slice(
        "keys = [\"/Life\", \"/Mana\"]\nexact_keys = [\"/Name\"]\nabsent_keys = [\"/Minion\"]\n\
         setup_mods = true\n",
    );
    let golden = golden(r#"{"/Life":10.5,"/Mana":3,"/Name":"x","/SkillDPS/#1/dps":1}"#);
    let ours = answer(
        r#"{"Life":10.500000000000009,"Minion":{"Life":0},"Name":"y","SkillDPS":[{"dps":1},{"dps":0}]}"#,
        LIFE_13,
    );
    let records = scored(&slice, &golden, Some(&ours)).unwrap();
    let want = [
        ("/Life", Status::Fail),
        ("/Mana", Status::Missing),
        ("/Minion", Status::Present),
        ("/Name", Status::Fail),
        ("/SkillDPS/#2/dps", Status::Present),
        ("setup-mods", Status::Fail),
    ];
    assert_eq!(records, statuses(&want));
}

#[test]
fn score_no_answer_or_a_malformed_one_makes_every_applicable_record_an_error() {
    let slice = player_slice("keys = [\"/Life\"]\nsetup_mods = true\n");
    let golden = golden(r#"{"/Life":1}"#);
    let want = statuses(&[("/Life", Status::Error), ("setup-mods", Status::Error)]);
    let malformed = [
        json!({ "output": { "Life": 1 } }),
        json!({ "output": { "Life": 1 }, "mods": {}, "extra": 1 }),
        json!({ "output": 1, "mods": { "player": 1 } }),
        json!({ "output": { "Life": null }, "mods": { "player": 1 } }),
        json!([1]),
    ];
    assert_eq!(scored(&slice, &golden, None).unwrap(), want);
    for output in &malformed {
        assert_eq!(
            scored(&slice, &golden, Some(output)).unwrap(),
            want,
            "{output}"
        );
    }
}

#[test]
fn score_output_path_with_a_control_character_makes_the_item_an_error() {
    let slice = player_slice("keys = [\"/Life\"]\n");
    let golden = golden(r#"{"/Life":1}"#);
    let ours = answer(r#"{"Life":1,"SkillDPS":{"a\nb":1}}"#, LIFE);
    let records = scored(&slice, &golden, Some(&ours)).unwrap();
    assert_eq!(records, statuses(&[("/Life", Status::Error)]));
}

#[test]
fn score_key_pob_does_not_write_is_a_stale_slice() {
    let slice = player_slice("keys = [\"/Mana\"]\n");
    let golden = golden(r#"{"/Life":1}"#);
    let ours = answer(r#"{"Mana":1}"#, LIFE);
    let err = scored(&slice, &golden, Some(&ours)).unwrap_err();
    assert!(
        matches!(&err, Error::Config(config) if config.kind() == ConfigErrorKind::StaleSlice),
        "{err}"
    );
}

#[test]
fn score_minion_keys_are_missing_while_the_answer_has_no_minion() {
    let minion = slice(
        "schema = \"slice.v1\"\nname = \"s\"\nmode = [\"oracle\"]\nfixtures = [\"a\"]\n\
         actors = [\"minion\"]\nkeys = [\"/Life\"]\n",
    );
    let golden_json = r#"{"schema":"golden-build.v1","actors":{"player":{"output":{"/Life":1}},"minion":{"output":{"/Life":2}}}}"#;
    let mods = format!(
        r#"{{"actors":{{"player":{}}},"schema":"golden-mods.v1"}}"#,
        mods_entry(LIFE)
    );
    let golden = Golden::parse(golden_json.as_bytes(), mods.as_bytes()).unwrap();
    let applicability = Applicability::of(&item("a"), [&minion]).unwrap();
    let (tolerance, closed) = (tolerance(), ClosedPrefixes::default());
    let policy = Policy {
        tolerance: &tolerance,
        closed: &closed,
    };
    let ours = answer(r#"{"Life":1}"#, LIFE);
    let records = score(&item("a"), &applicability, &golden, Some(&ours), policy).unwrap();
    let got: Vec<(Actor, String, Status)> = records
        .iter()
        .map(|(key, status)| (key.actor, key.assertion.as_str().to_owned(), status))
        .collect();
    assert_eq!(got, [(Actor::Minion, "/Life".to_owned(), Status::Missing)]);
}

#[test]
fn golden_parse_rejects_other_schemas_and_shapes() {
    let mods = format!(
        r#"{{"actors":{{"player":{}}},"schema":"golden-mods.v1"}}"#,
        mods_entry(LIFE)
    );
    let good =
        r#"{"schema":"golden-build.v1","actors":{"player":{"output":{"/Life":1}},"minion":null}}"#;
    assert!(Golden::parse(good.as_bytes(), mods.as_bytes()).is_ok());
    let bad_golden = [
        r#"{"schema":"golden-build.v2","actors":{"player":{"output":{"/Life":1}},"minion":null}}"#,
        r#"{"schema":"golden-build.v1","actors":{"player":{"output":{}},"minion":null}}"#,
        r#"{"schema":"golden-build.v1","actors":{"player":{"output":{"/Life":1}},"minion":{}}}"#,
    ];
    for golden in bad_golden {
        let err = Golden::parse(golden.as_bytes(), mods.as_bytes()).unwrap_err();
        assert!(matches!(err, Error::Invalid { .. }), "{golden}: {err}");
    }
    assert!(matches!(
        Golden::parse(b"{", mods.as_bytes()),
        Err(Error::Schema {
            what: "golden.json",
            ..
        })
    ));
    let bad_mods = [
        "null".to_owned(),
        r#"{"actors":{"player":1},"schema":"golden-mods.v1"}"#.to_owned(),
        r#"{"actors":1,"schema":"golden-mods.v1"}"#.to_owned(),
        mods.replace("golden-mods.v1", "golden-mods.v2"),
    ];
    for mods in bad_mods {
        let err = Golden::parse(good.as_bytes(), mods.as_bytes()).unwrap_err();
        assert!(matches!(err, Error::Invalid { .. }), "{mods}: {err}");
    }
}

#[test]
fn closed_prefixes_cover_closed_lists_keyed_collections_and_tables_only() {
    let outputs = r#"
[[collection]]
name = "SkillDps"
shape = "list"
pob = "SkillDPS"
closed = true

[[collection]]
name = "Hand"
shape = "keyed"
keys = ["MainHand", "OffHand"]
closed = true

[[collection]]
name = "Open"
shape = "list"
pob = "Open"

[[table]]
pob = "Minion"
closed = true
"#;
    let closed = closed_prefixes(outputs).unwrap();
    let slice = player_slice("keys = [\"/Life\"]\n");
    let golden = golden(r#"{"/Life":1}"#);
    let ours = answer(
        r#"{"Life":1,"MainHand":{"x":1},"OffHand":{"x":1},"Minion":{"x":1},"Open":{"x":1},"SkillDPS":[{"x":1}]}"#,
        LIFE,
    );
    let applicability = Applicability::of(&item("a"), [&slice]).unwrap();
    let tolerance = tolerance();
    let policy = Policy {
        tolerance: &tolerance,
        closed: &closed,
    };
    let records = score(&item("a"), &applicability, &golden, Some(&ours), policy).unwrap();
    let present: Vec<&str> = records
        .iter()
        .filter(|(_, status)| *status == Status::Present)
        .map(|(key, _)| key.assertion.as_str())
        .collect();
    assert_eq!(
        present,
        ["/MainHand/x", "/Minion/x", "/OffHand/x", "/SkillDPS/#1/x"]
    );
    for bad in [
        "[[table]]\nclosed = true\n",
        "[[table]]\npob = 1\nclosed = true\n",
        "x =",
    ] {
        assert!(closed_prefixes(bad).is_err(), "{bad}");
    }
}
