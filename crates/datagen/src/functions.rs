//! The functions file: every `$fn` marker of the dump, by key (ADR-0002 §4).

use std::collections::BTreeMap;

use tc_core::canon::{self, CanonKey, CanonValue};

use crate::error::Error;

/// The embedded functions found so far: each key with its site.
#[derive(Default)]
pub(crate) struct Functions(BTreeMap<String, String>);

impl Functions {
    /// Adds every function marker, at any depth, in the records of the dump file `file`.
    pub(crate) fn collect(
        &mut self,
        file: &str,
        records: &[(&[u8], CanonValue)],
    ) -> Result<(), Error> {
        for (line, (_, record)) in (1..).zip(records) {
            let mut found = Vec::new();
            markers(record, &mut found);
            for (site, key) in found {
                if self.0.insert(key.to_owned(), site.to_owned()).is_some() {
                    return Err(Error::DuplicateFunction {
                        path: file.to_owned(),
                        line,
                    });
                }
            }
        }
        Ok(())
    }

    /// The functions file, one canon record `{key, site}` per line, ascending by key, and its
    /// number of lines.
    pub(crate) fn into_file(self) -> (Vec<u8>, usize) {
        let records = self.0.len();
        let mut bytes = Vec::new();
        for (key, site) in self.0 {
            let record = CanonValue::Object(BTreeMap::from([
                (CanonKey::Str("key".to_owned()), CanonValue::Str(key)),
                (CanonKey::Str("site".to_owned()), CanonValue::Str(site)),
            ]));
            bytes.extend(canon::encode(&record).as_bytes());
            bytes.push(b'\n');
        }
        (bytes, records)
    }
}

/// Appends the site and key of every function marker in `value`, at any depth.
fn markers<'a>(value: &'a CanonValue, found: &mut Vec<(&'a str, &'a str)>) {
    match value {
        CanonValue::Function { site, key } => found.push((site, key)),
        CanonValue::Array(items) => items.iter().for_each(|item| markers(item, found)),
        CanonValue::Object(entries) => entries.values().for_each(|item| markers(item, found)),
        CanonValue::Number(_) | CanonValue::Bool(_) | CanonValue::Str(_) | CanonValue::Empty => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn records(lines: &[&str]) -> Vec<(&'static [u8], CanonValue)> {
        lines
            .iter()
            .map(|line| (&b""[..], canon::decode(line.as_bytes()).unwrap()))
            .collect()
    }

    #[test]
    fn collect_finds_markers_at_any_depth_and_writes_them_by_key() {
        let mut functions = Functions::default();
        let lines = [
            r#"{"a":[{"f":{"$fn":"Data/B.lua:9","key":"skill:B/f"}}]}"#,
            r#"{"g":{"$fn":"Data/A.lua:3","key":"skill:A/g"},"n":1}"#,
        ];
        functions.collect("skills.jsonl", &records(&lines)).unwrap();
        let (bytes, count) = functions.into_file();
        let want = concat!(
            r#"{"key":"skill:A/g","site":"Data/A.lua:3"}"#,
            "\n",
            r#"{"key":"skill:B/f","site":"Data/B.lua:9"}"#,
            "\n",
        );
        assert_eq!(
            (String::from_utf8(bytes).unwrap().as_str(), count),
            (want, 2)
        );
    }

    #[test]
    fn collect_key_seen_before_is_an_error_at_its_line() {
        let mut functions = Functions::default();
        let line = r#"{"g":{"$fn":"Data/A.lua:3","key":"skill:A/g"}}"#;
        functions
            .collect("skills.jsonl", &records(&[line]))
            .unwrap();
        let err = functions
            .collect("gems.jsonl", &records(&[r#"{"$t":"empty"}"#, line]))
            .unwrap_err();
        assert!(
            matches!(&err, Error::DuplicateFunction { path, line: 2 } if path == "gems.jsonl"),
            "{err:?}"
        );
    }
}
