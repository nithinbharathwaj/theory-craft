//! The handlers that stand in for the functions of PoB's parser tables, and their binding to
//! the dumped function entries (design note 0007 §7).

// Behaviour reference: Modules/ModParser.lua parseMod, the calls of specialModList, preFlagList,
// modTagList and jewelFuncList functions (lines 6682-6745) @ 868135ae

mod ailments;
mod ascendancy_a;
mod ascendancy_b;
mod ascendancy_c;
mod bleed_poison_deflection;
mod buffs;
mod combinators;
mod coverage;
mod explode_keystones;
mod extra_skill_conversion_crit;
mod fingerprint;
mod fragments;
mod gem_data;
mod item_skill;
mod masteries;
mod projectiles_defences;
mod radius_jewels;
mod remaining;
mod traps_minions;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use tc_core::budget::BudgetExceeded;
use tc_core::calc::pob_math::lua::{Scalar, tonumber};
use tc_core::model::Modifier;
use tc_core::{ParseResult, RequestBudget};
use tc_data::{Entry, Fragment, HandlerRef, ParserTables};
use tc_luapat::{Search, analyse};

use crate::Error;
use crate::scan::Captured;

use fingerprint::{fingerprint, globals};
pub(crate) use gem_data::GemData;

pub(crate) use combinators::skill_type_tag;
pub(crate) use coverage::coverage;
pub use coverage::{BindingState, FunctionCoverage, HandlerCoverage};

/// A `specialModList` function: the whole line to PoB's two return values. It charges the
/// budget for the mods it returns.
pub(crate) trait SpecialHandler: Send + Sync {
    /// The function's answer for `args`.
    fn apply(&self, args: &Args<'_>, cx: &mut HandlerCx<'_>) -> Result<ParseResult, HandlerError>;
}

/// A `preFlagList` or `modTagList` function: its captures to a fragment, or `nil`.
pub(crate) trait FragmentHandler: Send + Sync {
    /// The function's fragment for `args`.
    fn apply(
        &self,
        args: &Args<'_>,
        cx: &mut HandlerCx<'_>,
    ) -> Result<Option<Fragment>, HandlerError>;
}

impl<F> SpecialHandler for F
where
    F: Fn(&Args<'_>, &mut HandlerCx<'_>) -> Result<ParseResult, HandlerError> + Send + Sync,
{
    fn apply(&self, args: &Args<'_>, cx: &mut HandlerCx<'_>) -> Result<ParseResult, HandlerError> {
        self(args, cx)
    }
}

impl<F> FragmentHandler for F
where
    F: Fn(&Args<'_>, &mut HandlerCx<'_>) -> Result<Option<Fragment>, HandlerError> + Send + Sync,
{
    fn apply(
        &self,
        args: &Args<'_>,
        cx: &mut HandlerCx<'_>,
    ) -> Result<Option<Fragment>, HandlerError> {
        self(args, cx)
    }
}

/// A Lua value a handler receives.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Arg<'a> {
    Nil,
    Number(f64),
    Text(&'a [u8]),
}

impl Arg<'_> {
    /// `tonumber(x)`: a number, a string's number, or `None` for `nil` or a string that is not
    /// one. Lua's arithmetic coerces a string operand the same way.
    pub(crate) fn to_number(self) -> Option<f64> {
        match self {
            Self::Number(number) => Some(number),
            Self::Text(text) => tonumber(Scalar::String(text)),
            Self::Nil => None,
        }
    }
}

impl<'a> From<Option<&'a Captured>> for Arg<'a> {
    fn from(capture: Option<&'a Captured>) -> Self {
        match capture {
            None => Self::Nil,
            Some(Captured::Text(text)) => Self::Text(text),
            Some(Captured::Position(at)) => {
                u32::try_from(*at).map_or(Self::Nil, |at| Self::Number(f64::from(at)))
            }
        }
    }
}

/// What a table's function is called with: PoB's first argument, then the captures.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Args<'a> {
    first: Arg<'a>,
    captures: &'a [Captured],
}

impl<'a> Args<'a> {
    /// A `specialModList` call: `f(tonumber(cap[1]), unpack(cap))`.
    pub(crate) fn special(captures: &'a [Captured]) -> Self {
        let first = (Arg::from(captures.first()).to_number()).map_or(Arg::Nil, Arg::Number);
        Self { first, captures }
    }

    /// A `modTagList` call: `tonumber(cap[1])` when it holds a digit, else `cap[1]`; `None`
    /// where `tagCap[1]:match` raises, on a `nil` or a position capture.
    pub(crate) fn mod_tag(captures: &'a [Captured]) -> Option<Self> {
        let Some(Captured::Text(text)) = captures.first() else {
            return None;
        };
        let first = if text.iter().any(u8::is_ascii_digit) {
            tonumber(Scalar::String(text)).map_or(Arg::Nil, Arg::Number)
        } else {
            Arg::Text(text)
        };
        Some(Self { first, captures })
    }

    /// A `preFlagList` call: `f(unpack(cap))`.
    pub(crate) fn pre_flag(captures: &'a [Captured]) -> Self {
        Self {
            first: Arg::from(captures.first()),
            captures,
        }
    }

    /// The function's first parameter.
    pub(crate) fn first(&self) -> Arg<'a> {
        self.first
    }

    /// The `n`-th capture, numbered from 1 as Lua does.
    pub(crate) fn cap(&self, n: usize) -> Arg<'a> {
        Arg::from(n.checked_sub(1).and_then(|index| self.captures.get(index)))
    }
}

/// What a handler may read and charge.
pub(crate) struct HandlerCx<'a> {
    pub(crate) budget: &'a mut RequestBudget,
    pub(crate) tables: &'a ParserTables,
    pub(crate) gems: &'a GemData,
}

/// Why a handler gives no fragment or mods.
#[derive(Debug)]
pub(crate) enum HandlerError {
    /// The request ends.
    Request(Error),
    /// PoB's function raises a Lua error here.
    Lua,
    /// The model cannot hold PoB's result.
    Unrepresentable,
}

impl From<BudgetExceeded> for HandlerError {
    fn from(exceeded: BudgetExceeded) -> Self {
        Self::Request(Error::Budget(exceeded))
    }
}

impl From<tc_core::Error> for HandlerError {
    fn from(error: tc_core::Error) -> Self {
        Self::Request(error.into())
    }
}

/// A handler written against one function of PoB's tables.
pub(crate) struct Binding {
    /// The table and pattern of the function's entry.
    list: &'static str,
    pattern: &'static str,
    /// The fingerprint of the PoB function and the records it reaches that the handler
    /// reproduces ([`fingerprint`]).
    digest: &'static str,
    handler: Handler,
}

#[derive(Clone, Copy)]
pub(crate) enum Handler {
    Special(&'static dyn SpecialHandler),
    Fragment(&'static dyn FragmentHandler),
    /// A `jewelFuncList` function PoB calls at parse time: the site of the closure it returns.
    Jewel(&'static str),
}

impl Binding {
    /// A handler of the `specialModList` function at `pattern`.
    pub(crate) const fn special(
        pattern: &'static str,
        digest: &'static str,
        handler: &'static dyn SpecialHandler,
    ) -> Self {
        Self {
            list: "specialModList",
            pattern,
            digest,
            handler: Handler::Special(handler),
        }
    }

    /// A handler of the `modTagList` function at `pattern`.
    pub(crate) const fn mod_tag(
        pattern: &'static str,
        digest: &'static str,
        handler: &'static dyn FragmentHandler,
    ) -> Self {
        Self {
            list: "modTagList",
            pattern,
            digest,
            handler: Handler::Fragment(handler),
        }
    }

    /// A handler of the `preFlagList` function at `pattern`.
    pub(crate) const fn pre_flag(
        pattern: &'static str,
        digest: &'static str,
        handler: &'static dyn FragmentHandler,
    ) -> Self {
        Self {
            list: "preFlagList",
            pattern,
            digest,
            handler: Handler::Fragment(handler),
        }
    }

    /// The `jewelFuncList` function at `pattern`, which returns a closure defined at `returns`
    /// without raising for any captures of `pattern`.
    pub(crate) const fn jewel(
        pattern: &'static str,
        digest: &'static str,
        returns: &'static str,
    ) -> Self {
        Self {
            list: "jewelFuncList",
            pattern,
            digest,
            handler: Handler::Jewel(returns),
        }
    }

    /// The function key it binds to, `parser:<list>/<pattern>` with `~` and `/` escaped, and
    /// `/func` for a `jewelFuncList` entry, which holds its function in that field.
    fn key(&self) -> String {
        let pattern = self.pattern.replace('~', "~0").replace('/', "~1");
        let field = match self.handler {
            Handler::Jewel(_) => "/func",
            Handler::Special(_) | Handler::Fragment(_) => "",
        };
        format!("parser:{}/{pattern}{field}", self.list)
    }
}

/// The special handler of the one binding in `bindings` whose pattern holds `part`.
#[cfg(test)]
pub(crate) fn bound_special(bindings: &[Binding], part: &str) -> &'static dyn SpecialHandler {
    let mut matching = bindings.iter().filter(|b| b.pattern.contains(part));
    match (matching.next().map(|b| b.handler), matching.next()) {
        (Some(Handler::Special(handler)), None) => handler,
        _ => panic!("no one special binding holds {part:?}"),
    }
}

/// Whether PoB calls the function of the `jewelFuncList` entry `pattern`: whether the pattern
/// captures.
pub(crate) fn called(pattern: &str) -> bool {
    analyse(pattern.as_bytes(), Search::Pattern).is_ok_and(|shape| shape.captures() > 0)
}

/// The handler tasks of `specialModList` functions (design note 0007 §7.4), each with the index
/// of its last `parser_sections.toml` section.
const SPECIAL_GROUPS: [(&str, usize); 13] = [
    ("M2-11 explode_keystones", 2),
    ("M2-12 masteries", 7),
    ("M2-13 ascendancy_a", 19),
    ("M2-14 ascendancy_b", 36),
    ("M2-15 ascendancy_c", 51),
    ("M2-16 item_skill", 58),
    ("M2-17 extra_skill_conversion_crit", 61),
    ("M2-18 ailments", 63),
    ("M2-19 bleed_poison_deflection", 68),
    ("M2-20 buffs", 69),
    ("M2-21 traps_minions", 74),
    ("M2-22 projectiles_defences", 78),
    ("M2-23 remaining", 91),
];

/// The handler task of a `specialModList` function defined in the `parser_sections.toml`
/// section of index `section`; `M2-23 remaining` for one defined outside every section.
#[must_use]
pub fn handler_group(section: Option<usize>) -> &'static str {
    let remaining = ("M2-23 remaining", 0);
    let (task, _) = section
        .and_then(|index| SPECIAL_GROUPS.iter().find(|&&(_, last)| index <= last))
        .unwrap_or(&remaining);
    task
}

/// The handler group of the `preFlagList` and `modTagList` functions.
pub const FRAGMENTS: &str = "M2-10 fragments";

/// The handler group of the `jewelFuncList` functions PoB calls at parse time.
pub(crate) const RADIUS_JEWELS: &str = "M5-20 radius_jewels";

/// The handler group of a `specialModList` function defined at `site` (`<file>:<line>`): the
/// group of the section of `sections` (the first and last lines of each `parser_sections.toml`
/// section) that holds its line, `M2-23 remaining` outside every section.
#[must_use]
pub fn special_group(site: &str, sections: &[(u64, u64)]) -> &'static str {
    let line = (site.rsplit_once(':')).and_then(|(_, line)| line.parse::<u64>().ok());
    let section = line.and_then(|line| {
        (sections.iter()).position(|&(first, last)| (first..=last).contains(&line))
    });
    handler_group(section)
}

/// The fingerprint of the globals every binding is written against (design note 0007 §7.3).
const GLOBALS: &str = "a69fadc20efea797";

/// Every group's bindings, in group order.
const GROUPS: &[&[Binding]] = &[
    fragments::BINDINGS,
    explode_keystones::BINDINGS,
    masteries::BINDINGS,
    ascendancy_a::BINDINGS,
    ascendancy_b::BINDINGS,
    ascendancy_c::BINDINGS,
    item_skill::BINDINGS,
    extra_skill_conversion_crit::BINDINGS,
    ailments::BINDINGS,
    bleed_poison_deflection::BINDINGS,
    buffs::BINDINGS,
    traps_minions::BINDINGS,
    projectiles_defences::BINDINGS,
    remaining::BINDINGS,
    radius_jewels::BINDINGS,
];

/// An entry of a table whose entries may be functions, with its function bound.
pub(crate) enum Bound<V, H: ?Sized + 'static> {
    Static(V),
    Handler(&'static H),
    /// A function without a current handler, or a value the model cannot hold.
    Unanswered,
}

impl<V: fmt::Debug, H: ?Sized> fmt::Debug for Bound<V, H> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Static(value) => f.debug_tuple("Static").field(value).finish(),
            Self::Handler(_) => f.write_str("Handler"),
            Self::Unanswered => f.write_str("Unanswered"),
        }
    }
}

/// The handlers, by the key of the function they bind to, and what binding found.
pub(crate) struct Registry<'t> {
    by_key: BTreeMap<String, &'static Binding>,
    functions: &'t BTreeMap<Box<str>, HandlerRef>,
    /// Whether the dumped globals are the ones the bindings were written against.
    globals: bool,
    found: BTreeSet<String>,
    report: BindingReport,
}

/// The function keys of the tables without a current handler.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct BindingReport {
    /// Functions no handler binds to.
    pub(crate) unbound: Vec<Box<str>>,
    /// Functions whose source, or that of a record they reach, or the globals changed since
    /// their handler was written.
    pub(crate) changed: Vec<Box<str>>,
    /// Handlers whose function the tables do not have.
    pub(crate) stale: Vec<String>,
}

impl<'t> Registry<'t> {
    /// The registry of `groups`, written against the globals fingerprint `written` and checked
    /// against the function records and globals of `tables`.
    ///
    /// # Errors
    ///
    /// [`Error::DuplicateBinding`] when two handlers bind the same function.
    pub(crate) fn new(
        groups: &'static [&'static [Binding]],
        written: &str,
        tables: &'t ParserTables,
    ) -> Result<Self, Error> {
        let mut by_key = BTreeMap::new();
        for binding in groups.iter().copied().flatten() {
            let key = binding.key();
            if by_key.insert(key.clone(), binding).is_some() {
                return Err(Error::DuplicateBinding { key: key.into() });
            }
        }
        Ok(Self {
            by_key,
            functions: &tables.functions,
            globals: globals(&tables.enums) == written,
            found: BTreeSet::new(),
            report: BindingReport::default(),
        })
    }

    /// The registry of every group.
    pub(crate) fn all(tables: &'t ParserTables) -> Result<Self, Error> {
        Self::new(GROUPS, GLOBALS, tables)
    }

    /// The binding of `function` and, when it is current, its handler.
    fn lookup(&mut self, function: &HandlerRef) -> (BindingState, Option<Handler>) {
        let Some(binding) = self.by_key.get(&*function.key) else {
            return (BindingState::Unbound, None);
        };
        self.found.insert(function.key.to_string());
        if !self.globals
            || fingerprint(self.functions, &function.key).as_deref() != Some(binding.digest)
        {
            return (BindingState::Changed, None);
        }
        (BindingState::Bound, Some(binding.handler))
    }

    /// The binding of `function`, without reporting it.
    pub(crate) fn state(&mut self, function: &HandlerRef) -> BindingState {
        self.lookup(function).0
    }

    fn handler(&mut self, function: &HandlerRef) -> Option<Handler> {
        let (state, handler) = self.lookup(function);
        match state {
            BindingState::Bound => {}
            BindingState::Changed => self.report.changed.push(function.key.clone()),
            BindingState::Unbound => self.report.unbound.push(function.key.clone()),
        }
        handler
    }

    /// `entry` with its function bound to a special handler.
    pub(crate) fn special(
        &mut self,
        entry: &Entry<Box<[Modifier]>>,
    ) -> Bound<Box<[Modifier]>, dyn SpecialHandler> {
        match entry {
            Entry::Static(value) => Bound::Static(value.clone()),
            Entry::Function(function) => match self.handler(function) {
                Some(Handler::Special(handler)) => Bound::Handler(handler),
                Some(Handler::Fragment(_) | Handler::Jewel(_)) | None => Bound::Unanswered,
            },
        }
    }

    /// `entry` with its function bound to a fragment handler.
    pub(crate) fn fragment(
        &mut self,
        entry: &Entry<Fragment>,
    ) -> Bound<Fragment, dyn FragmentHandler> {
        match entry {
            Entry::Static(value) => Bound::Static(value.clone()),
            Entry::Function(function) => match self.handler(function) {
                Some(Handler::Fragment(handler)) => Bound::Handler(handler),
                Some(Handler::Special(_) | Handler::Jewel(_)) | None => Bound::Unanswered,
            },
        }
    }

    /// The site of the closure the function of the `jewelFuncList` entry `pattern` returns,
    /// when a current handler binds it. PoB calls only an entry whose pattern captures, and gives
    /// the function of an entry matched by its key as is: such a function is not reported, and a
    /// handler bound to it stays stale.
    pub(crate) fn jewel(&mut self, pattern: &str, function: &HandlerRef) -> Option<&'static str> {
        if !self.by_key.contains_key(&*function.key) || !called(pattern) {
            return None;
        }
        match self.handler(function)? {
            Handler::Jewel(returns) => Some(returns),
            Handler::Special(_) | Handler::Fragment(_) => None,
        }
    }

    /// What binding found; a handler whose function no table has is stale.
    pub(crate) fn finish(self) -> BindingReport {
        let mut report = self.report;
        report.stale = (self.by_key.into_keys())
            .filter(|key| !self.found.contains(key))
            .collect();
        report
    }
}

#[cfg(test)]
mod tests {
    use tc_core::canon::CanonValue;

    use super::*;
    use crate::testing::function;

    fn nothing(_: &Args<'_>, _: &mut HandlerCx<'_>) -> Result<ParseResult, HandlerError> {
        Ok(ParseResult {
            mods: None,
            extra: Some("special".into()),
        })
    }

    fn none(_: &Args<'_>, _: &mut HandlerCx<'_>) -> Result<Option<Fragment>, HandlerError> {
        Ok(Some(Fragment::default()))
    }

    const SPECIAL: &str = "parser:specialModList/^a~1b~0c$";
    const TAG: &str = "parser:modTagList/^a~1b~0c$";
    const PRE_FLAG: &str = "parser:preFlagList/^a~1b~0c$";
    const CHANGED: &str = "parser:specialModList/^changed$";
    const ALONE: &str = "parser:specialModList/^alone$";

    fn calls(name: &str, key: &str) -> tc_data::Upvalue {
        let marker = CanonValue::Function {
            site: "Modules/ModParser.lua:1".into(),
            key: key.into(),
        };
        tc_data::Upvalue {
            name: name.into(),
            value: tc_data::Captured::Value(marker),
        }
    }

    /// Two table functions reach the helper `local:g`, one through `local:h`; `^alone$` and
    /// `^changed$` reach nothing.
    fn functions() -> BTreeMap<Box<str>, HandlerRef> {
        let record = |key: &str, upvalues: Vec<tc_data::Upvalue>| {
            let record = HandlerRef {
                key: key.into(),
                upvalues: upvalues.into(),
                ..function()
            };
            (record.key.clone(), record)
        };
        BTreeMap::from([
            record(SPECIAL, vec![calls("h", "local:h")]),
            record(TAG, vec![calls("g", "local:g")]),
            record(PRE_FLAG, vec![]),
            record(CHANGED, vec![]),
            record(ALONE, vec![]),
            record("local:h", vec![calls("g", "local:g")]),
            record("local:g", vec![]),
        ])
    }

    /// Bindings of every table function in `functions()`, written against it, but `^changed$`
    /// against another digest; and `^gone$`, which no table has.
    /// `functions` with no globals.
    fn tables(functions: BTreeMap<Box<str>, HandlerRef>) -> ParserTables {
        let mut tables = ParserTables::default();
        tables.functions = functions;
        tables
    }

    /// The globals fingerprint of [`tables`].
    fn written() -> &'static str {
        Box::leak(globals(&BTreeMap::new()).into_boxed_str())
    }

    fn bindings() -> &'static [&'static [Binding]] {
        let functions = functions();
        let written = |key: &str| -> &'static str {
            Box::leak(fingerprint(&functions, key).unwrap().into_boxed_str())
        };
        let group = vec![
            Binding::special("^a/b~c$", written(SPECIAL), &nothing),
            Binding::mod_tag("^a/b~c$", written(TAG), &none),
            Binding::pre_flag("^a/b~c$", written(PRE_FLAG), &none),
            Binding::special("^changed$", "fedcba9876543210", &nothing),
            Binding::special("^alone$", written(ALONE), &nothing),
            Binding::special("^gone$", written(ALONE), &nothing),
        ];
        Box::leak(vec![&*Box::leak(group.into_boxed_slice())].into_boxed_slice())
    }

    fn entry(key: &str) -> Entry<Box<[Modifier]>> {
        Entry::Function(HandlerRef {
            key: key.into(),
            ..function()
        })
    }

    fn tag_entry(key: &str) -> Entry<Fragment> {
        Entry::Function(HandlerRef {
            key: key.into(),
            ..function()
        })
    }

    #[test]
    fn registry_binds_a_function_by_escaped_key_and_fingerprint_and_reports_the_rest() {
        let tables = tables(functions());
        let mut registry = Registry::new(bindings(), written(), &tables).unwrap();
        let cx = &mut HandlerCx {
            budget: &mut RequestBudget::default(),
            tables: &tables,
            gems: &GemData::default(),
        };
        let args = Args::special(&[]);
        let bound = registry.special(&entry(SPECIAL));
        assert_eq!(format!("{bound:?}"), "Handler");
        let Bound::Handler(special) = bound else {
            panic!("{bound:?}");
        };
        let answer = special.apply(&args, cx).unwrap();
        assert_eq!(answer.extra.as_deref(), Some("special"));
        for key in [TAG, PRE_FLAG] {
            let Bound::Handler(tag) = registry.fragment(&tag_entry(key)) else {
                panic!("{key} unbound");
            };
            assert_eq!(tag.apply(&args, cx).unwrap(), Some(Fragment::default()));
        }
        assert!(matches!(registry.special(&entry(ALONE)), Bound::Handler(_)));
        let changed = registry.special(&entry(CHANGED));
        assert!(matches!(changed, Bound::Unanswered));
        let unbound = registry.special(&entry("parser:specialModList/^new$"));
        assert!(matches!(unbound, Bound::Unanswered));
        let fixed = registry.special(&Entry::Static(Box::default()));
        assert!(matches!(fixed, Bound::Static(ref mods) if mods.is_empty()));
        assert_eq!(
            format!("{:?}", (fixed, unbound)),
            "(Static([]), Unanswered)"
        );
        assert_eq!(
            registry.finish(),
            BindingReport {
                unbound: vec!["parser:specialModList/^new$".into()],
                changed: vec![CHANGED.into()],
                stale: vec!["parser:specialModList/^gone$".into()],
            }
        );
    }

    /// Binds the four table functions of `functions()`, edited by `edit`, against `bindings()`;
    /// returns those reported changed.
    fn changed_after(edit: impl FnOnce(&mut ParserTables)) -> BTreeSet<&'static str> {
        let mut tables = tables(functions());
        edit(&mut tables);
        let mut registry = Registry::new(bindings(), written(), &tables).unwrap();
        for key in [SPECIAL, CHANGED, ALONE] {
            registry.special(&entry(key));
        }
        registry.fragment(&tag_entry(TAG));
        let changed = registry.finish().changed;
        [SPECIAL, TAG, CHANGED, ALONE]
            .into_iter()
            .filter(|key| changed.iter().any(|changed| &**changed == *key))
            .collect()
    }

    #[test]
    fn registry_a_changed_helper_changes_every_binding_that_reaches_it() {
        let helper = changed_after(|tables| {
            tables.functions.get_mut("local:g").unwrap().source_digest = "fedcba9876543210".into();
        });
        assert_eq!(helper, BTreeSet::from([SPECIAL, TAG, CHANGED]));
        let upvalue = changed_after(|tables| {
            let h = tables.functions.get_mut("local:h").unwrap();
            h.upvalues = vec![calls("g", "local:g"), calls("f", "local:g")].into();
        });
        assert_eq!(upvalue, BTreeSet::from([SPECIAL, CHANGED]));
        let site = changed_after(|tables| {
            tables.functions.get_mut("local:g").unwrap().site = "Modules/ModParser.lua:9".into();
        });
        assert_eq!(site, BTreeSet::from([CHANGED]));
        let missing = changed_after(|tables| {
            tables.functions.remove("local:h");
        });
        assert_eq!(missing, BTreeSet::from([SPECIAL, CHANGED]));
    }

    #[test]
    fn registry_changed_globals_change_every_binding() {
        let attack = BTreeMap::from([("Attack".into(), 1)]);
        let added = changed_after(|tables| {
            tables.enums.insert("ModFlag".into(), attack);
        });
        assert_eq!(added, BTreeSet::from([SPECIAL, TAG, CHANGED, ALONE]));
    }

    #[test]
    fn special_group_is_the_group_of_the_section_holding_its_line() {
        let sections = [(10, 19), (20, 29)];
        let cases = [
            ("M.lua:9", "M2-23 remaining"),
            ("M.lua:10", "M2-11 explode_keystones"),
            ("M.lua:19", "M2-11 explode_keystones"),
            ("M.lua:20", "M2-11 explode_keystones"),
            ("M.lua:30", "M2-23 remaining"),
            ("M.lua", "M2-23 remaining"),
        ];
        for (site, want) in cases {
            assert_eq!(special_group(site, &sections), want, "{site}");
        }
    }

    #[test]
    fn registry_jewel_binds_only_an_entry_whose_pattern_captures() {
        const RING: &str = "parser:jewelFuncList/(%d+) ring/func";
        const EXACT: &str = "parser:jewelFuncList/exact/func";
        let functions: BTreeMap<Box<str>, HandlerRef> = [RING, EXACT]
            .map(|key| {
                let record = HandlerRef {
                    key: key.into(),
                    ..function()
                };
                (record.key.clone(), record)
            })
            .into();
        let digest = |key| Box::leak(fingerprint(&functions, key).unwrap().into_boxed_str());
        let group: &'static [Binding] = Box::leak(Box::new([
            Binding::jewel("(%d+) ring", digest(RING), "M.lua:9"),
            Binding::jewel("exact", digest(EXACT), "M.lua:9"),
        ]));
        let groups: &'static [&'static [Binding]] = Box::leak(Box::new([group]));
        let tables = tables(functions.clone());
        let mut registry = Registry::new(groups, written(), &tables).unwrap();
        assert_eq!(
            registry.jewel("(%d+) ring", &functions[RING]),
            Some("M.lua:9")
        );
        assert_eq!(registry.jewel("exact", &functions[EXACT]), None);
        let report = registry.finish();
        assert_eq!(report.stale, [EXACT]);
        assert!(report.unbound.is_empty() && report.changed.is_empty());
    }

    #[test]
    fn registry_two_bindings_of_one_function_fail() {
        const TWICE: &[Binding] = &[Binding::special("^gone$", "0123456789abcdef", &nothing)];
        let tables = tables(functions());
        let groups = Box::leak(vec![bindings()[0], TWICE].into_boxed_slice());
        let got = Registry::new(groups, written(), &tables);
        let key = "parser:specialModList/^gone$";
        assert!(matches!(got, Err(Error::DuplicateBinding { key: k }) if &*k == key));
    }

    #[test]
    fn registry_groups_bind_distinct_functions() {
        Registry::all(&ParserTables::default()).unwrap();
    }

    fn text(text: &str) -> Captured {
        Captured::Text(text.as_bytes().into())
    }

    #[test]
    fn arg_to_number_is_lua_tonumber() {
        assert_eq!(Arg::Number(-2.5).to_number(), Some(-2.5));
        assert_eq!(Arg::Text(b" 0x10 ").to_number(), Some(16.0));
        assert_eq!(Arg::Text(b"fire").to_number(), None);
        assert_eq!(Arg::Nil.to_number(), None);
    }

    #[test]
    fn args_special_first_is_tonumber_of_the_first_capture() {
        fn first(captures: &[Captured]) -> Arg<'_> {
            Args::special(captures).first()
        }
        assert_eq!(first(&[text(" 0x10 "), text("b")]), Arg::Number(16.0));
        assert_eq!(first(&[text("1e2")]), Arg::Number(100.0));
        assert_eq!(first(&[text("fire")]), Arg::Nil);
        assert_eq!(first(&[Captured::Position(3)]), Arg::Number(3.0));
        assert_eq!(first(&[]), Arg::Nil);
    }

    #[test]
    fn args_mod_tag_first_is_a_number_only_for_a_capture_with_a_digit() {
        fn first(captures: &[Captured]) -> Option<Arg<'_>> {
            Args::mod_tag(captures).map(|args| args.first())
        }
        assert_eq!(first(&[text("5")]), Some(Arg::Number(5.0)));
        assert_eq!(first(&[text("5th")]), Some(Arg::Nil));
        assert_eq!(first(&[text("1e")]), Some(Arg::Nil));
        assert_eq!(first(&[text("frenzy")]), Some(Arg::Text(b"frenzy")));
        assert_eq!(first(&[text("")]), Some(Arg::Text(b"")));
        assert_eq!(first(&[Captured::Position(1)]), None);
        assert_eq!(first(&[]), None);
    }

    #[test]
    fn args_pre_flag_first_is_the_first_capture_and_cap_counts_from_one() {
        let captures = [text("7"), Captured::Position(2)];
        let args = Args::pre_flag(&captures);
        assert_eq!(args.first(), Arg::Text(b"7"));
        assert_eq!(
            [args.cap(0), args.cap(1), args.cap(2), args.cap(3)],
            [Arg::Nil, Arg::Text(b"7"), Arg::Number(2.0), Arg::Nil]
        );
    }
}
