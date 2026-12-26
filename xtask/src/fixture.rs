//! L4 fixtures (docs/design/crosscheck.md §4): TOML scenarios, validated against `fixture-l4.v1`
//! and turned into their canonical form, input hash and staged file (§4.1).

pub mod l5;

use std::collections::BTreeMap;
use std::io::Read;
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
/// The largest fixture file, in bytes.
pub const MAX_FIXTURE_BYTES: u64 = 1 << 20;

/// Reads a fixture file's text from `src`, failing beyond [`MAX_FIXTURE_BYTES`].
pub fn read_text(src: impl Read) -> Result<String> {
    let mut text = String::new();
    src.take(MAX_FIXTURE_BYTES + 1)
        .read_to_string(&mut text)
        .context("the fixture is not UTF-8 text")?;
    ensure!(
        u64::try_from(text.len()).is_ok_and(|len| len <= MAX_FIXTURE_BYTES),
        "the fixture exceeds {MAX_FIXTURE_BYTES} bytes"
    );
    Ok(text)
}

/// A validated L4 fixture in its canonical form.
#[derive(Debug)]
pub struct Fixture {
    json: Value,
    value: CanonValue,
}

impl Fixture {
    /// Parses `text`, the fixture file `<id>.toml`, and validates it against `fixture-l4.v1` from
    /// the repository at `root`. Its `id` must be `id`.
    pub fn parse(root: &Path, text: &str, id: &str) -> Result<Self> {
        let table: toml::Table = toml::from_str(text).context("the fixture is not TOML")?;
        let table = toml::Value::Table(table);
        reject_datetimes(&table)?;
        let json = toml_to_json(table)?;
        Schema::load(root, SCHEMA)?.validate(&json)?;
        ensure!(
            json.get("id").and_then(Value::as_str) == Some(id),
            "the fixture's id differs from its file name {id}.toml"
        );
        Ok(Self {
            value: to_canon(json.clone())?,
            json,
        })
    }

    /// The JSON form, as validated against `fixture-l4.v1`.
    pub fn json(&self) -> &Value {
        &self.json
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

/// A fixture holds no TOML datetimes: they have no canonical form, and JSON would turn them into
/// strings that look like any other.
fn reject_datetimes(value: &toml::Value) -> Result<()> {
    match value {
        toml::Value::Datetime(_) => bail!("a fixture holds no datetimes"),
        toml::Value::Array(items) => items.iter().try_for_each(reject_datetimes),
        toml::Value::Table(table) => table.values().try_for_each(reject_datetimes),
        _ => Ok(()),
    }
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
            r#"{{"fixture":{},"pob":{{"commit":"{}","harness_version":1,"image":"sha256:{}","tree_version":"1_0"}}}}"#,
            fixture.canonical(),
            lock.commit,
            lock.image.rsplit_once(":").unwrap().1,
        );
        assert_eq!(staged, expected);
    }

    /// Projection identities for MINIMAL: hand tables in PoB's order.
    const HANDS: &str = r#"expect_collection = { Hand = [{ hand = "MainHand" }, { hand = "OffHand" }] }
"#;

    #[test]
    fn parse_accepts_hand_identities_in_pob_order() {
        let one =
            |hand: &str| HANDS.replace(r#"{ hand = "MainHand" }, { hand = "OffHand" }"#, hand);
        for text in [
            HANDS.to_owned(),
            one(r#"{ hand = "MainHand" }"#),
            one(r#"{ hand = "OffHand" }"#),
        ] {
            parse(&format!("{MINIMAL}{text}")).unwrap_or_else(|err| panic!("{text}: {err:#}"));
        }
    }

    #[test]
    fn parse_rejects_schema_violations_and_a_foreign_id() {
        let cases = [
            ("unknown field", format!("{MINIMAL}extra = 1\n")),
            ("level 0", MINIMAL.replace("level = 1", "level = 0")),
            ("not toml", "schema = ".to_owned()),
            (
                "a datetime",
                MINIMAL.replace("boss = \"None\"", "boss = 2026-12-10T00:00:00Z"),
            ),
            (
                "OffHand before MainHand",
                format!("{MINIMAL}{HANDS}").replace(
                    r#""MainHand" }, { hand = "OffHand""#,
                    r#""OffHand" }, { hand = "MainHand""#,
                ),
            ),
            (
                "a hand twice",
                format!("{MINIMAL}{HANDS}").replace(r#""OffHand""#, r#""MainHand""#),
            ),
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
    fn read_text_accepts_the_limit_and_rejects_one_byte_more() {
        let at = "#".repeat(usize::try_from(MAX_FIXTURE_BYTES).unwrap());
        assert_eq!(read_text(at.as_bytes()).unwrap().len(), at.len());
        let over = format!("{at}#");
        let err = read_text(over.as_bytes()).unwrap_err();
        assert!(err.to_string().contains("exceeds"), "{err}");
        assert!(read_text(&[0xff_u8][..]).is_err());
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
