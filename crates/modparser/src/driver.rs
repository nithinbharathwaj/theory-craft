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
    use crate::handlers::{Args, Bound, FragmentHandler, HandlerCx, HandlerError};
    use crate::table::CompiledTable;

    fn table<V>(entries: Vec<(&str, V)>, search: Search) -> CompiledTable<V> {
        let entries: BTreeMap<Box<str>, V> = (entries.into_iter())
            .map(|(pattern, value)| (pattern.into(), value))
            .collect();
        CompiledTable::new(entries, search).unwrap()
    }

    /// A `PEN` form whose penetration table never matches, and `skill` as the skill name.
    fn rules(skill: &str) -> Rules {
        let mut rules = Rules::compile(ParserTables::default()).unwrap().0;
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
        use std::fs;
        use std::path::Path;

        use tc_core::canon::{self, CanonKey, CanonValue};
        use tc_data::GameData;

        use super::*;

        fn read_files(dir: &Path, prefix: &str, files: &mut BTreeMap<String, Vec<u8>>) {
            for entry in fs::read_dir(dir).unwrap() {
                let entry = entry.unwrap();
                let name = format!("{prefix}{}", entry.file_name().to_str().unwrap());
                if entry.file_type().unwrap().is_dir() {
                    read_files(&entry.path(), &format!("{name}/"), files);
                } else {
                    files.insert(name, fs::read(entry.path()).unwrap());
                }
            }
        }

        fn committed_files() -> BTreeMap<String, Vec<u8>> {
            let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/pob-868135ae");
            let mut files = BTreeMap::new();
            read_files(&dir, "", &mut files);
            files
        }

        fn load(files: &BTreeMap<String, Vec<u8>>) -> (GameData, ParserTables) {
            let file = |path: &str| files.get(path).map(Vec::as_slice);
            let data = GameData::load(&files["manifest.json"], file).unwrap();
            let tables = ParserTables::load(data.manifest(), file).unwrap();
            (data, tables)
        }

        #[test]
        fn compile_a_changed_shared_helper_changes_every_binding_that_reaches_it() {
            let (_, tables) = load(&committed_files());
            let grants = "parser:specialModList/^grants skill: (%D+)$";
            let cases = [
                ("local:mod", 56),
                ("local:grantedExtraSkill", 1),
                ("local:firstToUpper", 4),
            ];
            for (helper, count) in cases {
                let mut edited = tables.clone();
                let record = edited.functions.get_mut(helper).unwrap();
                record.source_digest = "0000000000000000".into();
                let (_, report) = Rules::compile(edited).unwrap();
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
            let (rules, report) = Rules::compile(tables).unwrap();
            assert_eq!(
                (report.changed.len(), report.stale.len()),
                (0, 0),
                "{report:?}"
            );
            let (_, oracle) = files
                .iter()
                .find(|(path, _)| path.starts_with("oracle/"))
                .unwrap();
            let mut answered = 0;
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
                if let Some(got) = got {
                    assert_eq!(data.oracle().lookup(line), Ok(&got), "{line}");
                    answered += 1;
                }
            }
            assert_eq!(answered, 3175);
        }
    }
}
