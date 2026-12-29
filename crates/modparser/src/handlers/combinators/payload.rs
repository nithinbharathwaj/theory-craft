//! `LIST` mods whose value is a table a handler computes, such as `ExtraSkill` and
//! `GemProperty` payloads.

// Behaviour reference: Modules/ModTools.lua modLib.createMod, as `mod(name, "LIST", { … }, …)`
// calls it @ 868135ae

use tc_core::canon::IntKey;
use tc_core::model::{
    HiddenTags, KeywordFlags, LuaTable, ModFlags, ModKind, ModName, ModValue, Modifier, TableKey,
    Tag,
};

use super::super::{HandlerCx, HandlerError};
use crate::pipeline::mod_bytes;

/// The table literal `{ key = value, … }`; a `None` value is `nil`, which the table leaves out.
pub(crate) fn fields<'a>(
    fields: impl IntoIterator<Item = (&'a str, Option<ModValue>)>,
) -> Result<LuaTable, HandlerError> {
    let mut table = LuaTable::new();
    for (key, value) in fields {
        if let Some(value) = value {
            (table.insert(TableKey::Str(key.into()), value))
                .map_err(|_| HandlerError::Unrepresentable)?;
        }
    }
    Ok(table)
}

/// The table literal `{ items[1], items[2], … }`.
pub(crate) fn sequence(
    items: impl IntoIterator<Item = ModValue>,
) -> Result<LuaTable, HandlerError> {
    let mut table = LuaTable::new();
    for (index, item) in (1..).zip(items) {
        let key = IntKey::try_from(index).map_err(|_| HandlerError::Unrepresentable)?;
        (table.insert(TableKey::Int(key), item)).map_err(|_| HandlerError::Unrepresentable)?;
    }
    Ok(table)
}

/// `mod(name, "LIST", value, tags…)`, charged to the budget.
pub(crate) fn list_mod(
    name: &'static str,
    value: LuaTable,
    tags: Box<[Tag]>,
    cx: &mut HandlerCx<'_>,
) -> Result<Modifier, HandlerError> {
    let modifier = Modifier {
        name: ModName::from_pob(name),
        kind: ModKind::List,
        value: ModValue::Table(value),
        flags: ModFlags::empty(),
        keyword_flags: KeywordFlags::empty(),
        source: None,
        tags,
        hidden_tags: HiddenTags::default(),
        source_slot: None,
        parsed_line: None,
    };
    cx.budget.reserve_bytes(mod_bytes(&modifier))?;
    Ok(modifier)
}

#[cfg(test)]
mod tests {
    use tc_core::RequestBudget;
    use tc_core::budget::{BudgetLimits, Counter};
    use tc_data::ParserTables;

    use super::*;
    use crate::handlers::GemData;

    #[test]
    fn fields_leave_out_nil_and_sequence_counts_from_one() {
        let table = fields([("level", Some(ModValue::Number(1.0))), ("noSupports", None)]).unwrap();
        let level = TableKey::Str("level".into());
        assert_eq!(table.len(), 1);
        assert_eq!(table.get(&level), Some(&ModValue::Number(1.0)));
        let words = sequence(["a", "b"].map(|word| ModValue::Str(word.into()))).unwrap();
        let second = TableKey::Int(IntKey::try_from(2).unwrap());
        assert_eq!(words.get(&second), Some(&ModValue::Str("b".into())));
        assert_eq!(words.len(), 2);
        let mod_key = fields([("mod", Some(ModValue::Bool(true)))]);
        assert!(matches!(mod_key, Err(HandlerError::Unrepresentable)));
    }

    #[test]
    fn list_mod_charges_the_budget_for_its_bytes() {
        let tables = ParserTables::default();
        let build = |budget: &mut RequestBudget| {
            let mut cx = HandlerCx {
                budget,
                tables: &tables,
                gems: &GemData::default(),
            };
            list_mod("ExtraSkill", LuaTable::new(), Box::default(), &mut cx)
        };
        let built = build(&mut RequestBudget::default()).unwrap();
        let bytes = u64::try_from(mod_bytes(&built)).unwrap();
        let limits = |bytes| BudgetLimits::default().with(Counter::Memory, bytes);
        assert!(build(&mut RequestBudget::new(limits(bytes))).is_ok());
        let short = build(&mut RequestBudget::new(limits(bytes - 1)));
        assert!(matches!(
            short,
            Err(HandlerError::Request(crate::Error::Budget(_)))
        ));
    }
}
