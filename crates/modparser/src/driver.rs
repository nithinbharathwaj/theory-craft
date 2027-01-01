// Behaviour reference: Modules/ModParser.lua, the parser it returns (lines 7477-7496) @ 868135ae

use tc_core::budget::Counter;
use tc_core::{ModSource, ParseResult, RequestBudget};

use crate::pipeline::{Order, parse_mod};
use crate::{Error, ParseCache, Rules};

/// The stage a budget error names when it runs out while a line is parsed.
const STAGE: &str = "parse";

/// The parser: answers each line from the compiled `rules`, as PoB's `parseMod` does with its
/// ModCache set aside, cold or through a [`ParseCache`].
#[derive(Clone, Copy, Debug)]
pub struct RustModParser<'a> {
    rules: &'a Rules,
    cache: Option<&'a ParseCache>,
}

impl<'a> RustModParser<'a> {
    /// A cold parser over `rules`.
    #[must_use]
    pub fn new(rules: &'a Rules) -> Self {
        Self { rules, cache: None }
    }

    /// A parser over `rules` that answers the lines `cache` holds from it and adds the others.
    #[must_use]
    pub fn with_cache(rules: &'a Rules, cache: &'a ParseCache) -> Self {
        Self {
            rules,
            cache: Some(cache),
        }
    }
}

impl ModSource for RustModParser<'_> {
    fn parse(
        &self,
        line: &str,
        budget: &mut RequestBudget,
    ) -> Result<Option<ParseResult>, tc_core::Error> {
        let outer = budget.enter_stage(STAGE);
        let answer = answer(self.rules, self.cache, line, budget);
        budget.enter_stage(outer);
        answer
    }
}

/// [`parse_line`], through `cache` when given, after charging the line, with every failure but
/// the request's own an unanswered line.
fn answer(
    rules: &Rules,
    cache: Option<&ParseCache>,
    line: &str,
    budget: &mut RequestBudget,
) -> Result<Option<ParseResult>, tc_core::Error> {
    budget.charge_iter(Counter::ParsedLines, 1)?;
    let parsed = match cache {
        Some(cache) => cache.parse(rules, line, budget),
        None => parse_line(rules, line, budget),
    };
    match parsed {
        Ok(answer) => Ok(answer),
        Err(Error::Budget(exceeded)) => Err(exceeded.into()),
        Err(Error::Intern(error)) => Err(error),
        Err(
            Error::Pattern { .. }
            | Error::Prefilter(_)
            | Error::PrefilterSearch(_)
            | Error::DuplicateBinding { .. }
            | Error::Data(_),
        ) => Ok(None),
    }
}

/// PoB's answer for `line`: the first pass, or the second when the first gives a list and any
/// `extra`, whitespace-only included. `None` when the pass that decides has no answer.
///
/// # Errors
///
/// [`Error::Budget`] when the budget runs out.
pub(crate) fn parse_line(
    rules: &Rules,
    line: &str,
    budget: &mut RequestBudget,
) -> Result<Option<ParseResult>, Error> {
    let first = parse_mod(rules, line, Order::First, budget)?;
    if retries(first.as_ref()) {
        parse_mod(rules, line, Order::Second, budget)
    } else {
        Ok(first)
    }
}

/// Whether the first pass's answer `first` sends the line to the second pass: a list and any
/// `extra`.
fn retries(first: Option<&ParseResult>) -> bool {
    matches!(
        first,
        Some(ParseResult {
            mods: Some(_),
            extra: Some(_),
        })
    )
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use tc_core::budget::{BudgetLimits, Counter};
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
    fn greedy(cx: &mut HandlerCx<'_>) -> HandlerError {
        cx.budget.reserve_bytes(usize::MAX).unwrap_err().into()
    }

    fn greedy_special(_: &Args<'_>, cx: &mut HandlerCx<'_>) -> Result<ParseResult, HandlerError> {
        Err(greedy(cx))
    }

    fn greedy_tag(_: &Args<'_>, cx: &mut HandlerCx<'_>) -> Result<Option<Fragment>, HandlerError> {
        Err(greedy(cx))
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

    #[test]
    fn rust_mod_parser_answers_as_parse_line_and_charges_one_parsed_line() {
        let rules = crate::testing::rules();
        let line = "10% increased Fire Damage";
        let budget = &mut RequestBudget::default();
        budget.enter_stage("setup.tree");
        let got = RustModParser::new(&rules).parse(line, budget).unwrap();
        assert_eq!(got, parse(&rules, line));
        assert!(got.unwrap().mods.is_some());
        assert_eq!(budget.used(Counter::ParsedLines), 1);
        assert_eq!(budget.stage(), "setup.tree");
    }

    #[test]
    fn rust_mod_parser_with_a_cache_answers_and_charges_as_the_cold_parser() {
        let rules = crate::testing::rules();
        let cache = ParseCache::new();
        let line = "10% increased Fire Damage";
        let cold = &mut RequestBudget::default();
        let want = RustModParser::new(&rules).parse(line, cold).unwrap();
        for _ in 0..2 {
            let budget = &mut RequestBudget::default();
            let got = RustModParser::with_cache(&rules, &cache).parse(line, budget);
            assert_eq!(got.unwrap(), want);
            for counter in [Counter::ParsedLines, Counter::Iterations, Counter::Memory] {
                assert_eq!(budget.used(counter), cold.used(counter), "{counter:?}");
            }
        }
    }

    #[test]
    fn rust_mod_parser_out_of_budget_names_the_parse_stage_and_restores_the_outer_one() {
        let rules = crate::testing::rules();
        for counter in [Counter::ParsedLines, Counter::Memory, Counter::Iterations] {
            let limits = tc_core::budget::BudgetLimits::default().with(counter, 0);
            let budget = &mut RequestBudget::new(limits);
            let got = RustModParser::new(&rules).parse("10% increased Fire Damage", budget);
            let Err(tc_core::Error::BudgetExceeded(exceeded)) = got else {
                panic!("{counter:?}: {got:?}");
            };
            assert_eq!((exceeded.stage, exceeded.counter), (STAGE, counter));
            assert_eq!(budget.stage(), tc_core::budget::REQUEST_STAGE);
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    mod committed {
        use std::collections::BTreeSet;
        use std::sync::{Arc, Mutex};

        use tc_core::model::{JewelFuncStage, ModValue};
        use tc_crosscheck::pin_divergences::{PinDivergences, digest};
        use tc_data::Entry;

        use super::*;
        use crate::bind;
        use crate::handlers::{Registry, SpecialHandler};
        use crate::testing::{committed_files, load, oracle_lines, same_answer, through_modcache};

        /// The keys of the bound functions no oracle line can reach, each with the reason. Every
        /// other bound function needs an oracle line whose mods carry its result, a `bindings` line of
        /// `harness/lua/lib/l1_bindings.lua` when no other origin has one (crosscheck §8.3); a
        /// listed key must be bound and reached by no line.
        const UNREACHABLE: &[(&str, &str)] = &[];

        /// The keys of the bound functions that ran since the log was last cleared.
        type Log = Arc<Mutex<BTreeSet<Box<str>>>>;

        /// A bound handler that notes its function's key in `log` before it answers.
        struct Witness<H: ?Sized + 'static> {
            key: Box<str>,
            handler: &'static H,
            log: Log,
        }

        impl<H: ?Sized> Witness<H> {
            fn leak(key: &str, handler: &'static H, log: &Log) -> &'static Self {
                let witness = Self {
                    key: key.into(),
                    handler,
                    log: Arc::clone(log),
                };
                Box::leak(Box::new(witness))
            }

            fn note(&self) {
                self.log.lock().unwrap().insert(self.key.clone());
            }
        }

        impl SpecialHandler for Witness<dyn SpecialHandler> {
            fn apply(
                &self,
                args: &Args<'_>,
                cx: &mut HandlerCx<'_>,
            ) -> Result<ParseResult, HandlerError> {
                self.note();
                self.handler.apply(args, cx)
            }
        }

        impl FragmentHandler for Witness<dyn FragmentHandler> {
            fn apply(
                &self,
                args: &Args<'_>,
                cx: &mut HandlerCx<'_>,
            ) -> Result<Option<Fragment>, HandlerError> {
                self.note();
                self.handler.apply(args, cx)
            }
        }

        /// Wraps every bound handler of `rules` in a [`Witness`] noting into `log`; returns the
        /// keys of the bound functions, the `jewelFuncList` ones included (their calls are
        /// noted by [`jewel_calls`]).
        fn witness(rules: &mut Rules, log: &Log) -> BTreeSet<Box<str>> {
            let mut registry = Registry::all(&rules.tables).unwrap();
            let mut keys = BTreeSet::new();
            let specials = bind(&rules.tables.specials, |entry| {
                match (registry.special(entry), entry) {
                    (Bound::Handler(handler), Entry::Function(function)) => {
                        keys.insert(function.key.clone());
                        let witness = Witness::leak(&function.key, handler, log);
                        Bound::Handler(witness as &dyn SpecialHandler)
                    }
                    (bound, _) => bound,
                }
            });
            let mut fragment = |entry: &Entry<Fragment>| match (registry.fragment(entry), entry) {
                (Bound::Handler(handler), Entry::Function(function)) => {
                    keys.insert(function.key.clone());
                    let witness = Witness::leak(&function.key, handler, log);
                    Bound::Handler(witness as &dyn FragmentHandler)
                }
                (bound, _) => bound,
            };
            let pre_flags = bind(&rules.tables.pre_flags, &mut fragment);
            let mod_tags = bind(&rules.tables.mod_tags, &mut fragment);
            for (pattern, jewel) in rules.tables.jewel_funcs.entries() {
                if registry.jewel(pattern, &jewel.func).is_some() {
                    keys.insert(jewel.func.key.clone());
                }
            }
            rules.specials = specials.unwrap();
            rules.pre_flags = pre_flags.unwrap();
            rules.mod_tags = mod_tags.unwrap();
            keys
        }

        /// The keys of the `jewelFuncList` functions `answer` holds the result of a call of.
        fn jewel_calls(answer: &ParseResult) -> impl Iterator<Item = Box<str>> + '_ {
            let mods = answer.mods.iter().flatten();
            mods.filter_map(|modifier| match &modifier.value {
                ModValue::JewelFunc(jewel)
                    if matches!(jewel.stage, JewelFuncStage::Called { .. }) =>
                {
                    let entry = jewel.entry.replace('~', "~0").replace('/', "~1");
                    Some(format!("parser:jewelFuncList/{entry}/func").into())
                }
                _ => None,
            })
        }

        /// Whether `got` is the oracle's answer `want` (crosscheck §9.3), or is once ModCache
        /// rounds it.
        fn agrees(want: &ParseResult, got: &ParseResult) -> bool {
            same_answer(want, got) || same_answer(want, &through_modcache(got))
        }

        #[test]
        fn load_compiles_the_committed_tables_for_a_parser_answering_as_pob() {
            let files = committed_files();
            let (data, _) = load(&files);
            let rules = Rules::load(&data, |path| files.get(path).map(Vec::as_slice)).unwrap();
            let line = "+.5 to Strength";
            let got = RustModParser::new(&rules).parse(line, &mut RequestBudget::default());
            assert_eq!(got.unwrap().as_ref(), data.oracle().lookup(line).ok());
            let missing = Rules::load(&data, |path| {
                (!path.starts_with("parser/patterns"))
                    .then(|| files.get(path).map(Vec::as_slice))?
            });
            assert!(matches!(missing, Err(Error::Data(_))), "{missing:?}");
        }

        #[test]
        fn compile_a_changed_shared_helper_changes_every_binding_that_reaches_it() {
            let (_, tables) = load(&committed_files());
            let grants = "parser:specialModList/^grants skill: (%D+)$";
            let cases = [
                ("local:mod", 365, true),
                ("local:grantedExtraSkill", 2, true),
                ("local:firstToUpper", 79, false),
            ];
            let mut diverging = Vec::new();
            for (helper, count, reaches_grants) in cases {
                let mut edited = tables.clone();
                let record = edited.functions.get_mut(helper).unwrap();
                record.source_digest = "0000000000000000".into();
                let (_, report) = Rules::compile(edited, GemData::default()).unwrap();
                let changed = report.changed.len();
                let grants_changed = report.changed.iter().any(|key| &**key == grants);
                let stale = report.stale.len();
                if (changed, grants_changed, stale) != (count, reaches_grants, 0) {
                    diverging.push(format!(
                        "{helper}: changed {changed}, grants changed {grants_changed}, stale {stale}"
                    ));
                }
            }
            let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
            let known = PinDivergences::load(&root).unwrap();
            let check = known.check("modparser.shared_helpers").unwrap();
            if let Err(drift) = check.verify(&diverging) {
                panic!("{drift}");
            }
        }

        #[test]
        fn parse_line_answers_each_committed_oracle_line_as_pob_did_or_not_at_all() {
            let files = committed_files();
            let (data, tables) = load(&files);
            let (rules, report) = Rules::compile(tables, GemData::new(&data).unwrap()).unwrap();
            let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
            let known = PinDivergences::load(&root).unwrap();
            let known = known.check("modparser.oracle_lines").unwrap();
            let changed = (!report.changed.is_empty()).then(|| digest(&report.changed));
            let stale = (!report.stale.is_empty()).then(|| digest(&report.stale));
            let bindings = [
                changed.map(|d| format!("changed {d}")),
                stale.map(|d| format!("stale {d}")),
            ];
            let mut diverging: Vec<String> = bindings.into_iter().flatten().collect();
            let mut wrong = Vec::new();
            let (mut answered, mut cache_rounded) = (0, 0);
            for line in oracle_lines(&files) {
                let got = parse_line(&rules, &line, &mut RequestBudget::default()).unwrap();
                let Some(got) = got else {
                    continue;
                };
                let want = data.oracle().lookup(&line).unwrap();
                if same_answer(want, &got) {
                } else if agrees(want, &got) {
                    cache_rounded += 1;
                } else {
                    diverging.push(format!("wrong: {line}"));
                    wrong.push(format!("{line}: {got:?}"));
                }
                answered += 1;
            }
            if let Err(drift) = known.verify(diverging) {
                panic!("{drift}{wrong:#?}{report:?}");
            }
            let counts = [("answered", answered), ("cache_rounded", cache_rounded)];
            if let Err(drift) = known.verify_counts(&counts) {
                panic!("{drift}");
            }
        }

        #[test]
        fn parse_line_every_committed_oracle_line_fits_one_default_budget_tenfold() {
            let files = committed_files();
            let (data, tables) = load(&files);
            let (rules, _) = Rules::compile(tables, GemData::new(&data).unwrap()).unwrap();
            let lines = oracle_lines(&files);
            assert!(lines.len() >= 3348, "{}", lines.len());
            let budget = &mut RequestBudget::default();
            for line in &lines {
                parse_line(&rules, line, budget).unwrap();
            }
            let limits = BudgetLimits::default();
            for counter in Counter::ALL {
                let used = budget.used(counter);
                assert!(used * 10 <= limits.limit(counter), "{counter}: {used}");
            }
            for counter in [Counter::Iterations, Counter::Memory] {
                let limits = limits.with(counter, budget.used(counter) - 1);
                let short = &mut RequestBudget::new(limits);
                let got =
                    (lines.iter()).try_for_each(|line| parse_line(&rules, line, short).map(drop));
                assert!(
                    matches!(&got, Err(Error::Budget(e)) if e.counter == counter),
                    "{counter}: {got:?}"
                );
            }
        }

        /// A handler that answers `extra` "inner" or no fragment, for a [`Witness`] to wrap.
        struct Inner;

        impl SpecialHandler for Inner {
            fn apply(
                &self,
                _: &Args<'_>,
                _: &mut HandlerCx<'_>,
            ) -> Result<ParseResult, HandlerError> {
                Ok(ParseResult {
                    mods: None,
                    extra: Some("inner".into()),
                })
            }
        }

        impl FragmentHandler for Inner {
            fn apply(
                &self,
                _: &Args<'_>,
                _: &mut HandlerCx<'_>,
            ) -> Result<Option<Fragment>, HandlerError> {
                Ok(None)
            }
        }

        #[test]
        fn witness_notes_its_key_and_answers_as_the_handler_it_wraps() {
            let (log, tables) = (Log::default(), ParserTables::default());
            let mut cx = HandlerCx {
                budget: &mut RequestBudget::default(),
                tables: &tables,
                gems: &GemData::default(),
            };
            let args = Args::special(&[]);
            let special = Witness::<dyn SpecialHandler>::leak("special", &Inner, &log);
            let answer = special.apply(&args, &mut cx).unwrap();
            assert_eq!(answer.extra.as_deref(), Some("inner"));
            let fragment = Witness::<dyn FragmentHandler>::leak("fragment", &Inner, &log);
            assert_eq!(fragment.apply(&args, &mut cx).unwrap(), None);
            let noted: Vec<_> = log.lock().unwrap().iter().cloned().collect();
            assert_eq!(noted, [Box::from("fragment"), Box::from("special")]);
        }

        /// A handler counts once it runs in the pass that answers a line with a non-empty mod
        /// list equal to PoB's: a special handler's result is that answer, as a jewel function's
        /// call is, and the pipeline gives mods after a fragment handler only once it has merged
        /// the fragment into every mod; its early returns give `nil` or `{}`.
        #[test]
        fn parse_line_puts_every_bound_handler_result_in_an_oracle_answer_as_pob_did() {
            let files = committed_files();
            let (data, tables) = load(&files);
            let (mut rules, _) = Rules::compile(tables, GemData::new(&data).unwrap()).unwrap();
            let log = Log::default();
            let bound = witness(&mut rules, &log);
            let mut reached = BTreeSet::new();
            for line in oracle_lines(&files) {
                let budget = &mut RequestBudget::default();
                log.lock().unwrap().clear();
                let mut got = parse_mod(&rules, &line, Order::First, budget).unwrap();
                if retries(got.as_ref()) {
                    log.lock().unwrap().clear();
                    got = parse_mod(&rules, &line, Order::Second, budget).unwrap();
                }
                let want = data.oracle().lookup(&line).unwrap();
                if let Some(got) = got
                    && got.mods.as_ref().is_some_and(|mods| !mods.is_empty())
                    && agrees(want, &got)
                {
                    reached.append(&mut log.lock().unwrap());
                    reached.extend(jewel_calls(&got));
                }
            }
            let allowed: BTreeSet<&str> = UNREACHABLE.iter().map(|&(key, _)| key).collect();
            let missing: Vec<_> = (bound.iter())
                .filter(|key| !reached.contains(*key) && !allowed.contains(&***key))
                .collect();
            assert!(missing.is_empty(), "no oracle line reaches {missing:#?}");
            for key in allowed {
                assert!(bound.contains(key), "{key} is not bound");
                assert!(!reached.contains(key), "an oracle line reaches {key}");
            }
        }
    }
}
