// Behaviour reference: Modules/ModParser.lua, the parser it returns (lines 7477-7496) @ 868135ae

use tc_core::{ParseResult, RequestBudget};

use crate::pipeline::{Order, parse_mod};
use crate::{Error, Rules};

/// PoB's answer for `line`: the first pass, or the second when the first gives a list and any
/// `extra`, whitespace-only included. `None` when the pass that decides has no answer.
///
/// # Errors
///
/// [`Error::Budget`] when the budget runs out.
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "RustModParser (design note 0007 §4.1) is the first caller"
    )
)]
pub(crate) fn parse_line(
    rules: &Rules,
    line: &str,
    budget: &mut RequestBudget,
) -> Result<Option<ParseResult>, Error> {
    match parse_mod(rules, line, Order::First, budget)? {
        Some(ParseResult {
            mods: Some(_),
            extra: Some(_),
        }) => parse_mod(rules, line, Order::Second, budget),
        first => Ok(first),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use tc_core::budget::Counter;
    use tc_core::model::{ModName, OneOrList};
    use tc_data::{Form, Fragment, NameEntry, ParserTables};
    use tc_luapat::Search;

    use super::*;
    use crate::handlers::{Args, Bound, FragmentHandler, GemData, HandlerCx, HandlerError};
    use crate::table::CompiledTable;

    fn table<V>(entries: Vec<(&str, V)>, search: Search) -> CompiledTable<V> {
        let entries: BTreeMap<Box<str>, V> = (entries.into_iter())
            .map(|(pattern, value)| (pattern.into(), value))
            .collect();
        CompiledTable::new(entries, search).unwrap()
    }

    /// A `PEN` form whose penetration table never matches, and `skill` as the skill name.
    fn rules(skill: &str) -> Rules {
        let mut rules = Rules::compile(ParserTables::default(), GemData::default())
            .unwrap()
            .0;
        rules.forms = table(vec![("^(%d+)%% pen", Form::Pen)], Search::Pattern);
        let cold = NameEntry {
            names: OneOrList::One(ModName::from_pob("ColdPenetration")),
            fragment: Fragment::default(),
        };
        rules.penetrations = table(vec![("cold", cold)], Search::Plain);
        rules.skill_names = table(vec![(skill, Fragment::default())], Search::Pattern);
        rules
    }

    fn parse(rules: &Rules, line: &str) -> Option<ParseResult> {
        parse_line(rules, line, &mut RequestBudget::default()).unwrap()
    }

    fn empty_list(extra: &str) -> Option<ParseResult> {
        Some(ParseResult {
            mods: Some(Vec::new()),
            extra: Some(extra.into()),
        })
    }

    #[test]
    fn parse_line_list_with_extra_takes_the_second_pass() {
        let rules = rules("arc");
        let first = parse_mod(
            &rules,
            "5% pen Arc",
            Order::First,
            &mut RequestBudget::default(),
        );
        assert_eq!(first.unwrap(), empty_list(" Arc "));
        assert_eq!(parse(&rules, "5% pen Arc"), empty_list("  "));
    }

    #[test]
    fn parse_line_whitespace_only_extra_still_takes_the_second_pass() {
        assert_eq!(parse(&rules(" "), "5% pen"), empty_list(""));
    }

    #[test]
    fn parse_line_without_a_list_keeps_the_first_pass() {
        let rules = rules("arc");
        let budget = &mut RequestBudget::default();
        let answer = parse_line(&rules, "Arc", budget).unwrap();
        let once = &mut RequestBudget::default();
        assert_eq!(
            parse_mod(&rules, "Arc", Order::First, once).unwrap(),
            answer
        );
        assert_eq!(
            budget.used(Counter::Iterations),
            once.used(Counter::Iterations)
        );
    }

    /// Reserves more bytes than any budget holds.
    fn greedy(cx: &mut HandlerCx<'_>) -> Result<(), HandlerError> {
        Ok(cx.budget.reserve_bytes(usize::MAX)?)
    }

    fn greedy_special(_: &Args<'_>, cx: &mut HandlerCx<'_>) -> Result<ParseResult, HandlerError> {
        greedy(cx)?;
        Ok(ParseResult {
            mods: None,
            extra: None,
        })
    }

    fn greedy_tag(_: &Args<'_>, cx: &mut HandlerCx<'_>) -> Result<Option<Fragment>, HandlerError> {
        greedy(cx)?;
        Ok(None)
    }

    #[test]
    fn parse_line_handler_over_the_budget_fails_the_request() {
        let mut rules = crate::testing::rules();
        rules.specials = table(
            vec![("^greedy$", Bound::Handler(&greedy_special))],
            Search::Pattern,
        );
        let tag: &dyn FragmentHandler = &greedy_tag;
        rules.mod_tags = table(vec![(" (greedy)", Bound::Handler(tag))], Search::Pattern);
        for line in ["Greedy", "1% increased Damage greedy"] {
            let got = parse_line(&rules, line, &mut RequestBudget::default());
            assert!(
                matches!(&got, Err(Error::Budget(e)) if e.counter == Counter::Memory),
                "{line}: {got:?}"
            );
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    mod committed {
        use tc_core::canon::{self, CanonKey, CanonValue};

        use super::*;
        use crate::testing::{committed_files, load, through_modcache};

        #[test]
        fn compile_a_changed_shared_helper_changes_every_binding_that_reaches_it() {
            let (_, tables) = load(&committed_files());
            let grants = "parser:specialModList/^grants skill: (%D+)$";
            let cases = [
                ("local:mod", 164),
                ("local:grantedExtraSkill", 2),
                ("local:firstToUpper", 34),
            ];
            for (helper, count) in cases {
                let mut edited = tables.clone();
                let record = edited.functions.get_mut(helper).unwrap();
                record.source_digest = "0000000000000000".into();
                let (_, report) = Rules::compile(edited, GemData::default()).unwrap();
                assert_eq!(report.changed.len(), count, "{helper}");
                assert_eq!(
                    report.changed.iter().any(|key| &**key == grants),
                    helper != "local:firstToUpper",
                    "{helper}"
                );
                assert!(report.stale.is_empty());
            }
        }

        #[test]
        fn parse_line_answers_each_committed_oracle_line_as_pob_did_or_not_at_all() {
            let files = committed_files();
            let (data, tables) = load(&files);
            let (rules, report) = Rules::compile(tables, GemData::new(&data)).unwrap();
            assert_eq!(
                (report.changed.len(), report.stale.len()),
                (0, 0),
                "{report:?}"
            );
            let (_, oracle) = files
                .iter()
                .find(|(path, _)| path.starts_with("oracle/"))
                .unwrap();
            let (mut answered, mut cache_rounded) = (0, 0);
            for record in oracle
                .split(|&byte| byte == b'\n')
                .filter(|r| !r.is_empty())
            {
                let CanonValue::Object(fields) = canon::decode(record).unwrap() else {
                    panic!("oracle record is not an object");
                };
                let Some(CanonValue::Str(line)) = fields.get(&CanonKey::Str("line".into())) else {
                    panic!("oracle record has no line");
                };
                let got = parse_line(&rules, line, &mut RequestBudget::default()).unwrap();
                let Some(got) = got else {
                    continue;
                };
                let want = data.oracle().lookup(line);
                if want != Ok(&got) {
                    assert_eq!(want, Ok(&through_modcache(&got)), "{line}");
                    cache_rounded += 1;
                }
                answered += 1;
            }
            assert_eq!((answered, cache_rounded), (3312, 1));
        }
    }
}
