//! L4 fixtures (docs/design/crosscheck.md §4): TOML scenarios, validated against `fixture-l4.v1`
//! and turned into their canonical form, input hash and staged file (§4.1).

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Context, Result, bail, ensure};
use serde_json::{Number, Value};
use tc_core::canon::{self, CanonKey, CanonValue};

use crate::pob::PobLock;
use crate::schema::{Schema, toml_to_json};

/// The schema every L4 fixture must satisfy.
const SCHEMA: &str = "fixture-l4.v1";
/// The largest integer magnitude a fixture may hold: every integer up to it is an exact `f64`.
const MAX_EXACT_INT: u64 = 1 << 53;

/// A validated L4 fixture in its canonical form.
#[derive(Debug)]
pub struct Fixture {
    value: CanonValue,
}

impl Fixture {
    /// Parses `text`, the fixture file `<id>.toml`, and validates it against `fixture-l4.v1` from
    /// the repository at `root`. Its `id` must be `id`.
    pub fn parse(root: &Path, text: &str, id: &str) -> Result<Self> {
        let table: toml::Table = toml::from_str(text).context("the fixture is not TOML")?;
        let json = toml_to_json(toml::Value::Table(table))?;
        Schema::load(root, SCHEMA)?.validate(&json)?;
        ensure!(
            json.get("id").and_then(Value::as_str) == Some(id),
            "the fixture's id differs from its file name {id}.toml"
        );
        Ok(Self {
            value: to_canon(json)?,
        })
    }

    /// The canonical form: the nested canon encoding of the fixture.
    pub fn canonical(&self) -> String {
        canon::encode(&self.value)
    }

    /// The input hash: the sha256 of the canonical form, as 64 lowercase hex digits.
    pub fn sha256(&self) -> String {
        crate::sha256_hex(self.canonical().as_bytes())
    }

    /// The file staged for the container: the canonical encoding of the fixture and the pin.
    pub fn staged(&self, lock: &PobLock) -> String {
        let staged = object([("fixture", self.value.clone()), ("pob", pin(lock))]);
        canon::encode(&staged)
    }
}

/// The pin as the goldens record it (§5.1).
pub fn pin(lock: &PobLock) -> CanonValue {
    object([
        ("commit", CanonValue::Str(lock.commit.clone())),
        ("image", CanonValue::Str(lock.image_digest().to_owned())),
        (
            "harness_version",
            CanonValue::Number(f64::from(lock.harness_version)),
        ),
        ("tree_version", CanonValue::Str(lock.tree_version.clone())),
    ])
}

fn object<const N: usize>(fields: [(&str, CanonValue); N]) -> CanonValue {
    CanonValue::Object(
        fields
            .into_iter()
            .map(|(key, value)| (CanonKey::Str(key.to_owned()), value))
            .collect(),
    )
}

/// Converts validated fixture JSON to a canon value. Empty arrays and objects become the empty
/// table; an integer beyond ±2^53, which a double cannot hold exactly, is an error.
fn to_canon(value: Value) -> Result<CanonValue> {
    Ok(match value {
        Value::Null => bail!("null has no canonical form"),
        Value::Bool(flag) => CanonValue::Bool(flag),
        Value::String(text) => CanonValue::Str(text),
        Value::Number(number) => CanonValue::Number(exact(&number)?),
        Value::Array(items) if items.is_empty() => CanonValue::Empty,
        Value::Array(items) => {
            CanonValue::Array(items.into_iter().map(to_canon).collect::<Result<_>>()?)
        }
        Value::Object(fields) if fields.is_empty() => CanonValue::Empty,
        Value::Object(fields) => CanonValue::Object(
            fields
                .into_iter()
                .map(|(key, value)| Ok((CanonKey::Str(key), to_canon(value)?)))
                .collect::<Result<BTreeMap<_, _>>>()?,
        ),
    })
}

fn exact(number: &Number) -> Result<f64> {
    let magnitude = number
        .as_i64()
        .map(i64::unsigned_abs)
        .or_else(|| number.as_u64());
    ensure!(
        magnitude.is_none_or(|magnitude| magnitude <= MAX_EXACT_INT),
        "the integer {number} lies beyond ±2^53"
    );
    number
        .as_f64()
        .with_context(|| format!("{number} has no double form"))
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use super::*;

    fn root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
    }

    const MINIMAL: &str = r#"
schema = "fixture-l4.v1"
id = "t-l1"
description = "test"
mechanics = []
attribution = ""
items = []
skills = [{ paste = "Fireball 20/0  1", main = true }]
character = { class = "Warrior", ascendancy = "", level = 1 }
tree = { nodes = [7, 3] }
config = { custom_mods = "", input = { enemyLevel = 84, boss = "None" } }
"#;

    fn parse(text: &str) -> Result<Fixture> {
        Fixture::parse(&root(), text, "t-l1")
    }

    #[test]
    fn canonical_sorts_keys_keeps_array_order_and_marks_empty_tables() {
        let fixture = parse(MINIMAL).unwrap();
        assert_eq!(
            fixture.canonical(),
            concat!(
                r#"{"attribution":"","character":{"ascendancy":"","class":"Warrior","level":1},"#,
                r#""config":{"custom_mods":"","input":{"boss":"None","enemyLevel":84}},"#,
                r#""description":"test","id":"t-l1","items":{"$t":"empty"},"#,
                r#""mechanics":{"$t":"empty"},"schema":"fixture-l4.v1","#,
                r#""skills":[{"main":true,"paste":"Fireball 20/0  1"}],"tree":{"nodes":[7,3]}}"#,
            )
        );
        assert_eq!(
            fixture.sha256(),
            "b91d7183cc4d07110649012ca8bdf897f0fd7077095e0d65a3343777f15a324c"
        );
    }

    #[test]
    fn canonical_ignores_comments_and_formatting() {
        let reformatted = format!("# a comment\n{}\n\n", MINIMAL.replace(" = ", "="));
        assert_eq!(
            parse(&reformatted).unwrap().sha256(),
            parse(MINIMAL).unwrap().sha256()
        );
    }

    #[test]
    fn staged_holds_the_fixture_and_the_pin_digest() {
        let lock = PobLock::load(&root()).unwrap();
        let fixture = parse(MINIMAL).unwrap();
        let staged = fixture.staged(&lock);
        let expected = format!(
            r#"{{"fixture":{},"pob":{{"commit":"{}","harness_version":1,"image":"sha256:{}","tree_version":"0_5"}}}}"#,
            fixture.canonical(),
            lock.commit,
            lock.image.rsplit_once(":").unwrap().1,
        );
        assert_eq!(staged, expected);
    }

    #[test]
    fn parse_rejects_schema_violations_and_a_foreign_id() {
        let cases = [
            ("unknown field", format!("{MINIMAL}extra = 1\n")),
            ("level 0", MINIMAL.replace("level = 1", "level = 0")),
            ("not toml", "schema = ".to_owned()),
        ];
        for (case, text) in cases {
            assert!(parse(&text).is_err(), "{case}");
        }
        let err = Fixture::parse(&root(), MINIMAL, "other").unwrap_err();
        assert!(err.to_string().contains("file name other.toml"), "{err}");
    }

    #[test]
    fn parse_accepts_integers_up_to_two_to_the_53_and_rejects_larger_ones() {
        let at = MINIMAL.replace("enemyLevel = 84", "enemyLevel = 9007199254740992");
        let fixture = parse(&at).unwrap();
        assert!(
            fixture
                .canonical()
                .contains(r#""enemyLevel":9007199254740992"#)
        );
        for beyond in ["9007199254740993", "-9007199254740993"] {
            let text = MINIMAL.replace("enemyLevel = 84", &format!("enemyLevel = {beyond}"));
            let err = parse(&text).unwrap_err();
            assert!(err.to_string().contains("beyond ±2^53"), "{beyond}: {err}");
        }
    }

    #[test]
    fn committed_l4_fixtures_parse_under_their_file_names() {
        let dir = root().join("tests/crosscheck/fixtures/L4");
        let mut count = 0;
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            let id = path.file_stem().unwrap().to_str().unwrap();
            Fixture::parse(&root(), &fs::read_to_string(&path).unwrap(), id).unwrap();
            count += 1;
        }
        assert!(count >= 2);
    }
}
