use super::*;
use crate::git::tests::{commit_files, repo};

pub(crate) const GOLDEN_JSON: &str =
    r#"{"schema":"golden-build.v1","actors":{"player":{"output":{"/Life":10}},"minion":null}}"#;
pub(crate) const MODS_JSON: &str = r#"{"actors":{"enemy":{"layers":[{"mods":{"$t":"empty"}}]},"player":{"layers":[{"mods":{"$t":"empty"}}]}},"schema":"golden-mods.v1"}"#;

/// A repository side with fixture `a` (active, in slice `s` with `/Life` and `setup-mods`),
/// fixture `old` (retired), the default tolerance and game data of one file, as `(path, text)`.
pub(crate) fn l4_files() -> Vec<(String, String)> {
    let files = [
        (
            FIXTURES,
            "schema = \"fixtures.v1\"\n[[fixture]]\nid = \"a\"\nlevel = \"L4\"\nstatus = \"active\"\ntrace_state = true\n[[fixture]]\nid = \"old\"\nlevel = \"L4\"\nstatus = \"retired\"\nreason = \"gone\"\n",
        ),
        (
            "tests/crosscheck/golden/L4/a/build.xml",
            "<PathOfBuilding2/>",
        ),
        ("tests/crosscheck/golden/L4/a/golden.json", GOLDEN_JSON),
        ("tests/crosscheck/golden/L4/a/mods.json", MODS_JSON),
        ("tests/crosscheck/golden/L4/a/trace.json", "{}"),
        (
            "tests/crosscheck/fixtures-inventory/slices/s.toml",
            "schema = \"slice.v1\"\nname = \"s\"\nmode = [\"oracle\"]\nfixtures = [\"a\"]\nactors = [\"player\"]\nkeys = [\"/Life\"]\nsetup_mods = true\n",
        ),
        (
            "tests/crosscheck/tolerance.toml",
            "schema = \"tolerance.v1\"\n[default]\nulps = 4\n",
        ),
        (
            PIN,
            "commit = \"0123456789abcdef0123456789abcdef01234567\"\n",
        ),
        (
            "data/pob-01234567/manifest.json",
            r#"{"files":[{"path":"x.1.json"}]}"#,
        ),
        ("data/pob-01234567/x.1.json", "[1]"),
    ];
    files
        .iter()
        .map(|(path, text)| ((*path).to_owned(), (*text).to_owned()))
        .collect()
}

fn as_refs(files: &[(String, String)]) -> Vec<(&str, &str)> {
    files
        .iter()
        .map(|(p, t)| (p.as_str(), t.as_str()))
        .collect()
}

fn item(id: &str) -> ItemRef {
    ItemRef {
        level: Level::L4,
        id: id.parse().unwrap(),
    }
}

#[test]
fn side_read_builds_the_inventory_and_reads_the_named_game_data() {
    let mut files = l4_files();
    let unlisted = ("data/pob-01234567/unlisted.json", "[3]");
    files.push((unlisted.0.to_owned(), unlisted.1.to_owned()));
    let (dir, sha) = repo("side-read", &as_refs(&files));
    let (side, data) = Side::read(dir.path(), &sha).unwrap();
    let golden_lines = format!(
        "golden.json\t{}\nmods.json\t{}\n",
        Sha256::of(GOLDEN_JSON.as_bytes()),
        Sha256::of(MODS_JSON.as_bytes())
    );
    let want = Item {
        kind: l4::KIND.parse().unwrap(),
        input: Sha256::of(b"<PathOfBuilding2/>"),
        golden: Sha256::of(golden_lines.as_bytes()),
    };
    let inventory = side.inventory();
    assert_eq!(
        inventory.items.iter().collect::<Vec<_>>(),
        [(&item("a"), &want)]
    );
    let slices: Vec<&str> = inventory.slices.keys().map(|s| s.as_str()).collect();
    assert_eq!(slices, ["s"]);
    assert_eq!(
        inventory.policy.keys().copied().collect::<Vec<_>>(),
        [PolicyFile::Tolerance]
    );
    let data_paths: Vec<&str> = data.keys().map(String::as_str).collect();
    assert_eq!(data_paths, ["manifest.json", "x.1.json"]);
    assert_eq!(side.run_inputs().data, data_identity(&data));
    assert_eq!(
        side.build_xml(&"a".parse().unwrap()).unwrap(),
        b"<PathOfBuilding2/>"
    );
    assert!(!side.files.keys().any(|path| path.ends_with("trace.json")));
}

#[test]
fn side_from_proposed_round_trips_the_side() {
    let files = l4_files();
    let (dir, sha) = repo("side-proposed", &as_refs(&files));
    let (side, _) = Side::read(dir.path(), &sha).unwrap();
    let back = Side::from_proposed(&side.to_proposed().unwrap()).unwrap();
    assert_eq!(back, side);
    assert!(Side::from_proposed(b"{\"schema\":\"proposed.v2\"}").is_err());
}

#[test]
fn side_without_an_inventory_or_pin_is_empty() {
    let (dir, sha) = repo("side-empty", &[("a.txt", "a")]);
    let (side, data) = Side::read(dir.path(), &sha).unwrap();
    assert_eq!(side.inventory(), &Inventory::default());
    assert!(data.is_empty());
}

#[test]
fn side_read_rejects_a_broken_inventory_or_game_data() {
    let cases = [
        ("tests/crosscheck/golden/L4/a/mods.json", None, "is missing"),
        (
            "tests/crosscheck/fixtures-inventory/slices/s.toml",
            Some("schema = \"slice.v1\"\nname = \"t\"\n"),
            "slice",
        ),
        (
            "tests/crosscheck/fixtures-inventory/slices/s.txt",
            Some("x"),
            "is not a slice",
        ),
        (
            "tests/crosscheck/tolerance.toml",
            Some("schema = 1\n"),
            "tolerance",
        ),
        (
            FIXTURES,
            Some("schema = \"fixtures.v2\"\n"),
            "fixture inventory",
        ),
        (
            "data/pob-01234567/manifest.json",
            Some(r#"{"files":[{"path":"../x"}]}"#),
            "data file",
        ),
        ("data/pob-01234567/x.1.json", None, "is missing"),
        ("data/pob-01234567/manifest.json", None, "manifest"),
    ];
    for (path, text, message) in cases {
        let mut files = l4_files();
        files.retain(|(p, _)| p != path);
        if let Some(text) = text {
            files.push((path.to_owned(), text.to_owned()));
        }
        let (dir, sha) = repo("side-broken", &as_refs(&files));
        let err = Side::read(dir.path(), &sha).unwrap_err();
        assert!(format!("{err:#}").contains(message), "{path}: {err:#}");
    }
}

#[test]
fn side_to_proposed_refuses_a_file_that_is_not_utf8() {
    let (dir, _) = repo("side-binary", &as_refs(&l4_files()));
    std::fs::create_dir_all(dir.path().join(BASELINE)).unwrap();
    std::fs::write(dir.path().join(BASELINE).join("x"), [0xff]).unwrap();
    let sha = commit_files(dir.path(), &[]);
    let (side, _) = Side::read(dir.path(), &sha).unwrap();
    assert!(side.to_proposed().is_err());
}
