//! Keyed records and their TSV form, the line format of the committed baseline
//! (docs/design/crosscheck.md §9.5).
//!
//! Baseline text comes from pull requests and is untrusted: [`Records::from_tsv`] accepts only
//! the canonical bytes that [`Records::to_tsv`] writes, so a file parses exactly when it
//! round-trips.

use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;

use tc_core::canon::TypedPath;

use crate::Error;
use crate::compare::Verdict;
use crate::inventory::ItemRef;

/// The largest TSV document [`Records::from_tsv`] reads.
pub const TSV_CAP: u64 = 64 << 20;

/// The header line of every TSV document, with its line feed.
pub const TSV_HEADER: &str = "mode\tlevel\titem\tactor\tassertion\tstatus\n";

/// Declares a field enum whose variants are written as fixed words.
macro_rules! words {
    ($(#[$meta:meta])* $name:ident, $field:literal { $($(#[$vmeta:meta])* $variant:ident => $word:literal,)+ }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub enum $name {
            $($(#[$vmeta])* $variant,)+
        }

        impl $name {
            /// Every value, in declaration order.
            pub const ALL: &'static [Self] = &[$(Self::$variant,)+];

            /// The word written in a record.
            #[must_use]
            pub fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $word,)+
                }
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(self.as_str())
            }
        }

        impl FromStr for $name {
            type Err = Error;

            /// Fails with [`Error::Invalid`] for anything but one of the words.
            fn from_str(text: &str) -> Result<Self, Error> {
                match text {
                    $($word => Ok(Self::$variant),)+
                    _ => Err(Error::invalid($field, text)),
                }
            }
        }
    };
}

words! {
    /// How the engine was run for a record (crosscheck §9.5, §9.7).
    Mode, "mode" {
        /// Mods taken from PoB.
        Oracle => "oracle",
        /// Our cold parser, without oracle fallback.
        Parser => "parser",
        /// PoB state injected at a capture point.
        Injected => "injected",
        /// Our parser with oracle fallback; never a pass metric.
        Production => "production",
    }
}

words! {
    /// The crosscheck level of a record's item.
    Level, "level" {
        /// Exact primitives: numerics, helpers, ModDB, luapat.
        L0 => "L0",
        /// Mod lines.
        L1 => "L1",
        /// Tree nodes.
        L2 => "L2",
        /// Items.
        L3 => "L3",
        /// Scenario fixtures.
        L4 => "L4",
        /// Contributed builds.
        L5 => "L5",
        /// Perturbed builds.
        L6 => "L6",
    }
}

words! {
    /// The actor a record's assertion is about.
    Actor, "actor" {
        /// The player.
        Player => "player",
        /// The minion.
        Minion => "minion",
        /// No actor: the item is not a build (written `-`).
        None => "-",
    }
}

words! {
    /// The outcome of one record (crosscheck §9.5).
    Status, "status" {
        /// The values match.
        Pass => "PASS",
        /// The values differ beyond their tolerance.
        Fail => "FAIL",
        /// A required path is missing from our output.
        Missing => "MISSING",
        /// A path that must be absent is in our output.
        Present => "PRESENT",
        /// The assertion was not evaluated.
        Skip => "SKIP",
        /// The path matches `[exclude]` and is not compared.
        Excluded => "EXCLUDED",
        /// PoB's own result varies between runs and ours is one of them; never a pass.
        Divergence => "DIVERGENCE",
        /// The candidate crashed, timed out or broke the protocol for the item.
        Error => "ERROR",
    }
}

impl From<Verdict> for Status {
    fn from(verdict: Verdict) -> Self {
        match verdict {
            Verdict::Pass => Self::Pass,
            Verdict::Fail => Self::Fail,
            Verdict::Missing => Self::Missing,
            Verdict::Present => Self::Present,
            Verdict::Excluded => Self::Excluded,
        }
    }
}

/// The id of an item: a fixture id, or an L0 to L3 golden id. Non-empty, with no C0 control
/// character and no DEL, so it never holds a tab or a line break.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ItemId(String);

impl ItemId {
    /// The id as written.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl FromStr for ItemId {
    type Err = Error;

    /// Fails with [`Error::Invalid`] for an empty id or one with a control character.
    fn from_str(text: &str) -> Result<Self, Error> {
        if text.is_empty() || has_control(text) {
            return Err(Error::invalid("item", text));
        }
        Ok(Self(text.to_owned()))
    }
}

impl fmt::Display for ItemId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// What a record asserts (crosscheck §9.5): an output path, or a whole-item check.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Assertion {
    /// An output path, with no control character in its encoded form.
    Path(TypedPath),
    /// The setup ModDB matches PoB's (`setup-mods`).
    SetupMods,
    /// A mod line parses as PoB parses it (`parse`).
    Parse,
    /// An L0 to L3 line's result (`result`).
    Result,
    /// The dispatch contract holds (`dispatch`).
    Dispatch,
    /// The runtime trace is valid (`trace-valid`).
    TraceValid,
}

impl Assertion {
    /// The assertion as written: the encoded path, or the keyword.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Path(path) => path.as_str(),
            Self::SetupMods => "setup-mods",
            Self::Parse => "parse",
            Self::Result => "result",
            Self::Dispatch => "dispatch",
            Self::TraceValid => "trace-valid",
        }
    }
}

impl TryFrom<TypedPath> for Assertion {
    type Error = Error;

    /// Fails with [`Error::Invalid`] for a path whose encoded form has a control character,
    /// which no TSV line can hold.
    fn try_from(path: TypedPath) -> Result<Self, Error> {
        if has_control(path.as_str()) {
            return Err(Error::invalid("assertion", path.as_str()));
        }
        Ok(Self::Path(path))
    }
}

impl FromStr for Assertion {
    type Err = Error;

    /// Fails with [`Error::Invalid`] for anything but a keyword or a typed path.
    fn from_str(text: &str) -> Result<Self, Error> {
        match text {
            "setup-mods" => Ok(Self::SetupMods),
            "parse" => Ok(Self::Parse),
            "result" => Ok(Self::Result),
            "dispatch" => Ok(Self::Dispatch),
            "trace-valid" => Ok(Self::TraceValid),
            _ => TypedPath::parse(text)
                .map_err(|_| Error::invalid("assertion", text))
                .and_then(Self::try_from),
        }
    }
}

impl fmt::Display for Assertion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The key of a record: (mode, level, item, actor, assertion).
///
/// Keys order by their written fields, compared as bytes one field after the other. No field
/// holds a character below the tab that separates them, so this is also the byte order of the
/// TSV lines.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RecordKey {
    /// The mode.
    pub mode: Mode,
    /// The level.
    pub level: Level,
    /// The item.
    pub item: ItemId,
    /// The actor.
    pub actor: Actor,
    /// The assertion.
    pub assertion: Assertion,
}

impl RecordKey {
    /// Checks the actor against the level: `-` for an L0 to L3 record, and only there.
    fn check_actor(&self) -> Result<(), Error> {
        let no_build = matches!(self.level, Level::L0 | Level::L1 | Level::L2 | Level::L3);
        if no_build == (self.actor == Actor::None) {
            return Ok(());
        }
        let mut text = String::new();
        push_line(&mut text, self, "");
        Err(Error::invalid("actor for level", text.trim_end()))
    }

    fn fields(&self) -> [&str; 5] {
        [
            self.mode.as_str(),
            self.level.as_str(),
            self.item.as_str(),
            self.actor.as_str(),
            self.assertion.as_str(),
        ]
    }
}

impl Ord for RecordKey {
    fn cmp(&self, other: &Self) -> Ordering {
        self.fields().cmp(&other.fields())
    }
}

impl PartialOrd for RecordKey {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// A set of records: one status per key, in key order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Records {
    records: BTreeMap<RecordKey, Status>,
}

impl Records {
    /// Adds a record.
    ///
    /// # Errors
    ///
    /// [`Error::Invalid`] if a record with this key is already present, or its actor does not fit
    /// its level: `-` exactly for L0 to L3.
    pub fn insert(&mut self, key: RecordKey, status: Status) -> Result<(), Error> {
        key.check_actor()?;
        if self.records.contains_key(&key) {
            let mut text = String::new();
            push_line(&mut text, &key, status.as_str());
            return Err(Error::invalid("duplicate record", text.trim_end()));
        }
        self.records.insert(key, status);
        Ok(())
    }

    /// Records an item that cannot be scored in `mode`, for example because an output path
    /// cannot be made into a record: every record of `mode` and `item` is dropped, and each of
    /// `keys`, the item's applicable records, is recorded `ERROR`. An item without applicable
    /// records is only dropped.
    ///
    /// Spec: crosscheck.md §9.5.
    ///
    /// # Errors
    ///
    /// [`Error::Invalid`] if a key belongs to another mode or item; `self` is then unchanged.
    pub fn set_item_error(
        &mut self,
        mode: Mode,
        item: &ItemRef,
        keys: impl IntoIterator<Item = RecordKey>,
    ) -> Result<(), Error> {
        let keys: Vec<RecordKey> = keys.into_iter().collect();
        let same_item =
            |key: &RecordKey| key.mode == mode && key.level == item.level && key.item == item.id;
        if let Some(other) = keys.iter().find(|key| !same_item(key)) {
            let mut text = String::new();
            push_line(&mut text, other, Status::Error.as_str());
            return Err(Error::invalid("item error key", text.trim_end()));
        }
        for key in &keys {
            key.check_actor()?;
        }
        self.records.retain(|key, _| !same_item(key));
        for key in keys {
            self.records.insert(key, Status::Error);
        }
        Ok(())
    }

    /// The status of the record with `key`, if there is one.
    #[must_use]
    pub fn get(&self, key: &RecordKey) -> Option<Status> {
        self.records.get(key).copied()
    }

    /// The records in key order.
    pub fn iter(&self) -> impl Iterator<Item = (&RecordKey, Status)> {
        self.records.iter().map(|(key, status)| (key, *status))
    }

    /// The number of records.
    #[must_use]
    pub fn len(&self) -> usize {
        self.records.len()
    }

    /// Whether there are no records.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }

    /// The canonical TSV document: [`TSV_HEADER`], then one line per record in key order, each
    /// ending in a line feed.
    #[must_use]
    pub fn to_tsv(&self) -> String {
        let mut out = String::from(TSV_HEADER);
        for (key, status) in self.iter() {
            push_line(&mut out, key, status.as_str());
        }
        out
    }

    /// Parses a TSV document, accepting only the bytes [`Self::to_tsv`] would write.
    ///
    /// Spec: crosscheck.md §9.5.
    ///
    /// # Errors
    ///
    /// [`Error::TooLarge`] above [`TSV_CAP`]; [`Error::Invalid`] for text that is not UTF-8, a
    /// wrong header, a missing final line feed, an empty line, a line without exactly six
    /// fields, an invalid field, or a line not strictly after the one before it.
    pub fn from_tsv(bytes: &[u8]) -> Result<Self, Error> {
        let len = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
        if len > TSV_CAP {
            return Err(Error::TooLarge {
                what: "TSV document",
                len,
                cap: TSV_CAP,
            });
        }
        let text =
            std::str::from_utf8(bytes).map_err(|_| Error::invalid("TSV encoding", "not UTF-8"))?;
        let Some(body) = text.strip_prefix(TSV_HEADER) else {
            let first = text.split('\n').next().unwrap_or_default();
            return Err(Error::invalid("TSV header", first));
        };
        if !body.is_empty() && !body.ends_with('\n') {
            return Err(Error::invalid("TSV line", "no final line feed"));
        }
        let mut records = Self::default();
        for (index, text) in body.split_terminator('\n').enumerate() {
            let at = || format!("line {}: {text}", index.saturating_add(2));
            let (key, status) = parse_line(text).map_err(|_| Error::invalid("TSV line", &at()))?;
            if records
                .records
                .last_key_value()
                .is_some_and(|(last, _)| *last >= key)
            {
                return Err(Error::invalid("TSV order", &at()));
            }
            records.records.insert(key, status);
        }
        Ok(records)
    }
}

/// Appends a record's TSV line, with `status` in its last field, and its line feed.
pub(crate) fn push_line(out: &mut String, key: &RecordKey, status: &str) {
    for field in key.fields() {
        out.push_str(field);
        out.push('\t');
    }
    out.push_str(status);
    out.push('\n');
}

fn parse_line(text: &str) -> Result<(RecordKey, Status), Error> {
    let fields: Vec<&str> = text.splitn(7, '\t').collect();
    let [mode, level, item, actor, assertion, status] = fields[..] else {
        return Err(Error::invalid("TSV fields", text));
    };
    let key = RecordKey {
        mode: mode.parse()?,
        level: level.parse()?,
        item: item.parse()?,
        actor: actor.parse()?,
        assertion: assertion.parse()?,
    };
    key.check_actor()?;
    Ok((key, status.parse()?))
}

/// Whether `text` has a C0 control character or DEL.
fn has_control(text: &str) -> bool {
    text.chars().any(|c| c.is_ascii_control())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A record key from its five written fields.
    pub(crate) fn key(
        mode: &str,
        level: &str,
        item: &str,
        actor: &str,
        assertion: &str,
    ) -> RecordKey {
        RecordKey {
            mode: mode.parse().unwrap(),
            level: level.parse().unwrap(),
            item: item.parse().unwrap(),
            actor: actor.parse().unwrap(),
            assertion: assertion.parse().unwrap(),
        }
    }

    /// Records from `(key, status)` pairs.
    pub(crate) fn records(pairs: impl IntoIterator<Item = (RecordKey, Status)>) -> Records {
        let mut records = Records::default();
        for (key, status) in pairs {
            records.insert(key, status).unwrap();
        }
        records
    }

    const SAMPLE: &str = "mode\tlevel\titem\tactor\tassertion\tstatus\n\
        injected\tL4\tw\tplayer\tsetup-mods\tSKIP\n\
        oracle\tL0\tmoddb#000001\t-\tresult\tERROR\n\
        oracle\tL4\ta\tplayer\t/Life\tPASS\n\
        oracle\tL4\ta\tplayer\tdispatch\tDIVERGENCE\n\
        oracle\tL4\ta-b\tminion\t/Minion/#1\tPRESENT\n\
        oracle\tL4\ta.b\tplayer\t/~0x\tMISSING\n\
        parser\tL1\tline 7\t-\tparse\tFAIL\n\
        production\tL6\tp\tplayer\ttrace-valid\tEXCLUDED\n";

    fn sample() -> Records {
        // Inserted out of order: to_tsv sorts by the written fields.
        records([
            (
                key("production", "L6", "p", "player", "trace-valid"),
                Status::Excluded,
            ),
            (
                key("oracle", "L4", "a.b", "player", "/~0x"),
                Status::Missing,
            ),
            (
                key("oracle", "L4", "a", "player", "dispatch"),
                Status::Divergence,
            ),
            (
                key("oracle", "L4", "a-b", "minion", "/Minion/#1"),
                Status::Present,
            ),
            (key("parser", "L1", "line 7", "-", "parse"), Status::Fail),
            (key("oracle", "L4", "a", "player", "/Life"), Status::Pass),
            (
                key("oracle", "L0", "moddb#000001", "-", "result"),
                Status::Error,
            ),
            (
                key("injected", "L4", "w", "player", "setup-mods"),
                Status::Skip,
            ),
        ])
    }

    #[test]
    fn records_write_canonical_tsv_in_line_byte_order() {
        let tsv = sample().to_tsv();
        assert_eq!(tsv, SAMPLE);
        let lines: Vec<&str> = tsv.lines().skip(1).collect();
        assert!(lines.is_sorted());
    }

    #[test]
    fn canonical_tsv_round_trips() {
        assert_eq!(Records::from_tsv(SAMPLE.as_bytes()).unwrap(), sample());
        let empty = Records::from_tsv(TSV_HEADER.as_bytes()).unwrap();
        assert!(empty.is_empty());
        assert_eq!(empty.to_tsv(), TSV_HEADER);
    }

    #[test]
    fn non_canonical_or_invalid_tsv_is_rejected() {
        let row = "oracle\tL4\ta\tplayer\t/Life\tPASS";
        let doc = |body: &str| format!("{TSV_HEADER}{body}");
        let cases: Vec<(String, &str)> = vec![
            (String::new(), "TSV header"),
            (format!("\u{feff}{}", doc("")), "TSV header"),
            (TSV_HEADER.replace('\n', "\r\n"), "TSV header"),
            (TSV_HEADER.replace("status", "result"), "TSV header"),
            (doc(row), "TSV line"),
            (doc(&format!("{row}\r\n")), "TSV line"),
            (doc(&format!("{row}\n\n")), "TSV line"),
            (doc("oracle\tL4\ta\tplayer\tPASS\n"), "TSV line"),
            (doc(&format!("{row}\tx\n")), "TSV line"),
            (doc(&format!("{row} \n")), "TSV line"),
            (doc("oracle\tL4\ta\tplayer\t/Life\tpass\n"), "TSV line"),
            (doc("Oracle\tL4\ta\tplayer\t/Life\tPASS\n"), "TSV line"),
            (doc("oracle\tL7\ta\tplayer\t/Life\tPASS\n"), "TSV line"),
            (doc("oracle\tL4\t\tplayer\t/Life\tPASS\n"), "TSV line"),
            (doc("oracle\tL4\ta\x7f\tplayer\t/Life\tPASS\n"), "TSV line"),
            (doc("oracle\tL4\ta\tPlayer\t/Life\tPASS\n"), "TSV line"),
            (doc("oracle\tL4\ta\t-\t/Life\tPASS\n"), "TSV line"),
            (doc("oracle\tL0\ta\tplayer\tresult\tPASS\n"), "TSV line"),
            (doc("parser\tL3\ta\tminion\tresult\tPASS\n"), "TSV line"),
            (doc("oracle\tL4\ta\tplayer\tLife\tPASS\n"), "TSV line"),
            (doc("oracle\tL4\ta\tplayer\t/#01\tPASS\n"), "TSV line"),
            (doc("oracle\tL4\ta\tplayer\t/a\u{b}b\tPASS\n"), "TSV line"),
            (doc(&format!("{row}\n{row}\n")), "TSV order"),
            (
                doc(&format!(
                    "{row}\noracle\tL4\ta\tplayer\t/Life2\tPASS\noracle\tL4\ta\tplayer\t/Life1\tPASS\n"
                )),
                "TSV order",
            ),
        ];
        for (text, field) in cases {
            let err = Records::from_tsv(text.as_bytes()).unwrap_err();
            assert!(
                matches!(&err, Error::Invalid { field: f, .. } if *f == field),
                "{text:?}: {err}"
            );
        }
        let err = Records::from_tsv(b"mode\tlevel\xff").unwrap_err();
        assert!(matches!(
            err,
            Error::Invalid {
                field: "TSV encoding",
                ..
            }
        ));
    }

    #[test]
    fn oversized_tsv_is_rejected_before_parsing() {
        let len = usize::try_from(TSV_CAP).unwrap() + 1;
        let err = Records::from_tsv(&vec![b'x'; len]).unwrap_err();
        assert!(matches!(err, Error::TooLarge { cap: TSV_CAP, .. }));
    }

    #[test]
    fn line_errors_name_the_line_as_an_excerpt() {
        let text = format!(
            "{TSV_HEADER}oracle\tL4\ta\tplayer\t/Life\tPASS\noracle\tL4\t<b>\tplayer\t/Life\tBAD\n"
        );
        let err = Records::from_tsv(text.as_bytes()).unwrap_err();
        assert!(
            matches!(&err, Error::Invalid { value, .. } if value == "line 3: oracle?L4??b??player?/Life?BAD"),
            "{err}"
        );
    }

    #[test]
    fn the_actor_must_fit_the_level() {
        let cases = [
            ("L0", "-", true),
            ("L3", "-", true),
            ("L4", "player", true),
            ("L6", "minion", true),
            ("L0", "player", false),
            ("L3", "minion", false),
            ("L4", "-", false),
            ("L6", "-", false),
        ];
        for (level, actor, fits) in cases {
            let mut records = Records::default();
            let result = records.insert(key("oracle", level, "a", actor, "result"), Status::Pass);
            assert_eq!(result.is_ok(), fits, "{level} {actor}");
            if !fits {
                assert!(matches!(
                    result,
                    Err(Error::Invalid {
                        field: "actor for level",
                        ..
                    })
                ));
                let item = ItemRef {
                    level: level.parse().unwrap(),
                    id: "a".parse().unwrap(),
                };
                let key = key("oracle", level, "a", actor, "result");
                assert!(records.set_item_error(Mode::Oracle, &item, [key]).is_err());
                assert!(records.is_empty());
            }
        }
    }

    #[test]
    fn a_duplicate_record_is_rejected() {
        let mut records = sample();
        let err = records
            .insert(key("oracle", "L4", "a", "player", "/Life"), Status::Fail)
            .unwrap_err();
        assert!(matches!(
            err,
            Error::Invalid {
                field: "duplicate record",
                ..
            }
        ));
        assert_eq!(records, sample());
    }

    #[test]
    fn assertions_reject_paths_a_tsv_line_cannot_hold() {
        let path = TypedPath::parse("/a\tb").unwrap();
        assert!(Assertion::try_from(path).is_err());
        let path = TypedPath::parse("/a b").unwrap();
        assert_eq!(Assertion::try_from(path).unwrap().as_str(), "/a b");
        assert!("".parse::<ItemId>().is_err());
        assert_eq!("x".parse::<ItemId>().unwrap().to_string(), "x");
    }

    #[test]
    fn an_item_with_an_unrecordable_output_path_becomes_error_records() {
        let mut got = records([
            (key("oracle", "L4", "a", "player", "/Life"), Status::Pass),
            (key("oracle", "L4", "a", "player", "/Mana"), Status::Fail),
            (
                key("oracle", "L4", "a", "minion", "/Minion/x"),
                Status::Present,
            ),
            (key("oracle", "L4", "b", "player", "/Life"), Status::Pass),
            (key("parser", "L4", "a", "player", "/Life"), Status::Pass),
        ]);
        let hostile = TypedPath::parse("/Minion/a\tb").unwrap();
        assert!(Assertion::try_from(hostile).is_err());
        let applicable = [
            key("oracle", "L4", "a", "player", "/Life"),
            key("oracle", "L4", "a", "player", "/Mana"),
        ];
        let a = ItemRef {
            level: Level::L4,
            id: "a".parse().unwrap(),
        };
        got.set_item_error(Mode::Oracle, &a, applicable).unwrap();
        let expected = records([
            (key("oracle", "L4", "a", "player", "/Life"), Status::Error),
            (key("oracle", "L4", "a", "player", "/Mana"), Status::Error),
            (key("oracle", "L4", "b", "player", "/Life"), Status::Pass),
            (key("parser", "L4", "a", "player", "/Life"), Status::Pass),
        ]);
        assert_eq!(got, expected);
        got.set_item_error(Mode::Parser, &a, []).unwrap();
        let dropped = records([
            (key("oracle", "L4", "a", "player", "/Life"), Status::Error),
            (key("oracle", "L4", "a", "player", "/Mana"), Status::Error),
            (key("oracle", "L4", "b", "player", "/Life"), Status::Pass),
        ]);
        assert_eq!(got, dropped);
    }

    #[test]
    fn item_error_keys_must_belong_to_the_mode_and_item() {
        let first = key("oracle", "L4", "a", "player", "/Life");
        let a = ItemRef {
            level: Level::L4,
            id: "a".parse().unwrap(),
        };
        let others = [
            key("parser", "L4", "a", "player", "/Life"),
            key("oracle", "L5", "a", "player", "/Life"),
            key("oracle", "L4", "b", "player", "/Life"),
        ];
        for other in others {
            let mut got = sample();
            let err = got
                .set_item_error(Mode::Oracle, &a, [first.clone(), other.clone()])
                .unwrap_err();
            assert!(
                matches!(
                    err,
                    Error::Invalid {
                        field: "item error key",
                        ..
                    }
                ),
                "{other:?}"
            );
            assert_eq!(got, sample());
        }
    }

    #[test]
    fn comparator_verdicts_map_to_their_statuses() {
        let cases = [
            (Verdict::Pass, Status::Pass),
            (Verdict::Fail, Status::Fail),
            (Verdict::Missing, Status::Missing),
            (Verdict::Present, Status::Present),
            (Verdict::Excluded, Status::Excluded),
        ];
        for (verdict, status) in cases {
            assert_eq!(Status::from(verdict), status);
            assert_eq!(status.to_string().parse::<Status>().unwrap(), status);
        }
    }
}
