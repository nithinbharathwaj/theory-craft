//! An item's local stats: its weapon and armour data, from its base, quality and the local mods
//! of its selected lines in its first slot.
//!
//! Behaviour reference: Classes/Item.lua calcLocal, ItemClass:BuildModList,
//! ItemClass:BuildModListForSlotNum § weapon and armour @ 868135ae

use std::collections::BTreeMap;

use tc_core::calc::pob_math::helpers::{round, round_to};
use tc_core::calc::pob_math::lua;
use tc_core::model::{
    KeywordFlags, ModFlags, ModKind, ModName, ModValue, Modifier, TableKey, Tag, TagKind,
};
use tc_data::{ArmourBase, ItemBase, WeaponBase};

use crate::model::{LineFlag, ModLine};

/// A damage type of a weapon's hits, in PoB's `dmgTypeList` order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DamageType {
    /// Physical.
    Physical,
    /// Lightning.
    Lightning,
    /// Cold.
    Cold,
    /// Fire.
    Fire,
    /// Chaos.
    Chaos,
}

impl DamageType {
    /// Every damage type, in PoB's order.
    pub const ALL: [Self; 5] = [
        Self::Physical,
        Self::Lightning,
        Self::Cold,
        Self::Fire,
        Self::Chaos,
    ];

    /// PoB's name of the type, as mod names and weapon data keys spell it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Physical => "Physical",
            Self::Lightning => "Lightning",
            Self::Cold => "Cold",
            Self::Fire => "Fire",
            Self::Chaos => "Chaos",
        }
    }

    const fn is_elemental(self) -> bool {
        matches!(self, Self::Lightning | Self::Cold | Self::Fire)
    }
}

/// A weapon's hits of one damage type.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WeaponDamage {
    /// The lowest hit.
    pub min: f64,
    /// The highest hit.
    pub max: f64,
    /// The average hit times the attack rate.
    pub dps: f64,
}

/// A weapon's stats in its first slot: PoB's `weaponData[1]`.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct WeaponData {
    /// The base's type, such as `Bow`.
    pub kind: Box<str>,
    /// The item's name.
    pub name: Box<str>,
    /// Local increased attack speed, in percent.
    pub attack_speed_inc: f64,
    /// Attacks per second, to two places.
    pub attack_rate: f64,
    /// Local added range.
    pub range_bonus: f64,
    /// The weapon's range.
    pub range: f64,
    /// Local increased reload speed and the reload time, for weapons that reload.
    pub reload: Option<(f64, f64)>,
    /// The hits of each damage type the weapon deals, in [`DamageType::ALL`] order.
    pub damage: [Option<WeaponDamage>; 5],
    /// The elemental types' damage per second, when it deals any.
    pub elemental_dps: Option<f64>,
    /// The critical hit chance, in percent to two places.
    pub crit_chance: f64,
    /// Every type's damage per second.
    pub total_dps: f64,
    /// Values the item's `WeaponData` mods set, by key.
    pub extra: BTreeMap<Box<str>, ModValue>,
}

/// An armour's defences: PoB's `armourData`.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct ArmourData {
    /// The base's armour.
    pub armour_base: f64,
    /// Armour with local mods and quality.
    pub armour: f64,
    /// The base's evasion.
    pub evasion_base: f64,
    /// Evasion with local mods and quality.
    pub evasion: f64,
    /// The base's energy shield.
    pub energy_shield_base: f64,
    /// Energy shield with local mods and quality.
    pub energy_shield: f64,
    /// The base's ward.
    pub ward_base: f64,
    /// Ward with local mods and quality.
    pub ward: f64,
    /// Evasion per character level.
    pub evasion_per_level: f64,
    /// Energy shield per character level.
    pub energy_shield_per_level: f64,
    /// Ward per character level.
    pub ward_per_level: f64,
    /// The block chance, for bases that block.
    pub block_chance: Option<f64>,
    /// Values the item's `ArmourData` mods set, by key, other than the defences above, which
    /// they override.
    pub extra: BTreeMap<Box<str>, ModValue>,
}

/// The mods of an item's first slot.
struct SlotMods<'a>(Vec<&'a Modifier>);

/// The `type` and `num` of a raw slot tag such as `InSlot`.
fn slot_tag(tag: &Tag) -> Option<(&str, Option<f64>)> {
    let TagKind::Unknown(raw) = &tag.kind else {
        return None;
    };
    let Some(ModValue::Str(kind)) = raw.table.get(&TableKey::Str("type".into())) else {
        return None;
    };
    let num = match raw.table.get(&TableKey::Str("num".into())) {
        Some(ModValue::Number(num)) => Some(*num),
        _ => None,
    };
    Some((kind, num))
}

impl<'a> SlotMods<'a> {
    /// The mods of the selected, parsed lines in slot `slot` (none for an item of one slot),
    /// without those an `InSlot` or `SlotNumber` tag keeps to another slot.
    fn of(lines: &'a [ModLine], slot: Option<f64>) -> Self {
        let in_slot = |m: &&Modifier| {
            m.tags.iter().all(|tag| match slot_tag(tag) {
                Some(("InSlot" | "SlotNumber", num)) => match (num, slot) {
                    (Some(num), Some(slot)) => num.total_cmp(&slot).is_eq(),
                    (None, None) => true,
                    _ => false,
                },
                _ => true,
            })
        };
        let mods = lines
            .iter()
            .filter(|line| {
                line.active && line.extra.is_none() && !line.flags.contains(&LineFlag::Disabled)
            })
            .flat_map(|line| line.mods.iter())
            .filter(in_slot)
            .collect();
        Self(mods)
    }

    /// PoB's `calcLocal` for a numeric type: the sum of the values of the mods named `name` of
    /// `kind` with exactly `flags`, no keyword flags, and no tag but a first `InSlot`.
    fn local(&self, name: &str, kind: ModKind, flags: ModFlags) -> f64 {
        let name = ModName::from_pob(name);
        self.0
            .iter()
            .filter(|m| {
                m.name == name
                    && m.kind == kind
                    && m.flags == flags
                    && m.keyword_flags == KeywordFlags::empty()
                    && m.tags
                        .first()
                        .is_none_or(|tag| slot_tag(tag).is_some_and(|(kind, _)| kind == "InSlot"))
            })
            .filter_map(|m| match m.value {
                ModValue::Number(value) => Some(value),
                _ => None,
            })
            .sum()
    }

    fn base(&self, name: &str) -> f64 {
        self.local(name, ModKind::Base, ModFlags::empty())
    }

    fn inc(&self, name: &str) -> f64 {
        self.local(name, ModKind::Inc, ModFlags::empty())
    }

    /// The `{key, value}` payloads of the untagged `LIST` mods named `name`, in order, later
    /// keys overriding earlier ones; a payload without a value clears its key.
    fn list(&self, name: &str) -> BTreeMap<Box<str>, Option<ModValue>> {
        let name = ModName::from_pob(name);
        let mut out = BTreeMap::new();
        for m in self
            .0
            .iter()
            .filter(|m| m.name == name && m.tags.is_empty())
        {
            if let ModValue::Table(table) = &m.value
                && let Some(ModValue::Str(key)) = table.get(&TableKey::Str("key".into()))
            {
                let value = table.get(&TableKey::Str("value".into()));
                out.insert(key.clone(), value.cloned());
            }
        }
        out
    }
}

/// The weapon data of an item named `name` on a weapon `base` of type `kind`.
fn weapon(
    slot: &SlotMods<'_>,
    base: &WeaponBase,
    kind: &str,
    name: &str,
    quality: f64,
) -> WeaponData {
    let attack = |name| slot.local(name, ModKind::Inc, ModFlags::ATTACK);
    let attack_speed_inc = attack("Speed")
        + lua::floor(quality / 8.0 * slot.inc("AlternateQualityLocalAttackSpeedPer8Quality"));
    let attack_rate = round_to(base.attack_rate * (1.0 + attack_speed_inc / 100.0), 2.0);
    let range_bonus = slot.base("WeaponRange")
        + 10.0 * slot.base("WeaponRangeMetre")
        + lua::floor(quality / 10.0 * slot.base("AlternateQualityLocalWeaponRangePer10Quality"));
    let reload = base.reload_time.map(|time| {
        let inc = attack("ReloadSpeed") + attack_speed_inc;
        (inc, round_to(time / (1.0 + inc / 100.0), 2.0))
    });
    let local_elemental = slot.inc("LocalElementalDamage");
    let quality_scalar = if slot.base("AlternateQualityWeapon") > 0.0 {
        0.0
    } else {
        quality
    };
    let mut damage = [None; 5];
    for ((slot_damage, kind), (min, max)) in
        damage.iter_mut().zip(DamageType::ALL).zip(base.damage())
    {
        let type_name = kind.name();
        let scaled = |value: f64| match kind {
            DamageType::Physical => round(
                value * (1.0 + slot.inc("PhysicalDamage") / 100.0) * (1.0 + quality_scalar / 100.0),
            ),
            DamageType::Chaos => value,
            _ => round(
                value
                    * (1.0
                        + (slot.inc(&format!("Local{type_name}Damage")) + local_elemental) / 100.0),
            ),
        };
        let min = scaled(min.unwrap_or(0.0) + slot.base(&format!("{type_name}Min")));
        let max = scaled(max.unwrap_or(0.0) + slot.base(&format!("{type_name}Max")));
        if min > 0.0 && max > 0.0 {
            let dps = (min + max) / 2.0 * attack_rate;
            *slot_damage = Some(WeaponDamage { min, max, dps });
        }
    }
    let elemental: Vec<f64> = DamageType::ALL
        .iter()
        .zip(&damage)
        .filter(|(kind, _)| kind.is_elemental())
        .filter_map(|(_, hit)| hit.map(|hit| hit.dps))
        .collect();
    let elemental_dps = (!elemental.is_empty()).then(|| elemental.iter().sum());
    let crit_inc = slot.inc("CritChance")
        + lua::floor(quality / 4.0 * slot.inc("AlternateQualityLocalCritChancePer4Quality"));
    let crit_chance = round_to(
        (base.crit_chance + slot.base("CritChance")) * (1.0 + crit_inc / 100.0),
        2.0,
    );
    let mut data = WeaponData {
        kind: kind.into(),
        name: name.into(),
        attack_speed_inc,
        attack_rate,
        range_bonus,
        range: base.range + range_bonus,
        reload,
        damage,
        elemental_dps,
        crit_chance,
        total_dps: 0.0,
        extra: BTreeMap::new(),
    };
    for (key, value) in slot.list("WeaponData") {
        data.set(&key, value);
    }
    data.total_dps = data.damage.iter().flatten().map(|hit| hit.dps).sum();
    data
}

/// The armour data of an armour `base`.
fn armour(slot: &SlotMods<'_>, base: &ArmourBase, quality: f64) -> ArmourData {
    let quality_scalar = if slot.base("AlternateQualityArmour") > 0.0 {
        0.0
    } else {
        quality
    };
    let quality = 1.0 + quality_scalar / 100.0;
    let (armour_evasion, evasion_es, armour_es) = (
        slot.base("ArmourAndEvasion"),
        slot.base("EvasionAndEnergyShield"),
        slot.base("ArmourAndEnergyShield"),
    );
    let (armour_evasion_inc, evasion_es_inc, armour_es_inc, defences) = (
        slot.inc("ArmourAndEvasion"),
        slot.inc("EvasionAndEnergyShield"),
        slot.inc("ArmourAndEnergyShield"),
        slot.inc("Defences"),
    );
    let armour_inc = slot.inc("Armour") + armour_evasion_inc + armour_es_inc + defences;
    let evasion_inc = slot.inc("Evasion") + armour_evasion_inc + evasion_es_inc + defences;
    let es_inc = slot.inc("EnergyShield") + armour_es_inc + evasion_es_inc + defences;
    let ward_inc = slot.inc("Ward") + defences;
    let scaled = |value: f64, inc: f64| value * (1.0 + inc / 100.0) * quality;
    let of = |value: Option<f64>| value.unwrap_or(0.0);
    let block_chance = base.block_chance.map(|block| {
        lua::floor((block + slot.base("BlockChance")) * (1.0 + slot.inc("BlockChance") / 100.0))
    });
    ArmourData {
        armour_base: of(base.armour),
        armour: round(scaled(
            slot.base("Armour") + of(base.armour) + armour_evasion + armour_es,
            armour_inc,
        )),
        evasion_base: of(base.evasion),
        evasion: round(scaled(
            slot.base("Evasion") + of(base.evasion) + armour_evasion + evasion_es,
            evasion_inc,
        )),
        energy_shield_base: of(base.energy_shield),
        energy_shield: round(scaled(
            slot.base("EnergyShield") + of(base.energy_shield) + evasion_es + armour_es,
            es_inc,
        )),
        ward_base: of(base.ward),
        ward: round(scaled(slot.base("Ward") + of(base.ward), ward_inc)),
        evasion_per_level: scaled(slot.base("EvasionPerLevel"), evasion_inc),
        energy_shield_per_level: scaled(slot.base("EnergyShieldPerLevel"), es_inc),
        ward_per_level: scaled(slot.base("WardPerLevel"), ward_inc),
        block_chance,
        extra: BTreeMap::new(),
    }
}

impl WeaponData {
    /// Sets `key` to `value`, as a `WeaponData` mod does: a damage type's `Min`, `Max` or `DPS`
    /// without a value takes that type's damage away, and any other key is kept by name.
    fn set(&mut self, key: &str, value: Option<ModValue>) {
        let damage = DamageType::ALL
            .iter()
            .zip(&mut self.damage)
            .find(|(kind, _)| {
                ["Min", "Max", "DPS"]
                    .iter()
                    .any(|part| key.strip_prefix(kind.name()) == Some(*part))
            });
        match (damage, value) {
            (Some((_, hit)), None) => *hit = None,
            (_, Some(value)) => {
                self.extra.insert(key.into(), value);
            }
            (None, None) => {
                self.extra.remove(key);
            }
        }
    }
}

impl ArmourData {
    /// Sets the defence `key` names to a number `value`, as an `ArmourData` mod does; `false`
    /// when `key` names no defence or `value` is no number.
    fn set(&mut self, key: &str, value: &ModValue) -> bool {
        let ModValue::Number(value) = value else {
            return false;
        };
        let field = match key {
            "Armour" => &mut self.armour,
            "Evasion" => &mut self.evasion,
            "EnergyShield" => &mut self.energy_shield,
            "Ward" => &mut self.ward,
            _ => return false,
        };
        *field = *value;
        true
    }
}

/// Names of the items PoB takes the energy shield off.
const NO_ENERGY_SHIELD: [&str; 5] = [
    "Tabula Rasa, Simple Robe",
    "Skin of the Loyal, Simple Robe",
    "Skin of the Lords, Simple Robe",
    "The Apostate, Cabalist Regalia",
    "Geofri's Sanctuary, Revered Vestments",
];

/// The weapon and armour data of an item named `name` on `base`, with `quality` and `lines`.
pub(crate) fn local_data(
    base: &ItemBase,
    name: &str,
    quality: f64,
    lines: &[ModLine],
) -> (Option<WeaponData>, Option<ArmourData>) {
    if let Some(weapon_base) = &base.weapon {
        let slot = SlotMods::of(lines, Some(1.0));
        return (
            Some(weapon(&slot, weapon_base, &base.kind, name, quality)),
            None,
        );
    }
    let slot = SlotMods::of(lines, None);
    let armour = base.armour.as_ref().map(|armour_base| {
        let mut data = armour(&slot, armour_base, quality);
        let mut values = slot.list("ArmourData");
        if NO_ENERGY_SHIELD.contains(&name) {
            values.insert("EnergyShield".into(), Some(ModValue::Number(0.0)));
        }
        data.extra = values
            .into_iter()
            .filter_map(|(key, value)| value.map(|value| (key, value)))
            .filter(|(key, value)| !data.set(key, value))
            .collect();
        data
    });
    (None, armour)
}
