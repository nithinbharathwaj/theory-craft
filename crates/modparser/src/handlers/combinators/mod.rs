//! Handlers built from values instead of code: a list of mods PoB's `mod` builds from the
//! function's first argument, and tag tables read from the arguments (design note 0007 §7.2).

// Behaviour reference: Modules/ModTools.lua modLib.createMod, and Modules/ModParser.lua `mod`
// and the specialModList functions of the form `function(num) return { mod(…) } end` @ 868135ae

mod tags;

use tc_core::ParseResult;
use tc_core::calc::pob_math::lua::{Scalar, tonumber};
use tc_core::canon::CanonValue;
use tc_core::model::{KeywordFlags, LuaTable, ModFlags, ModKind, ModName, ModValue, Modifier, Tag};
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
    fn value(self, args: &Args<'_>) -> Result<ModValue, HandlerError> {
        let arg = match self.source {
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
        let number = match arg {
            Arg::Number(number) => Some(number),
            Arg::Text(text) => tonumber(Scalar::String(text)),
            Arg::Nil => None,
        };
        number
            .map(|number| ModValue::Number(-number))
            .ok_or(HandlerError::Lua)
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
    fn tag(self, args: &Args<'_>, tables: &ParserTables) -> Result<Tag, HandlerError> {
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

/// One `mod(name, type, value, nil, flags, 0, tag)` of a handler, possibly inside
/// `mod(wrapper, "LIST", { mod = … })`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Stat {
    name: Name,
    kind: ModKind,
    value: Num,
    flags: ModFlags,
    tag: Option<TagLit>,
    inside: Option<&'static str>,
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

    fn build(self, args: &Args<'_>, cx: &mut HandlerCx<'_>) -> Result<Modifier, HandlerError> {
        let tags = match self.tag {
            Some(tag) => Box::from([tag.tag(args, cx.tables)?]),
            None => Box::default(),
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
            value: self.value.value(args)?,
            flags: self.flags,
            keyword_flags: KeywordFlags::empty(),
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
