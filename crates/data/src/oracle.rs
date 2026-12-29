//! The oracle parse table and [`OracleModSource`], the [`ModSource`] that answers from it
//! (ADR-0001 §8, ADR-0002 §5).

use std::mem::size_of;

use tc_core::budget::Counter;
use tc_core::canon::CanonKey;
use tc_core::model::{
    JEWEL_FUNC_ARGS, JewelFunc, JewelFuncKind, JewelFuncStage, ModValue, Modifier, TableKey,
};
use tc_core::{ModSource, ParseResult, RequestBudget};

use tc_core::canon::{CanonValue, TypedPath};

use crate::error::{Error, RecordProblem};
use crate::game_data::in_record;
use crate::manifest::FileName;
use crate::read::{At, Problem};

/// PoB's own answer for every mod line in the oracle parse table, looked up by exact line.
///
/// The table holds what `modLib.parseMod` returned for each line, `extra` included, so a line PoB
/// parses only in part, or not at all, is still answered: its [`ParseResult`] carries PoB's
/// `mods` (`None` when PoB returned no list) and `extra`, and turning that into a diagnostic is
/// the caller's job. Only a line the table does not hold has no answer:
/// [`lookup`](Self::lookup) gives [`UnsupportedLine`], and [`ModSource::parse`] gives `Ok(None)`.
///
/// Lookup is exact, so a caller must ask for the lines PoB parsed (PLAN M1-17): custom-mod lines
/// with colour escapes stripped as `StripEscapes` does, trimmed of Lua's ASCII `%s` set (space,
/// `\t`, `\n`, `\v`, `\f`, `\r`) and with blank lines skipped; and tree stat lines walked as
/// `PassiveTreeClass:ProcessStats` does, joining a line PoB does not fully parse with the
/// following ones. A caller turns `Ok(None)` into a diagnostic, never into "no mods".
///
/// ```
/// use tc_core::{ModSource, RequestBudget};
/// use tc_data::{OracleModSource, UnsupportedLine};
///
/// let oracle = OracleModSource::default();
/// assert_eq!(oracle.lookup("+5 to Strength"), Err(UnsupportedLine));
/// let answer = oracle.parse("+5 to Strength", &mut RequestBudget::default())?;
/// assert_eq!(answer, None);
/// # Ok::<(), tc_core::Error>(())
/// ```
#[derive(Clone, Debug, Default)]
pub struct OracleModSource {
    /// Ascending by line, without repeats.
    entries: Box<[(Box<str>, ParseResult, OracleOrigin)]>,
}

/// Where the L1 corpus took an oracle line from: the first of the line's origins in the order
/// tree, fixture, forms, bindings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum OracleOrigin {
    /// A stat line of the tree's nodes, or a join of such lines PoB tries.
    Tree,
    /// A custom-mod line of an active L4 fixture.
    Fixture,
    /// A hand-picked line of the L1 corpus's `forms` group.
    Forms,
    /// A line the L1 corpus holds for a bound parser function.
    Bindings,
    /// A line PoB's `Item` class handed `parseMod` while the L3 corpus built its items.
    Item,
}

impl OracleOrigin {
    /// The origin named `name` in the oracle parse file.
    fn from_name(name: &str) -> Option<Self> {
        match name {
            "tree" => Some(Self::Tree),
            "fixture" => Some(Self::Fixture),
            "forms" => Some(Self::Forms),
            "bindings" => Some(Self::Bindings),
            _ => None,
        }
    }
}

/// The diagnostic for a mod line the oracle parse table holds no answer for.
///
/// It carries no line text: the caller holds the line it asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the mod line is not in the oracle parse table")]
pub struct UnsupportedLine;

impl OracleModSource {
    /// The table built from entries that ascend strictly by line.
    pub(crate) fn from_sorted(entries: Vec<(Box<str>, ParseResult, OracleOrigin)>) -> Self {
        debug_assert!(entries.is_sorted_by(|(a, ..), (b, ..)| a < b));
        Self {
            entries: entries.into_boxed_slice(),
        }
    }

    /// The table of the oracle parse file's `records`: `{line, mods, extra, origin}` each, the lines
    /// ascending by bytes without repeats, as the data's `oracle/parse` holds them.
    ///
    /// # Errors
    ///
    /// [`Error::Record`] for a record that is not an answer, or whose line does not ascend.
    pub fn from_records(records: &[CanonValue]) -> Result<Self, Error> {
        Self::from_records_read(records, Self::read_entry)
    }

    /// The table of the L3 corpus's `parse.jsonl` `records`: `{line, mods, extra}` each, the lines
    /// ascending by bytes without repeats, every line of origin [`OracleOrigin::Item`].
    ///
    /// # Errors
    ///
    /// [`Error::Record`] for a record that is not an answer, or whose line does not ascend.
    pub fn from_item_records(records: &[CanonValue]) -> Result<Self, Error> {
        Self::from_records_read(records, |at| {
            let (line, answer) = Self::read_answer(at, &[])?;
            Ok((line, answer, OracleOrigin::Item))
        })
    }

    /// The table of `records`, each read by `read`, whose lines must ascend by bytes.
    fn from_records_read(
        records: &[CanonValue],
        read: impl Fn(&At<'_>) -> Result<(Box<str>, ParseResult, OracleOrigin), Problem>,
    ) -> Result<Self, Error> {
        let mut entries: Vec<(Box<str>, _, _)> = Vec::with_capacity(records.len());
        for (record, value) in (1..).zip(records) {
            let in_oracle = in_record(FileName::OracleParse, record);
            let entry = read(&At::root(value)).map_err(in_oracle)?;
            if entries.last().is_some_and(|(last, ..)| *last >= entry.0) {
                return Err(in_record(FileName::OracleParse, record)(Problem {
                    path: TypedPath::default(),
                    problem: RecordProblem::LineOrder,
                }));
            }
            entries.push(entry);
        }
        Ok(Self::from_sorted(entries))
    }

    /// Reads one record of the oracle parse file: the `line`, PoB's `mods` and `extra` for it,
    /// each absent when PoB returned nil, and the line's `origin`. A record with a `jewel` field
    /// answers with its one `JewelFunc` mod typed as the entry and captures it names
    /// ([`ModValue::JewelFunc`]), as the mod parser answers.
    pub(crate) fn read_entry(
        at: &At<'_>,
    ) -> Result<(Box<str>, ParseResult, OracleOrigin), Problem> {
        let (line, mut answer) = Self::read_answer(at, &["origin", "jewel"])?;
        let at_origin = at.field("origin")?;
        let Some(origin) = OracleOrigin::from_name(&at_origin.text()?) else {
            return at_origin.fail(RecordProblem::UnknownOrigin);
        };
        if let Some(jewel) = at.opt_field("jewel")? {
            let Some([modifier]) = answer.mods.as_deref_mut() else {
                return jewel.fail(RecordProblem::WrongType);
            };
            modifier.value = jewel_func(&jewel, &modifier.value)?;
        }
        Ok((line, answer, origin))
    }

    /// Reads the `line`, `mods` and `extra` of a record that holds no other field than those and
    /// `more`.
    fn read_answer(at: &At<'_>, more: &[&str]) -> Result<(Box<str>, ParseResult), Problem> {
        for (key, field) in at.entries()? {
            let known =
                |name: &str| ["extra", "line", "mods"].contains(&name) || more.contains(&name);
            if !matches!(key, CanonKey::Str(name) if known(name)) {
                return field.fail(RecordProblem::UnexpectedField);
            }
        }
        let line = at.field("line")?.text()?;
        let mods = at
            .opt_field("mods")?
            .map(|mods| mods.list(At::modifier))
            .transpose()?
            .map(Vec::from);
        let extra = at
            .opt_field("extra")?
            .map(|extra| extra.text())
            .transpose()?;
        Ok((line, ParseResult { mods, extra }))
    }

    /// PoB's answer for exactly `line`.
    ///
    /// # Errors
    ///
    /// [`UnsupportedLine`] when the table does not hold `line`.
    pub fn lookup(&self, line: &str) -> Result<&ParseResult, UnsupportedLine> {
        let index = self
            .entries
            .binary_search_by(|(known, ..)| (**known).cmp(line))
            .map_err(|_| UnsupportedLine)?;
        self.entries
            .get(index)
            .map(|(_, result, _)| result)
            .ok_or(UnsupportedLine)
    }

    /// Every line of the table with its origin, ascending by line.
    pub fn origins(&self) -> impl Iterator<Item = (&str, OracleOrigin)> {
        (self.entries.iter()).map(|(line, _, origin)| (&**line, *origin))
    }

    /// How many lines the table answers.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the table answers no line.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

impl ModSource for OracleModSource {
    /// A copy of [`lookup`](OracleModSource::lookup)'s answer; `Ok(None)` for an
    /// [`UnsupportedLine`]. Charges one [`Counter::ParsedLines`] before the lookup, and reserves
    /// the copy's memory (its mod list, each mod's heap and the unparsed part) before making it.
    ///
    /// # Errors
    ///
    /// [`tc_core::Error::BudgetExceeded`].
    fn parse(
        &self,
        line: &str,
        budget: &mut RequestBudget,
    ) -> Result<Option<ParseResult>, tc_core::Error> {
        budget.charge_iter(Counter::ParsedLines, 1)?;
        let Ok(answer) = self.lookup(line) else {
            return Ok(None);
        };
        budget.reserve_bytes(copy_bytes(answer))?;
        Ok(Some(answer.clone()))
    }
}

/// The `JewelFunc` value PoB's `{ func, type }` table `value` holds for the `jewelFuncList` entry
/// and captures the record's `jewel` field names: its site is the function's, its stage
/// [`JewelFuncStage::Called`] with the captures when the field has them.
fn jewel_func(jewel: &At<'_>, value: &ModValue) -> Result<ModValue, Problem> {
    jewel.only_fields(&[&["entry", "captures"]])?;
    let ModValue::Table(table) = value else {
        return jewel.fail(RecordProblem::WrongType);
    };
    let field = |name: &str| table.get(&TableKey::Str(name.into()));
    let (Some(ModValue::Function(func)), Some(ModValue::Str(kind))) =
        (field("func"), field("type"))
    else {
        return jewel.fail(RecordProblem::WrongType);
    };
    let Some(kind) = JewelFuncKind::from_pob(kind) else {
        return jewel.fail(RecordProblem::WrongType);
    };
    let stage = match jewel.opt_field("captures")? {
        None => JewelFuncStage::Entry,
        Some(list) => {
            let mut captures: [Option<Box<str>>; JEWEL_FUNC_ARGS] = Default::default();
            let texts = list.list(At::text)?;
            if texts.is_empty() || texts.len() > JEWEL_FUNC_ARGS {
                return list.fail(RecordProblem::WrongType);
            }
            for (capture, text) in captures.iter_mut().zip(texts) {
                *capture = Some(text);
            }
            JewelFuncStage::Called { captures }
        }
    };
    Ok(ModValue::JewelFunc(Box::new(JewelFunc {
        kind,
        stage,
        entry: jewel.field("entry")?.text()?,
        site: func.site.clone(),
    })))
}

/// The heap a copy of `answer` allocates: its mod list, each mod's own heap, and its unparsed
/// part.
fn copy_bytes(answer: &ParseResult) -> usize {
    let mods = answer.mods.as_deref().unwrap_or_default();
    let list = mods.len().saturating_mul(size_of::<Modifier>());
    let heaps = mods.iter().fold(list, |bytes, modifier| {
        bytes.saturating_add(modifier.heap_bytes())
    });
    heaps.saturating_add(answer.extra.as_deref().map_or(0, str::len))
}

#[cfg(test)]
mod tests {
    use tc_core::canon;

    use super::*;

    const LIFE: &str = r#"{"flags":0,"keywordFlags":0,"name":"Life","type":"BASE","value":10}"#;

    fn entry(text: &str) -> Result<(Box<str>, ParseResult, OracleOrigin), Problem> {
        OracleModSource::read_entry(&At::root(&canon::decode(text.as_bytes()).unwrap()))
    }

    fn answer(mods: Option<&[&str]>, extra: Option<&str>) -> ParseResult {
        let modifier =
            |text: &str| Modifier::try_from(&canon::decode(text.as_bytes()).unwrap()).unwrap();
        ParseResult {
            mods: mods.map(|mods| mods.iter().map(|text| modifier(text)).collect()),
            extra: extra.map(Box::from),
        }
    }

    fn oracle() -> OracleModSource {
        OracleModSource::from_sorted(vec![
            (
                "+10 to Life".into(),
                answer(Some(&[LIFE]), None),
                OracleOrigin::Tree,
            ),
            (
                "Gain Rage".into(),
                answer(None, Some("Gain Rage ")),
                OracleOrigin::Fixture,
            ),
            (
                "Life, and more".into(),
                answer(Some(&[]), Some(", and more")),
                OracleOrigin::Forms,
            ),
        ])
    }

    #[test]
    fn read_entry_keeps_pob_answer_for_parsed_partial_and_unmatched_lines() {
        let cases = [
            (
                format!(r#"{{"line":"+10 to Life","mods":[{LIFE}],"origin":"tree"}}"#),
                answer(Some(&[LIFE]), None),
                OracleOrigin::Tree,
            ),
            (
                r#"{"extra":", and more","line":"x","mods":{"$t":"empty"},"origin":"fixture"}"#
                    .to_owned(),
                answer(Some(&[]), Some(", and more")),
                OracleOrigin::Fixture,
            ),
            (
                r#"{"extra":"x ","line":"x","origin":"forms"}"#.to_owned(),
                answer(None, Some("x ")),
                OracleOrigin::Forms,
            ),
            (
                r#"{"line":"x","origin":"bindings"}"#.to_owned(),
                answer(None, None),
                OracleOrigin::Bindings,
            ),
        ];
        for (text, want, origin) in cases {
            let (_, got, got_origin) = entry(&text).unwrap();
            assert_eq!((got, got_origin), (want, origin), "{text}");
        }
    }

    #[test]
    fn read_entry_not_of_the_record_shape_is_an_error_at_its_path() {
        let cases = [
            (r#"{"mods":{"$t":"empty"}}"#, "/line missing field"),
            (r#"{"line":1}"#, "/line wrong value type"),
            (r#"{"extra":true,"line":"x"}"#, "/extra wrong value type"),
            (
                r#"{"line":"x","mods":[{"name":"Life"}]}"#,
                "/mods/#1 invalid mod",
            ),
            (r#"["x"]"#, " wrong value type"),
            (r#"{"line":"x","mod":1}"#, "/mod unexpected field"),
            (r#"{"line":"x"}"#, "/origin missing field"),
            (
                r#"{"line":"x","origin":"gem"}"#,
                "/origin unknown oracle origin",
            ),
            (
                r#"{"line":"x","origin":["tree"]}"#,
                "/origin wrong value type",
            ),
        ];
        for (text, want) in cases {
            let Problem { path, problem } = entry(text).unwrap_err();
            assert_eq!(format!("{path} {problem}"), want, "{text}");
            if want.ends_with("invalid mod") {
                assert!(matches!(problem, RecordProblem::Mod(_)), "{text}");
            }
        }
    }

    const JEWEL_MOD: &str = r#"{"flags":0,"keywordFlags":0,"name":"JewelFunc","type":"LIST","value":{"func":{"$fn":"Modules/ModParser.lua:7456","key":"l1:0/value/func"},"type":"Other"}}"#;

    fn jewel_entry(jewel: &str, mods: &str) -> Result<ModValue, Problem> {
        let text = format!(r#"{{"jewel":{jewel},"line":"x","mods":{mods},"origin":"bindings"}}"#);
        let (_, answer, _) = entry(&text)?;
        Ok(answer.mods.unwrap().remove(0).value)
    }

    #[test]
    fn read_entry_types_a_jewel_func_by_the_entry_and_captures_its_record_names() {
        let value = jewel_entry(
            r#"{"captures":["small","+8 to maximum life"],"entry":"e"}"#,
            &format!("[{JEWEL_MOD}]"),
        );
        let want = JewelFunc {
            kind: JewelFuncKind::Other,
            stage: JewelFuncStage::Called {
                captures: [
                    Some("small".into()),
                    Some("+8 to maximum life".into()),
                    None,
                    None,
                    None,
                ],
            },
            entry: "e".into(),
            site: "Modules/ModParser.lua:7456".into(),
        };
        assert_eq!(value.unwrap(), ModValue::JewelFunc(Box::new(want)));
        let ModValue::JewelFunc(entry) =
            jewel_entry(r#"{"entry":"e"}"#, &format!("[{JEWEL_MOD}]")).unwrap()
        else {
            panic!("not a jewel func");
        };
        assert_eq!(entry.stage, JewelFuncStage::Entry);
    }

    #[test]
    fn read_entry_refuses_a_jewel_field_on_another_answer() {
        let two = format!("[{JEWEL_MOD},{JEWEL_MOD}]");
        let cases = [
            (r#"{"entry":"e"}"#.to_owned(), format!("[{LIFE}]")),
            (r#"{"entry":"e"}"#.to_owned(), two),
            (
                r#"{"entry":"e","x":1}"#.to_owned(),
                format!("[{JEWEL_MOD}]"),
            ),
            (
                r#"{"captures":["1","2","3","4","5","6"],"entry":"e"}"#.to_owned(),
                format!("[{JEWEL_MOD}]"),
            ),
            (
                r#"{"entry":"e"}"#.to_owned(),
                format!("[{}]", JEWEL_MOD.replace("Other", "Odd")),
            ),
        ];
        for (jewel, mods) in cases {
            assert!(jewel_entry(&jewel, &mods).is_err(), "{jewel} {mods}");
        }
    }

    #[test]
    fn from_item_records_reads_lines_without_origin_as_item_lines() {
        let records = |texts: &[&str]| -> Vec<CanonValue> {
            (texts.iter())
                .map(|text| canon::decode(text.as_bytes()).unwrap())
                .collect()
        };
        let life = format!(r#"{{"line":"+10 to Life","mods":[{LIFE}]}}"#);
        let oracle =
            OracleModSource::from_item_records(&records(&[&life, r#"{"line":"x"}"#])).unwrap();
        assert_eq!(
            oracle.lookup("+10 to Life"),
            Ok(&answer(Some(&[LIFE]), None))
        );
        let origins: Vec<_> = oracle.origins().collect();
        let want = [
            ("+10 to Life", OracleOrigin::Item),
            ("x", OracleOrigin::Item),
        ];
        assert_eq!(origins, want);
        let with_origin = records(&[r#"{"line":"x","origin":"tree"}"#]);
        let unordered = records(&[r#"{"line":"x"}"#, r#"{"line":"x"}"#]);
        for bad in [with_origin, unordered] {
            let err = OracleModSource::from_item_records(&bad).unwrap_err();
            assert!(matches!(err, Error::Record { .. }), "{err:?}");
        }
        let strict = OracleModSource::from_records(&records(&[r#"{"line":"x"}"#]));
        assert!(matches!(strict, Err(Error::Record { .. })));
    }

    #[test]
    fn lookup_known_line_gives_pob_answer_even_when_pob_did_not_parse_it() {
        let oracle = oracle();
        assert_eq!(
            oracle.lookup("+10 to Life"),
            Ok(&answer(Some(&[LIFE]), None))
        );
        assert_eq!(
            oracle.lookup("Gain Rage"),
            Ok(&answer(None, Some("Gain Rage ")))
        );
        assert_eq!(
            oracle.lookup("Life, and more"),
            Ok(&answer(Some(&[]), Some(", and more")))
        );
        assert_eq!(oracle.len(), 3);
        let origins: Vec<_> = oracle.origins().collect();
        let want = [
            ("+10 to Life", OracleOrigin::Tree),
            ("Gain Rage", OracleOrigin::Fixture),
            ("Life, and more", OracleOrigin::Forms),
        ];
        assert_eq!(origins, want);
    }

    #[test]
    fn lookup_line_not_in_the_table_is_unsupported() {
        let oracle = oracle();
        for line in ["", "+10 to life", "+10 to Life ", "Gain Rage\n", "zzz"] {
            assert_eq!(oracle.lookup(line), Err(UnsupportedLine), "{line:?}");
        }
    }

    #[test]
    fn parse_charges_a_parsed_line_per_call_and_reserves_the_copy() {
        use tc_core::budget::BudgetLimits;

        let oracle = oracle();
        let limits = BudgetLimits::default().with(Counter::ParsedLines, 2);
        let mut budget = RequestBudget::new(limits);
        oracle.parse("zzz", &mut budget).unwrap();
        assert_eq!(budget.used(Counter::Memory), 0);
        let parsed = oracle.parse("+10 to Life", &mut budget).unwrap().unwrap();
        assert_eq!(budget.used(Counter::ParsedLines), 2);
        assert_eq!(
            budget.used(Counter::Memory),
            u64::try_from(copy_bytes(&parsed)).unwrap()
        );
        assert!(copy_bytes(&parsed) >= size_of::<Modifier>());
        let err = oracle.parse("+10 to Life", &mut budget).unwrap_err();
        let tc_core::Error::BudgetExceeded(exceeded) = err else {
            panic!("{err:?}");
        };
        assert_eq!(exceeded.counter, Counter::ParsedLines);
    }

    #[test]
    fn parse_answers_known_lines_and_gives_none_for_unsupported_ones() {
        let oracle = oracle();
        let mut budget = RequestBudget::default();
        let parsed = oracle.parse("Gain Rage", &mut budget).unwrap();
        assert_eq!(parsed, Some(answer(None, Some("Gain Rage "))));
        assert_eq!(oracle.parse("Gain rage", &mut budget).unwrap(), None);
    }
}
