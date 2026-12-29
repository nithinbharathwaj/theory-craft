// Behaviour reference: Modules/ModParser.lua parseMod (lines 6679-6793) @ 868135ae

use std::borrow::Cow;
use std::mem::size_of;

use tc_core::budget::BudgetExceeded;
use tc_core::model::{HiddenTags, KeywordFlags, ModFlags, ModKind, ModName, ModValue, Modifier};
use tc_core::{ParseResult, RequestBudget};
use tc_data::{FlagType, Form, Fragment, NameEntry};

use crate::handlers::{Args, Bound, FragmentHandler, HandlerCx, HandlerError};
use crate::jewel;
use crate::line::LineBuf;
use crate::scan::{Captured, scan, select};
use crate::table::CompiledTable;
use crate::{Error, Rules, forms};

/// The cluster jewel line `parseMod` answers before its scans, matched case-sensitively.
const CLUSTER_PREFIX: &str = "Added Small Passive Skills also grant: ";

/// Which of PoB's two passes `parseMod` makes: where it scans `skillNameList`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Order {
    /// `order == 1`: after the mod name.
    First,
    /// `order == 2`: before the mod name.
    Second,
}

/// What the scans of `parseMod` found, which the form's value logic turns into mods.
#[derive(Debug)]
pub(crate) struct Scanned<'r> {
    pub(crate) form: Form,
    /// The form's captures; for [`Form::Flag`], `flag` stands in for the first.
    pub(crate) form_captures: Vec<Captured>,
    pub(crate) flag: Option<&'r FlagType>,
    pub(crate) pre_flag: Option<Cow<'r, Fragment>>,
    pub(crate) skill: Option<&'r Fragment>,
    pub(crate) mod_tag: Option<Cow<'r, Fragment>>,
    pub(crate) mod_tag2: Option<Cow<'r, Fragment>>,
    /// The `modNameList` entry, or for [`Form::Pen`], [`Form::BaseCost`] and
    /// [`Form::TotalCost`] the entry of their own table.
    pub(crate) name: Option<&'r NameEntry>,
    pub(crate) mod_flag: Option<&'r Fragment>,
    /// The line left over, the appended space included.
    pub(crate) line: LineBuf,
}

/// Why `parseMod` ends before the forms.
#[derive(Debug)]
pub(crate) enum Stop {
    /// PoB returns this answer.
    Early(ParseResult),
    /// PoB's answer needs what is not implemented, or PoB raises.
    Unanswered,
    /// The request ends.
    Failed(Error),
}

impl From<Error> for Stop {
    fn from(error: Error) -> Self {
        Self::Failed(error)
    }
}

impl From<tc_core::Error> for Stop {
    fn from(error: tc_core::Error) -> Self {
        Self::Failed(error.into())
    }
}

impl From<HandlerError> for Stop {
    fn from(error: HandlerError) -> Self {
        match error {
            HandlerError::Request(error) => Self::Failed(error),
            HandlerError::Lua | HandlerError::Unrepresentable => Self::Unanswered,
        }
    }
}

impl From<BudgetExceeded> for Stop {
    fn from(exceeded: BudgetExceeded) -> Self {
        Self::Failed(Error::Budget(exceeded))
    }
}

/// PoB's `parseMod(line, order)`: its answer, or `None` where the answer needs a function,
/// form or value not implemented.
///
/// # Errors
///
/// [`Error::Budget`] when the budget runs out.
pub(crate) fn parse_mod(
    rules: &Rules,
    text: &str,
    order: Order,
    budget: &mut RequestBudget,
) -> Result<Option<ParseResult>, Error> {
    let answer = scan_line(rules, text, order, budget)
        .and_then(|mut scanned| forms::apply(rules, &mut scanned, budget));
    match answer {
        Ok(answer) | Err(Stop::Early(answer)) => Ok(Some(answer)),
        Err(Stop::Unanswered) => Ok(None),
        Err(Stop::Failed(error)) => Err(error),
    }
}

fn scan_line<'r>(
    rules: &'r Rules,
    text: &str,
    order: Order,
    budget: &mut RequestBudget,
) -> Result<Scanned<'r>, Stop> {
    let mut line = LineBuf::new(text, budget)?;
    whole_line(rules, text, &line, budget)?;
    line.push_space();
    let pre_flag = match scan(&rules.pre_flags, &mut line, budget)? {
        Some(hit) => fragment(rules, hit.value, &Args::pre_flag(&hit.captures), budget)?,
        None => None,
    };
    let mut skill = scan(&rules.pre_skill_names, &mut line, budget)?.map(|hit| hit.value);
    let Some(form) = scan(&rules.forms, &mut line, budget)? else {
        return Err(early(None, &line, budget));
    };
    let mod_tag = mod_tag(rules, &mut line, budget)?;
    let mod_tag2 = match &mod_tag {
        Some(_) => self::mod_tag(rules, &mut line, budget)?,
        None => None,
    };
    if order == Order::Second && skill.is_none() {
        skill = scan(&rules.skill_names, &mut line, budget)?.map(|hit| hit.value);
    }
    let (name, flag) = mod_name(rules, *form.value, &mut line, budget)?;
    if order == Order::First && skill.is_none() {
        skill = scan(&rules.skill_names, &mut line, budget)?.map(|hit| hit.value);
    }
    let mod_flag = scan(&rules.mod_flags, &mut line, budget)?.map(|hit| hit.value);
    Ok(Scanned {
        form: *form.value,
        form_captures: form.captures,
        flag,
        pre_flag,
        skill,
        mod_tag,
        mod_tag2,
        name,
        mod_flag,
        line,
    })
}

/// The answers `parseMod` gives for a whole line, before it appends a space: radius jewel
/// functions, unsupported lines, special mods and the cluster jewel line.
fn whole_line(
    rules: &Rules,
    text: &str,
    line: &LineBuf,
    budget: &mut RequestBudget,
) -> Result<(), Stop> {
    let lowered = line.lowered();
    if let Some(jewel) = jewel::answer(&rules.jewel_funcs, lowered, budget)? {
        return Err(Stop::Early(ParseResult {
            mods: Some(vec![jewel]),
            extra: None,
        }));
    }
    if rules.unsupported.contains(lowered) {
        return Err(early(Some(Vec::new()), line, budget));
    }
    if let Some(special) = select(&rules.specials, line, budget)?
        && special.span == (0..lowered.len())
    {
        return Err(match special.value {
            Bound::Static(mods) => Stop::Early(ParseResult {
                mods: Some(copy_mods(mods, budget)?),
                extra: None,
            }),
            Bound::Handler(handler) => {
                let args = Args::special(&special.captures);
                let mut cx = HandlerCx {
                    budget,
                    tables: &rules.tables,
                    gems: &rules.gems,
                };
                Stop::Early(handler.apply(&args, &mut cx)?)
            }
            Bound::Unanswered => Stop::Unanswered,
        });
    }
    if let Some(node) = text.strip_prefix(CLUSTER_PREFIX)
        && !node.is_empty()
    {
        let cluster = Modifier {
            name: ModName::from_pob("AddToClusterJewelNode"),
            kind: ModKind::List,
            value: ModValue::Str(node.into()),
            flags: ModFlags::empty(),
            keyword_flags: KeywordFlags::empty(),
            source: None,
            tags: Box::default(),
            hidden_tags: HiddenTags::default(),
            source_slot: None,
            parsed_line: None,
        };
        budget.reserve_bytes(mod_bytes(&cluster))?;
        return Err(Stop::Early(ParseResult {
            mods: Some(vec![cluster]),
            extra: None,
        }));
    }
    Ok(())
}

/// Scans `modTagList`; a function entry is called with its captures, unless PoB's
/// `tagCap[1]:match` raises first.
fn mod_tag<'r>(
    rules: &'r Rules,
    line: &mut LineBuf,
    budget: &mut RequestBudget,
) -> Result<Option<Cow<'r, Fragment>>, Stop> {
    let Some(hit) = scan(&rules.mod_tags, line, budget)? else {
        return Ok(None);
    };
    let args = Args::mod_tag(&hit.captures).ok_or(Stop::Unanswered);
    match hit.value {
        Bound::Static(fragment) => Ok(Some(Cow::Borrowed(fragment))),
        bound => self::fragment(rules, bound, &args?, budget),
    }
}

/// The fragment of a `preFlagList` or `modTagList` entry: its value, or its handler's result
/// (`None` for `nil`).
fn fragment<'r>(
    rules: &'r Rules,
    bound: &'r Bound<Fragment, dyn FragmentHandler>,
    args: &Args<'_>,
    budget: &mut RequestBudget,
) -> Result<Option<Cow<'r, Fragment>>, Stop> {
    match bound {
        Bound::Static(fragment) => Ok(Some(Cow::Borrowed(fragment))),
        Bound::Handler(handler) => {
            let mut cx = HandlerCx {
                budget,
                tables: &rules.tables,
                gems: &rules.gems,
            };
            Ok(handler.apply(args, &mut cx)?.map(Cow::Owned))
        }
        Bound::Unanswered => Err(Stop::Unanswered),
    }
}

/// Scans the mod name the way `form` reads it; returns it, and for [`Form::Flag`] the flag.
fn mod_name<'r>(
    rules: &'r Rules,
    form: Form,
    line: &mut LineBuf,
    budget: &mut RequestBudget,
) -> Result<(Option<&'r NameEntry>, Option<&'r FlagType>), Stop> {
    let own_table = match form {
        Form::Pen => &rules.penetrations,
        Form::BaseCost => &rules.base_costs,
        Form::TotalCost => &rules.costs,
        Form::Flag => {
            let Some(flag) = scan(&rules.flag_types, line, budget)? else {
                return Err(early(None, line, budget));
            };
            let name = scan(&rules.mod_names, line, budget)?.map(|hit| hit.value);
            return Ok((name, Some(flag.value)));
        }
        _ => {
            let name = scan(&rules.mod_names, line, budget)?.map(|hit| hit.value);
            return Ok((name, None));
        }
    };
    own_name(rules, own_table, line, budget).map(|name| (Some(name), None))
}

/// The name of a form with its own name table: a miss is `{}` and the line; a hit also cuts the
/// `modNameList` match, whose value PoB discards.
fn own_name<'r>(
    rules: &Rules,
    table: &'r CompiledTable<NameEntry>,
    line: &mut LineBuf,
    budget: &mut RequestBudget,
) -> Result<&'r NameEntry, Stop> {
    let Some(name) = scan(table, line, budget)? else {
        return Err(early(Some(Vec::new()), line, budget));
    };
    scan(&rules.mod_names, line, budget)?;
    Ok(name.value)
}

/// An early return of `parseMod`: `mods` and the raw line as `extra`, whitespace included.
pub(crate) fn early(
    mods: Option<Vec<Modifier>>,
    line: &LineBuf,
    budget: &mut RequestBudget,
) -> Stop {
    let Ok(extra) = str::from_utf8(line.original()) else {
        return Stop::Unanswered;
    };
    match budget.reserve_bytes(extra.len()) {
        Ok(()) => Stop::Early(ParseResult {
            mods,
            extra: Some(extra.into()),
        }),
        Err(exceeded) => exceeded.into(),
    }
}

/// A copy of `mods`, reserved before it is made.
fn copy_mods(mods: &[Modifier], budget: &mut RequestBudget) -> Result<Vec<Modifier>, Stop> {
    let bytes = (mods.iter()).fold(0, |bytes: usize, modifier| {
        bytes.saturating_add(mod_bytes(modifier))
    });
    budget.reserve_bytes(bytes)?;
    Ok(mods.to_vec())
}

/// What a mod takes in a list: its inline size and its heap.
pub(crate) fn mod_bytes(modifier: &Modifier) -> usize {
    size_of::<Modifier>().saturating_add(modifier.heap_bytes())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use tc_core::budget::{BudgetLimits, Counter};
    use tc_luapat::Search;

    use super::*;
    use crate::handlers::{Arg, HandlerError};
    use crate::jewel::Jewel;
    use crate::testing::{answer, fragment, list_mod, name, parse, rules, table};

    fn scanned<'r>(rules: &'r Rules, text: &str, order: Order) -> Scanned<'r> {
        scan_line(rules, text, order, &mut RequestBudget::default()).unwrap()
    }

    #[test]
    fn parse_mod_radius_jewel_match_with_a_capture_or_exact_key_is_its_jewel_func_alone() {
        let mut rules = rules();
        let jewels = vec![
            ("^(%a+) ring", Jewel::new("Other", "s:1", Some("s:2"))),
            ("jewel", Jewel::new("Other", "s:3", None)),
            ("5% more", Jewel::new("Self", "s:4", None)),
        ];
        rules.jewel_funcs = table(jewels, Search::Pattern);
        for (line, site) in [("Cobalt Ring", "s:2"), ("5% More", "s:4")] {
            let got = parse(&rules, line).unwrap();
            let [jewel] = got.mods.as_deref().unwrap() else {
                panic!("{line}: not one mod");
            };
            assert!(matches!(&jewel.value, ModValue::JewelFunc(value) if &*value.site == site));
            assert_eq!(got.extra, None);
        }
        assert_eq!(parse(&rules, "A Jewel"), answer(None, Some("A Jewel ")));
    }

    #[test]
    fn parse_mod_unsupported_line_is_an_empty_list_and_the_unspaced_line() {
        let mut rules = rules();
        rules.unsupported = BTreeSet::from([Box::from(&b"mirrored"[..])]);
        assert_eq!(
            parse(&rules, "Mirrored"),
            answer(Some(vec![]), Some("Mirrored"))
        );
    }

    #[test]
    fn parse_mod_special_covering_the_whole_line_answers_by_its_entry() {
        let life = list_mod("Life", ModKind::Base, ModValue::Number(10.0));
        let mut rules = rules();
        rules.specials = table(
            vec![
                ("^(%d+) life$", Bound::Static(Box::from([life.clone()]))),
                ("^call (%d+) (%a+)$", Bound::Handler(&called)),
                ("^tornado$", Bound::Unanswered),
                ("mana", Bound::Static(Box::default())),
            ],
            Search::Pattern,
        );
        assert_eq!(parse(&rules, "10 Life"), answer(Some(vec![life]), None));
        let call = list_mod("Call", ModKind::Base, ModValue::Number(3.0));
        assert_eq!(
            parse(&rules, "Call 3 ok"),
            answer(Some(vec![call]), Some("ok"))
        );
        assert_eq!(parse(&rules, "Call 3 lua"), None);
        assert_eq!(parse(&rules, "Tornado"), None);
        assert_eq!(parse(&rules, "10 Mana"), answer(None, Some("10 Mana ")));
    }

    /// `function(num, _, word) return { mod("Call", "BASE", num) }, word end`, raising on
    /// "lua".
    fn called(args: &Args<'_>, cx: &mut HandlerCx<'_>) -> Result<ParseResult, HandlerError> {
        let (Arg::Number(num), Arg::Text(word)) = (args.first(), args.cap(2)) else {
            return Err(HandlerError::Unrepresentable);
        };
        cx.budget.reserve_bytes(1)?;
        if word == b"lua" {
            return Err(HandlerError::Lua);
        }
        Ok(ParseResult {
            mods: Some(vec![list_mod("Call", ModKind::Base, ModValue::Number(num))]),
            extra: Some(String::from_utf8_lossy(word).into()),
        })
    }

    #[test]
    fn parse_mod_cluster_jewel_line_is_a_list_mod_of_the_rest_matched_by_case() {
        let rules = rules();
        let node = "1% increased Damage";
        let value = ModValue::Str(node.into());
        let cluster = list_mod("AddToClusterJewelNode", ModKind::List, value);
        let line = format!("{CLUSTER_PREFIX}{node}");
        assert_eq!(parse(&rules, &line), answer(Some(vec![cluster]), None));
        let lowered = line.to_lowercase();
        assert_eq!(
            parse(&rules, &lowered),
            answer(None, Some(&format!("{lowered} ")))
        );
        let bare = format!("{CLUSTER_PREFIX} ");
        assert_eq!(parse(&rules, CLUSTER_PREFIX), answer(None, Some(&bare)));
    }

    #[test]
    fn parse_mod_chosen_pre_flag_or_tag_function_without_handler_is_unanswered() {
        let mut rules = rules();
        rules.pre_flags = table(vec![("^hits ", Bound::Unanswered)], Search::Pattern);
        rules.mod_tags = table(vec![(" per (%d+)", Bound::Unanswered)], Search::Pattern);
        assert_eq!(parse(&rules, "Hits deal"), None);
        let tagged = scan_line(
            &rules,
            "1% increased Damage per 2",
            Order::First,
            &mut RequestBudget::default(),
        );
        assert!(matches!(tagged, Err(Stop::Unanswered)));
    }

    const FLAGGED: &dyn FragmentHandler = &flagged;

    /// A fragment whose flags are its first argument, or `nil` for "none".
    fn flagged(args: &Args<'_>, _: &mut HandlerCx<'_>) -> Result<Option<Fragment>, HandlerError> {
        match args.first() {
            Arg::Number(flags) => Ok(Some(fragment(flags.to_bits() >> 52))),
            Arg::Text(b"none") => Ok(None),
            Arg::Text(text) => Ok(Some(fragment(u64::try_from(text.len()).unwrap()))),
            Arg::Nil => Ok(Some(fragment(64))),
        }
    }

    #[test]
    fn scan_line_calls_tag_functions_with_pob_first_arguments() {
        let mut rules = rules();
        rules.pre_flags = table(vec![("^(%d+) ", Bound::Handler(FLAGGED))], Search::Pattern);
        let tags = vec![(" by (%w+)", Bound::Handler(FLAGGED))];
        rules.mod_tags = table(tags, Search::Pattern);
        let got = scanned(&rules, "8 1% increased Damage by 0x10 by abc", Order::First);
        assert_eq!(got.pre_flag.as_deref(), Some(&fragment(1)));
        let hex = 16.0_f64.to_bits() >> 52;
        assert_eq!(
            (got.mod_tag.as_deref(), got.mod_tag2.as_deref()),
            (Some(&fragment(hex)), Some(&fragment(3)))
        );
        let nil = scanned(&rules, "1% increased Damage by none by abc", Order::First);
        assert_eq!((nil.mod_tag, nil.mod_tag2), (None, None));
    }

    #[test]
    fn scan_line_tag_function_on_a_position_capture_is_unanswered() {
        let mut rules = rules();
        let tags = vec![(" by ()x", Bound::Handler(FLAGGED))];
        rules.mod_tags = table(tags, Search::Pattern);
        let line = "1% increased Damage by x";
        let got = scan_line(&rules, line, Order::First, &mut RequestBudget::default());
        assert!(matches!(got, Err(Stop::Unanswered)));
    }

    #[test]
    fn parse_mod_extra_cut_inside_a_character_is_unanswered() {
        let mut rules = rules();
        rules.pre_flags = table(vec![("^.", Bound::Static(fragment(0)))], Search::Pattern);
        assert_eq!(parse(&rules, "Éx"), None);
        assert_eq!(parse(&rules, "Ex"), answer(None, Some("x ")));
    }

    #[test]
    fn parse_mod_over_the_budget_fails() {
        let limits = BudgetLimits::default().with(Counter::Iterations, 3);
        let got = parse_mod(
            &rules(),
            "Damage",
            Order::First,
            &mut RequestBudget::new(limits),
        );
        assert!(matches!(got, Err(Error::Budget(e)) if e.counter == Counter::Iterations));
    }

    #[test]
    fn parse_mod_reserves_the_answer_it_copies_and_fails_one_byte_short() {
        let life = list_mod("Life", ModKind::Base, ModValue::Number(10.0));
        let mut rules = rules();
        let special = Bound::Static(Box::from([life.clone()]));
        rules.specials = table(vec![("^life$", special)], Search::Pattern);
        let cluster_line = format!("{CLUSTER_PREFIX}x");
        let node = ModValue::Str("x".into());
        let cluster = list_mod("AddToClusterJewelNode", ModKind::List, node);
        let cases = [
            ("Mana", "Mana ".len()),
            ("Life", mod_bytes(&life)),
            (&cluster_line, mod_bytes(&cluster)),
        ];
        for (text, answer_bytes) in cases {
            let budget = &mut RequestBudget::default();
            let answered = parse_mod(&rules, text, Order::First, budget).unwrap();
            assert!(answered.is_some(), "{text}");
            let used = budget.used(Counter::Memory);
            let want = u64::try_from(2 * (text.len() + 1) + answer_bytes).unwrap();
            assert_eq!(used, want, "{text}");
            let limits = BudgetLimits::default().with(Counter::Memory, used - 1);
            let got = parse_mod(&rules, text, Order::First, &mut RequestBudget::new(limits));
            let short = matches!(got, Err(Error::Budget(e)) if e.counter == Counter::Memory);
            assert!(short, "{text}: {got:?}");
        }
    }

    #[test]
    fn scan_line_cuts_each_phrase_in_pob_order_and_keeps_its_value() {
        let mut rules = rules();
        rules.pre_flags = table(
            vec![("^hits ", Bound::Static(fragment(2)))],
            Search::Pattern,
        );
        let tags = vec![
            (" on full life", Bound::Static(fragment(4))),
            (" while moving", Bound::Static(fragment(8))),
        ];
        rules.mod_tags = table(tags, Search::Pattern);
        rules.mod_flags = table(vec![("with axes", fragment(16))], Search::Plain);
        let text = "Hits 10% increased Fire Damage with Axes while moving on Full Life";
        let got = scanned(&rules, text, Order::First);
        assert_eq!(got.form, Form::Inc);
        assert_eq!(got.form_captures, [Captured::Text(b"10"[..].into())]);
        assert_eq!(got.pre_flag.as_deref(), Some(&fragment(2)));
        assert_eq!(
            (got.mod_tag.as_deref(), got.mod_tag2.as_deref()),
            (Some(&fragment(8)), Some(&fragment(4)))
        );
        assert_eq!((got.name, got.skill), (Some(&name("FireDamage")), None));
        assert_eq!(got.mod_flag, Some(&fragment(16)));
        assert_eq!(got.line.original(), b"   ");
    }

    #[test]
    fn scan_line_second_order_scans_skill_names_before_the_mod_name() {
        let mut rules = rules();
        let text = "10% increased Fire Damage";
        let first = scanned(&rules, text, Order::First);
        assert_eq!((first.skill, first.name), (None, Some(&name("FireDamage"))));
        let second = scanned(&rules, text, Order::Second);
        assert_eq!(
            (second.skill, second.name),
            (Some(&fragment(1)), Some(&name("Damage")))
        );
        rules.pre_skill_names = table(vec![("^arc: ", fragment(32))], Search::Pattern);
        let pre = scanned(&rules, &format!("Arc: {text}"), Order::Second);
        assert_eq!(
            (pre.skill, pre.name),
            (Some(&fragment(32)), Some(&name("FireDamage")))
        );
    }

    #[test]
    fn scan_line_cost_forms_read_their_own_table_then_cut_the_mod_name() {
        for form in [Form::Pen, Form::BaseCost, Form::TotalCost] {
            let mut rules = rules();
            rules.forms = table(vec![("^cost ", form)], Search::Pattern);
            let own = table(vec![("mana", name("ManaCost"))], Search::Plain);
            match form {
                Form::Pen => rules.penetrations = own,
                Form::BaseCost => rules.base_costs = own,
                _ => rules.costs = own,
            }
            let got = scanned(&rules, "Cost Mana Damage", Order::First);
            assert_eq!(got.name, Some(&name("ManaCost")), "{form}");
            assert_eq!(got.line.original(), b"  ", "{form}");
            let miss = parse(&rules, "Cost Life");
            assert_eq!(miss, answer(Some(vec![]), Some("Life ")), "{form}");
        }
    }

    #[test]
    fn scan_line_flag_form_needs_a_flag_type_before_the_mod_name() {
        let mut rules = rules();
        let onslaught = FlagType::Name(ModName::from_pob("Condition:Onslaught"));
        rules.flag_types = table(vec![("onslaught", onslaught.clone())], Search::Pattern);
        let got = scanned(&rules, "You have Onslaught Damage", Order::First);
        assert_eq!(
            (got.flag, got.name),
            (Some(&onslaught), Some(&name("Damage")))
        );
        let miss = parse(&rules, "You have Fire Damage");
        assert_eq!(miss, answer(None, Some("Fire Damage ")));
    }
}
