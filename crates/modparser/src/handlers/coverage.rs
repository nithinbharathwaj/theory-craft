//! Which functions of PoB's parser tables a current handler binds, by handler group (design note
//! 0017).

use std::collections::BTreeMap;

use tc_data::{Entry, HandlerRef, ParserTables};
use tc_luapat::{Search, analyse};

use super::fingerprint::fingerprint;
use super::{Registry, handler_group};
use crate::Error;

/// The group of the `preFlagList` and `modTagList` functions.
const FRAGMENTS: &str = "M2-10 fragments";

/// The group of the `jewelFuncList` functions PoB calls at parse time.
const RADIUS_JEWELS: &str = "M5-20 radius_jewels";

/// Whether a function has a current handler.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BindingState {
    /// A handler is bound to it and written against its current fingerprint.
    Bound,
    /// A handler is bound to it but written against another fingerprint.
    Changed,
    /// No handler is bound to it.
    Unbound,
}

/// One function of the parser tables and its binding.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FunctionCoverage {
    /// The function's key, `parser:<list>/<pattern>[/<path>]`.
    pub key: Box<str>,
    /// Its handler group, such as `M2-11 explode_keystones`.
    pub group: &'static str,
    /// Its binding.
    pub state: BindingState,
    /// The fingerprint a binding of it is written against; `None` when a record it reaches is
    /// missing.
    pub fingerprint: Option<String>,
}

/// Every function a handler may bind, and the handlers no function has.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HandlerCoverage {
    /// The functions, by table and then pattern.
    pub functions: Vec<FunctionCoverage>,
    /// The keys of the handlers whose function the tables do not have.
    pub stale: Vec<String>,
}

/// The coverage of every group's handlers over `tables`: every function of `specialModList`,
/// `preFlagList` and `modTagList`, and every `jewelFuncList` function whose pattern captures (PoB
/// gives the others uncalled). `sections` are the first and last lines of the
/// `parser_sections.toml` sections, which place each special in its group.
pub(crate) fn coverage(
    tables: &ParserTables,
    sections: &[(u64, u64)],
) -> Result<HandlerCoverage, Error> {
    let registry = Registry::all(tables)?;
    Ok(cover(
        registry,
        &tables.functions,
        functions(tables, sections),
    ))
}

/// The functions a handler may bind, each with its group.
fn functions<'t>(
    tables: &'t ParserTables,
    sections: &[(u64, u64)],
) -> impl Iterator<Item = (&'static str, &'t HandlerRef)> {
    let specials = (tables.specials.entries().iter()).filter_map(|(_, entry)| match entry {
        Entry::Function(function) => Some((special_group(function, sections), function)),
        Entry::Static(_) => None,
    });
    let fragments = (tables.pre_flags.entries().iter())
        .chain(tables.mod_tags.entries())
        .filter_map(|(_, entry)| match entry {
            Entry::Function(function) => Some((FRAGMENTS, function)),
            Entry::Static(_) => None,
        });
    let jewels = (tables.jewel_funcs.entries().iter())
        .filter(|(pattern, _)| {
            analyse(pattern.as_bytes(), Search::Pattern).is_ok_and(|shape| shape.captures() > 0)
        })
        .map(|(_, jewel)| (RADIUS_JEWELS, &jewel.func));
    specials.chain(fragments).chain(jewels)
}

/// The state of each of `functions` in `registry`, with the fingerprint over `records` a binding
/// of it is written against.
fn cover<'f>(
    mut registry: Registry<'_>,
    records: &BTreeMap<Box<str>, HandlerRef>,
    functions: impl IntoIterator<Item = (&'static str, &'f HandlerRef)>,
) -> HandlerCoverage {
    let functions = (functions.into_iter())
        .map(|(group, function)| FunctionCoverage {
            key: function.key.clone(),
            group,
            state: registry.state(function),
            fingerprint: fingerprint(records, &function.key),
        })
        .collect();
    HandlerCoverage {
        functions,
        stale: registry.finish().stale,
    }
}

/// The group of the special `function`: by the section that holds its site, `M2-23 remaining`
/// outside every section.
fn special_group(function: &HandlerRef, sections: &[(u64, u64)]) -> &'static str {
    let line = (function.site.rsplit_once(':')).and_then(|(_, line)| line.parse::<u64>().ok());
    let section = line.and_then(|line| {
        (sections.iter()).position(|&(first, last)| (first..=last).contains(&line))
    });
    handler_group(section)
}

#[cfg(test)]
mod tests {
    use tc_core::ParseResult;

    use super::super::fingerprint::globals;
    use super::super::{Args, Binding, HandlerCx, HandlerError};
    use super::*;
    use crate::testing::function;

    fn nothing(_: &Args<'_>, _: &mut HandlerCx<'_>) -> Result<ParseResult, HandlerError> {
        Ok(ParseResult {
            mods: None,
            extra: None,
        })
    }

    fn record(key: &str, line: u64) -> HandlerRef {
        HandlerRef {
            key: key.into(),
            site: format!("Modules/ModParser.lua:{line}").into(),
            ..function()
        }
    }

    const A: &str = "parser:specialModList/^a$";
    const B: &str = "parser:specialModList/^b$";
    const C: &str = "parser:specialModList/^c$";

    #[test]
    fn cover_gives_each_function_its_state_and_fingerprint_and_lists_stale_handlers() {
        let records: BTreeMap<Box<str>, HandlerRef> =
            [A, B, C].map(|key| (key.into(), record(key, 1))).into();
        let digest = Box::leak(fingerprint(&records, A).unwrap().into_boxed_str());
        let group: &'static [Binding] = Box::leak(Box::new([
            Binding::special("^a$", digest, &nothing),
            Binding::special("^b$", "0000000000000000", &nothing),
            Binding::special("^gone$", "0000000000000000", &nothing),
        ]));
        let groups: &'static [&'static [Binding]] = Box::leak(Box::new([group]));
        let mut tables = ParserTables::default();
        tables.functions = records.clone();
        let registry = Registry::new(groups, &globals(&tables.enums), &tables).unwrap();
        let missing = record("parser:modTagList/t", 1);
        let functions = [A, B, C].map(|key| ("g", &records[key]));
        let got = cover(
            registry,
            &records,
            functions.into_iter().chain([("f", &missing)]),
        );
        let row = |key: &str, group, state, fingerprint| FunctionCoverage {
            key: key.into(),
            group,
            state,
            fingerprint,
        };
        let want = HandlerCoverage {
            functions: vec![
                row(A, "g", BindingState::Bound, Some(digest.to_owned())),
                row(B, "g", BindingState::Changed, fingerprint(&records, B)),
                row(C, "g", BindingState::Unbound, fingerprint(&records, C)),
                row("parser:modTagList/t", "f", BindingState::Unbound, None),
            ],
            stale: vec!["parser:specialModList/^gone$".into()],
        };
        assert_eq!(got, want);
    }

    #[test]
    fn special_group_is_the_group_of_the_section_holding_its_site() {
        let sections = [(10, 19), (20, 29)];
        let cases = [
            (9, "M2-23 remaining"),
            (10, "M2-11 explode_keystones"),
            (19, "M2-11 explode_keystones"),
            (20, "M2-11 explode_keystones"),
            (30, "M2-23 remaining"),
        ];
        for (line, want) in cases {
            assert_eq!(special_group(&record(A, line), &sections), want, "{line}");
        }
        let no_line = HandlerRef {
            site: "Modules/ModParser.lua".into(),
            ..record(A, 0)
        };
        assert_eq!(special_group(&no_line, &sections), "M2-23 remaining");
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn functions_of_the_committed_tables_are_every_special_fragment_and_called_jewel_function() {
        use crate::testing::{committed_files, load};

        let (_, tables) = load(&committed_files());
        let mut counts = BTreeMap::new();
        for (group, _) in functions(&tables, &[]) {
            *counts.entry(group).or_insert(0) += 1;
        }
        let want = BTreeMap::from([
            ("M2-23 remaining", 1385),
            (FRAGMENTS, 168),
            (RADIUS_JEWELS, 24),
        ]);
        assert_eq!(counts, want);
    }
}
