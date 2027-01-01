// Behaviour reference: src/Modules/CalcSetup.lua calcs.initEnv (env.player.itemList, lines
// 1300-1302, 1462-1521); src/Classes/ModStore.lua ModStoreClass:EvalMod § ItemCondition
// (lines 800-855); src/Classes/Item.lua ItemClass:FindModifierSubstring @ 868135ae

use std::sync::Arc;

use tc_core::budget::Counter;
use tc_core::model::{ModValue, Modifier, TagKind};
use tc_data::ItemBase;
use tc_item::{Item, Rarity};
use tc_moddb::{EquippedItem, ItemList};

use crate::{ActorRef, CalcError, DiagnosticKind, StageCtx};

const SEARCH: &str = "items.condition_search";

#[derive(Debug)]
struct Listed {
    name: Box<str>,
    rarity: Rarity,
    corrupted: bool,
    jewel: bool,
}

impl EquippedItem for Listed {
    fn name(&self) -> &str {
        &self.name
    }

    fn rarity(&self) -> Option<&str> {
        Some(self.rarity.name())
    }

    fn is_corrupted(&self) -> bool {
        self.corrupted
    }

    fn is_jewel(&self) -> bool {
        self.jewel
    }

    fn has_mod_text(&self, _: &str, _: &str) -> bool {
        false
    }
}
pub(super) fn is_listed(base: &ItemBase) -> bool {
    base.flask.is_none() && base.charm.is_none()
}
pub(super) fn set_item_list<'e>(
    ctx: &mut StageCtx<'_>,
    actor: ActorRef,
    equipped: impl ExactSizeIterator<Item = (&'static str, &'e Item, &'e ItemBase)>,
) -> Result<(), CalcError> {
    ctx.charge_iter(equipped.len())?;
    let mut list = ItemList::default();
    for (slot, item, base) in equipped.filter(|(_, _, base)| is_listed(base)) {
        let entry = size_of::<(Box<str>, Box<str>, Arc<dyn EquippedItem>)>();
        let shared = size_of::<Listed>().saturating_add(2 * size_of::<usize>());
        let text = item.name.len().saturating_add(2 * slot.len());
        ctx.reserve_bytes(entry.saturating_add(shared).saturating_add(text))?;
        let listed = Listed {
            name: item.name.clone(),
            rarity: item.rarity,
            corrupted: item.state.corrupted,
            jewel: &*base.kind == "Jewel",
        };
        list.insert(slot.into(), Arc::new(listed));
    }
    ctx.set_items(actor, list)
}
pub(super) fn report_searches(ctx: &mut StageCtx<'_>, actor: ActorRef) -> Result<(), CalcError> {
    let mut store = Some(ctx.state().mod_db(actor)?);
    let found = ctx.query(|world, budget| {
        while let Some(at) = store {
            for (_, bucket) in world.buckets(at)? {
                for modifier in bucket {
                    budget.charge_iter(Counter::ModEvals, 1)?;
                    if searches_items(modifier) {
                        return Ok(true);
                    }
                }
            }
            store = world.parent_of(at)?;
        }
        Ok(false)
    })?;
    if found {
        ctx.diagnose(DiagnosticKind::Unsupported { mechanic: SEARCH })?;
    }
    Ok(())
}

fn searches_items(modifier: &Modifier) -> bool {
    let mut next = Some(modifier);
    while let Some(modifier) = next {
        let searched = modifier.tags.iter().any(|tag| {
            matches!(&tag.kind, TagKind::ItemCondition(condition) if condition.search.is_some())
        });
        if searched {
            return true;
        }
        next = match &modifier.value {
            ModValue::Table(table) => table.nested_mod(),
            _ => None,
        };
    }
    false
}
