//! Handlers built from values instead of code: a list of mods PoB's `mod` builds from the
//! function's first argument, and tag tables read from the arguments (design note 0007 §7.2).

// Behaviour reference: Modules/ModTools.lua modLib.createMod, and Modules/ModParser.lua `mod`
// and the specialModList functions of the form `function(num) return { mod(…) } end` @ 868135ae

mod tags;

use tc_core::ParseResult;
use tc_core::calc::pob_math::lua::{Scalar, tonumber};
use tc_core::canon::CanonValue;
use tc_core::model::{KeywordFlags, ModFlags, ModKind, ModName, ModValue, Modifier, Tag};

use super::{Arg, Args, HandlerCx, HandlerError, SpecialHandler};
use crate::pipeline::mod_bytes;
use crate::tag::lua_tag;

pub(crate) use tags::{Field, Source, Tags};

/// The function's first parameter, `num`, as a mod value: negated, `-num`, when `negate`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Num {
    negate: bool,
}

/// `num`.
pub(crate) const fn num() -> Num {
    Num { negate: false }
}

impl Num {
    /// `-num`.
    pub(crate) const fn neg(self) -> Self {
        Self {
            negate: !self.negate,
        }
    }

    /// The value for `args`: `num` is passed on as it is; `-num` coerces a string as Lua's
    /// arithmetic does and raises on anything else.
    fn value(self, args: &Args<'_>) -> Result<ModValue, HandlerError> {
        let first = args.first();
        if !self.negate {
            return match first {
                Arg::Number(number) => Ok(ModValue::Number(number)),
                Arg::Text(text) => (str::from_utf8(text))
                    .map(|text| ModValue::Str(text.into()))
                    .map_err(|_| HandlerError::Unrepresentable),
                Arg::Nil => Err(HandlerError::Unrepresentable),
            };
        }
        let number = match first {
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
}

/// `{ type = "Condition", var = var }`.
pub(crate) const fn while_(var: &'static str) -> TagLit {
    TagLit::Condition(var)
}

/// `{ type = "Global" }`.
pub(crate) const fn global() -> TagLit {
    TagLit::Global
}

impl TagLit {
    fn tag(self) -> Option<Tag> {
        let kind = |kind: &str| ("type", CanonValue::Str(kind.into()));
        match self {
            Self::Condition(var) => {
                lua_tag([kind("Condition"), ("var", CanonValue::Str(var.into()))])
            }
            Self::Global => lua_tag([kind("Global")]),
        }
    }
}

/// A mod name awaiting its type and value.
#[derive(Clone, Copy, Debug)]
pub(crate) struct StatName(&'static str);

/// `mod(name, …)`.
pub(crate) const fn stat(name: &'static str) -> StatName {
    StatName(name)
}

impl StatName {
    const fn of(self, kind: ModKind, value: Num) -> Stat {
        Stat {
            name: self.0,
            kind,
            value,
            flags: ModFlags::empty(),
            tag: None,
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
}

/// One `mod(name, type, value, nil, flags, 0, tag)` of a handler.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Stat {
    name: &'static str,
    kind: ModKind,
    value: Num,
    flags: ModFlags,
    tag: Option<TagLit>,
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

    fn build(self, args: &Args<'_>) -> Result<Modifier, HandlerError> {
        let tags = match self.tag {
            Some(tag) => Box::from([tag.tag().ok_or(HandlerError::Unrepresentable)?]),
            None => Box::default(),
        };
        Ok(Modifier {
            name: ModName::from_pob(self.name),
            kind: self.kind,
            value: self.value.value(args)?,
            flags: self.flags,
            keyword_flags: KeywordFlags::empty(),
            source: None,
            tags,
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
            let modifier = stat.build(args)?;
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
