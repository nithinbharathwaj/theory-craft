//! The armour pieces an actor has equipped, as the defence stages read them: PoB's
//! `actor.itemList[slot].armourData` for the slots `calcs.defence` reads.

// Behaviour reference: Modules/CalcDefence.lua calcs.defence § Primary defences, Block;
// Classes/Item.lua ItemClass:GetArmourDataValue @ 868135ae

use tc_core::stats::OutStat;

/// A slot whose item's armour data the defence stages read, in PoB's loop order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ArmourSlot {
    /// `Helmet`.
    Helmet,
    /// `Gloves`.
    Gloves,
    /// `Boots`.
    Boots,
    /// `Body Armour`.
    BodyArmour,
    /// `Weapon 2`, the off hand of the active weapon set.
    OffHand,
}

impl ArmourSlot {
    /// Every slot, in PoB's loop order.
    pub const ALL: [Self; 5] = [
        Self::Helmet,
        Self::Gloves,
        Self::Boots,
        Self::BodyArmour,
        Self::OffHand,
    ];

    /// The slot's name in PoB's item list.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Helmet => "Helmet",
            Self::Gloves => "Gloves",
            Self::Boots => "Boots",
            Self::BodyArmour => "Body Armour",
            Self::OffHand => "Weapon 2",
        }
    }

    /// The slot PoB's item list names `name`, if the defence stages read it.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|slot| slot.name() == name)
    }

    fn index(self) -> usize {
        match self {
            Self::Helmet => 0,
            Self::Gloves => 1,
            Self::Boots => 2,
            Self::BodyArmour => 3,
            Self::OffHand => 4,
        }
    }
}

/// One of the four defences an armour piece has.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Defence {
    /// Armour.
    Armour,
    /// Evasion rating.
    Evasion,
    /// Energy shield.
    EnergyShield,
    /// Ward.
    Ward,
}

impl Defence {
    /// The defence's output.
    #[must_use]
    pub fn output(self) -> OutStat {
        match self {
            Self::Armour => OutStat::Armour,
            Self::Evasion => OutStat::Evasion,
            Self::EnergyShield => OutStat::EnergyShield,
            Self::Ward => OutStat::Ward,
        }
    }

    /// The output of the defence the equipped armour pieces give (`Gear:<defence>`).
    #[must_use]
    pub fn gear_output(self) -> OutStat {
        match self {
            Self::Armour => OutStat::GearArmour,
            Self::Evasion => OutStat::GearEvasion,
            Self::EnergyShield => OutStat::GearEnergyShield,
            Self::Ward => OutStat::GearWard,
        }
    }
}

/// An equipped armour piece's defences at the character's level
/// (`item:GetArmourDataValue(name, level)`), and its block chance.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ArmourPiece {
    /// Armour.
    pub armour: f64,
    /// Evasion rating.
    pub evasion: f64,
    /// Energy shield.
    pub energy_shield: f64,
    /// Ward.
    pub ward: f64,
    /// The block chance, for bases that block.
    pub block_chance: Option<f64>,
}

impl ArmourPiece {
    /// The value of `defence`.
    #[must_use]
    pub fn defence(&self, defence: Defence) -> f64 {
        match defence {
            Defence::Armour => self.armour,
            Defence::Evasion => self.evasion,
            Defence::EnergyShield => self.energy_shield,
            Defence::Ward => self.ward,
        }
    }
}

/// An actor's equipped armour pieces, at most one per [`ArmourSlot`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Armour([Option<ArmourPiece>; 5]);

impl Armour {
    /// Equips `piece` in `slot`, replacing any piece there.
    pub fn equip(&mut self, slot: ArmourSlot, piece: ArmourPiece) {
        if let Some(held) = self.0.get_mut(slot.index()) {
            *held = Some(piece);
        }
    }

    /// The piece in `slot`, if any.
    #[must_use]
    pub fn get(&self, slot: ArmourSlot) -> Option<&ArmourPiece> {
        self.0.get(slot.index()).and_then(Option::as_ref)
    }

    /// Every equipped piece with its slot, in PoB's loop order.
    pub fn iter(&self) -> impl Iterator<Item = (ArmourSlot, &ArmourPiece)> {
        ArmourSlot::ALL
            .into_iter()
            .zip(&self.0)
            .filter_map(|(slot, piece)| Some((slot, piece.as_ref()?)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iter_yields_pieces_in_pob_slot_order_whatever_the_equip_order() {
        let mut armour = Armour::default();
        for (slot, value) in [
            (ArmourSlot::OffHand, 5.0),
            (ArmourSlot::Helmet, 1.0),
            (ArmourSlot::BodyArmour, 4.0),
            (ArmourSlot::Helmet, 2.0),
        ] {
            let piece = ArmourPiece {
                armour: value,
                ..ArmourPiece::default()
            };
            armour.equip(slot, piece);
        }
        let seen: Vec<_> = armour.iter().map(|(slot, p)| (slot, p.armour)).collect();
        assert_eq!(
            seen,
            [
                (ArmourSlot::Helmet, 2.0),
                (ArmourSlot::BodyArmour, 4.0),
                (ArmourSlot::OffHand, 5.0)
            ]
        );
        assert_eq!(armour.get(ArmourSlot::Gloves), None);
    }

    #[test]
    fn from_name_reads_only_the_slots_the_defence_stages_read() {
        let names = [
            "Body Armour",
            "Weapon 2",
            "Weapon 1",
            "Weapon 2 Swap",
            "Ring 1",
        ];
        let slots = names.map(ArmourSlot::from_name);
        assert_eq!(
            slots,
            [
                Some(ArmourSlot::BodyArmour),
                Some(ArmourSlot::OffHand),
                None,
                None,
                None
            ]
        );
    }
}
