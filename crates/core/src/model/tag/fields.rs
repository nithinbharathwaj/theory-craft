//! Reading a tag table into a typed payload field by field, exactly or not at all, and writing
//! it back.
//!
//! A read fails with the name of the first field that does not fit: a wrong Lua type, a switch
//! that is not `true`, both halves of an either/or pair, or a field the payload does not have.

use crate::model::tag::payload::{ActorLink, Amount, Limit, LimitMode, Number, Numeral, OneOrList};
use crate::model::{LuaTable, ModValue, OutputName, TableKey, VarId};

/// The first field of a tag table that does not fit the typed payload.
pub(super) type Misfit = Box<str>;

fn key(name: &str) -> TableKey {
    TableKey::Str(name.into())
}

/// The fields of a tag table not read yet.
pub(super) struct Reader(LuaTable);

impl Reader {
    /// A reader over a tag table without its `type`.
    pub(super) fn new(mut table: LuaTable) -> Self {
        table.remove(&key("type"));
        Self(table)
    }

    fn take(&mut self, name: &str) -> Option<ModValue> {
        self.0.remove(&key(name))
    }

    /// A field read by `item`.
    pub(super) fn field<T>(
        &mut self,
        name: &str,
        item: impl FnOnce(&ModValue) -> Option<T>,
    ) -> Result<Option<T>, Misfit> {
        match self.take(name) {
            None => Ok(None),
            Some(value) => Ok(Some(item(&value).ok_or(name)?)),
        }
    }

    /// A Lua number, or a string that is a [`Numeral`].
    pub(super) fn number(&mut self, name: &str) -> Result<Option<Number>, Misfit> {
        match self.take(name) {
            None => Ok(None),
            Some(value) => Ok(Some(number(&value).ok_or(name)?)),
        }
    }

    pub(super) fn name<T>(&mut self, name: &str, make: fn(&str) -> T) -> Result<Option<T>, Misfit> {
        match self.take(name) {
            None => Ok(None),
            Some(ModValue::Str(s)) => Ok(Some(make(&s))),
            Some(_) => Err(name.into()),
        }
    }

    /// A switch is absent (`false`) or `true`; PoB reads anything else as a Lua truth value,
    /// which the payload cannot hold.
    pub(super) fn switch(&mut self, name: &str) -> Result<bool, Misfit> {
        match self.take(name) {
            None => Ok(false),
            Some(ModValue::Bool(true)) => Ok(true),
            Some(_) => Err(name.into()),
        }
    }

    pub(super) fn actor(&mut self, name: &str) -> Result<Option<ActorLink>, Misfit> {
        match self.name(name, ActorLink::from_pob)? {
            None => Ok(None),
            Some(Some(actor)) => Ok(Some(actor)),
            Some(None) => Err(name.into()),
        }
    }

    /// `one` or `list` (a sequence of strings), never both.
    pub(super) fn one_or_list<T>(
        &mut self,
        one: &str,
        list: &str,
        make: fn(&str) -> T,
    ) -> Result<Option<OneOrList<T>>, Misfit> {
        self.one_or_list_of(one, list, |value| text(value).map(make))
    }

    /// `one` or `list`, never both, each item read by `item`.
    pub(super) fn one_or_list_of<T>(
        &mut self,
        one: &str,
        list: &str,
        item: impl Fn(&ModValue) -> Option<T>,
    ) -> Result<Option<OneOrList<T>>, Misfit> {
        let single = self.field(one, &item)?;
        let items = match self.take(list) {
            None => None,
            Some(ModValue::Table(table)) => Some(sequence(&table, item).ok_or(list)?),
            Some(_) => return Err(list.into()),
        };
        match (single, items) {
            (Some(_), Some(_)) => Err(list.into()),
            (single, items) => Ok(single.map(OneOrList::One).or(items.map(OneOrList::List))),
        }
    }

    pub(super) fn vars(&mut self) -> Result<Option<OneOrList<VarId>>, Misfit> {
        self.one_or_list("var", "varList", VarId::from_pob)
    }

    pub(super) fn stats(&mut self) -> Result<Option<OneOrList<OutputName>>, Misfit> {
        self.one_or_list("stat", "statList", OutputName::from_pob)
    }

    /// A number in `value` or a multiplier in `var`, never both.
    pub(super) fn amount(&mut self, value: &str, var: &str) -> Result<Option<Amount>, Misfit> {
        match (self.number(value)?, self.name(var, VarId::from_pob)?) {
            (Some(_), Some(_)) => Err(var.into()),
            (Some(x), None) => Ok(Some(Amount::Value(x))),
            (None, Some(v)) => Ok(Some(Amount::Var(v))),
            (None, None) => Ok(None),
        }
    }

    /// `limit` or `limitVar`, with at most one of `limitTotal` and `limitNegTotal`.
    pub(super) fn limit(&mut self) -> Result<Option<Limit>, Misfit> {
        let amount = self.amount("limit", "limitVar")?;
        let total = self.switch("limitTotal")?;
        let neg_total = self.switch("limitNegTotal")?;
        let mode = match (total, neg_total) {
            (false, false) => LimitMode::Cap,
            (true, false) => LimitMode::Total,
            (false, true) => LimitMode::NegTotal,
            (true, true) => return Err("limitNegTotal".into()),
        };
        match amount {
            Some(amount) => Ok(Some(Limit { amount, mode })),
            None if mode == LimitMode::Cap => Ok(None),
            None if total => Err("limitTotal".into()),
            None => Err("limitNegTotal".into()),
        }
    }

    /// Fails with the first field nothing read.
    pub(super) fn finish(self) -> Result<(), Misfit> {
        match self.0.iter().next() {
            Some((TableKey::Str(name), _)) => Err(name.clone()),
            Some((TableKey::Int(k), _)) => Err(format!("#{}", k.get()).into()),
            None if self.0.nested_mod().is_some() => Err("mod".into()),
            None => Ok(()),
        }
    }
}

/// A sequence: keys exactly `1..n`, every value read by `item`, and no nested mod.
pub(super) fn sequence<T>(
    table: &LuaTable,
    item: impl Fn(&ModValue) -> Option<T>,
) -> Option<Vec<T>> {
    if table.nested_mod().is_some() {
        return None;
    }
    table
        .iter()
        .zip(1..)
        .map(|((key, value), index)| match key {
            TableKey::Int(k) if k.get() == index => item(value),
            _ => None,
        })
        .collect()
}

/// A Lua string.
pub(super) fn text(value: &ModValue) -> Option<&str> {
    match value {
        ModValue::Str(s) => Some(&**s),
        _ => None,
    }
}

/// A Lua number, or a string that is a [`Numeral`]; `None` for any other value.
pub(super) fn number(value: &ModValue) -> Option<Number> {
    match value {
        ModValue::Number(x) => Some(Number::Value(*x)),
        ModValue::Str(text) => Numeral::new(text).map(Number::Numeral),
        _ => None,
    }
}

/// The Lua value of a numeric field.
pub(super) fn number_value(number: &Number) -> ModValue {
    match number {
        Number::Value(x) => ModValue::Number(*x),
        Number::Numeral(numeral) => ModValue::Str(numeral.as_str().into()),
    }
}

/// A missing required field.
pub(super) fn required<T>(value: Option<T>, name: &str) -> Result<T, Misfit> {
    value.ok_or_else(|| name.into())
}

/// A tag table being written; the inverse of [`Reader`].
pub(super) struct Writer(LuaTable);

impl Writer {
    pub(super) fn new(kind: &str) -> Self {
        let mut table = LuaTable::new();
        table.insert_field("type", ModValue::Str(kind.into()));
        Self(table)
    }

    pub(super) fn number(&mut self, name: &'static str, value: Option<&Number>) {
        if let Some(number) = value {
            self.0.insert_field(name, number_value(number));
        }
    }

    pub(super) fn name(&mut self, name: &'static str, value: Option<&str>) {
        if let Some(s) = value {
            self.0.insert_field(name, ModValue::Str(s.into()));
        }
    }

    pub(super) fn value(&mut self, name: &'static str, value: ModValue) {
        self.0.insert_field(name, value);
    }

    pub(super) fn switch(&mut self, name: &'static str, on: bool) {
        if on {
            self.0.insert_field(name, ModValue::Bool(true));
        }
    }

    pub(super) fn actor(&mut self, name: &'static str, actor: Option<ActorLink>) {
        self.name(name, actor.map(ActorLink::pob_name));
    }

    pub(super) fn one_or_list<T>(
        &mut self,
        one: &'static str,
        list: &'static str,
        value: Option<&OneOrList<T>>,
        name: fn(&T) -> &str,
    ) {
        self.one_or_list_of(one, list, value, |item| ModValue::Str(name(item).into()));
    }

    /// `one` or `list`, each item written by `item`.
    pub(super) fn one_or_list_of<T>(
        &mut self,
        one: &'static str,
        list: &'static str,
        value: Option<&OneOrList<T>>,
        item: impl Fn(&T) -> ModValue,
    ) {
        match value {
            None => {}
            Some(OneOrList::One(single)) => self.0.insert_field(one, item(single)),
            Some(OneOrList::List(items)) => {
                let table = LuaTable::sequence(items.iter().map(item));
                self.0.insert_field(list, ModValue::Table(table));
            }
        }
    }

    pub(super) fn vars(&mut self, vars: Option<&OneOrList<VarId>>) {
        self.one_or_list("var", "varList", vars, VarId::pob_name);
    }

    pub(super) fn stats(&mut self, stats: &OneOrList<OutputName>) {
        self.one_or_list("stat", "statList", Some(stats), OutputName::pob_name);
    }

    pub(super) fn amount(
        &mut self,
        value: &'static str,
        var: &'static str,
        amount: Option<&Amount>,
    ) {
        match amount {
            None => {}
            Some(Amount::Value(x)) => self.number(value, Some(x)),
            Some(Amount::Var(v)) => self.name(var, Some(v.pob_name())),
        }
    }

    pub(super) fn limit(&mut self, limit: Option<&Limit>) {
        let Some(limit) = limit else { return };
        self.amount("limit", "limitVar", Some(&limit.amount));
        self.switch("limitTotal", limit.mode == LimitMode::Total);
        self.switch("limitNegTotal", limit.mode == LimitMode::NegTotal);
    }

    pub(super) fn finish(self) -> LuaTable {
        self.0
    }
}
