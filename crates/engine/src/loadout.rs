//! The items an actor has equipped, as `doActorAttribsConditions` reads `actor.itemList`.

/// An equipped item: the base name of its slot, such as `Weapon 2`, its base's type, such as
/// `Shield`, and whether its base is a weapon.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct LoadoutItem {
    pub(crate) slot: &'static str,
    pub(crate) kind: Box<str>,
    pub(crate) weapon: bool,
    pub(crate) accuracy: Option<f64>,
}

/// An actor's equipped items in the active weapon set, empty until setup equips any.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Loadout {
    items: Vec<LoadoutItem>,
}

impl Loadout {
    pub(crate) fn new(items: Vec<LoadoutItem>) -> Self {
        Self { items }
    }

    /// The item in the slot whose base name is `slot`, if any.
    pub(crate) fn item(&self, slot: &str) -> Option<&LoadoutItem> {
        self.items.iter().find(|item| item.slot == slot)
    }

    pub(crate) fn heap_bytes(&self) -> usize {
        let items = self.items.iter().map(|item| item.kind.len());
        let item = std::mem::size_of::<LoadoutItem>();
        items
            .sum::<usize>()
            .saturating_add(item.saturating_mul(self.items.len()))
    }
}
