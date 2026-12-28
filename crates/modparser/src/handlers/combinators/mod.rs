//! Handlers built from values instead of code: a list of mods PoB's `mod` builds from the
//! function's first argument, and tag tables read from the arguments (design note 0007 §7.2).

// Behaviour reference: Modules/ModTools.lua modLib.createMod, and Modules/ModParser.lua `mod`
// and the specialModList functions of the form `function(num) return { mod(…) } end` @ 868135ae

mod payload;
mod skills;
mod tags;

use tc_core::ParseResult;
use tc_core::canon::{CanonKey, CanonValue};
use tc_core::model::{
    HiddenTags, KeywordFlags, LuaTable, ModFlags, ModKind, ModName, ModValue, Modifier,
    Source as ModSource, Tag,
};
use tc_data::ParserTables;

use super::{Arg, Args, HandlerCx, HandlerError, SpecialHandler};
use crate::pipeline::mod_bytes;
use crate::tag::lua_tag;

pub(crate) use payload::{fields, list_mod, sequence};
pub(crate) use skills::extra_skill;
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
    /// A tag field's value, read as [`Tags`] reads it.
    Field(Field),
}

/// A mod value: a parameter, a literal or `true`, negated when `negate`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Num {
    source: NumSource,
    negate: bool,
}

/// `num`, the function's first parameter.
pub(crate) const fn num() -> Num {
    Num {
        source: NumSource::Arg(Source::First),
        negate: false,
    }
}

/// The function's `n`-th capture.
pub(crate) const fn cap(n: usize) -> Num {
    Num {
        source: NumSource::Arg(Source::Cap(n)),
        negate: false,
    }
}

/// The value of the tag field `field`, as `0.01 * num` or `firstToUpper(name)` computes a mod's
/// value.
pub(crate) const fn field(field: Field) -> Num {
    Num {
        source: NumSource::Field(field),
        negate: false,
    }
}

/// The number literal `value`.
pub(crate) const fn lit(value: f64) -> Num {
    Num {
        source: NumSource::Lit(value),
        negate: false,
    }
}

impl Num {
    /// `-x`.
    pub(crate) const fn neg(self) -> Self {
        Self {
            negate: !self.negate,
            ..self
        }
    }

    /// The value for `args`: a parameter is passed on as it is; `-x` coerces a string as Lua's
    /// arithmetic does and raises on anything else.
    fn value(self, args: &Args<'_>, tables: &ParserTables) -> Result<ModValue, HandlerError> {
        let arg = match self.source {
            NumSource::Field(field) => return self.field_value(field, args, tables),
            NumSource::Lit(value) => Arg::Number(value),
            NumSource::True if self.negate => return Err(HandlerError::Lua),
            NumSource::True => return Ok(ModValue::Bool(true)),
            NumSource::Arg(source) => source.arg(args),
        };
        if !self.negate {
            return match arg {
                Arg::Number(number) => Ok(ModValue::Number(number)),
                Arg::Text(text) => (str::from_utf8(text))
                    .map(|text| ModValue::Str(text.into()))
                    .map_err(|_| HandlerError::Unrepresentable),
                Arg::Nil => Err(HandlerError::Unrepresentable),
            };
        }
        (arg.to_number())
            .map(|number| ModValue::Number(-number))
            .ok_or(HandlerError::Lua)
    }
}

impl Num {
    /// `tonumber(x)` of the value for `args`: `None` for `nil`, or for a value that is neither a
    /// number nor a string holding one.
    fn to_number(
        self,
        args: &Args<'_>,
        tables: &ParserTables,
    ) -> Result<Option<f64>, HandlerError> {
        let value = match self.source {
            NumSource::Arg(source) if !self.negate => return Ok(source.arg(args).to_number()),
            NumSource::Arg(_) | NumSource::Lit(_) | NumSource::True | NumSource::Field(_) => {
                self.value(args, tables)?
            }
        };
        Ok(match value {
            ModValue::Number(number) => Some(number),
            ModValue::Str(text) => Arg::Text(text.as_bytes()).to_number(),
            _ => None,
        })
    }

    /// [`Num::value`] of a tag field: a number, string or boolean, `-x` as Lua's arithmetic
    /// computes it.
    fn field_value(
        self,
        field: Field,
        args: &Args<'_>,
        tables: &ParserTables,
    ) -> Result<ModValue, HandlerError> {
        match (field.value(args, tables)?, self.negate) {
            (Some(CanonValue::Number(number)), false) => Ok(ModValue::Number(number)),
            (Some(CanonValue::Number(number)), true) => Ok(ModValue::Number(-number)),
            (Some(CanonValue::Str(text)), false) => Ok(ModValue::Str(text.into())),
            (Some(CanonValue::Str(text)), true) => (Arg::Text(text.as_bytes()).to_number())
                .map(|number| ModValue::Number(-number))
                .ok_or(HandlerError::Lua),
            (Some(CanonValue::Bool(value)), false) => Ok(ModValue::Bool(value)),
            (Some(CanonValue::Bool(_)) | None, true) => Err(HandlerError::Lua),
            (
                Some(table @ (CanonValue::Array(_) | CanonValue::Object(_) | CanonValue::Empty)),
                false,
            ) => table_value(table),
            _ => Err(HandlerError::Unrepresentable),
        }
    }
}

/// A table field's value as a mod value: a table of numbers, strings, booleans and tables.
fn table_value(value: CanonValue) -> Result<ModValue, HandlerError> {
    let table = match value {
        CanonValue::Number(number) => return Ok(ModValue::Number(number)),
        CanonValue::Bool(value) => return Ok(ModValue::Bool(value)),
        CanonValue::Str(text) => return Ok(ModValue::Str(text.into())),
        CanonValue::Function { .. } => return Err(HandlerError::Unrepresentable),
        CanonValue::Empty => LuaTable::new(),
        CanonValue::Array(items) => sequence(
            (items.into_iter())
                .map(table_value)
                .collect::<Result<Vec<_>, _>>()?,
        )?,
        CanonValue::Object(entries) => {
            let mut keys = Vec::with_capacity(entries.len());
            let mut values = Vec::with_capacity(entries.len());
            for (key, item) in entries {
                let CanonKey::Str(key) = key else {
                    return Err(HandlerError::Unrepresentable);
                };
                keys.push(key);
                values.push(Some(table_value(item)?));
            }
            fields(keys.iter().map(String::as_str).zip(values))?
        }
    };
    Ok(ModValue::Table(table))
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
    /// `{ type = "Multiplier", var = var, … }`.
    Per(Per),
}

/// `{ type = "Multiplier", var = var }` with its optional `actor`, `div`, `limit` and
/// `limitTotal`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Per {
    var: &'static str,
    actor: Option<&'static str>,
    div: Option<Field>,
    limit: Option<Field>,
    limit_total: bool,
    global_limit: Option<(Field, &'static str)>,
}

/// `{ type = "Multiplier", var = var }`.
pub(crate) const fn per(var: &'static str) -> Per {
    Per {
        var,
        actor: None,
        div: None,
        limit: None,
        limit_total: false,
        global_limit: None,
    }
}

impl Per {
    /// With `div = div`.
    pub(crate) const fn div(self, div: Field) -> Self {
        Self {
            div: Some(div),
            ..self
        }
    }

    /// With `limit = limit`.
    pub(crate) const fn limit(self, limit: Field) -> Self {
        Self {
            limit: Some(limit),
            ..self
        }
    }

    /// With `actor = actor`.
    pub(crate) const fn actor(self, actor: &'static str) -> Self {
        Self {
            actor: Some(actor),
            ..self
        }
    }

    /// With `limitTotal = true`.
    pub(crate) const fn limit_total(self) -> Self {
        Self {
            limit_total: true,
            ..self
        }
    }

    /// With `globalLimit = limit` (left out when `nil`) and `globalLimitKey = key`.
    pub(crate) const fn global_limit(self, limit: Field, key: &'static str) -> Self {
        Self {
            global_limit: Some((limit, key)),
            ..self
        }
    }

    /// The tag.
    pub(crate) const fn tag(self) -> TagLit {
        TagLit::Per(self)
    }

    fn build(self, args: &Args<'_>, tables: &ParserTables) -> Result<Tag, HandlerError> {
        let mut fields = vec![
            ("type", CanonValue::Str("Multiplier".into())),
            ("var", CanonValue::Str(self.var.into())),
        ];
        if let Some(actor) = self.actor {
            fields.push(("actor", CanonValue::Str(actor.into())));
        }
        for (key, field) in [("div", self.div), ("limit", self.limit)] {
            let Some(field) = field else {
                continue;
            };
            if let Some(value) = field.value(args, tables)? {
                fields.push((key, value));
            }
        }
        if self.limit_total {
            fields.push(("limitTotal", CanonValue::Bool(true)));
        }
        if let Some((limit, key)) = self.global_limit {
            if let Some(value) = limit.value(args, tables)? {
                fields.push(("globalLimit", value));
            }
            fields.push(("globalLimitKey", CanonValue::Str(key.into())));
        }
        lua_tag(fields).ok_or(HandlerError::Unrepresentable)
    }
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
            Self::SkillType(name) => skill_type_tag(name, tables),
            Self::Table(fields) => tags::tag(fields, args, tables),
            Self::Per(per) => per.build(args, tables),
        }
    }
}

/// `{ type = "SkillType", skillType = SkillType[name] }`, `skillType` left out when the dumped
/// table lacks `name`.
pub(crate) fn skill_type_tag(name: &str, tables: &ParserTables) -> Result<Tag, HandlerError> {
    let skill_type = tags::skill_type(name, tables)?;
    let fields = [("type", CanonValue::Str("SkillType".into()))].into_iter();
    lua_tag(fields.chain(skill_type.map(|value| ("skillType", value))))
        .ok_or(HandlerError::Unrepresentable)
}

/// A mod's name: a literal, `prefix .. firstToUpper(x) .. suffix`, a string field,
/// `firstToUpper(a) .. infix .. firstToUpper(b)` or `from .. "DamageGainAs" .. to`.
#[derive(Clone, Copy, Debug)]
enum Name {
    Fixed(&'static str),
    Upper(&'static str, Source, &'static str),
    Field(Field),
    Between(Source, &'static str, Source),
    GainAs(&'static str, &'static str),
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

/// `mod(name, …)`, the name the string value of the tag field `name`.
pub(crate) const fn stat_field(name: Field) -> StatName {
    StatName(Name::Field(name))
}

/// `mod(firstToUpper(first) .. infix .. firstToUpper(second), …)`.
pub(crate) const fn stat_between(first: Source, infix: &'static str, second: Source) -> StatName {
    StatName(Name::Between(first, infix, second))
}

/// `mod(firstToUpper(from) .. "DamageConvertTo" .. firstToUpper(to), "BASE", pct)`.
pub(crate) const fn convert(from: Source, to: Source, pct: Num) -> Stat {
    stat_between(from, "DamageConvertTo", to).base(pct)
}

/// `mod(from .. "DamageGainAs" .. to, "BASE", pct)`.
pub(crate) const fn gain_as(from: &'static str, to: &'static str, pct: Num) -> Stat {
    StatName(Name::GainAs(from, to)).base(pct)
}

/// `flag(name)`: `mod(name, "FLAG", true)`.
pub(crate) const fn flag(name: &'static str) -> Stat {
    stat(name).of(
        ModKind::Flag,
        Num {
            source: NumSource::True,
            negate: false,
        },
    )
}

impl StatName {
    const fn of(self, kind: ModKind, value: Num) -> Stat {
        Stat {
            name: self.0,
            kind,
            value,
            flags: ModFlags::empty(),
            tag: None,
            inside: None,
            keyword_flags: KeywordFlags::empty(),
            tags: &[],
            wrapper_tags: &[],
            wrapper_fields: &[],
            wrapper_flags: ModFlags::empty(),
            source: None,
            gapped: false,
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

    /// `mod(name, "CHANCE", value)`.
    pub(crate) const fn chance(self, value: Num) -> Stat {
        self.of(ModKind::Chance, value)
    }

    /// `mod(name, "LIST", value)`.
    pub(crate) const fn list(self, value: Num) -> Stat {
        self.of(ModKind::List, value)
    }

    /// `mod(name, "FLAG", value)`, a flag whose value is not `true`.
    pub(crate) const fn flag_value(self, value: Num) -> Stat {
        self.of(ModKind::Flag, value)
    }

    /// `flag(name)`: `mod(name, "FLAG", true)`.
    pub(crate) const fn flag(self) -> Stat {
        self.of(
            ModKind::Flag,
            Num {
                source: NumSource::True,
                negate: false,
            },
        )
    }
}

/// One `mod(name, type, value, nil, flags, keywordFlags, tags…)` of a handler, possibly inside
/// `mod(wrapper, "LIST", { mod = … }, tags…)`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Stat {
    name: Name,
    kind: ModKind,
    value: Num,
    flags: ModFlags,
    tag: Option<TagLit>,
    inside: Option<&'static str>,
    keyword_flags: KeywordFlags,
    /// The tags after `tag`.
    tags: &'static [TagLit],
    /// The tags of the wrapper.
    wrapper_tags: &'static [TagLit],
    /// The wrapper table's fields beside `mod`.
    wrapper_fields: TagTable,
    /// The wrapper's mod flags.
    wrapper_flags: ModFlags,
    /// The source string PoB's `mod` takes before the flags.
    source: Option<&'static str>,
    /// Whether a `nil` before the tags leaves tag slot 1 empty.
    gapped: bool,
}

impl Stat {
    /// With the mod flags `flags`.
    pub(crate) const fn flags(self, flags: ModFlags) -> Self {
        Self { flags, ..self }
    }

    /// With the one tag `tag`.
    pub(crate) const fn tag(self, tag: TagLit) -> Self {
        Self {
            tag: Some(tag),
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

    /// With the source string `source`: `mod(name, type, value, source, …)`.
    pub(crate) const fn source(self, source: &'static str) -> Self {
        Self {
            source: Some(source),
            ..self
        }
    }

    /// With the keyword flags `keyword_flags`.
    pub(crate) const fn keyword(self, keyword_flags: KeywordFlags) -> Self {
        Self {
            keyword_flags,
            ..self
        }
    }

    /// With the tags `tags`, after the one [`Stat::tag`] sets.
    pub(crate) const fn tags(self, tags: &'static [TagLit]) -> Self {
        Self { tags, ..self }
    }

    /// Wrapped as `mod(wrapper, "LIST", { mod = … }, tags…)`.
    pub(crate) const fn inside_with(self, wrapper: &'static str, tags: &'static [TagLit]) -> Self {
        Self {
            inside: Some(wrapper),
            wrapper_tags: tags,
            ..self
        }
    }

    /// Wrapped as `mod(wrapper, "LIST", { mod = …, fields… }, tags…)`.
    pub(crate) const fn inside_table(
        self,
        wrapper: &'static str,
        fields: TagTable,
        tags: &'static [TagLit],
    ) -> Self {
        Self {
            inside: Some(wrapper),
            wrapper_fields: fields,
            wrapper_tags: tags,
            ..self
        }
    }

    /// With a `nil` before the tags: `mod(name, type, value, nil, tags…)` leaves tag slot 1
    /// empty, so the tags sit behind the gap.
    pub(crate) const fn gapped(self) -> Self {
        Self {
            gapped: true,
            ..self
        }
    }

    /// With the wrapper's mod flags `flags`: `mod(wrapper, "LIST", { mod = … }, nil, flags, …)`.
    pub(crate) const fn wrapper_flags(self, flags: ModFlags) -> Self {
        Self {
            wrapper_flags: flags,
            ..self
        }
    }

    fn build(self, args: &Args<'_>, cx: &mut HandlerCx<'_>) -> Result<Modifier, HandlerError> {
        let tags: Vec<Tag> = (self.tag.iter().chain(self.tags))
            .map(|tag| tag.tag(args, cx.tables))
            .collect::<Result<_, _>>()?;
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
            Name::Field(field) => match field.value(args, cx.tables)? {
                Some(CanonValue::Str(name)) => ModName::intern(&name, cx.budget)?,
                _ => return Err(HandlerError::Unrepresentable),
            },
            Name::Between(first, infix, second) => {
                let upper = |source, suffix| match Field::Upper("", source, suffix)
                    .value(args, cx.tables)?
                {
                    Some(CanonValue::Str(part)) => Ok(part),
                    _ => Err(HandlerError::Lua),
                };
                let name = upper(first, infix)? + &upper(second, "")?;
                ModName::intern(&name, cx.budget)?
            }
            Name::GainAs(from, to) => ModName::from_pob(&format!("{from}DamageGainAs{to}")),
        };
        let mut modifier = Modifier {
            name,
            kind: self.kind,
            value: self.value.value(args, cx.tables)?,
            flags: self.flags,
            keyword_flags: self.keyword_flags,
            source: self.source.map(ModSource::new),
            tags: Box::default(),
            hidden_tags: HiddenTags::default(),
            source_slot: None,
        };
        if self.gapped {
            modifier.set_slots(
                std::iter::once(None)
                    .chain(tags.into_iter().map(Some))
                    .collect(),
            );
        } else {
            modifier.tags = tags.into();
        }
        let Some(wrapper) = self.inside else {
            return Ok(modifier);
        };
        let entries = (self.wrapper_fields.iter())
            .map(|&(key, field)| {
                let value = field.value(args, cx.tables)?.map(table_value).transpose()?;
                Ok((key, value))
            })
            .collect::<Result<Vec<_>, HandlerError>>()?;
        let mut table = fields(entries)?;
        table.set_nested_mod(Some(modifier));
        Ok(Modifier {
            name: ModName::from_pob(wrapper),
            kind: ModKind::List,
            value: ModValue::Table(table),
            flags: self.wrapper_flags,
            keyword_flags: KeywordFlags::empty(),
            source: None,
            tags: (self.wrapper_tags.iter())
                .map(|tag| tag.tag(args, cx.tables))
                .collect::<Result<_, _>>()?,
            hidden_tags: HiddenTags::default(),
            source_slot: None,
        })
    }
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

    use tc_core::canon::IntKey;
    use tc_core::model::TableKey;

    use super::*;
    use crate::handlers::GemData;
    use crate::scan::Captured;

    fn text(text: &str) -> Captured {
        Captured::Text(text.as_bytes().into())
    }

    fn value(num: Num, first: Arg<'_>) -> Result<ModValue, HandlerError> {
        let args = Args {
            first,
            captures: &[],
        };
        num.value(&args, &ParserTables::default())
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

    fn apply<const N: usize>(
        mods: &Mods<N>,
        line_num: &str,
        budget: &mut RequestBudget,
    ) -> Result<ParseResult, HandlerError> {
        let tables = ParserTables::default();
        let mut cx = HandlerCx {
            budget,
            tables: &tables,
            gems: &GemData::default(),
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
    fn mods_read_a_numbered_capture_and_tag_the_dumped_skill_type() {
        let handler = Mods([
            stat("Speed").inc(cap(2).neg()).tag(skill_type("Meta")),
            stat("Speed").inc(cap(1)).tag(skill_type("Totem")),
        ]);
        let mut tables = ParserTables::default();
        let skill_types = [("Meta".into(), 31)].into_iter().collect();
        tables.enums.insert("SkillType".into(), skill_types);
        let mut budget = RequestBudget::default();
        let mut cx = HandlerCx {
            budget: &mut budget,
            tables: &tables,
            gems: &GemData::default(),
        };
        let captures = [text("7"), text("12")];
        let got = handler.apply(&Args::special(&captures), &mut cx).unwrap();
        let mods = got.mods.unwrap();
        let values: Vec<_> = mods.iter().map(|m| m.value.clone()).collect();
        assert_eq!(values, [ModValue::Number(-12.0), ModValue::Str("7".into())]);
        let kind = ("type", CanonValue::Str("SkillType".into()));
        let meta = lua_tag([kind.clone(), ("skillType", CanonValue::Number(31.0))]);
        let tags: Vec<_> = mods.iter().map(|m| m.tags.to_vec()).collect();
        assert_eq!(tags, [vec![meta.unwrap()], vec![lua_tag([kind]).unwrap()]]);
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
            gems: &GemData::default(),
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
    fn stat_names_build_max_chance_and_flag_mods() {
        let handler = Mods([
            stat("ArmourDefense").max(num()),
            stat("HitsInvertEleResChance").chance(lit(0.25)),
            stat_upper("LifeLeechBasedOn", Source::Cap(2), "Damage").flag(),
        ]);
        let tables = ParserTables::default();
        let mut budget = RequestBudget::default();
        let mut cx = HandlerCx {
            budget: &mut budget,
            tables: &tables,
            gems: &GemData::default(),
        };
        let captures = [text("50"), text("fire")];
        let mods = (handler.apply(&Args::special(&captures), &mut cx))
            .unwrap()
            .mods
            .unwrap();
        let shape: Vec<_> = (mods.iter())
            .map(|m| (m.name.to_pob(), m.kind, m.value.clone()))
            .collect();
        assert_eq!(
            shape,
            [
                ("ArmourDefense".into(), ModKind::Max, ModValue::Number(50.0)),
                (
                    "HitsInvertEleResChance".into(),
                    ModKind::Chance,
                    ModValue::Number(0.25)
                ),
                (
                    "LifeLeechBasedOnFireDamage".into(),
                    ModKind::Flag,
                    ModValue::Bool(true)
                ),
            ]
        );
    }

    #[test]
    fn stats_carry_keyword_flags_several_tags_and_wrapper_tags_in_order() {
        static HANDLER: Mods<2> = Mods([
            stat("Damage")
                .inc(num())
                .keyword(KeywordFlags::SPELL)
                .tag(while_("Readied"))
                .tags(&[global(), while_("Empowered")]),
            stat("Speed")
                .flag_value(num())
                .tags(&[global()])
                .inside_with("MinionModifier", &[while_("Readied"), global()])
                .wrapper_flags(ModFlags::HIT),
        ]);
        let mods = apply(&HANDLER, "4", &mut RequestBudget::default())
            .unwrap()
            .mods
            .unwrap();
        let tag = |literal: TagLit| literal.tag(&Args::special(&[]), &ParserTables::default());
        let [readied, everywhere, empowered] =
            [while_("Readied"), global(), while_("Empowered")].map(|t| tag(t).unwrap());
        assert_eq!(mods[0].keyword_flags, KeywordFlags::SPELL);
        assert_eq!(
            mods[0].tags.to_vec(),
            [readied.clone(), everywhere.clone(), empowered]
        );
        assert_eq!(
            (mods[1].kind, mods[1].flags, mods[1].keyword_flags),
            (ModKind::List, ModFlags::HIT, KeywordFlags::empty())
        );
        assert_eq!(mods[1].tags.to_vec(), [readied, everywhere.clone()]);
        let ModValue::Table(wrapped) = &mods[1].value else {
            panic!("MinionModifier holds a table");
        };
        let inner = wrapped.nested_mod().unwrap();
        assert_eq!(
            (
                inner.kind,
                inner.value.clone(),
                inner.flags,
                inner.tags.to_vec()
            ),
            (
                ModKind::Flag,
                ModValue::Number(4.0),
                ModFlags::empty(),
                vec![everywhere]
            )
        );
    }

    #[test]
    fn field_values_a_mod_from_a_tag_field_and_neg_negates_it_as_lua_does() {
        let five = Arg::Number(5.0);
        let scaled = field(Field::Times(Source::First, 0.01));
        assert_eq!(value(scaled, five).unwrap(), ModValue::Number(0.05));
        assert_eq!(value(scaled.neg(), five).unwrap(), ModValue::Number(-0.05));
        let word = field(Field::Upper("", Source::First, ""));
        let fire = Arg::Text(b"fire");
        assert_eq!(value(word, fire).unwrap(), ModValue::Str("Fire".into()));
        assert!(matches!(value(word.neg(), fire), Err(HandlerError::Lua)));
        let digits = value(word.neg(), Arg::Text(b"12")).unwrap();
        assert_eq!(digits, ModValue::Number(-12.0));
        let yes = field(Field::Bool(true));
        assert_eq!(value(yes, five).unwrap(), ModValue::Bool(true));
        assert!(matches!(value(yes.neg(), five), Err(HandlerError::Lua)));
        let nil = field(Field::ToNumber(Source::First));
        assert!(matches!(
            value(nil, fire),
            Err(HandlerError::Unrepresentable)
        ));
        assert!(matches!(value(nil.neg(), fire), Err(HandlerError::Lua)));
        let list = field(Field::Strs(&["a"]));
        let ModValue::Table(items) = value(list, five).unwrap() else {
            panic!("a list field is a table value");
        };
        let first = TableKey::Int(IntKey::try_from(1).unwrap());
        assert_eq!(items.get(&first), Some(&ModValue::Str("a".into())));
        assert!(matches!(
            value(list.neg(), five),
            Err(HandlerError::Unrepresentable)
        ));
    }

    #[test]
    fn list_builds_a_list_mod_of_its_value() {
        let handler =
            Mods([stat("AlternateClassStart").list(field(Field::Upper("", Source::Cap(1), "")))]);
        let got = apply(&handler, "ranger", &mut RequestBudget::default()).unwrap();
        let mods = got.mods.unwrap();
        assert_eq!(
            (mods[0].kind, mods[0].value.clone()),
            (ModKind::List, ModValue::Str("Ranger".into()))
        );
    }

    #[test]
    fn stat_field_names_a_mod_from_a_string_field_only() {
        let named = Mods([stat_field(Field::Concat(&[
            Field::Upper("", Source::Cap(1), "Can"),
            Field::Camel(Source::Cap(2)),
        ]))
        .flag()]);
        let tables = ParserTables::default();
        let mut budget = RequestBudget::default();
        let mut cx = HandlerCx {
            budget: &mut budget,
            tables: &tables,
            gems: &GemData::default(),
        };
        let captures = [text("cold"), text("heavy stun")];
        let got = named.apply(&Args::special(&captures), &mut cx).unwrap();
        assert_eq!(got.mods.unwrap()[0].name.to_pob(), "ColdCanHeavyStun");
        let number = Mods([stat_field(Field::Num(1.0)).flag()]);
        let got = number.apply(&Args::special(&captures), &mut cx);
        assert!(matches!(got, Err(HandlerError::Unrepresentable)));
    }

    #[test]
    fn source_sets_the_mod_source_and_leaves_its_wrapper_without() {
        let handler = Mods([
            stat("ArmourDefense").max(num()).source("Armour Mastery"),
            stat("Life")
                .base(num())
                .source("Mastery")
                .inside("MinionModifier"),
            stat("Mana").base(num()),
        ]);
        let mods = apply(&handler, "5", &mut RequestBudget::default())
            .unwrap()
            .mods
            .unwrap();
        assert_eq!(mods[0].source, Some(ModSource::new("Armour Mastery")));
        assert_eq!(mods[1].source, None);
        let ModValue::Table(wrapped) = &mods[1].value else {
            panic!("MinionModifier holds a table");
        };
        let inner = wrapped.nested_mod().unwrap();
        assert_eq!(inner.source, Some(ModSource::new("Mastery")));
        assert_eq!(mods[2].source, None);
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
    fn table_fields_list_tables_wrapper_fields_and_nested_lists_build_as_pob_does() {
        use Field::{Arg as Param, Bool, GemId, List, Num as Number, SkillType, Str, Table};
        static HANDLER: Mods<3> = Mods([
            stat("JewelData").list(field(Table(&[
                ("key", Str("fromNothingKeystone")),
                ("value", Param(Source::Cap(2))),
                ("skill", GemId(Source::Cap(2))),
                ("to", List(&[Str("Notable"), Str("Normal")])),
                ("gone", Param(Source::Cap(9))),
            ]))),
            (stat("Speed").inc(num()).flags(ModFlags::CAST)).inside_table(
                "ExtraAura",
                &[("onlyAllies", Bool(true))],
                &[while_("Phasing")],
            ),
            stat("CritMultiplier").inc(num()).tags(&[
                table(&[
                    ("type", Str("DistanceRamp")),
                    (
                        "ramp",
                        List(&[
                            List(&[Number(35.0), Number(0.0)]),
                            List(&[Number(70.0), Number(1.0)]),
                        ]),
                    ),
                ]),
                table(&[
                    ("type", Str("SkillType")),
                    (
                        "skillTypeList",
                        List(&[SkillType("Storm"), SkillType("Plant")]),
                    ),
                ]),
            ]),
        ]);
        let mut tables = ParserTables::default();
        let skill_types = [("Storm".into(), 254), ("Plant".into(), 270)];
        tables
            .enums
            .insert("SkillType".into(), skill_types.into_iter().collect());
        let gem = "Metadata/Items/Gems/SkillGemConductivity";
        tables.gem_id_lookup.insert("ruby".into(), gem.into());
        let mut budget = RequestBudget::default();
        let mut cx = HandlerCx {
            budget: &mut budget,
            tables: &tables,
            gems: &GemData::default(),
        };
        let captures = [text("7"), text("ruby")];
        let got = HANDLER.apply(&Args::special(&captures), &mut cx).unwrap();
        let want = pob(r##"[
            {"flags":0,"keywordFlags":0,"name":"JewelData","type":"LIST",
             "value":{"key":"fromNothingKeystone","value":"ruby",
                      "skill":"Metadata/Items/Gems/SkillGemConductivity","to":["Notable","Normal"]}},
            {"flags":0,"keywordFlags":0,"name":"ExtraAura","type":"LIST",
             "value":{"mod":{"flags":16,"keywordFlags":0,"name":"Speed","type":"INC","value":7},
                      "onlyAllies":true},
             "#1":{"type":"Condition","var":"Phasing"}},
            {"flags":0,"keywordFlags":0,"name":"CritMultiplier","type":"INC","value":7,
             "#1":{"type":"DistanceRamp","ramp":[[35,0],[70,1]]},
             "#2":{"type":"SkillType","skillTypeList":[254,270]}}
        ]"##);
        assert_eq!(got.mods, Some(want));
        let empty = field(Table(&[("gone", Param(Source::Cap(9)))]));
        let empty = empty.value(&Args::special(&captures), &tables).unwrap();
        assert_eq!(empty, ModValue::Table(LuaTable::new()));
        let unknown = [text("7"), text("nothing")];
        let lookup = field(GemId(Source::Cap(2))).value(&Args::special(&unknown), &tables);
        assert!(matches!(lookup, Err(HandlerError::Unrepresentable)));
    }

    #[test]
    fn mods_name_from_a_number_raises() {
        let tables = ParserTables::default();
        let mut budget = RequestBudget::default();
        let mut cx = HandlerCx {
            budget: &mut budget,
            tables: &tables,
            gems: &GemData::default(),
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

    /// The mods of `handler` for the special captures `captures`.
    fn special<const N: usize>(
        handler: &Mods<N>,
        captures: &[&str],
    ) -> Result<Vec<Modifier>, HandlerError> {
        let tables = ParserTables::default();
        let mut cx = HandlerCx {
            budget: &mut RequestBudget::default(),
            tables: &tables,
            gems: &GemData::default(),
        };
        let captures: Vec<_> = captures.iter().map(|capture| text(capture)).collect();
        let got = handler.apply(&Args::special(&captures), &mut cx)?;
        Ok(got.mods.unwrap())
    }

    #[test]
    fn convert_names_its_mod_from_two_parameters_first_letters_upper() {
        let handler = Mods([convert(Source::Cap(2), Source::Cap(3), num())]);
        let got = special(&handler, &["40", "physical", "Fire"]).unwrap();
        let want = pob(
            r#"[{"flags":0,"keywordFlags":0,"name":"PhysicalDamageConvertToFire",
            "type":"BASE","value":40}]"#,
        );
        assert_eq!(got, want);
        let empty = special(&handler, &["40", "", "cold"]).unwrap();
        assert_eq!(empty[0].name.to_pob(), "DamageConvertToCold");
        let nil = special(&handler, &["40", "physical"]);
        assert!(matches!(nil, Err(HandlerError::Lua)), "{nil:?}");
        let number = Mods([convert(Source::First, Source::Cap(2), num())]);
        let number = special(&number, &["40", "cold"]);
        assert!(matches!(number, Err(HandlerError::Lua)), "{number:?}");
    }

    #[test]
    fn per_tags_a_multiplier_with_its_actor_div_and_limits_leaving_nil_out() {
        let handler = Mods([
            stat("Life").base(num()).tag(per("Rage").tag()),
            (stat("Life").base(num())).tag(
                per("Rage")
                    .div(Field::ToNumber(Source::Cap(2)))
                    .limit(Field::Num(5.0))
                    .tag(),
            ),
            stat("Life")
                .base(num())
                .tag(per("Rage").div(Field::ToNumber(Source::Cap(9))).tag()),
            stat("Life")
                .base(num())
                .tag(per("Rage").actor("enemy").limit_total().tag()),
        ]);
        let got = special(&handler, &["3", "10"]).unwrap();
        let want = pob(r##"[
            {"flags":0,"keywordFlags":0,"name":"Life","type":"BASE","value":3,
             "#1":{"type":"Multiplier","var":"Rage"}},
            {"flags":0,"keywordFlags":0,"name":"Life","type":"BASE","value":3,
             "#1":{"type":"Multiplier","var":"Rage","div":10,"limit":5}},
            {"flags":0,"keywordFlags":0,"name":"Life","type":"BASE","value":3,
             "#1":{"type":"Multiplier","var":"Rage"}},
            {"flags":0,"keywordFlags":0,"name":"Life","type":"BASE","value":3,
             "#1":{"type":"Multiplier","var":"Rage","actor":"enemy","limitTotal":true}}
        ]"##);
        assert_eq!(got, want);
    }

    #[test]
    fn gain_as_between_and_gapped_name_mods_and_hide_tags_behind_a_nil_slot() {
        const TAGS: &[TagLit] = &[while_("Ignited"), global()];
        let handler = Mods([
            gain_as("Physical", "Cold", num()),
            gain_as("", "Fire", num()).tags(TAGS).gapped(),
            stat_between(Source::Cap(2), "ResConvertTo", Source::Cap(3)).base(num()),
            stat("Life").base(num()).gapped(),
        ]);
        let got = special(&handler, &["7", "fire", "Cold"]).unwrap();
        let want = pob(r##"[
            {"flags":0,"keywordFlags":0,"name":"PhysicalDamageGainAsCold","type":"BASE","value":7},
            {"flags":0,"keywordFlags":0,"name":"DamageGainAsFire","type":"BASE","value":7,
             "#2":{"type":"Condition","var":"Ignited"},"#3":{"type":"Global"}},
            {"flags":0,"keywordFlags":0,"name":"FireResConvertToCold","type":"BASE","value":7},
            {"flags":0,"keywordFlags":0,"name":"Life","type":"BASE","value":7}
        ]"##);
        assert_eq!(got, want);
        assert!(got[1].is_gapped() && got[1].visible().is_empty());
        assert!(!got[3].is_gapped());
    }

    #[test]
    fn per_global_limit_tags_the_limit_and_its_key_leaving_a_nil_limit_out() {
        let handler = Mods([
            stat("Armour").base(num()).tag(
                per("WarcryPower")
                    .global_limit(Field::ToNumber(Source::Cap(2)), "WarningCall")
                    .tag(),
            ),
            stat("Armour").base(num()).tag(
                per("WarcryPower")
                    .global_limit(Field::ToNumber(Source::Cap(9)), "WarningCall")
                    .tag(),
            ),
        ]);
        let got = special(&handler, &["25", "100"]).unwrap();
        let want = pob(r##"[
            {"flags":0,"keywordFlags":0,"name":"Armour","type":"BASE","value":25,
             "#1":{"type":"Multiplier","var":"WarcryPower","globalLimit":100,
                   "globalLimitKey":"WarningCall"}},
            {"flags":0,"keywordFlags":0,"name":"Armour","type":"BASE","value":25,
             "#1":{"type":"Multiplier","var":"WarcryPower","globalLimitKey":"WarningCall"}}
        ]"##);
        assert_eq!(got, want);
    }
}
