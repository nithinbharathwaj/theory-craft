//! Capture and checkpoint instances: their names, keys and outputs, and the JSON form they are
//! read from (docs/design/crosscheck.md §7.1, §7.2, §7.3).

use std::collections::BTreeMap;
use std::fmt;
use std::num::NonZeroU32;
use std::str::FromStr;

use serde::Deserialize;
use serde::de::IgnoredAny;
use tc_core::canon::{self, CanonValue, TypedPath};

use crate::Error;

/// The largest instance or trace document [`parse_instances`] and [`parse_trace_captures`]
/// read.
pub const INSTANCES_CAP: u64 = 64 << 20;

/// The most characters a [`Name`] has.
pub const NAME_LEN: usize = 128;

/// The most characters a [`SkillId`] has.
pub const SKILL_LEN: usize = 256;

/// The name of a capture point, checkpoint, stage, actor, hand or pass:
/// `[A-Za-z0-9][A-Za-z0-9._-]*`, at most [`NAME_LEN`] characters.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
#[serde(try_from = "String")]
pub struct Name(String);

impl Name {
    /// The name as written.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl FromStr for Name {
    type Err = Error;

    /// Fails with [`Error::Invalid`] for a name outside the allowed form.
    fn from_str(text: &str) -> Result<Self, Error> {
        let mut bytes = text.bytes();
        let ok = text.len() <= NAME_LEN
            && bytes.next().is_some_and(|b| b.is_ascii_alphanumeric())
            && bytes.all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'));
        if !ok {
            return Err(Error::invalid("name", text));
        }
        Ok(Self(text.to_owned()))
    }
}

impl TryFrom<String> for Name {
    type Error = Error;

    fn try_from(text: String) -> Result<Self, Error> {
        text.parse()
    }
}

impl fmt::Display for Name {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A skill id as a trace records it (`trace.v1`): non-empty, not `-`, with no `|` and no control
/// character, at most [`SKILL_LEN`] characters. Untrusted text.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
#[serde(try_from = "String")]
pub struct SkillId(String);

impl SkillId {
    /// The id as written.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl FromStr for SkillId {
    type Err = Error;

    /// Fails with [`Error::Invalid`] for an id outside the allowed form.
    fn from_str(text: &str) -> Result<Self, Error> {
        let ok = !text.is_empty()
            && text != "-"
            && text.chars().count() <= SKILL_LEN
            && !text.chars().any(|c| c == '|' || c.is_control());
        if !ok {
            return Err(Error::invalid("skill", text));
        }
        Ok(Self(text.to_owned()))
    }
}

impl TryFrom<String> for SkillId {
    type Error = Error;

    fn try_from(text: String) -> Result<Self, Error> {
        text.parse()
    }
}

/// The key of one capture or checkpoint instance (crosscheck §7.1):
/// `(point, actor, skill, hand, pass, occurrence)`. For our engine, `point` is the checkpoint.
///
/// Displayed as in a trace's `instance` field, `-` standing for no skill or hand:
/// `defence.exit|player|-|-|main|1`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct InstanceKey {
    /// The PoB capture point, or our checkpoint.
    pub point: Name,
    /// The actor.
    pub actor: Name,
    /// The skill, if the instance belongs to one.
    pub skill: Option<SkillId>,
    /// The hand, if the instance belongs to one.
    pub hand: Option<Name>,
    /// The pass.
    pub pass: Name,
    /// Which repeat of the other five fields within one fixture run this is, from 1.
    pub occurrence: NonZeroU32,
}

impl fmt::Display for InstanceKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}|{}|{}|{}|{}|{}",
            self.point,
            self.actor,
            self.skill.as_ref().map_or("-", SkillId::as_str),
            self.hand.as_ref().map_or("-", Name::as_str),
            self.pass,
            self.occurrence
        )
    }
}

/// One capture or checkpoint instance: its key and the flattened output it observed.
#[derive(Clone, Debug, PartialEq)]
pub struct Instance {
    /// The instance key.
    pub key: InstanceKey,
    /// The actor's output at the instance, by typed path; `None` when the actor has no output.
    pub output: Option<BTreeMap<TypedPath, CanonValue>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawInstance {
    point: Name,
    actor: Name,
    skill: Option<SkillId>,
    hand: Option<Name>,
    pass: Name,
    occurrence: NonZeroU32,
    #[serde(default, rename = "call_seq")]
    _call_seq: Option<NonZeroU32>,
    output: Option<serde_json::Value>,
    #[serde(default)]
    state: Option<IgnoredAny>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTrace {
    schema: String,
    #[serde(rename = "input")]
    _input: IgnoredAny,
    #[serde(rename = "capture_points")]
    _capture_points: IgnoredAny,
    #[serde(rename = "calls")]
    _calls: IgnoredAny,
    #[serde(rename = "writes")]
    _writes: IgnoredAny,
    captures: Vec<RawInstance>,
    #[serde(default)]
    objects: Option<IgnoredAny>,
}

/// Parses a JSON array of instances in the form of a `trace.v1` capture (crosscheck §7.2), in
/// the order they were taken: each `{"point", "actor", "skill", "hand", "pass", "occurrence",
/// "call_seq", "output"}`. `output` is in the flattened form (§3.4), `{"$t":"empty"}` when the
/// actor's output has no keys, and `null` when the actor has no output. Our engine's instances use
/// the same form, with the checkpoint as `point` and `call_seq` left out.
///
/// # Errors
///
/// [`Error::TooLarge`] above [`INSTANCES_CAP`]; [`Error::Schema`] for a document of another
/// shape; [`Error::Invalid`] for an output that is not in the flattened form, two instances with
/// one key, or occurrences that do not count 1, 2, … in order for each key.
pub fn parse_instances(bytes: &[u8]) -> Result<Vec<Instance>, Error> {
    let raw: Vec<RawInstance> = crate::driver::parse_capped("instances", bytes, INSTANCES_CAP)?;
    instances(raw)
}

/// Parses a whole `trace.v1` or `trace.v2` document (crosscheck §7.2, design note 0011) and
/// returns its captures as instances, as [`parse_instances`] reads them; the state of a v2
/// injection point is not read.
///
/// # Errors
///
/// [`Error::TooLarge`] above [`INSTANCES_CAP`]; [`Error::Schema`] for a document of another
/// shape; [`Error::Invalid`] for another `schema`, a v1 document with state or an object pool,
/// a v2 document without its pool, and every error of [`parse_instances`].
pub fn parse_trace_captures(bytes: &[u8]) -> Result<Vec<Instance>, Error> {
    let trace: RawTrace = crate::driver::parse_capped("trace", bytes, INSTANCES_CAP)?;
    let has_state = trace.captures.iter().any(|capture| capture.state.is_some());
    match trace.schema.as_str() {
        "trace.v1" if has_state || trace.objects.is_some() => {
            Err(Error::invalid("trace.v1 state", &trace.schema))
        }
        "trace.v2" if trace.objects.is_none() => {
            Err(Error::invalid("trace.v2 objects", &trace.schema))
        }
        "trace.v1" | "trace.v2" => instances(trace.captures),
        other => Err(Error::invalid("trace schema", other)),
    }
}

fn instances(raw: Vec<RawInstance>) -> Result<Vec<Instance>, Error> {
    let instances = raw
        .into_iter()
        .map(|raw| {
            let key = InstanceKey {
                point: raw.point,
                actor: raw.actor,
                skill: raw.skill,
                hand: raw.hand,
                pass: raw.pass,
                occurrence: raw.occurrence,
            };
            let output = raw
                .output
                .map(|json| flat_output(&json))
                .transpose()
                .map_err(|()| Error::invalid("instance output", &key.to_string()))?;
            Ok(Instance { key, output })
        })
        .collect::<Result<Vec<_>, Error>>()?;
    check_occurrences(&instances)?;
    Ok(instances)
}

fn flat_output(json: &serde_json::Value) -> Result<BTreeMap<TypedPath, CanonValue>, ()> {
    if *json == serde_json::json!({"$t": "empty"}) {
        return Ok(BTreeMap::new());
    }
    let table = canon::decode_flat(json.to_string().as_bytes()).map_err(|_| ())?;
    let leaves = canon::flatten(&table).map_err(|_| ())?;
    Ok(leaves
        .into_iter()
        .map(|(path, leaf)| (path, leaf.clone()))
        .collect())
}

/// Checks that no two instances share a key, and that each key's occurrences count 1, 2, … in
/// the order the instances are listed.
pub(super) fn check_occurrences(instances: &[Instance]) -> Result<(), Error> {
    let mut counts: BTreeMap<InstanceKey, u32> = BTreeMap::new();
    for instance in instances {
        let mut repeat = instance.key.clone();
        repeat.occurrence = NonZeroU32::MIN;
        let count = counts.entry(repeat).or_default();
        *count = count.saturating_add(1);
        if instance.key.occurrence.get() != *count {
            return Err(Error::invalid(
                "instance occurrence",
                &instance.key.to_string(),
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_accept_points_checkpoints_and_stages_and_reject_others() {
        for ok in ["initEnv.exit", "SetupModDb", "setup.custom_mods", "a-1"] {
            assert_eq!(ok.parse::<Name>().unwrap().as_str(), ok);
        }
        let long = "a".repeat(NAME_LEN + 1);
        for bad in ["", "-", ".a", "a|b", "a b", "a/b", "é", long.as_str()] {
            assert!(bad.parse::<Name>().is_err(), "{bad:?}");
        }
    }

    const EMPTY: &str = r#"{"$t":"empty"}"#;

    fn one(output: &str) -> String {
        format!(
            r#"{{"point":"p","actor":"player","skill":null,"hand":null,"pass":"main","occurrence":1,"output":{output}}}"#
        )
    }

    #[test]
    fn skill_ids_take_any_text_without_a_bar_or_control_character() {
        for ok in ["FireballPlayer", "Fire ball <b>", "é", "a-"] {
            assert_eq!(ok.parse::<SkillId>().unwrap().as_str(), ok);
        }
        let long = "a".repeat(SKILL_LEN + 1);
        for bad in ["", "-", "a|b", "a\nb", long.as_str()] {
            assert!(bad.parse::<SkillId>().is_err(), "{bad:?}");
        }
    }

    #[test]
    fn trace_documents_of_another_schema_or_shape_are_rejected() {
        let trace = |schema: &str, extra: &str| {
            format!(
                r#"{{"schema":"{schema}","input":{{}},"capture_points":"0","calls":[],"writes":[],"captures":[{}]{extra}}}"#,
                one(EMPTY)
            )
        };
        assert_eq!(
            parse_trace_captures(trace("trace.v1", "").as_bytes())
                .unwrap()
                .len(),
            1
        );
        let err = parse_trace_captures(trace("trace.v3", "").as_bytes()).unwrap_err();
        assert!(
            matches!(
                err,
                Error::Invalid {
                    field: "trace schema",
                    ..
                }
            ),
            "{err}"
        );
        let err = parse_trace_captures(trace("trace.v1", r#","x":1"#).as_bytes()).unwrap_err();
        assert!(matches!(err, Error::Schema { .. }), "{err}");
        let unhashed = trace("trace.v1", "").replace(r#""capture_points":"0","#, "");
        let err = parse_trace_captures(unhashed.as_bytes()).unwrap_err();
        assert!(matches!(err, Error::Schema { .. }), "{err}");
    }

    #[test]
    fn trace_v2_documents_carry_state_only_with_their_object_pool() {
        let state = r#""state":{"data":{"a":1},"refs":{"$t":"empty"}}"#;
        let with_state = one(EMPTY).replacen("\"output\"", &format!("{state},\"output\""), 1);
        let trace = |schema: &str, capture: &str, objects: &str| {
            format!(
                r#"{{"schema":"{schema}","input":{{}},"capture_points":"0","calls":[],"writes":[],"captures":[{capture},{}]{objects}}}"#,
                one(EMPTY).replace(r#""point":"p""#, r#""point":"q""#)
            )
        };
        let pool = r#","objects":{}"#;
        let parsed = parse_trace_captures(trace("trace.v2", &with_state, pool).as_bytes()).unwrap();
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].output, Some(BTreeMap::new()));
        let field = |doc: String| match parse_trace_captures(doc.as_bytes()) {
            Err(Error::Invalid { field, .. }) => field,
            other => panic!("{:?}", other.map(|instances| instances.len())),
        };
        assert_eq!(
            field(trace("trace.v2", &with_state, "")),
            "trace.v2 objects"
        );
        assert_eq!(
            field(trace("trace.v1", &with_state, pool)),
            "trace.v1 state"
        );
        assert_eq!(
            field(trace("trace.v1", &one(EMPTY), pool)),
            "trace.v1 state"
        );
        assert_eq!(field(trace("trace.v1", &with_state, "")), "trace.v1 state");
    }

    #[test]
    fn instance_keys_display_as_the_trace_writes_them() {
        let instances = parse_instances(
            br#"[{"point":"defence.exit","actor":"player","skill":null,"hand":null,"pass":"main","occurrence":1,"call_seq":4,"output":{"$t":"empty"}},
                 {"point":"offence.exit","actor":"player","skill":"Fire ball<b>","hand":"MainHand","pass":"main","occurrence":1,"output":{"/Life":1}},
                 {"point":"offence.exit","actor":"minion","skill":null,"hand":null,"pass":"main","occurrence":1,"output":null}]"#,
        )
        .unwrap();
        let keys: Vec<String> = instances.iter().map(|i| i.key.to_string()).collect();
        assert_eq!(
            keys,
            [
                "defence.exit|player|-|-|main|1",
                "offence.exit|player|Fire ball<b>|MainHand|main|1",
                "offence.exit|minion|-|-|main|1"
            ]
        );
        assert_eq!(instances[0].output.as_ref().map(BTreeMap::len), Some(0));
        assert_eq!(instances[1].output.as_ref().map(BTreeMap::len), Some(1));
        assert_eq!(instances[2].output, None);
    }

    #[test]
    fn instance_documents_with_bad_occurrences_or_outputs_are_rejected() {
        let doc = |entries: &[(&str, u32, &str)]| {
            let items: Vec<String> = entries
                .iter()
                .map(|(pass, occurrence, output)| {
                    let output = if *output == "{}" { EMPTY } else { output };
                    format!(
                        r#"{{"point":"p","actor":"player","skill":null,"hand":null,"pass":"{pass}","occurrence":{occurrence},"output":{output}}}"#
                    )
                })
                .collect();
            format!("[{}]", items.join(","))
        };
        let cases = [
            (doc(&[("main", 2, "{}")]), "instance occurrence"),
            (
                doc(&[("main", 1, "{}"), ("main", 1, "{}")]),
                "instance occurrence",
            ),
            (
                doc(&[("main", 1, "{}"), ("main", 3, "{}")]),
                "instance occurrence",
            ),
            (doc(&[("main", 1, r#"{"Life":1}"#)]), "instance output"),
            (doc(&[("main", 1, "[1]")]), "instance output"),
            ("[".to_owned() + &one("{}") + "]", "instance output"),
        ];
        for (text, field) in cases {
            let err = parse_instances(text.as_bytes()).unwrap_err();
            assert!(
                matches!(&err, Error::Invalid { field: f, .. } if *f == field),
                "{text}: {err}"
            );
        }
        let ok = doc(&[("main", 1, "{}"), ("other", 1, "{}"), ("main", 2, "{}")]);
        assert_eq!(parse_instances(ok.as_bytes()).unwrap().len(), 3);
        for bad in [
            doc(&[("main", 0, "{}")]),
            doc(&[("bad pass", 1, "{}")]),
            r#"[{"point":"p","actor":"player","pass":"main","occurrence":1,"output":{},"x":1}]"#
                .to_owned(),
        ] {
            let err = parse_instances(bad.as_bytes()).unwrap_err();
            assert!(matches!(err, Error::Schema { .. }), "{bad}: {err}");
        }
    }
}
