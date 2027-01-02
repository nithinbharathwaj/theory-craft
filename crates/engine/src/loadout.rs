// Behaviour reference: Modules/CalcSetup.lua calcs.initEnv § weapon data (lines 2295-2329),
// Classes/Item.lua ItemClass:BuildModListForSlotNum § weaponData (lines 2747-2790) @ 60e8e7c4

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Held {
    pub(crate) kind: Box<str>,
    pub(crate) weapon: Option<WeaponTraits>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct WeaponTraits {
    pub(crate) counts_as_all_1h: bool,
    pub(crate) counts_as_dual_wielding: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Worn {
    Helmet,
    BodyArmour,
    Gloves,
    Boots,
}

impl Worn {
    pub(crate) const ALL: [Self; 4] = [Self::Helmet, Self::BodyArmour, Self::Gloves, Self::Boots];

    pub(crate) const fn slot(self) -> &'static str {
        match self {
            Self::Helmet => "Helmet",
            Self::BodyArmour => "Body Armour",
            Self::Gloves => "Gloves",
            Self::Boots => "Boots",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Loadout {
    pub(crate) main_hand: Option<Held>,
    pub(crate) off_hand: Option<Held>,
    pub(crate) worn: Vec<Worn>,
}

impl Loadout {
    pub(crate) fn wears(&self, slot: Worn) -> bool {
        self.worn.contains(&slot)
    }

    pub(crate) fn heap_bytes(&self) -> usize {
        let kind = |held: &Option<Held>| held.as_ref().map_or(0, |held| held.kind.len());
        kind(&self.main_hand)
            .saturating_add(kind(&self.off_hand))
            .saturating_add(self.worn.len().saturating_mul(size_of::<Worn>()))
    }
}
