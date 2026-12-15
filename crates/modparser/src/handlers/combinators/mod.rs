//! Handlers built from values instead of code: a list of mods PoB's `mod` builds from the
//! function's first argument, and tag tables read from the arguments (design note 0007 §7.2).

// Behaviour reference: Modules/ModTools.lua modLib.createMod, and Modules/ModParser.lua `mod`
// and the specialModList functions of the form `function(num) return { mod(…) } end` @ 868135ae

mod tags;

use tc_core::ParseResult;
use tc_core::calc::pob_math::lua::{Scalar, tonumber};
use tc_core::canon::{CanonValue, IntKey};
use tc_core::model::{
    KeywordFlags, LuaTable, ModFlags, ModKind, ModName, ModValue, Modifier, TableKey, Tag,
};
use tc_data::ParserTables;

use super::{Arg, Args, HandlerCx, HandlerError, SpecialHandler};
use crate::pipeline::mod_bytes;
use crate::tag::lua_tag;

pub(crate) use tags::{Field, OnEnemy, Source, TagTable, Tags};

/// Where a mod value comes from.
#[derive(Clone, Copy, Debug)]
enum NumSource {
    /// A parameter of the function.
    Arg(Source),
    /// A number literal.
    Lit(f64),
    /// `true`, the value `flag` gives.
    True,
}

/// A mod value: a parameter, a literal or `true`, read through `tonumber` when `to_number`,
/// negated when `negate`, then divided by `divisor`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Num {
    source: NumSource,
    to_number: bool,
    negate: bool,
    divisor: Option<f64>,
}

impl Num {
    const fn of(source: NumSource) -> Self {
        Self {
            source,
            to_number: false,
            negate: false,
            divisor: None,
        }
    }
}

/// `num`, the function's first parameter.
pub(crate) const fn num() -> Num {
    Num::of(NumSource::Arg(Source::First))
}

/// The function's `n`-th capture.
pub(crate) const fn cap(n: usize) -> Num {
    Num::of(NumSource::Arg(Source::Cap(n)))
}

/// `tonumber(x)` of the function's `n`-th capture.
pub(crate) const fn cap_num(n: usize) -> Num {
    Num {
        to_number: true,
        ..cap(n)
    }
}

/// The number literal `value`.
pub(crate) const fn lit(value: f64) -> Num {
    Num::of(NumSource::Lit(value))
}

impl Num {
    /// `-x`.
    pub(crate) const fn neg(self) -> Self {
        Self {
            negate: !self.negate,
            ..self
        }
    }

    /// `x / divisor`.
    pub(crate) const fn div(self, divisor: f64) -> Self {
        Self {
            divisor: Some(divisor),
            ..self
        }
    }

    /// The value for `args`: a parameter is passed on as it is, or as `tonumber` gives it;
    /// arithmetic (`-x`, `x / k`) coerces a string as Lua does and raises on anything else.
    fn value(self, args: &Args<'_>) -> Result<ModValue, HandlerError> {
        let arg = match self.source {
            NumSource::Lit(value) => Arg::Number(value),
            NumSource::True if self.negate || self.divisor.is_some() => {
                return Err(HandlerError::Lua);
            }
            NumSource::True => return Ok(ModValue::Bool(true)),
            NumSource::Arg(source) => source.arg(args),
        };
        let arg = match arg {
            Arg::Text(text) if self.to_number => {
                tonumber(Scalar::String(text)).map_or(Arg::Nil, Arg::Number)
            }
            arg => arg,
        };
        if !self.negate && self.divisor.is_none() {
            return match arg {
                Arg::Number(number) => Ok(ModValue::Number(number)),
                Arg::Text(text) => (str::from_utf8(text))
                    .map(|text| ModValue::Str(text.into()))
                    .map_err(|_| HandlerError::Unrepresentable),
                Arg::Nil => Err(HandlerError::Unrepresentable),
            };
        }
        let number = match arg {
            Arg::Number(number) => Some(number),
            Arg::Text(text) => tonumber(Scalar::String(text)),
            Arg::Nil => None,
        };
        let number = number.ok_or(HandlerError::Lua)?;
        let number = if self.negate { -number } else { number };
        Ok(ModValue::Number(
            self.divisor.map_or(number, |divisor| number / divisor),
        ))
    }
}

/// A tag table of a mod.
#[derive(Clone, Copy, Debug)]
pub(crate) enum TagLit {
    /// `{ type = "Condition", var = var }`.
    Condition(&'static str),
    /// `{ type = "Global" }`.
    Global,
    /// `{ type = "SkillType", skillType = SkillType.name }`.
    SkillType(&'static str),
    /// Any table, its fields read from the arguments as [`Tags`] reads them.
    Table(TagTable),
}

/// `{ type = "Condition", var = var }`.
pub(crate) const fn while_(var: &'static str) -> TagLit {
    TagLit::Condition(var)
}

/// `{ type = "Global" }`.
pub(crate) const fn global() -> TagLit {
    TagLit::Global
}

/// `{ type = "SkillType", skillType = SkillType.name }`.
pub(crate) const fn skill_type(name: &'static str) -> TagLit {
    TagLit::SkillType(name)
}

/// The table `fields`.
pub(crate) const fn table(fields: TagTable) -> TagLit {
    TagLit::Table(fields)
}

impl TagLit {
    /// The tag for `args`; `tables` holds the globals its fields read.
    pub(crate) fn tag(self, args: &Args<'_>, tables: &ParserTables) -> Result<Tag, HandlerError> {
        let kind = |kind: &str| ("type", CanonValue::Str(kind.into()));
        match self {
            Self::Condition(var) => {
                lua_tag([kind("Condition"), ("var", CanonValue::Str(var.into()))])
                    .ok_or(HandlerError::Unrepresentable)
            }
            Self::Global => lua_tag([kind("Global")]).ok_or(HandlerError::Unrepresentable),
            Self::SkillType(name) => {
                let skill_type = tags::skill_type(name, tables)?;
                let fields = [kind("SkillType")].into_iter();
                lua_tag(fields.chain(skill_type.map(|value| ("skillType", value))))
                    .ok_or(HandlerError::Unrepresentable)
            }
            Self::Table(fields) => tags::tag(fields, args, tables),
        }
    }
}

/// A mod's name: a literal, or `prefix .. firstToUpper(x) .. suffix`.
#[derive(Clone, Copy, Debug)]
enum Name {
    Fixed(&'static str),
    Upper(&'static str, Source, &'static str),
}

/// A mod name awaiting its type and value.
#[derive(Clone, Copy, Debug)]
pub(crate) struct StatName(Name);

/// `mod(name, …)`.
pub(crate) const fn stat(name: &'static str) -> StatName {
    StatName(Name::Fixed(name))
}

/// `mod(prefix .. firstToUpper(x) .. suffix, …)`.
pub(crate) const fn stat_upper(
    prefix: &'static str,
    source: Source,
    suffix: &'static str,
) -> StatName {
    StatName(Name::Upper(prefix, source, suffix))
}

/// `flag(name)`: `mod(name, "FLAG", true)`.
pub(crate) const fn flag(name: &'static str) -> Stat {
    stat(name).flag()
}

impl StatName {
    const fn of(self, kind: ModKind, value: Num) -> Stat {
        self.with(kind, Value::Num(value))
    }

    const fn with(self, kind: ModKind, value: Value) -> Stat {
        Stat {
            name: self.0,
            kind,
            value,
            flags: ModFlags::empty(),
            keyword_flags: KeywordFlags::empty(),
            tags: TagList::None,
            inside: None,
        }
    }

    /// `mod(name, "BASE", value)`.
    pub(crate) const fn base(self, value: Num) -> Stat {
        self.of(ModKind::Base, value)
    }

    /// `mod(name, "INC", value)`.
    pub(crate) const fn inc(self, value: Num) -> Stat {
        self.of(ModKind::Inc, value)
    }

    /// `mod(name, "MORE", value)`.
    pub(crate) const fn more(self, value: Num) -> Stat {
        self.of(ModKind::More, value)
    }

    /// `mod(name, "OVERRIDE", value)`.
    pub(crate) const fn override_(self, value: Num) -> Stat {
        self.of(ModKind::Override, value)
    }

    /// `mod(name, "MAX", value)`.
    pub(crate) const fn max(self, value: Num) -> Stat {
        self.of(ModKind::Max, value)
    }

    /// `flag(name)`: `mod(name, "FLAG", true)`.
    pub(crate) const fn flag(self) -> Stat {
        self.of(ModKind::Flag, Num::of(NumSource::True))
    }

    /// `mod(name, "LIST", { … })`: a table of `fields`, read as tag fields are.
    pub(crate) const fn list(self, fields: TagTable) -> Stat {
        self.with(ModKind::List, Value::Table(fields, None))
    }

    /// `mod(name, "LIST", { mod = modifier, … })`: `modifier` beside a table of `fields`.
    pub(crate) const fn list_mod(self, fields: TagTable, modifier: &'static Stat) -> Stat {
        self.with(ModKind::List, Value::Table(fields, Some(modifier)))
    }
}

/// A mod's value: a number, or a `LIST` table of fields and an optional nested mod.
#[derive(Clone, Copy, Debug)]
enum Value {
    Num(Num),
    Table(TagTable, Option<&'static Stat>),
}

/// The tags of a mod, in order.
#[derive(Clone, Copy, Debug)]
enum TagList {
    None,
    One(TagLit),
    Many(&'static [TagLit]),
}

/// One `mod(name, type, value, nil, flags, 0, tag)` of a handler, possibly inside
/// `mod(wrapper, "LIST", { mod = … })`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Stat {
    name: Name,
    kind: ModKind,
    value: Value,
    flags: ModFlags,
    keyword_flags: KeywordFlags,
    tags: TagList,
    inside: Option<&'static str>,
}

impl Stat {
    /// With the mod flags `flags`.
    pub(crate) const fn flags(self, flags: ModFlags) -> Self {
        Self { flags, ..self }
    }

    /// With the keyword flags `keyword_flags`.
    pub(crate) const fn keyword(self, keyword_flags: KeywordFlags) -> Self {
        Self {
            keyword_flags,
            ..self
        }
    }

    /// With the one tag `tag`.
    pub(crate) const fn tag(self, tag: TagLit) -> Self {
        Self {
            tags: TagList::One(tag),
            ..self
        }
    }

    /// With the tags `tags`, in order.
    pub(crate) const fn tags(self, tags: &'static [TagLit]) -> Self {
        Self {
            tags: TagList::Many(tags),
            ..self
        }
    }

    /// Wrapped as `mod(wrapper, "LIST", { mod = … })`.
    pub(crate) const fn inside(self, wrapper: &'static str) -> Self {
        Self {
            inside: Some(wrapper),
            ..self
        }
    }

    fn build(self, args: &Args<'_>, cx: &mut HandlerCx<'_>) -> Result<Modifier, HandlerError> {
        let tags = match self.tags {
            TagList::None => Box::default(),
            TagList::One(tag) => Box::from([tag.tag(args, cx.tables)?]),
            TagList::Many(tags) => (tags.iter())
                .map(|tag| tag.tag(args, cx.tables))
                .collect::<Result<_, _>>()?,
        };
        let name = match self.name {
            Name::Fixed(name) => ModName::from_pob(name),
            Name::Upper(prefix, source, suffix) => {
                let Some(CanonValue::Str(name)) =
                    Field::Upper(prefix, source, suffix).value(args, cx.tables)?
                else {
                    return Err(HandlerError::Lua);
                };
                ModName::intern(&name, cx.budget)?
            }
        };
        let modifier = Modifier {
            name,
            kind: self.kind,
            value: self.value.value(args, cx)?,
            flags: self.flags,
            keyword_flags: self.keyword_flags,
            source: None,
            tags,
        };
        let Some(wrapper) = self.inside else {
            return Ok(modifier);
        };
        let mut table = LuaTable::new();
        table.set_nested_mod(Some(modifier));
        Ok(Modifier {
            name: ModName::from_pob(wrapper),
            kind: ModKind::List,
            value: ModValue::Table(table),
            flags: ModFlags::empty(),
            keyword_flags: KeywordFlags::empty(),
            source: None,
            tags: Box::default(),
        })
    }
}

impl Value {
    fn value(self, args: &Args<'_>, cx: &mut HandlerCx<'_>) -> Result<ModValue, HandlerError> {
        let (fields, nested) = match self {
            Self::Num(num) => return num.value(args),
            Self::Table(fields, nested) => (fields, nested),
        };
        let mut table = LuaTable::new();
        for &(key, field) in fields {
            if let Some(value) = field.value(args, cx.tables)? {
                let value = mod_value(value)?;
                (table.insert(TableKey::Str(key.into()), value))
                    .map_err(|_| HandlerError::Unrepresentable)?;
            }
        }
        if let Some(nested) = nested {
            table.set_nested_mod(Some(nested.build(args, cx)?));
        }
        Ok(ModValue::Table(table))
    }
}

/// A field's value as a mod value: a scalar, or a list of scalars.
fn mod_value(value: CanonValue) -> Result<ModValue, HandlerError> {
    Ok(match value {
        CanonValue::Number(number) => ModValue::Number(number),
        CanonValue::Bool(value) => ModValue::Bool(value),
        CanonValue::Str(text) => ModValue::Str(text.into()),
        CanonValue::Array(items) => {
            let mut table = LuaTable::new();
            for (index, item) in (1..).zip(items) {
                let key = IntKey::try_from(index).map_err(|_| HandlerError::Unrepresentable)?;
                (table.insert(TableKey::Int(key), mod_value(item)?))
                    .map_err(|_| HandlerError::Unrepresentable)?;
            }
            ModValue::Table(table)
        }
        CanonValue::Empty | CanonValue::Object(_) | CanonValue::Function { .. } => {
            return Err(HandlerError::Unrepresentable);
        }
    })
}

/// `function(num) return { mod(…), … } end`: the mods, in order.
#[derive(Debug)]
pub(crate) struct Mods<const N: usize>(pub(crate) [Stat; N]);

impl<const N: usize> SpecialHandler for Mods<N> {
    fn apply(&self, args: &Args<'_>, cx: &mut HandlerCx<'_>) -> Result<ParseResult, HandlerError> {
        let mut mods = Vec::with_capacity(N);
        for stat in &self.0 {
            let modifier = stat.build(args, cx)?;
            cx.budget.reserve_bytes(mod_bytes(&modifier))?;
            mods.push(modifier);
        }
        Ok(ParseResult {
            mods: Some(mods),
            extra: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use tc_core::RequestBudget;
    use tc_core::budget::{BudgetLimits, Counter};
    use tc_data::ParserTables;

    use super::*;
    use crate::scan::Captured;

    fn text(text: &str) -> Captured {
        Captured::Text(text.as_bytes().into())
    }

    fn value(num: Num, first: Arg<'_>) -> Result<ModValue, HandlerError> {
        num.value(&Args {
            first,
            captures: &[],
        })
    }

    #[test]
    fn num_passes_the_first_argument_on_and_neg_negates_it_as_lua_does() {
        let five = Arg::Number(5.0);
        assert_eq!(value(num(), five).unwrap(), ModValue::Number(5.0));
        assert_eq!(value(num().neg(), five).unwrap(), ModValue::Number(-5.0));
        assert_eq!(
            value(num().neg().neg(), five).unwrap(),
            ModValue::Number(5.0)
        );
        let zero = value(num().neg(), Arg::Number(0.0)).unwrap();
        assert!(matches!(zero, ModValue::Number(z) if z == 0.0 && z.is_sign_negative()));
        let coerced = value(num().neg(), Arg::Text(b" 0x10 ")).unwrap();
        assert_eq!(coerced, ModValue::Number(-16.0));
        let word = Arg::Text(b"fire");
        assert_eq!(value(num(), word).unwrap(), ModValue::Str("fire".into()));
        assert!(matches!(value(num().neg(), word), Err(HandlerError::Lua)));
        assert!(matches!(
            value(num(), Arg::Nil),
            Err(HandlerError::Unrepresentable)
        ));
        assert!(matches!(
            value(num().neg(), Arg::Nil),
            Err(HandlerError::Lua)
        ));
    }

    #[test]
    fn cap_num_reads_its_capture_through_tonumber() {
        let captures = [text("0x10"), text("fire"), text("35")];
        let args = Args::special(&captures);
        assert_eq!(cap_num(1).value(&args).unwrap(), ModValue::Number(16.0));
        assert!(matches!(
            cap_num(2).value(&args),
            Err(HandlerError::Unrepresentable)
        ));
        assert_eq!(cap(1).value(&args).unwrap(), ModValue::Str("0x10".into()));
        let negated = cap_num(3).neg().value(&args).unwrap();
        assert_eq!(negated, ModValue::Number(-35.0));
        assert!(matches!(
            cap_num(2).neg().value(&args),
            Err(HandlerError::Lua)
        ));
    }

    #[test]
    fn div_divides_as_lua_arithmetic_does() {
        let captures = [text("0x10"), text("fire"), text("35")];
        let args = Args::special(&captures);
        let ratio = cap_num(3).div(100.0).value(&args).unwrap();
        assert_eq!(ratio, ModValue::Number(35.0 / 100.0));
        let coerced = cap(3).div(100.0).value(&args).unwrap();
        assert_eq!(coerced, ModValue::Number(35.0 / 100.0));
        let third = num().neg().div(3.0).value(&args).unwrap();
        assert_eq!(third, ModValue::Number(-16.0 / 3.0));
        assert!(matches!(
            cap(2).div(3.0).value(&args),
            Err(HandlerError::Lua)
        ));
        let Value::Num(truth) = flag("X").value else {
            panic!("a flag's value is a number source");
        };
        assert!(matches!(
            truth.div(2.0).value(&args),
            Err(HandlerError::Lua)
        ));
    }

    /// PoB's answer, in the corpus's JSON form, as mods.
    fn pob(json: &str) -> Vec<Modifier> {
        let CanonValue::Array(mods) = tc_core::canon::decode(json.as_bytes()).unwrap() else {
            panic!("a list of mods");
        };
        mods.iter()
            .map(|m| Modifier::try_from(m).unwrap())
            .collect()
    }

    #[test]
    fn mods_build_list_tables_keyword_flags_and_several_tags_in_order() {
        static HANDLER: Mods<4> = Mods([
            stat("JewelData").list(&[
                ("key", Field::Str("fromNothingKeystone")),
                ("value", Field::Arg(Source::Cap(2))),
                ("to", Field::Strs(&["Notable", "Normal"])),
                ("gone", Field::Arg(Source::Cap(9))),
            ]),
            (stat("ExtraAura").list_mod(
                &[("onlyAllies", Field::Bool(true))],
                &stat("Speed").inc(num()).flags(ModFlags::CAST),
            ))
            .tags(&[while_("Phasing"), global()])
            .keyword(KeywordFlags::ATTACK),
            stat_upper("Legacy", Source::Cap(2), "").flag(),
            stat("EvadeChanceMax").max(num()),
        ]);
        let tables = ParserTables::default();
        let mut budget = RequestBudget::default();
        let mut cx = HandlerCx {
            budget: &mut budget,
            tables: &tables,
        };
        let captures = [text("7"), text("ruby")];
        let got = HANDLER.apply(&Args::special(&captures), &mut cx).unwrap();
        let want = pob(r##"[
            {"flags":0,"keywordFlags":0,"name":"JewelData","type":"LIST",
             "value":{"key":"fromNothingKeystone","value":"ruby","to":["Notable","Normal"]}},
            {"flags":0,"keywordFlags":65536,"name":"ExtraAura","type":"LIST",
             "value":{"mod":{"flags":16,"keywordFlags":0,"name":"Speed","type":"INC","value":7},
                      "onlyAllies":true},
             "#1":{"type":"Condition","var":"Phasing"},"#2":{"type":"Global"}},
            {"flags":0,"keywordFlags":0,"name":"LegacyRuby","type":"FLAG","value":true},
            {"flags":0,"keywordFlags":0,"name":"EvadeChanceMax","type":"MAX","value":7}
        ]"##);
        assert_eq!(got.mods, Some(want));
    }

    fn apply<const N: usize>(
        mods: &Mods<N>,
        line_num: &str,
        budget: &mut RequestBudget,
    ) -> Result<ParseResult, HandlerError> {
        let tables = ParserTables::default();
        let mut cx = HandlerCx {
            budget,
            tables: &tables,
        };
        let captures = [text(line_num)];
        mods.apply(&Args::special(&captures), &mut cx)
    }

    #[test]
    fn mods_build_each_mod_in_order_with_its_flags_and_tag() {
        let handler = Mods([
            stat("Life").base(num()).flags(ModFlags::ATTACK),
            stat("Mana").inc(num().neg()).tag(while_("Readied")),
            stat("Damage").more(num()).tag(global()),
            stat("ChillMax").override_(num()),
        ]);
        let got = apply(&handler, "12", &mut RequestBudget::default()).unwrap();
        assert_eq!(got.extra, None);
        let mods = got.mods.unwrap();
        let shape: Vec<_> = (mods.iter())
            .map(|m| (m.name.to_pob(), m.kind, m.value.clone(), m.flags))
            .collect();
        assert_eq!(
            shape,
            [
                (
                    "Life".into(),
                    ModKind::Base,
                    ModValue::Number(12.0),
                    ModFlags::ATTACK
                ),
                (
                    "Mana".into(),
                    ModKind::Inc,
                    ModValue::Number(-12.0),
                    ModFlags::empty()
                ),
                (
                    "Damage".into(),
                    ModKind::More,
                    ModValue::Number(12.0),
                    ModFlags::empty()
                ),
                (
                    "ChillMax".into(),
                    ModKind::Override,
                    ModValue::Number(12.0),
                    ModFlags::empty()
                ),
            ]
        );
        let kind = |kind: &str| ("type", CanonValue::Str(kind.into()));
        let readied = lua_tag([
            kind("Condition"),
            ("var", CanonValue::Str("Readied".into())),
        ]);
        let tags: Vec<_> = mods.iter().map(|m| m.tags.to_vec()).collect();
        assert_eq!(
            tags,
            [
                vec![],
                vec![readied.unwrap()],
                vec![lua_tag([kind("Global")]).unwrap()],
                vec![],
            ]
        );
    }

    #[test]
    fn mods_read_names_values_tags_and_wrappers_from_the_arguments() {
        let handler = Mods([
            stat_upper("ArmourAppliesTo", Source::Cap(2), "DamageTaken").base(num()),
            flag("PoisonCanStack"),
            stat("Life").base(lit(1.0)).tag(table(&[
                ("type", Field::Str("PercentStat")),
                ("stat", Field::Str("EnergyShield")),
                ("percent", Field::Arg(Source::First)),
            ])),
            stat("LifeRecoup").base(num()).inside("MinionModifier"),
        ]);
        let tables = ParserTables::default();
        let mut budget = RequestBudget::default();
        let mut cx = HandlerCx {
            budget: &mut budget,
            tables: &tables,
        };
        let captures = [text("7"), text("fire")];
        let mods = handler
            .apply(&Args::special(&captures), &mut cx)
            .unwrap()
            .mods
            .unwrap();
        let names: Vec<_> = mods.iter().map(|m| m.name.to_pob()).collect();
        assert_eq!(
            names,
            [
                "ArmourAppliesToFireDamageTaken",
                "PoisonCanStack",
                "Life",
                "MinionModifier"
            ]
        );
        let values: Vec<_> = mods[..3]
            .iter()
            .map(|m| (m.kind, m.value.clone()))
            .collect();
        assert_eq!(
            values,
            [
                (ModKind::Base, ModValue::Number(7.0)),
                (ModKind::Flag, ModValue::Bool(true)),
                (ModKind::Base, ModValue::Number(1.0)),
            ]
        );
        let percent = lua_tag([
            ("type", CanonValue::Str("PercentStat".into())),
            ("stat", CanonValue::Str("EnergyShield".into())),
            ("percent", CanonValue::Number(7.0)),
        ]);
        assert_eq!(mods[2].tags.to_vec(), vec![percent.unwrap()]);
        let ModValue::Table(wrapped) = &mods[3].value else {
            panic!("MinionModifier holds a table");
        };
        let inner = wrapped.nested_mod().unwrap();
        assert_eq!(
            (inner.name.to_pob(), inner.value.clone()),
            ("LifeRecoup".into(), ModValue::Number(7.0))
        );
        assert_eq!((mods[3].kind, mods[3].tags.len()), (ModKind::List, 0));
    }

    #[test]
    fn mods_name_from_a_number_raises() {
        let tables = ParserTables::default();
        let mut budget = RequestBudget::default();
        let mut cx = HandlerCx {
            budget: &mut budget,
            tables: &tables,
        };
        let upper = Mods([stat_upper("", Source::First, "Threshold").base(num())]);
        let captures = [text("7")];
        let got = upper.apply(&Args::special(&captures), &mut cx);
        assert!(matches!(got, Err(HandlerError::Lua)));
    }

    #[test]
    fn mods_charge_the_budget_for_every_mod() {
        let handler = Mods([stat("Life").base(num()), stat("Mana").base(num())]);
        let mods = apply(&handler, "3", &mut RequestBudget::default()).unwrap();
        let bytes: usize = mods.mods.unwrap().iter().map(mod_bytes).sum();
        let limits = |bytes: usize| {
            let bytes = u64::try_from(bytes).unwrap();
            RequestBudget::new(BudgetLimits::default().with(Counter::Memory, bytes))
        };
        assert!(apply(&handler, "3", &mut limits(bytes)).is_ok());
        let short = apply(&handler, "3", &mut limits(bytes - 1));
        assert!(matches!(
            short,
            Err(HandlerError::Request(crate::Error::Budget(_)))
        ));
    }
}
