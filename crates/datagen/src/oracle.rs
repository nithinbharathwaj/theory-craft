//! The oracle parse file, from the L1 parse corpus that `harness/lua/gen_l1.lua` writes
//! (`docs/design/crosscheck.md` §8.3, ADR-0002 §5).

use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::value::RawValue;
use tc_core::canon::{self, CanonKey, CanonValue, TypedPath};

use crate::dump::{canonical, lines};
use crate::error::Error;
use crate::mods::{index_keys, round_trip};

/// The L1 parse corpus, as errors name it: relative to `.cache/harness/`.
pub(crate) const CORPUS: &str = "gen_l1/parse.jsonl";

/// The origins of the lines the oracle answers: the tree's node lines, the fixtures' custom mods,
/// the hand-picked form lines and the lines for the bound parser functions (ADR-0002 §5). A line
/// of several is recorded under the first in this order.
const ORACLE_ORIGINS: [&str; 4] = ["tree", "fixture", "forms", "bindings"];

/// The fields of an `l1-parse.v1` record the oracle keeps: PoB's answer for `line`.
#[derive(Deserialize)]
struct L1Record<'a> {
    line: String,
    #[serde(borrow)]
    mods: Option<Vec<&'a RawValue>>,
    extra: Option<String>,
    origin: Vec<String>,
    #[serde(borrow)]
    jewel: Option<&'a RawValue>,
}

/// The oracle parse file built from the L1 corpus `corpus`, and its number of lines.
///
/// Each corpus record of an oracle origin becomes one canon record `{extra, jewel, line, mods,
/// origin}`, with `mods` and `extra` left out where PoB returned nil, `jewel` where the record has
/// none, and the first of its oracle origins in
/// [`ORACLE_ORIGINS`] order, ascending by line. Every mod must be canonical and
/// round-trip through the model.
pub(crate) fn parse_file(corpus: &[u8]) -> Result<(Vec<u8>, usize), Error> {
    let mut entries = BTreeMap::new();
    for (line, text) in (1..).zip(lines(corpus)) {
        let record: L1Record<'_> =
            serde_json::from_slice(text).map_err(|source| Error::CorpusSyntax { line, source })?;
        let Some(origin) = (ORACLE_ORIGINS.iter())
            .find(|&&oracle| record.origin.iter().any(|origin| origin == oracle))
        else {
            continue;
        };
        let mut fields = BTreeMap::new();
        if let Some(mods) = record.mods {
            let at = TypedPath::default().join(&field("mods"));
            let values = index_keys()
                .zip(mods)
                .map(|(key, raw)| {
                    let value = canonical(CORPUS, line, raw.get().as_bytes())?;
                    round_trip(&value, CORPUS, line, at.join(&key))?;
                    Ok(value)
                })
                .collect::<Result<Vec<_>, Error>>()?;
            let list = if values.is_empty() {
                CanonValue::Empty
            } else {
                CanonValue::Array(values)
            };
            fields.insert(field("mods"), list);
        }
        if let Some(extra) = record.extra {
            fields.insert(field("extra"), CanonValue::Str(extra));
        }
        if let Some(jewel) = record.jewel {
            let value = canonical(CORPUS, line, jewel.get().as_bytes())?;
            fields.insert(field("jewel"), value);
        }
        fields.insert(field("line"), CanonValue::Str(record.line.clone()));
        fields.insert(field("origin"), CanonValue::Str((*origin).to_owned()));
        if entries
            .insert(record.line, CanonValue::Object(fields))
            .is_some()
        {
            return Err(Error::DuplicateLine { line });
        }
    }
    let count = entries.len();
    let bytes = entries
        .values()
        .flat_map(|record| canon::encode(record).into_bytes().into_iter().chain(*b"\n"))
        .collect();
    Ok((bytes, count))
}

fn field(name: &str) -> CanonKey {
    CanonKey::Str(name.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIFE: &str = r#"{"flags":0,"keywordFlags":0,"name":"Life","type":"BASE","value":10}"#;

    fn record(line: &str, mods: &str, extra: &str) -> String {
        format!(
            r#"{{"extra":{extra},"form":null,"id":"00","line":"{line}","mods":{mods},"origin":["tree"],"special_pattern":null}}"#
        )
    }

    fn generated(records: &[String]) -> Result<(String, usize), Error> {
        let corpus: String = records.iter().map(|r| format!("{r}\n")).collect();
        parse_file(corpus.as_bytes())
            .map(|(bytes, count)| (String::from_utf8(bytes).unwrap(), count))
    }

    #[test]
    fn parse_file_keeps_pob_answer_per_line_in_line_order() {
        let (text, count) = generated(&[
            record("b", &format!("[{LIFE}]"), "null"),
            record("a \\\"x\\\"", "null", r#""a ""#),
            record("c", "[]", r#"" c ""#),
            record("d", "null", "null"),
        ])
        .unwrap();
        let want = [
            r#"{"extra":"a ","line":"a \"x\"","origin":"tree"}"#.to_owned(),
            format!(r#"{{"line":"b","mods":[{LIFE}],"origin":"tree"}}"#),
            r#"{"extra":" c ","line":"c","mods":{"$t":"empty"},"origin":"tree"}"#.to_owned(),
            r#"{"line":"d","origin":"tree"}"#.to_owned(),
        ];
        assert_eq!(text, format!("{}\n", want.join("\n")));
        assert_eq!(count, 4);
        assert_eq!(generated(&[]).unwrap(), (String::new(), 0));
    }

    #[test]
    fn parse_file_keeps_a_records_jewel_identity() {
        let jewel = r#"{"captures":["20"],"entry":"(%d+)"}"#;
        let with =
            record("a", "null", "null").replace(r#""line""#, &format!(r#""jewel":{jewel},"line""#));
        let (text, _) = generated(&[with]).unwrap();
        assert_eq!(
            text,
            format!("{{\"jewel\":{jewel},\"line\":\"a\",\"origin\":\"tree\"}}\n")
        );
    }

    #[test]
    fn parse_file_answers_only_tree_fixture_forms_and_bindings_lines() {
        let with_origin =
            |line: &str, origin: &str| record(line, "null", "null").replace(r#"["tree"]"#, origin);
        let (text, count) = generated(&[
            with_origin("a", r#"["modcache","unique","rare","itemmod","gem"]"#),
            with_origin("b", r#"["modcache","tree"]"#),
            with_origin("c", r#"["unique","fixture"]"#),
            with_origin("e", r#"["modcache","forms"]"#),
            with_origin("f", r#"["tree","fixture","forms"]"#),
            with_origin("g", r#"["fixture","forms"]"#),
            with_origin("h", r#"["itemmod","bindings"]"#),
            with_origin("i", r#"["forms","bindings"]"#),
            // Left out before its mods are checked: they are not canonical.
            record("d", "[{ }]", "null").replace(r#"["tree"]"#, r#"["itemmod"]"#),
        ])
        .unwrap();
        let want = [
            ("b", "tree"),
            ("c", "fixture"),
            ("e", "forms"),
            ("f", "tree"),
            ("g", "fixture"),
            ("h", "bindings"),
            ("i", "forms"),
        ];
        let want = want.map(|(line, origin)| format!(r#"{{"line":"{line}","origin":"{origin}"}}"#));
        assert_eq!(text, format!("{}\n", want.join("\n")));
        assert_eq!(count, 7);
    }

    #[test]
    fn parse_file_corpus_that_fails_a_check_is_an_error() {
        let life = format!("[{LIFE}]");
        let spaced = format!("[{}]", LIFE.replace(":0,", ": 0,"));
        let bad_kind = format!("[{}]", LIFE.replace("BASE", "Base"));
        type Expect = fn(&Error) -> bool;
        let cases: [(Vec<String>, Expect); 4] = [
            (vec!["{".to_owned()], |e| {
                matches!(e, Error::CorpusSyntax { line: 1, .. })
            }),
            (
                vec![record("a", &life, "null"), record("a", "null", "null")],
                |e| matches!(e, Error::DuplicateLine { line: 2 }),
            ),
            (vec![record("a", &spaced, "null")], |e| {
                matches!(e, Error::NotCanonical { line: 1, .. })
            }),
            (
                vec![record("a", &bad_kind, "null")],
                |e| matches!(e, Error::InvalidMod { line: 1, at, .. } if at.as_str() == "/mods/#1"),
            ),
        ];
        for (records, want) in cases {
            let err = generated(&records).unwrap_err();
            assert!(want(&err), "{records:?}: {err:?}");
        }
    }
}
