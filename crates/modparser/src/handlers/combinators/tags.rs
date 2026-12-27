//! `modTagList` functions that return a tag table literal: `{ tag = { … } }` or
//! `{ tagList = { { … }, … } }`, its fields read from the arguments.

// Behaviour reference: Modules/ModParser.lua firstToUpper (line 13) and the modTagList functions
// of that form @ 868135ae

use std::collections::BTreeMap;

use tc_core::canon::{CanonKey, CanonValue};
use tc_core::model::Tag;
use tc_data::{Fragment, ParserTables, TagSpec};

use super::super::{Arg, Args, FragmentHandler, HandlerCx, HandlerError};
use crate::tag::lua_tag;

/// A parameter of the function: its first, or the `n`-th capture.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Source {
    First,
    Cap(usize),
}

impl Source {
    pub(super) fn arg<'a>(self, args: &Args<'a>) -> Arg<'a> {
        match self {
            Self::First => args.first(),
            Self::Cap(n) => args.cap(n),
        }
    }
}

/// The value of one field of a tag table.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Field {
    /// A string literal.
    Str(&'static str),
    /// A list of string literals.
    Strs(&'static [&'static str]),
    /// A number literal.
    Num(f64),
    /// A boolean literal.
    Bool(bool),
    /// The parameter as it is; `nil` leaves the field out.
    Arg(Source),
    /// `x * k`, coercing a string as Lua's arithmetic does.
    Times(Source, f64),
    /// `tonumber(x)`; `nil` leaves the field out.
    ToNumber(Source),
    /// `prefix .. firstToUpper(x) .. suffix`.
    Upper(&'static str, Source, &'static str),
    /// `SkillType.name`; a name the table lacks leaves the field out.
    SkillType(&'static str),
    /// `SkillType[firstToUpper(x)]`; a name the table lacks leaves the field out.
    SkillTypeUpper(Source),
    /// `k / x`, coercing a string as Lua's arithmetic does.
    Over(f64, Source),
    /// `x / k`, coercing a string as Lua's arithmetic does.
    Div(Source, f64),
    /// `k / x * y`, coercing strings as Lua's arithmetic does.
    OverTimes(f64, Source, Source),
    /// `x / y`, coercing strings as Lua's arithmetic does.
    Quotient(Source, Source),
    /// The list `{ a, b, … }` of fields; the model cannot hold a `nil` element.
    List(&'static [Field]),
    /// `a .. b .. …` of string fields; the model does not format a number as Lua does.
    Concat(&'static [Field]),
    /// `x:gsub("^%l", string.upper):gsub(" %l", string.upper):gsub(" ", "")`.
    Camel(Source),
    /// `combineToUpper(x)`: each run of non-space characters, `firstToUpper`ed, joined.
    Combine(Source),
    /// `string.gsub(" " .. x, "%W%l", string.upper):sub(2)`.
    Title(Source),
    /// `gemIdLookup[x]`; a name the table lacks leaves the field out.
    GemId(Source),
    /// The table `{ key = field, … }`; a `nil` field is left out.
    Table(TagTable),
}

impl Field {
    /// The field's value, `None` for `nil`; `tables` holds the globals it reads.
    pub(super) fn value(
        self,
        args: &Args<'_>,
        tables: &ParserTables,
    ) -> Result<Option<CanonValue>, HandlerError> {
        Ok(Some(match self {
            Self::Str(text) => CanonValue::Str(text.into()),
            Self::Strs(texts) => CanonValue::Array(
                texts
                    .iter()
                    .map(|&text| CanonValue::Str(text.into()))
                    .collect(),
            ),
            Self::Num(number) => CanonValue::Number(number),
            Self::Bool(value) => CanonValue::Bool(value),
            Self::Arg(source) => match source.arg(args) {
                Arg::Nil => return Ok(None),
                Arg::Number(number) => CanonValue::Number(number),
                Arg::Text(text) => CanonValue::Str(utf8(text)?.into()),
            },
            Self::Times(source, factor) => {
                CanonValue::Number(arithmetic(source.arg(args))? * factor)
            }
            Self::ToNumber(source) => match source.arg(args).to_number() {
                Some(number) => CanonValue::Number(number),
                None => return Ok(None),
            },
            Self::Upper(prefix, source, suffix) => {
                let Arg::Text(text) = source.arg(args) else {
                    return Err(HandlerError::Lua);
                };
                let mut text = utf8(text)?.to_owned();
                if let Some(first) = text.get_mut(..1) {
                    first.make_ascii_uppercase();
                }
                CanonValue::Str(format!("{prefix}{text}{suffix}"))
            }
            Self::SkillType(name) => return skill_type(name, tables),
            Self::SkillTypeUpper(source) => {
                let Some(CanonValue::Str(name)) =
                    Self::Upper("", source, "").value(args, tables)?
                else {
                    return Err(HandlerError::Lua);
                };
                return skill_type(&name, tables);
            }
            Self::Over(dividend, source) => finite(dividend / arithmetic(source.arg(args))?)?,
            Self::Div(source, divisor) => finite(arithmetic(source.arg(args))? / divisor)?,
            Self::OverTimes(dividend, divisor, factor) => {
                finite(dividend / arithmetic(divisor.arg(args))? * arithmetic(factor.arg(args))?)?
            }
            Self::Quotient(dividend, divisor) => {
                finite(arithmetic(dividend.arg(args))? / arithmetic(divisor.arg(args))?)?
            }
            Self::Concat(fields) => CanonValue::Str(concat(fields, args, tables)?),
            Self::Camel(source) => CanonValue::Str(camel(text(source.arg(args))?)),
            Self::Combine(source) => CanonValue::Str(combine(text(source.arg(args))?)),
            Self::Title(source) => CanonValue::Str(title(text(source.arg(args))?)),
            Self::List(fields) => CanonValue::Array(
                (fields.iter())
                    .map(|field| {
                        field
                            .value(args, tables)?
                            .ok_or(HandlerError::Unrepresentable)
                    })
                    .collect::<Result<_, _>>()?,
            ),
            Self::GemId(source) => return Ok(gem_id(source.arg(args), tables)),
            Self::Table(fields) => table_of(fields, args, tables)?,
        }))
    }
}

/// `gemIdLookup[x]`: `None` for `nil`.
fn gem_id(name: Arg<'_>, tables: &ParserTables) -> Option<CanonValue> {
    let Arg::Text(name) = name else {
        return None;
    };
    let id = tables.gem_id_lookup.get(utf8(name).ok()?)?;
    Some(CanonValue::Str(id.to_string()))
}

/// `{ key = field, … }`, its `nil` fields left out.
fn table_of(
    fields: TagTable,
    args: &Args<'_>,
    tables: &ParserTables,
) -> Result<CanonValue, HandlerError> {
    let mut table = BTreeMap::new();
    for &(key, field) in fields {
        if let Some(value) = field.value(args, tables)? {
            table.insert(CanonKey::Str(key.into()), value);
        }
    }
    Ok(if table.is_empty() {
        CanonValue::Empty
    } else {
        CanonValue::Object(table)
    })
}

/// `x` as an operand of Lua's arithmetic: a string coerces to its number; `nil` or any other
/// string raises.
fn arithmetic(arg: Arg<'_>) -> Result<f64, HandlerError> {
    arg.to_number().ok_or(HandlerError::Lua)
}

/// A computed number; the model holds no infinity or NaN.
fn finite(number: f64) -> Result<CanonValue, HandlerError> {
    if number.is_finite() {
        Ok(CanonValue::Number(number))
    } else {
        Err(HandlerError::Unrepresentable)
    }
}

/// `SkillType[name]`: `None` for `nil`. Indexing the global raises when the dump lacks it.
pub(super) fn skill_type(
    name: &str,
    tables: &ParserTables,
) -> Result<Option<CanonValue>, HandlerError> {
    let skill_types = tables.enums.get("SkillType").ok_or(HandlerError::Lua)?;
    let Some(&value) = skill_types.get(name) else {
        return Ok(None);
    };
    let value = u32::try_from(value).map_err(|_| HandlerError::Unrepresentable)?;
    Ok(Some(CanonValue::Number(f64::from(value))))
}

/// The string a string method is called on: a number or `nil` raises.
fn text<'a>(arg: Arg<'a>) -> Result<&'a str, HandlerError> {
    match arg {
        Arg::Text(text) => utf8(text),
        Arg::Number(_) | Arg::Nil => Err(HandlerError::Lua),
    }
}

/// `a .. b .. …`: `nil`, a boolean or a table raises.
fn concat(
    fields: &[Field],
    args: &Args<'_>,
    tables: &ParserTables,
) -> Result<String, HandlerError> {
    let mut joined = String::new();
    for field in fields {
        match field.value(args, tables)? {
            Some(CanonValue::Str(part)) => joined.push_str(&part),
            Some(CanonValue::Number(_)) => return Err(HandlerError::Unrepresentable),
            _ => return Err(HandlerError::Lua),
        }
    }
    Ok(joined)
}

/// The first letter and every lowercase letter after a space upper-cased, then the spaces
/// removed. Lua's `%l` is ASCII here.
fn camel(text: &str) -> String {
    let mut after_space = true;
    let mut camel = String::with_capacity(text.len());
    for letter in text.chars() {
        if letter == ' ' {
            after_space = true;
            continue;
        }
        camel.push(if after_space {
            letter.to_ascii_uppercase()
        } else {
            letter
        });
        after_space = false;
    }
    camel
}

/// Every lowercase letter at the start or after a character that is not a letter or digit
/// upper-cased. Lua's `%W` and `%l` are ASCII here.
fn title(text: &str) -> String {
    let mut after_word = false;
    (text.chars())
        .map(|letter| {
            let upper = if after_word {
                letter
            } else {
                letter.to_ascii_uppercase()
            };
            after_word = letter.is_ascii_alphanumeric();
            upper
        })
        .collect()
}

/// `combineToUpper(text)`: Lua's `%S+` runs, split on its six ASCII space characters.
fn combine(text: &str) -> String {
    (text.split([' ', '\t', '\n', '\x0b', '\x0c', '\r']))
        .map(|word| {
            let mut word = word.to_owned();
            if let Some(first) = word.get_mut(..1) {
                first.make_ascii_uppercase();
            }
            word
        })
        .collect()
}

fn utf8(text: &[u8]) -> Result<&str, HandlerError> {
    str::from_utf8(text).map_err(|_| HandlerError::Unrepresentable)
}

/// The fields of one tag table, in source order.
pub(crate) type TagTable = &'static [(&'static str, Field)];

pub(super) fn tag(
    table: TagTable,
    args: &Args<'_>,
    tables: &ParserTables,
) -> Result<Tag, HandlerError> {
    let mut fields = Vec::with_capacity(table.len());
    for &(key, field) in table {
        if let Some(value) = field.value(args, tables)? {
            fields.push((key, value));
        }
    }
    lua_tag(fields).ok_or(HandlerError::Unrepresentable)
}

/// The fragment a tag function returns.
#[derive(Debug)]
pub(crate) enum Tags {
    /// `{ tag = { … } }`.
    One(TagTable),
    /// `{ tagList = { { … }, … } }`.
    List(&'static [TagTable]),
}

impl FragmentHandler for Tags {
    fn apply(
        &self,
        args: &Args<'_>,
        cx: &mut HandlerCx<'_>,
    ) -> Result<Option<Fragment>, HandlerError> {
        let tags = match self {
            Self::One(table) => TagSpec::One(tag(table, args, cx.tables)?),
            Self::List(tables) => TagSpec::List(
                (tables.iter())
                    .map(|table| tag(table, args, cx.tables))
                    .collect::<Result<_, _>>()?,
            ),
        };
        Ok(Some(Fragment {
            tags,
            ..Fragment::default()
        }))
    }
}

/// A tag function's fragment that applies to enemies: `{ tag = …, applyToEnemy = true }`, with
/// `modSuffix = suffix` when `mod_suffix` is set.
#[derive(Debug)]
pub(crate) struct OnEnemy {
    pub(crate) tags: Tags,
    pub(crate) mod_suffix: Option<&'static str>,
}

impl FragmentHandler for OnEnemy {
    fn apply(
        &self,
        args: &Args<'_>,
        cx: &mut HandlerCx<'_>,
    ) -> Result<Option<Fragment>, HandlerError> {
        let Some(mut fragment) = self.tags.apply(args, cx)? else {
            return Ok(None);
        };
        fragment.misc.apply_to_enemy = Some(true);
        fragment.misc.mod_suffix = self.mod_suffix.map(Box::from);
        Ok(Some(fragment))
    }
}

#[cfg(test)]
mod tests {
    use tc_core::RequestBudget;
    use tc_data::ParserTables;

    use super::Field::{
        Arg as Param, Bool, Camel, Combine, Concat, Div, List, Num, Over, OverTimes, Quotient,
        SkillType, SkillTypeUpper, Str, Strs, Times, Title, ToNumber, Upper,
    };
    use super::Source::{Cap, First};
    use super::*;
    use crate::handlers::GemData;
    use crate::scan::Captured;

    fn args(first: Arg<'static>, captures: &'static [Captured]) -> Args<'static> {
        Args { first, captures }
    }

    fn value(field: Field, first: Arg<'static>) -> Result<Option<CanonValue>, HandlerError> {
        field.value(&args(first, &[]), &ParserTables::default())
    }

    fn text(text: &str) -> Option<CanonValue> {
        Some(CanonValue::Str(text.into()))
    }

    #[test]
    fn field_reads_its_parameter_as_lua_does() {
        let five = Arg::Number(5.0);
        let hex = Arg::Text(b"0x10");
        let word = Arg::Text(b"frenzy");
        assert_eq!(
            value(Param(First), five).unwrap(),
            Some(CanonValue::Number(5.0))
        );
        assert_eq!(value(Param(First), word).unwrap(), text("frenzy"));
        assert_eq!(value(Param(First), Arg::Nil).unwrap(), None);
        assert_eq!(
            value(Times(First, 10.0), hex).unwrap(),
            Some(CanonValue::Number(160.0))
        );
        assert!(matches!(
            value(Times(First, 10.0), word),
            Err(HandlerError::Lua)
        ));
        assert!(matches!(
            value(Times(First, 10.0), Arg::Nil),
            Err(HandlerError::Lua)
        ));
        assert_eq!(
            value(ToNumber(First), hex).unwrap(),
            Some(CanonValue::Number(16.0))
        );
        assert_eq!(value(ToNumber(First), word).unwrap(), None);
        assert_eq!(value(ToNumber(First), Arg::Nil).unwrap(), None);
        let list = value(Strs(&["a", "b"]), Arg::Nil).unwrap();
        assert_eq!(
            list,
            Some(CanonValue::Array(vec![
                text("a").unwrap(),
                text("b").unwrap()
            ]))
        );
        assert_eq!(
            value(Num(1.0), Arg::Nil).unwrap(),
            Some(CanonValue::Number(1.0))
        );
        assert_eq!(
            value(Bool(true), Arg::Nil).unwrap(),
            Some(CanonValue::Bool(true))
        );
    }

    #[test]
    fn over_divides_its_literal_by_the_parameter_as_lua_does() {
        let over = |first| value(Over(1000.0, First), first);
        assert_eq!(
            over(Arg::Number(8.0)).unwrap(),
            Some(CanonValue::Number(125.0))
        );
        assert_eq!(
            over(Arg::Text(b" 0x10 ")).unwrap(),
            Some(CanonValue::Number(62.5))
        );
        assert!(matches!(over(Arg::Text(b"kills")), Err(HandlerError::Lua)));
        assert!(matches!(over(Arg::Nil), Err(HandlerError::Lua)));
        assert!(matches!(
            over(Arg::Number(0.0)),
            Err(HandlerError::Unrepresentable)
        ));
    }

    #[test]
    fn div_divides_the_parameter_by_its_literal_as_lua_does() {
        let div = |first| value(Div(First, 100.0), first);
        assert_eq!(
            div(Arg::Number(15.0)).unwrap(),
            Some(CanonValue::Number(0.15))
        );
        assert_eq!(
            div(Arg::Text(b"2.5")).unwrap(),
            Some(CanonValue::Number(0.025))
        );
        assert!(matches!(div(Arg::Text(b"far")), Err(HandlerError::Lua)));
        assert!(matches!(div(Arg::Nil), Err(HandlerError::Lua)));
        assert!(matches!(
            div(Arg::Number(f64::INFINITY)),
            Err(HandlerError::Unrepresentable)
        ));
    }

    #[test]
    fn over_times_divides_its_literal_by_one_parameter_then_multiplies_by_another_as_lua_does() {
        let captures = [
            Captured::Text(b"10".as_slice().into()),
            Captured::Text(b"3".as_slice().into()),
        ];
        let over_times = |first, captures| {
            OverTimes(1.0, First, Cap(2)).value(&Args { first, captures }, &ParserTables::default())
        };
        assert_eq!(
            over_times(Arg::Number(10.0), &captures).unwrap(),
            Some(CanonValue::Number(0.300_000_000_000_000_04))
        );
        let words = [
            Captured::Text(b"x".as_slice().into()),
            Captured::Text(b"y".as_slice().into()),
        ];
        assert!(matches!(
            over_times(Arg::Number(10.0), &words),
            Err(HandlerError::Lua)
        ));
        assert!(matches!(
            over_times(Arg::Nil, &captures),
            Err(HandlerError::Lua)
        ));
        assert!(matches!(
            over_times(Arg::Number(0.0), &captures),
            Err(HandlerError::Unrepresentable)
        ));
    }

    #[test]
    fn quotient_divides_a_capture_by_the_parameter_as_lua_does() {
        let quotient = |first, cap: &[u8]| {
            let captures = [
                Captured::Text(b"10".as_slice().into()),
                Captured::Text(cap.into()),
            ];
            let args = Args {
                first,
                captures: &captures,
            };
            Quotient(Cap(2), First).value(&args, &ParserTables::default())
        };
        assert_eq!(
            quotient(Arg::Number(10.0), b"50").unwrap(),
            Some(CanonValue::Number(5.0))
        );
        assert!(matches!(
            quotient(Arg::Number(10.0), b"up"),
            Err(HandlerError::Lua)
        ));
        assert!(matches!(quotient(Arg::Nil, b"50"), Err(HandlerError::Lua)));
        assert!(matches!(
            quotient(Arg::Number(0.0), b"50"),
            Err(HandlerError::Unrepresentable)
        ));
    }

    #[test]
    fn title_upper_cases_each_lowercase_letter_after_a_non_alphanumeric_one() {
        assert_eq!(title("temporal chains"), "Temporal Chains");
        assert_eq!(title("a-b c1d 2e éf"), "A-B C1d 2e éF");
        assert_eq!(title("  x"), "  X");
        assert_eq!(title(""), "");
        let got = value(Title(First), Arg::Text(b"enfeeble"));
        assert_eq!(got.unwrap(), text("Enfeeble"));
        assert!(matches!(
            value(Title(First), Arg::Nil),
            Err(HandlerError::Lua)
        ));
    }

    #[test]
    fn camel_upper_cases_the_first_letter_and_each_after_a_space_then_drops_spaces() {
        assert_eq!(camel("heavy stun"), "HeavyStun");
        assert_eq!(camel(" a  bC d1 é"), "ABCD1é");
        assert_eq!(camel("x\ty"), "X\ty");
        assert_eq!(camel(""), "");
        let got = value(Camel(First), Arg::Text(b"electrocute"));
        assert_eq!(got.unwrap(), text("Electrocute"));
        assert!(matches!(
            value(Camel(First), Arg::Number(1.0)),
            Err(HandlerError::Lua)
        ));
    }

    #[test]
    fn combine_upper_cases_each_word_and_joins_them() {
        assert_eq!(combine("energy shield"), "EnergyShield");
        assert_eq!(combine("\tlife \r\n mana\x0b\x0cx "), "LifeManaX");
        assert_eq!(combine("1st Word"), "1stWord");
        let got = value(Combine(First), Arg::Text(b"life"));
        assert_eq!(got.unwrap(), text("Life"));
        assert!(matches!(
            value(Combine(First), Arg::Nil),
            Err(HandlerError::Lua)
        ));
    }

    #[test]
    fn concat_joins_strings_and_raises_on_nil() {
        let joined = value(
            Concat(&[Str("Can"), Upper("", First, "")]),
            Arg::Text(b"pin"),
        );
        assert_eq!(joined.unwrap(), text("CanPin"));
        let number = value(Concat(&[Str("a"), Num(1.0)]), Arg::Nil);
        assert!(matches!(number, Err(HandlerError::Unrepresentable)));
        let nil = value(Concat(&[Str("a"), ToNumber(First)]), Arg::Nil);
        assert!(matches!(nil, Err(HandlerError::Lua)));
        let boolean = value(Concat(&[Bool(true)]), Arg::Nil);
        assert!(matches!(boolean, Err(HandlerError::Lua)));
    }

    #[test]
    fn list_holds_each_element_in_order_and_no_nil() {
        let captures = [b"shield".as_slice(), b"focus"].map(|text| Captured::Text(text.into()));
        let list = List(&[Upper("Using", Cap(1), ""), Upper("Using", Cap(2), "")]);
        let args = Args {
            first: Arg::Nil,
            captures: &captures,
        };
        let got = list.value(&args, &ParserTables::default());
        let want = CanonValue::Array(vec![
            text("UsingShield").unwrap(),
            text("UsingFocus").unwrap(),
        ]);
        assert_eq!(got.unwrap(), Some(want));
        assert_eq!(
            value(List(&[]), Arg::Nil).unwrap(),
            Some(CanonValue::Array(vec![]))
        );
        let nil = value(List(&[Str("a"), ToNumber(First)]), Arg::Nil);
        assert!(matches!(nil, Err(HandlerError::Unrepresentable)));
    }

    #[test]
    fn skill_type_reads_the_dumped_global_and_leaves_out_a_name_it_lacks() {
        let mut tables = ParserTables::default();
        let skill_types = [("Meta".into(), 31)].into_iter().collect();
        tables.enums.insert("SkillType".into(), skill_types);
        let value = |field: Field, first| field.value(&args(first, &[]), &tables);
        let meta = Some(CanonValue::Number(31.0));
        assert_eq!(value(SkillType("Meta"), Arg::Nil).unwrap(), meta);
        assert_eq!(value(SkillType("Totem"), Arg::Nil).unwrap(), None);
        assert_eq!(
            value(SkillTypeUpper(First), Arg::Text(b"meta")).unwrap(),
            meta
        );
        assert_eq!(
            value(SkillTypeUpper(First), Arg::Text(b"mETA")).unwrap(),
            None
        );
        let undumped = SkillType("Meta").value(&args(Arg::Nil, &[]), &ParserTables::default());
        assert!(matches!(undumped, Err(HandlerError::Lua)));
    }

    #[test]
    fn on_enemy_applies_its_tags_to_enemies_with_its_suffix() {
        let handler = OnEnemy {
            tags: Tags::One(&[("type", Str("Condition")), ("var", Upper("", First, ""))]),
            mod_suffix: Some("Taken"),
        };
        let tables = ParserTables::default();
        let mut cx = HandlerCx {
            budget: &mut RequestBudget::default(),
            tables: &tables,
            gems: &GemData::default(),
        };
        let got = handler.apply(&args(Arg::Text(b"shocked"), &[]), &mut cx);
        let fragment = got.unwrap().unwrap();
        let fields = [
            ("type", CanonValue::Str("Condition".into())),
            ("var", CanonValue::Str("Shocked".into())),
        ];
        assert_eq!(fragment.tags, TagSpec::One(lua_tag(fields).unwrap()));
        assert_eq!(fragment.misc.apply_to_enemy, Some(true));
        assert_eq!(fragment.misc.mod_suffix.as_deref(), Some("Taken"));
    }

    #[test]
    fn upper_capitalises_only_a_leading_ascii_lowercase_letter() {
        let upper = |first| value(Upper("Removable", First, "Charge"), first);
        assert_eq!(
            upper(Arg::Text(b"frenzy")).unwrap(),
            text("RemovableFrenzyCharge")
        );
        assert_eq!(
            upper(Arg::Text(b"Power")).unwrap(),
            text("RemovablePowerCharge")
        );
        assert_eq!(
            upper(Arg::Text(b"1st")).unwrap(),
            text("Removable1stCharge")
        );
        assert_eq!(
            upper(Arg::Text("éa".as_bytes())).unwrap(),
            text("RemovableéaCharge")
        );
        assert_eq!(upper(Arg::Text(b"")).unwrap(), text("RemovableCharge"));
        assert!(matches!(upper(Arg::Number(1.0)), Err(HandlerError::Lua)));
        assert!(matches!(upper(Arg::Nil), Err(HandlerError::Lua)));
    }

    fn apply(tags: &Tags, args: &Args<'_>) -> Result<Option<Fragment>, HandlerError> {
        let tables = ParserTables::default();
        let mut budget = RequestBudget::default();
        let mut cx = HandlerCx {
            budget: &mut budget,
            tables: &tables,
            gems: &GemData::default(),
        };
        tags.apply(args, &mut cx)
    }

    fn expected<'k>(fields: impl IntoIterator<Item = (&'k str, CanonValue)>) -> Tag {
        lua_tag(fields).unwrap()
    }

    #[test]
    fn tags_one_and_list_build_the_tables_leaving_nil_fields_out() {
        static CAPTURES: [Captured; 2] = [Captured::Position(1), Captured::Position(2)];
        let one = Tags::One(&[
            ("type", Str("Multiplier")),
            ("var", Upper("", Cap(9), "SupportGems")),
        ]);
        let args = args(Arg::Number(3.0), &CAPTURES);
        assert!(matches!(apply(&one, &args), Err(HandlerError::Lua)));
        let list = Tags::List(&[
            &[
                ("type", Str("PerStat")),
                ("stat", Str("Str")),
                ("div", Param(Cap(2))),
            ],
            &[
                ("type", Str("Multiplier")),
                ("var", Str("Rage")),
                ("limit", Param(Cap(3))),
            ],
        ]);
        let got = apply(&list, &args).unwrap().unwrap();
        let str_ = |text: &str| CanonValue::Str(text.into());
        let want = [
            expected([
                ("type", str_("PerStat")),
                ("stat", str_("Str")),
                ("div", CanonValue::Number(2.0)),
            ]),
            expected([("type", str_("Multiplier")), ("var", str_("Rage"))]),
        ];
        let want = Fragment {
            tags: TagSpec::List(want.into()),
            ..Fragment::default()
        };
        assert_eq!(got, want);
    }
}
