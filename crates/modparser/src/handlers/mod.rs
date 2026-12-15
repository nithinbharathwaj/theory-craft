//! The handlers that stand in for the functions of PoB's parser tables, and their binding to
//! the dumped function entries (design note 0007 §7).

// Behaviour reference: Modules/ModParser.lua parseMod, the calls of specialModList, preFlagList
// and modTagList functions (lines 6696-6745) @ 868135ae

mod ailments;
mod ascendancy_a;
mod ascendancy_b;
mod ascendancy_c;
mod bleed_poison_deflection;
mod buffs;
mod combinators;
mod explode_keystones;
mod extra_skill_conversion_crit;
mod fragments;
mod item_skill;
mod masteries;
mod projectiles_defences;
mod remaining;
mod traps_minions;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use tc_core::budget::BudgetExceeded;
use tc_core::calc::pob_math::lua::{Scalar, tonumber};
use tc_core::model::Modifier;
use tc_core::{ParseResult, RequestBudget};
use tc_data::{Entry, Fragment, HandlerRef, ParserTables};

use crate::Error;
use crate::scan::Captured;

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
        let first = match Arg::from(captures.first()) {
            Arg::Text(text) => tonumber(Scalar::String(text)).map_or(Arg::Nil, Arg::Number),
            other => other,
        };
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
    /// The `source_digest` of the PoB source the handler reproduces.
    digest: &'static str,
    handler: Handler,
}

#[derive(Clone, Copy)]
pub(crate) enum Handler {
    Special(&'static dyn SpecialHandler),
    Fragment(&'static dyn FragmentHandler),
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

    /// The function key it binds to, `parser:<list>/<pattern>` with `~` and `/` escaped.
    fn key(&self) -> String {
        let pattern = self.pattern.replace('~', "~0").replace('/', "~1");
        format!("parser:{}/{pattern}", self.list)
    }
}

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
pub(crate) struct Registry {
    by_key: BTreeMap<String, &'static Binding>,
    found: BTreeSet<String>,
    report: BindingReport,
}

/// The function keys of the tables without a current handler.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct BindingReport {
    /// Functions no handler binds to.
    pub(crate) unbound: Vec<Box<str>>,
    /// Functions whose source changed since their handler was written.
    pub(crate) changed: Vec<Box<str>>,
    /// Handlers whose function the tables do not have.
    pub(crate) stale: Vec<String>,
}

impl Registry {
    /// The registry of `groups`.
    ///
    /// # Errors
    ///
    /// [`Error::DuplicateBinding`] when two handlers bind the same function.
    pub(crate) fn new(groups: &'static [&'static [Binding]]) -> Result<Self, Error> {
        let mut by_key = BTreeMap::new();
        for binding in groups.iter().copied().flatten() {
            let key = binding.key();
            if by_key.insert(key.clone(), binding).is_some() {
                return Err(Error::DuplicateBinding { key: key.into() });
            }
        }
        Ok(Self {
            by_key,
            found: BTreeSet::new(),
            report: BindingReport::default(),
        })
    }

    /// The registry of every group.
    pub(crate) fn all() -> Result<Self, Error> {
        Self::new(GROUPS)
    }

    fn handler(&mut self, function: &HandlerRef) -> Option<Handler> {
        let Some(binding) = self.by_key.get(&*function.key) else {
            self.report.unbound.push(function.key.clone());
            return None;
        };
        self.found.insert(function.key.to_string());
        if binding.digest != &*function.source_digest {
            self.report.changed.push(function.key.clone());
            return None;
        }
        Some(binding.handler)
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
                Some(Handler::Fragment(_)) | None => Bound::Unanswered,
            },
            Entry::Unrepresentable { .. } => Bound::Unanswered,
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
                Some(Handler::Special(_)) | None => Bound::Unanswered,
            },
            Entry::Unrepresentable { .. } => Bound::Unanswered,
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

    const DIGEST: &str = "0123456789abcdef";

    /// Built at run time, as the groups' constants are at compile time.
    fn bound() -> &'static [Binding] {
        Box::leak(Box::new([
            Binding::special("^a/b~c$", DIGEST, &nothing),
            Binding::special("^changed$", "fedcba9876543210", &nothing),
            Binding::special("^gone$", DIGEST, &nothing),
            Binding::mod_tag("^a/b~c$", DIGEST, &none),
            Binding::pre_flag("^a/b~c$", DIGEST, &none),
        ]))
    }

    fn entry(key: &str) -> Entry<Box<[Modifier]>> {
        Entry::Function(HandlerRef {
            key: key.into(),
            ..function()
        })
    }

    #[test]
    fn registry_binds_a_function_by_escaped_key_and_digest_and_reports_the_rest() {
        let mut registry = Registry::new(Box::leak(Box::new([bound()]))).unwrap();
        let cx = &mut HandlerCx {
            budget: &mut RequestBudget::default(),
            tables: &ParserTables::default(),
        };
        let args = Args::special(&[]);
        let bound = registry.special(&entry("parser:specialModList/^a~1b~0c$"));
        assert_eq!(format!("{bound:?}"), "Handler");
        let Bound::Handler(special) = bound else {
            panic!("{bound:?}");
        };
        assert_eq!(
            special.apply(&args, cx).unwrap().extra.as_deref(),
            Some("special")
        );
        for list in ["modTagList", "preFlagList"] {
            let tag = Entry::Function(HandlerRef {
                key: format!("parser:{list}/^a~1b~0c$").into(),
                ..function()
            });
            let Bound::Handler(tag) = registry.fragment(&tag) else {
                panic!("{list} function unbound");
            };
            assert_eq!(tag.apply(&args, cx).unwrap(), Some(Fragment::default()));
        }
        let changed = registry.special(&entry("parser:specialModList/^changed$"));
        assert!(matches!(changed, Bound::Unanswered));
        let unbound = registry.special(&entry("parser:specialModList/^new$"));
        assert!(matches!(unbound, Bound::Unanswered));
        let fixed = registry.special(&Entry::Static(Box::default()));
        assert!(matches!(fixed, Bound::Static(ref mods) if mods.is_empty()));
        let reason = tc_data::Unrepresentable::GappedTags;
        let gapped = registry.fragment(&Entry::Unrepresentable { reason });
        assert_eq!(format!("{:?}", (fixed, gapped)), "(Static([]), Unanswered)");
        assert_eq!(
            registry.finish(),
            BindingReport {
                unbound: vec!["parser:specialModList/^new$".into()],
                changed: vec!["parser:specialModList/^changed$".into()],
                stale: vec!["parser:specialModList/^gone$".into()],
            }
        );
    }

    #[test]
    fn registry_two_bindings_of_one_function_fail() {
        const TWICE: &[Binding] = &[Binding::special("^gone$", DIGEST, &nothing)];
        let got = Registry::new(Box::leak(Box::new([bound(), TWICE])));
        let key = "parser:specialModList/^gone$";
        assert!(matches!(got, Err(Error::DuplicateBinding { key: k }) if &*k == key));
    }

    #[test]
    fn registry_groups_bind_distinct_functions() {
        Registry::all().unwrap();
    }

    fn text(text: &str) -> Captured {
        Captured::Text(text.as_bytes().into())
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
