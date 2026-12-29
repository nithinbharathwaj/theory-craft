//! The `JewelFunc` answers of `parseMod`: a `jewelFuncList` pattern that captures, or an entry
//! whose key is the lowered line (design note 0007 §7.6).

// Behaviour reference: Modules/ModParser.lua parseMod (the jewelFuncList loop and lookup,
// lines 6682-6691) @ 868135ae

use std::str;

use tc_core::RequestBudget;
use tc_core::model::{
    HiddenTags, JEWEL_FUNC_ARGS, JewelFunc, JewelFuncKind, JewelFuncStage, KeywordFlags, ModFlags,
    ModKind, ModName, ModValue, Modifier,
};

use crate::pipeline::{Stop, mod_bytes};
use crate::scan::{Captured, captured};
use crate::table::CompiledTable;

/// A `jewelFuncList` entry, compiled.
#[derive(Debug)]
pub(crate) struct Jewel {
    /// The entry's `type`; `None` for a name the model does not know.
    kind: Option<JewelFuncKind>,
    /// Where the entry's function is defined.
    site: Box<str>,
    /// Where the closure the function returns when PoB calls it is defined, when a current
    /// binding states it.
    returns: Option<&'static str>,
}

impl Jewel {
    /// The entry of `type` `kind` whose function is defined at `site`.
    pub(crate) fn new(kind: &str, site: &str, returns: Option<&'static str>) -> Self {
        Self {
            kind: JewelFuncKind::from_pob(kind),
            site: site.into(),
            returns,
        }
    }
}

/// PoB's `{ mod("JewelFunc", "LIST", { func = …, type = … }) }` for the lowered line, or `None`
/// when no entry applies and `parseMod` goes on.
///
/// PoB tries the patterns in `pairs()` order and takes the first that matches with a capture,
/// calling its function with `cap1` to `cap5`; so a line two capturing patterns match is
/// unanswered. Without such a match, an entry whose key is the line gives its function as is.
pub(crate) fn answer(
    table: &CompiledTable<Jewel>,
    lowered: &[u8],
    budget: &mut RequestBudget,
) -> Result<Option<Modifier>, Stop> {
    let (entry, jewel, stage, site) = match captured(table, lowered, budget)?.as_slice() {
        [] => {
            let Some((entry, jewel)) = table.get(lowered) else {
                return Ok(None);
            };
            (entry, jewel, JewelFuncStage::Entry, &*jewel.site)
        }
        [hit] => {
            let captures = arguments(&hit.captures)?;
            let site = hit.value.returns.ok_or(Stop::Unanswered)?;
            (
                hit.pattern,
                hit.value,
                JewelFuncStage::Called { captures },
                site,
            )
        }
        _ => return Err(Stop::Unanswered),
    };
    let value = JewelFunc {
        kind: jewel.kind.ok_or(Stop::Unanswered)?,
        stage,
        entry: entry.into(),
        site: site.into(),
    };
    let modifier = Modifier {
        name: ModName::from_pob("JewelFunc"),
        kind: ModKind::List,
        value: ModValue::JewelFunc(Box::new(value)),
        flags: ModFlags::empty(),
        keyword_flags: KeywordFlags::empty(),
        source: None,
        tags: Box::default(),
        hidden_tags: HiddenTags::default(),
        source_slot: None,
        parsed_line: None,
    };
    budget.reserve_bytes(mod_bytes(&modifier))?;
    Ok(Some(modifier))
}

/// `cap1` to `cap5` as PoB passes them; a position capture or text that is not UTF-8 is
/// unanswered.
fn arguments(captures: &[Captured]) -> Result<[Option<Box<str>>; JEWEL_FUNC_ARGS], Stop> {
    let mut arguments: [Option<Box<str>>; JEWEL_FUNC_ARGS] = Default::default();
    for (argument, capture) in arguments.iter_mut().zip(captures) {
        let Captured::Text(text) = capture else {
            return Err(Stop::Unanswered);
        };
        *argument = Some(str::from_utf8(text).map_err(|_| Stop::Unanswered)?.into());
    }
    Ok(arguments)
}

#[cfg(test)]
mod tests {
    use tc_luapat::Search;

    use super::*;
    use crate::testing::table;

    const SITE: &str = "Modules/ModParser.lua:1";
    const RETURNS: &str = "Modules/ModParser.lua:2";

    fn jewels(entries: Vec<(&str, Jewel)>) -> CompiledTable<Jewel> {
        table(entries, Search::Pattern)
    }

    fn other(returns: Option<&'static str>) -> Jewel {
        Jewel::new("Other", SITE, returns)
    }

    fn got(table: &CompiledTable<Jewel>, lowered: &str) -> Result<Option<Modifier>, Stop> {
        answer(table, lowered.as_bytes(), &mut RequestBudget::default())
    }

    fn jewel_func(stage: JewelFuncStage, entry: &str, site: &str) -> Option<Modifier> {
        let value = JewelFunc {
            kind: JewelFuncKind::Other,
            stage,
            entry: entry.into(),
            site: site.into(),
        };
        Some(Modifier {
            name: ModName::from_pob("JewelFunc"),
            kind: ModKind::List,
            value: ModValue::JewelFunc(Box::new(value)),
            flags: ModFlags::empty(),
            keyword_flags: KeywordFlags::empty(),
            source: None,
            tags: Box::default(),
            hidden_tags: HiddenTags::default(),
            source_slot: None,
            parsed_line: None,
        })
    }

    fn called(captures: [Option<&str>; JEWEL_FUNC_ARGS]) -> JewelFuncStage {
        JewelFuncStage::Called {
            captures: captures.map(|capture| capture.map(Box::from)),
        }
    }

    #[test]
    fn answer_capturing_pattern_passes_five_arguments_to_the_returned_closure() {
        let table = jewels(vec![(
            "^(%a+) (%a+) (%a+) (%a+) (%a+) (%a+)$",
            other(Some(RETURNS)),
        )]);
        let all = [Some("a"), Some("b"), Some("c"), Some("d"), Some("e")];
        assert_eq!(
            got(&table, "a b c d e f").unwrap(),
            jewel_func(
                called(all),
                "^(%a+) (%a+) (%a+) (%a+) (%a+) (%a+)$",
                RETURNS
            )
        );
        let table = jewels(vec![("(%d+) ring", other(Some(RETURNS)))]);
        assert_eq!(
            got(&table, "a 5 ring").unwrap(),
            jewel_func(
                called([Some("5"), None, None, None, None]),
                "(%d+) ring",
                RETURNS
            )
        );
    }

    #[test]
    fn answer_capturing_pattern_wins_over_the_line_as_key() {
        let table = jewels(vec![
            ("(%d+) ring", other(Some(RETURNS))),
            ("5 ring", other(None)),
        ]);
        assert_eq!(
            got(&table, "5 ring").unwrap(),
            jewel_func(
                called([Some("5"), None, None, None, None]),
                "(%d+) ring",
                RETURNS
            )
        );
    }

    #[test]
    fn answer_line_as_key_is_the_entry_function_uncalled() {
        let table = jewels(vec![("grant nothing", other(None))]);
        assert_eq!(
            got(&table, "grant nothing").unwrap(),
            jewel_func(JewelFuncStage::Entry, "grant nothing", SITE)
        );
        assert_eq!(got(&table, "skills grant nothing").unwrap(), None);
    }

    #[test]
    fn answer_without_binding_tie_position_or_unknown_kind_is_unanswered() {
        let unbound = jewels(vec![("(%d+) ring", other(None))]);
        assert!(matches!(got(&unbound, "5 ring"), Err(Stop::Unanswered)));
        let tie = jewels(vec![
            ("(%d+) ring", other(Some(RETURNS))),
            ("(%a+)$", other(Some(RETURNS))),
        ]);
        assert!(matches!(got(&tie, "5 ring"), Err(Stop::Unanswered)));
        let position = jewels(vec![("()ring", other(Some(RETURNS)))]);
        assert!(matches!(got(&position, "ring"), Err(Stop::Unanswered)));
        let unknown = jewels(vec![("ring", Jewel::new("Elsewhere", SITE, None))]);
        assert!(matches!(got(&unknown, "ring"), Err(Stop::Unanswered)));
    }
}
