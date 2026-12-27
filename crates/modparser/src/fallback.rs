//! The shipping mod source: the parser first, then PoB's own answer from the oracle parse table
//! (ADR-0001 §8).

use std::sync::atomic::{AtomicUsize, Ordering};

use tc_core::{ModSource, ParseResult, RequestBudget};
use tc_data::OracleModSource;

use crate::RustModParser;

/// [`RustModParser`], with the oracle's answer for each line the parser leaves without an
/// answer, without a mod list or with an unparsed part, counted for the request's diagnostic.
#[derive(Debug)]
pub struct OracleFallback<'a> {
    parser: RustModParser<'a>,
    oracle: &'a OracleModSource,
    fallbacks: AtomicUsize,
}

impl<'a> OracleFallback<'a> {
    /// `parser`, falling back to `oracle`; build one per request.
    #[must_use]
    pub fn new(parser: RustModParser<'a>, oracle: &'a OracleModSource) -> Self {
        Self {
            parser,
            oracle,
            fallbacks: AtomicUsize::new(0),
        }
    }

    /// The lines answered from the oracle so far.
    #[must_use]
    pub fn fallbacks(&self) -> usize {
        self.fallbacks.load(Ordering::Relaxed)
    }
}

impl ModSource for OracleFallback<'_> {
    fn parse(
        &self,
        line: &str,
        budget: &mut RequestBudget,
    ) -> Result<Option<ParseResult>, tc_core::Error> {
        let parsed = self.parser.parse(line, budget)?;
        let complete = |answer: &ParseResult| answer.mods.is_some() && answer.extra.is_none();
        if parsed.as_ref().is_some_and(complete) {
            return Ok(parsed);
        }
        let Some(oracle) = self.oracle.parse(line, budget)? else {
            return Ok(parsed);
        };
        self.fallbacks.fetch_add(1, Ordering::Relaxed);
        Ok(Some(oracle))
    }
}

#[cfg(test)]
mod tests {
    use tc_core::budget::{BudgetLimits, Counter};
    use tc_core::canon;

    use super::*;
    use crate::testing::rules;

    /// An oracle answering `line` with `mods`, a canon list, and `extra`.
    fn oracle(records: &[(&str, &str, Option<&str>)]) -> OracleModSource {
        let records: Vec<_> = (records.iter())
            .map(|(line, mods, extra)| {
                let extra = extra.map_or(String::new(), |extra| format!(r#","extra":"{extra}""#));
                let text = format!(r#"{{"line":"{line}","mods":{mods}{extra},"origin":"tree"}}"#);
                canon::decode(text.as_bytes()).unwrap()
            })
            .collect();
        OracleModSource::from_records(&records).unwrap()
    }

    const LIFE: &str = r#"[{"flags":0,"keywordFlags":0,"name":"Life","type":"BASE","value":1}]"#;

    #[test]
    fn parse_takes_a_complete_parser_answer_and_never_asks_the_oracle() {
        let rules = rules();
        let oracle = oracle(&[("10% increased Fire Damage", LIFE, None)]);
        let source = OracleFallback::new(RustModParser::new(&rules), &oracle);
        let budget = &mut RequestBudget::default();
        let got = source.parse("10% increased Fire Damage", budget).unwrap();
        let want = RustModParser::new(&rules)
            .parse("10% increased Fire Damage", &mut RequestBudget::default());
        assert_eq!(got, want.unwrap());
        assert_eq!(
            (source.fallbacks(), budget.used(Counter::ParsedLines)),
            (0, 1)
        );
    }

    #[test]
    fn parse_answers_an_unparsed_or_partial_line_from_the_oracle_and_counts_it() {
        let rules = rules();
        let lines = ["10% increased Fire Damage on Tuesdays", "Cannot parse this"];
        let oracle = oracle(&[(lines[0], LIFE, Some(" x")), (lines[1], LIFE, None)]);
        let source = OracleFallback::new(RustModParser::new(&rules), &oracle);
        for (count, line) in (1..).zip(lines) {
            let got = source.parse(line, &mut RequestBudget::default()).unwrap();
            assert_eq!(got.as_ref(), oracle.lookup(line).ok(), "{line}");
            assert_eq!(source.fallbacks(), count);
        }
    }

    #[test]
    fn parse_keeps_the_parser_answer_when_the_oracle_has_none() {
        let rules = rules();
        let oracle = oracle(&[]);
        let source = OracleFallback::new(RustModParser::new(&rules), &oracle);
        let line = "10% increased Fire Damage on Tuesdays";
        let got = source.parse(line, &mut RequestBudget::default()).unwrap();
        let want = RustModParser::new(&rules).parse(line, &mut RequestBudget::default());
        assert_eq!(got, want.unwrap());
        assert!(got.unwrap().extra.is_some());
        assert_eq!(source.fallbacks(), 0);
    }

    #[test]
    fn parse_fails_the_request_when_the_oracle_lookup_runs_out_of_budget() {
        let rules = rules();
        let oracle = oracle(&[("Cannot parse this", LIFE, None)]);
        let source = OracleFallback::new(RustModParser::new(&rules), &oracle);
        let limits = BudgetLimits::default().with(Counter::ParsedLines, 1);
        let got = source.parse("Cannot parse this", &mut RequestBudget::new(limits));
        let Err(tc_core::Error::BudgetExceeded(exceeded)) = got else {
            panic!("{got:?}");
        };
        assert_eq!(exceeded.counter, Counter::ParsedLines);
        assert_eq!(source.fallbacks(), 0);
    }
}
