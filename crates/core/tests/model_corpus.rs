//! The hand-made canon mod corpus: each line decodes, converts to the model and back, and
//! re-encodes to the same bytes, with the expected typed kind or fallback reason for each tag.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::collections::BTreeSet;

use tc_core::canon::{self, CanonKey, CanonValue};
use tc_core::model::{Fallback, ModKind, Modifier, TagKind};

/// One line per case: `{"expect":"<labels>","mod":<canon mod>}`.
const CORPUS: &str = include_str!("data/model_corpus.jsonl");

/// The typed kind's name, or the fallback reason of a raw tag.
fn label(kind: &TagKind) -> String {
    let typed = match kind {
        TagKind::Condition(_) => "Condition",
        TagKind::ActorCondition(_) => "ActorCondition",
        TagKind::Multiplier(_) => "Multiplier",
        TagKind::MultiplierThreshold(_) => "MultiplierThreshold",
        TagKind::PerStat(_) => "PerStat",
        TagKind::PercentStat(_) => "PercentStat",
        TagKind::StatThreshold(_) => "StatThreshold",
        TagKind::SkillType(_) => "SkillType",
        TagKind::SkillName(_) => "SkillName",
        TagKind::SkillId(_) => "SkillId",
        TagKind::SkillPart(_) => "SkillPart",
        TagKind::SlotName(_) => "SlotName",
        TagKind::GemTag(_) => "GemTag",
        TagKind::MonsterTag(_) => "MonsterTag",
        TagKind::BaseFlag(_) => "BaseFlag",
        TagKind::ModFlagOr(_) => "ModFlagOr",
        TagKind::KeywordFlagAnd(_) => "KeywordFlagAnd",
        TagKind::Limit(_) => "Limit",
        TagKind::DistanceRamp(_) => "DistanceRamp",
        TagKind::SocketedIn(_) => "SocketedIn",
        TagKind::ItemCondition(_) => "ItemCondition",
        TagKind::Global => "Global",
        TagKind::GlobalEffect(_) => "GlobalEffect",
        TagKind::IgnoreCond => "IgnoreCond",
        TagKind::Unknown(raw) => match &raw.reason {
            Fallback::UnrecognisedType => "UnrecognisedType",
            Fallback::Deferred => "Deferred",
            Fallback::UnexpectedShape { field } => return format!("UnexpectedShape:{field}"),
        },
    };
    typed.to_owned()
}

fn labels(modifier: &Modifier) -> Vec<String> {
    modifier.tags.iter().map(|tag| label(&tag.kind)).collect()
}

#[test]
fn corpus_round_trips_byte_for_byte() {
    let key = |name: &str| CanonKey::Str(name.to_owned());
    let mut kinds = BTreeSet::new();
    let mut seen = BTreeSet::new();
    for (at, line) in CORPUS.lines().enumerate() {
        let line_no = at + 1;
        let CanonValue::Object(mut case) = canon::decode(line.as_bytes()).unwrap() else {
            panic!("line {line_no}: not an object");
        };
        let modifier = Modifier::try_from(&case[&key("mod")])
            .unwrap_or_else(|error| panic!("line {line_no}: {error}"));
        assert_eq!(
            Some(&CanonValue::Str(labels(&modifier).join(","))),
            case.get(&key("expect")),
            "line {line_no}"
        );
        kinds.insert(modifier.kind.pob_name());
        seen.extend(labels(&modifier));
        case.insert(key("mod"), CanonValue::from(&modifier));
        assert_eq!(
            canon::encode(&CanonValue::Object(case)),
            line,
            "line {line_no}"
        );
    }
    let all: BTreeSet<_> = ModKind::ALL.iter().map(|kind| kind.pob_name()).collect();
    assert_eq!(kinds, all, "the corpus covers every mod kind");
    let typed = [
        "Condition",
        "ActorCondition",
        "Multiplier",
        "MultiplierThreshold",
        "PerStat",
        "PercentStat",
        "StatThreshold",
        "SkillType",
        "SkillName",
        "SkillId",
        "SkillPart",
        "SlotName",
        "GemTag",
        "MonsterTag",
        "BaseFlag",
        "ModFlagOr",
        "KeywordFlagAnd",
        "Limit",
        "DistanceRamp",
        "SocketedIn",
        "ItemCondition",
        "Global",
        "GlobalEffect",
        "IgnoreCond",
    ];
    for kind in typed {
        assert!(seen.contains(kind), "the corpus covers typed {kind}");
    }
}
