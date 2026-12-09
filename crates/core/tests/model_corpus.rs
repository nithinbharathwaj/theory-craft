//! The hand-made canon mod corpus: each line decodes, converts to the model and back, and
//! re-encodes to the same bytes, with the expected fallback reason for each tag.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::collections::BTreeSet;

use tc_core::canon::{self, CanonKey, CanonValue};
use tc_core::model::{Fallback, ModKind, Modifier, TagKind};

/// One line per case: `{"expect":"<reasons>","mod":<canon mod>}`.
const CORPUS: &str = include_str!("data/model_corpus.jsonl");

fn reasons(modifier: &Modifier) -> String {
    let reason = |kind: &TagKind| match kind {
        TagKind::Unknown(raw) => match &raw.reason {
            Fallback::UnrecognisedType => "UnrecognisedType".to_owned(),
            Fallback::Deferred => "Deferred".to_owned(),
            Fallback::UnexpectedShape { field } => format!("UnexpectedShape:{field}"),
        },
    };
    let all: Vec<String> = modifier.tags.iter().map(|tag| reason(&tag.kind)).collect();
    all.join(",")
}

#[test]
fn corpus_round_trips_byte_for_byte() {
    let key = |name: &str| CanonKey::Str(name.to_owned());
    let mut kinds = BTreeSet::new();
    for (at, line) in CORPUS.lines().enumerate() {
        let line_no = at + 1;
        let CanonValue::Object(mut case) = canon::decode(line.as_bytes()).unwrap() else {
            panic!("line {line_no}: not an object");
        };
        let modifier = Modifier::try_from(&case[&key("mod")])
            .unwrap_or_else(|error| panic!("line {line_no}: {error}"));
        assert_eq!(
            Some(&CanonValue::Str(reasons(&modifier))),
            case.get(&key("expect")),
            "line {line_no}"
        );
        kinds.insert(modifier.kind.pob_name());
        case.insert(key("mod"), CanonValue::from(&modifier));
        assert_eq!(
            canon::encode(&CanonValue::Object(case)),
            line,
            "line {line_no}"
        );
    }
    let all: BTreeSet<_> = ModKind::ALL.iter().map(|kind| kind.pob_name()).collect();
    assert_eq!(kinds, all, "the corpus covers every mod kind");
}
