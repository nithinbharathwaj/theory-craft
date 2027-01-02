//! An item's local stats: its weapon and armour data, from its base, quality and the local mods
//! of its selected lines in its first slot.
//!
//! Behaviour reference: Classes/Item.lua calcLocal, ItemClass:BuildModList,
//! ItemClass:BuildModListForSlotNum § weapon and armour @ 868135ae;
//! ItemClass:GetArmourDataValue @ 60e8e7c4

use std::collections::BTreeMap;

pub use tc_core::calc::damage::DamageType;
use tc_core::calc::pob_math::helpers::{round, round_to};
use tc_core::calc::pob_math::lua;
use tc_core::model::{
    KeywordFlags, ModFlags, ModKind, ModName, ModValue, Modifier, TableKey, Tag, TagKind,
};
use tc_data::{ArmourBase, ItemBase, WeaponBase};
use tc_moddb::{Precision, Rounding};

use crate::ItemError;
use crate::model::{LineFlag, ModLine};
use crate::runes::infer::Effects;

/// A weapon's hits of one damage type: each part PoB's `weaponData` holds, if it does.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WeaponDamage {
    /// The lowest hit.
    pub min: Option<f64>,
    /// The highest hit.
    pub max: Option<f64>,
    /// The average hit times the attack rate.
    pub dps: Option<f64>,
}

/// A weapon's stats in its first slot: PoB's `weaponData[1]`. A stat a `WeaponData` mod clears
/// is `None`.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct WeaponData {
    /// The base's type, such as `Bow`.
    pub kind: Box<str>,
    /// The item's name.
    pub name: Box<str>,
    /// Local increased attack speed, in percent.
    pub attack_speed_inc: Option<f64>,
    /// Attacks per second, to two places.
    pub attack_rate: Option<f64>,
    /// Local added range.
    pub range_bonus: Option<f64>,
    /// The weapon's range.
    pub range: Option<f64>,
    /// Local increased reload speed, for weapons that reload.
    pub reload_speed_inc: Option<f64>,
    /// The reload time, for weapons that reload.
    pub reload_time: Option<f64>,
    /// The hits of each damage type, in [`DamageType::ALL`] order.
    pub damage: [WeaponDamage; 5],
    /// The elemental types' damage per second, when it deals any.
    pub elemental_dps: Option<f64>,
    /// The critical hit chance, in percent to two places.
    pub crit_chance: Option<f64>,
    /// Every type's damage per second.
    pub total_dps: f64,
    /// Values `WeaponData` mods set for keys other than the stats above, by key.
    pub extra: BTreeMap<Box<str>, ModValue>,
    /// The item's `baseModList:Sum("BASE", nil, "Accuracy")`: its untagged `Accuracy` base mods
    /// without flags, or `None` when one of those mods has a tag.
    pub base_accuracy: Option<f64>,
}

/// An armour's defences: PoB's `armourData`. A defence an `ArmourData` mod clears is `None`.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct ArmourData {
    /// The base's armour.
    pub armour_base: Option<f64>,
    /// Armour with local mods and quality.
    pub armour: Option<f64>,
    /// The base's evasion.
    pub evasion_base: Option<f64>,
    /// Evasion with local mods and quality.
    pub evasion: Option<f64>,
    /// The base's energy shield.
    pub energy_shield_base: Option<f64>,
    /// Energy shield with local mods and quality.
    pub energy_shield: Option<f64>,
    /// The base's ward.
    pub ward_base: Option<f64>,
    /// Ward with local mods and quality.
    pub ward: Option<f64>,
    /// The local `EvasionPerLevel` BASE sum, raw: no increases or quality.
    pub evasion_per_level: Option<f64>,
    /// The local `EnergyShieldPerLevel` BASE sum, raw: no increases or quality.
    pub energy_shield_per_level: Option<f64>,
    /// The local `WardPerLevel` BASE sum, raw: no increases or quality.
    pub ward_per_level: Option<f64>,
    /// The base's evasion plus local added evasion, hybrid adds included, before scaling.
    pub evasion_flat: Option<f64>,
    /// The factor from local increases and quality that evasion is multiplied by.
    pub evasion_scale: Option<f64>,
    /// The base's energy shield plus local adds, hybrid adds included, before scaling.
    pub energy_shield_flat: Option<f64>,
    /// The factor from local increases and quality that energy shield is multiplied by.
    pub energy_shield_scale: Option<f64>,
    /// The base's ward plus local added ward, before scaling.
    pub ward_flat: Option<f64>,
    /// The factor from local increases and quality that ward is multiplied by.
    pub ward_scale: Option<f64>,
    /// The block chance, for bases that block.
    pub block_chance: Option<f64>,
    /// Values `ArmourData` mods set for keys other than the defences above, by key.
    pub extra: BTreeMap<Box<str>, ModValue>,
}

/// Which of an armour's defences [`ArmourData::defence`] reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Defence {
    /// Armour.
    Armour,
    /// Evasion.
    Evasion,
    /// Energy shield.
    EnergyShield,
    /// Ward.
    Ward,
}

/// The mods of an item's first slot.
struct SlotMods<'a>(Vec<&'a Modifier>);

/// The `type` and `num` of a raw slot tag such as `InSlot`.
pub(crate) fn slot_tag(tag: &Tag) -> Option<(&str, Option<f64>)> {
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
    /// then `scaled`, without those an `InSlot` or `SlotNumber` tag keeps to another slot.
    /// Bonded lines' mods are not the item's own.
    fn of(lines: &'a [ModLine], scaled: &'a [Modifier], slot: Option<f64>) -> Self {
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
        Self(Self::all(lines, scaled).filter(in_slot).collect())
    }

    fn all(lines: &'a [ModLine], scaled: &'a [Modifier]) -> impl Iterator<Item = &'a Modifier> {
        lines
            .iter()
            .filter(|line| {
                line.copies > 0
                    && line.extra.is_none()
                    && !line.flags.contains(&LineFlag::Disabled)
                    && !line.flags.contains(&LineFlag::Bonded)
            })
            .flat_map(|line| {
                let copies = usize::try_from(line.copies).unwrap_or(0);
                line.mods
                    .iter()
                    .flat_map(move |m| std::iter::repeat_n(m, copies))
            })
            .chain(scaled)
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
            .fold(0.0, |sum, value| sum + value)
    }

    fn base(&self, name: &str) -> f64 {
        self.local(name, ModKind::Base, ModFlags::empty())
    }

    fn inc(&self, name: &str) -> f64 {
        self.local(name, ModKind::Inc, ModFlags::empty())
    }

    /// The `{key, value}` payloads of the untagged `LIST` mods named `name`, in line order, rune
    /// copies last, so a later key overrides an earlier one; no value clears the key.
    fn list(&self, name: &str) -> Vec<(Box<str>, Option<ModValue>)> {
        let name = ModName::from_pob(name);
        self.0
            .iter()
            .filter(|m| m.name == name && m.tags.is_empty())
            .filter_map(|m| match &m.value {
                ModValue::Table(table) => match table.get(&TableKey::Str("key".into())) {
                    Some(ModValue::Str(key)) => Some((
                        key.clone(),
                        table.get(&TableKey::Str("value".into())).cloned(),
                    )),
                    _ => None,
                },
                _ => None,
            })
            .collect()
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
    let mut damage = [WeaponDamage::default(); 5];
    let mut elemental_dps: Option<f64> = None;
    for ((hit, kind), (min, max)) in damage.iter_mut().zip(DamageType::ALL).zip(base.damage()) {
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
            *hit = WeaponDamage {
                min: Some(min),
                max: Some(max),
                dps: Some(dps),
            };
            if kind.is_elemental() {
                elemental_dps = Some(elemental_dps.unwrap_or(0.0) + dps);
            }
        }
    }
    let crit_inc = slot.inc("CritChance")
        + lua::floor(quality / 4.0 * slot.inc("AlternateQualityLocalCritChancePer4Quality"));
    let crit_chance = round_to(
        (base.crit_chance + slot.base("CritChance")) * (1.0 + crit_inc / 100.0),
        2.0,
    );
    let mut data = WeaponData {
        kind: kind.into(),
        name: name.into(),
        attack_speed_inc: Some(attack_speed_inc),
        attack_rate: Some(attack_rate),
        range_bonus: Some(range_bonus),
        range: Some(base.range + range_bonus),
        reload_speed_inc: reload.map(|(inc, _)| inc),
        reload_time: reload.map(|(_, time)| time),
        damage,
        elemental_dps,
        crit_chance: Some(crit_chance),
        total_dps: 0.0,
        extra: BTreeMap::new(),
        base_accuracy: None,
    };
    for (key, value) in slot.list("WeaponData") {
        data.set(&key, value);
    }
    data.total_dps = data
        .damage
        .iter()
        .fold(0.0, |total, hit| total + hit.dps.unwrap_or(0.0));
    data
}

fn base_accuracy(lines: &[ModLine], scaled: &[Modifier]) -> Option<f64> {
    let name = ModName::from_pob("Accuracy");
    SlotMods::all(lines, scaled)
        .filter(|m| {
            m.name == name
                && m.kind == ModKind::Base
                && m.flags.is_empty()
                && m.keyword_flags.is_empty()
        })
        .try_fold(0.0, |sum, m| match (&m.value, m.tags.is_empty()) {
            (ModValue::Number(value), true) => Some(sum + value),
            _ => None,
        })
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
    let of = |value: Option<f64>| value.unwrap_or(0.0);
    let scale = |inc: f64| (1.0 + inc / 100.0) * quality;
    let (evasion_flat, es_flat, ward_flat) = (
        slot.base("Evasion") + of(base.evasion) + armour_evasion + evasion_es,
        slot.base("EnergyShield") + of(base.energy_shield) + evasion_es + armour_es,
        slot.base("Ward") + of(base.ward),
    );
    let (evasion_scale, es_scale, ward_scale) =
        (scale(evasion_inc), scale(es_inc), scale(ward_inc));
    let block_chance = base.block_chance.map(|block| {
        lua::floor((block + slot.base("BlockChance")) * (1.0 + slot.inc("BlockChance") / 100.0))
    });
    ArmourData {
        armour_base: Some(of(base.armour)),
        armour: Some(round(
            (slot.base("Armour") + of(base.armour) + armour_evasion + armour_es)
                * (1.0 + armour_inc / 100.0)
                * quality,
        )),
        evasion_base: Some(of(base.evasion)),
        evasion: Some(round(evasion_flat * evasion_scale)),
        energy_shield_base: Some(of(base.energy_shield)),
        energy_shield: Some(round(es_flat * es_scale)),
        ward_base: Some(of(base.ward)),
        ward: Some(round(ward_flat * ward_scale)),
        evasion_per_level: Some(slot.base("EvasionPerLevel")),
        energy_shield_per_level: Some(slot.base("EnergyShieldPerLevel")),
        ward_per_level: Some(slot.base("WardPerLevel")),
        evasion_flat: Some(evasion_flat),
        evasion_scale: Some(evasion_scale),
        energy_shield_flat: Some(es_flat),
        energy_shield_scale: Some(es_scale),
        ward_flat: Some(ward_flat),
        ward_scale: Some(ward_scale),
        block_chance,
        extra: BTreeMap::new(),
    }
}

/// Sets a typed stat to a `WeaponData` or `ArmourData` mod's value: a number sets it, no value
/// clears it, and a value of another kind, which no mod gives a stat, leaves it as it is.
fn set_stat(stat: &mut Option<f64>, value: Option<&ModValue>) {
    match value {
        None => *stat = None,
        Some(ModValue::Number(number)) => *stat = Some(*number),
        Some(_) => {}
    }
}

/// Sets `key` in `extra` to `value`, or removes it when there is none.
fn set_extra(extra: &mut BTreeMap<Box<str>, ModValue>, key: &str, value: Option<ModValue>) {
    match value {
        Some(value) => {
            extra.insert(key.into(), value);
        }
        None => {
            extra.remove(key);
        }
    }
}

impl WeaponData {
    /// The typed stat PoB's key `key` names, if any.
    fn stat(&mut self, key: &str) -> Option<&mut Option<f64>> {
        let stat = match key {
            "AttackSpeedInc" => &mut self.attack_speed_inc,
            "AttackRate" => &mut self.attack_rate,
            "rangeBonus" => &mut self.range_bonus,
            "range" => &mut self.range,
            "ReloadSpeedInc" => &mut self.reload_speed_inc,
            "ReloadTime" => &mut self.reload_time,
            "ElementalDPS" => &mut self.elemental_dps,
            "CritChance" => &mut self.crit_chance,
            _ => {
                let (hit, part) =
                    DamageType::ALL
                        .iter()
                        .zip(&mut self.damage)
                        .find_map(|(kind, hit)| {
                            key.strip_prefix(kind.name()).map(|part| (hit, part))
                        })?;
                match part {
                    "Min" => &mut hit.min,
                    "Max" => &mut hit.max,
                    "DPS" => &mut hit.dps,
                    _ => return None,
                }
            }
        };
        Some(stat)
    }

    /// Sets `key` to `value`, as a `WeaponData` mod does: a typed stat takes it, any other key
    /// is kept by name, and no value clears just that key. `TotalDPS` is summed afterwards and
    /// the type and name are the base's and the item's.
    fn set(&mut self, key: &str, value: Option<ModValue>) {
        if matches!(key, "TotalDPS" | "type" | "name") {
            return;
        }
        match self.stat(key) {
            Some(stat) => set_stat(stat, value.as_ref()),
            None => set_extra(&mut self.extra, key, value),
        }
    }
}

impl ArmourData {
    /// PoB's `GetArmourDataValue` at character `level`: with a non-zero per-level part,
    /// `round((flat + floor(per_level * level)) * scale)`, else the stored value (0 if cleared).
    /// `None` when there is such a part but its flat or scale is cleared; armour never has one.
    #[must_use]
    pub fn defence(&self, defence: Defence, level: f64) -> Option<f64> {
        let (value, per_level, flat, scale) = match defence {
            Defence::Armour => return Some(self.armour.unwrap_or(0.0)),
            Defence::Evasion => (
                self.evasion,
                self.evasion_per_level,
                self.evasion_flat,
                self.evasion_scale,
            ),
            Defence::EnergyShield => (
                self.energy_shield,
                self.energy_shield_per_level,
                self.energy_shield_flat,
                self.energy_shield_scale,
            ),
            Defence::Ward => (
                self.ward,
                self.ward_per_level,
                self.ward_flat,
                self.ward_scale,
            ),
        };
        match per_level {
            Some(per_level) if per_level != 0.0 => {
                // Floor the per-level part before the scale, not the scaled product.
                Some(round((flat? + lua::floor(per_level * level)) * scale?))
            }
            _ => Some(value.unwrap_or(0.0)),
        }
    }

    /// Sets `key` to `value` as an `ArmourData` mod does, and clears the key's per-level part.
    fn apply(&mut self, key: &str, value: Option<ModValue>) {
        self.set(key, value);
        self.set(&format!("{key}PerLevel"), None);
    }

    /// Sets `key` to `value`, as an `ArmourData` mod does: a defence takes it, any other key is
    /// kept by name, and no value clears just that key.
    fn set(&mut self, key: &str, value: Option<ModValue>) {
        let stat = match key {
            "ArmourBase" => &mut self.armour_base,
            "Armour" => &mut self.armour,
            "EvasionBase" => &mut self.evasion_base,
            "Evasion" => &mut self.evasion,
            "EnergyShieldBase" => &mut self.energy_shield_base,
            "EnergyShield" => &mut self.energy_shield,
            "WardBase" => &mut self.ward_base,
            "Ward" => &mut self.ward,
            "EvasionPerLevel" => &mut self.evasion_per_level,
            "EnergyShieldPerLevel" => &mut self.energy_shield_per_level,
            "WardPerLevel" => &mut self.ward_per_level,
            "EvasionFlat" => &mut self.evasion_flat,
            "EvasionScale" => &mut self.evasion_scale,
            "EnergyShieldFlat" => &mut self.energy_shield_flat,
            "EnergyShieldScale" => &mut self.energy_shield_scale,
            "WardFlat" => &mut self.ward_flat,
            "WardScale" => &mut self.ward_scale,
            "BlockChance" => &mut self.block_chance,
            _ => return set_extra(&mut self.extra, key, value),
        };
        set_stat(stat, value.as_ref());
    }
}

/// Names of the items PoB takes the energy shield off.
pub(crate) const NO_ENERGY_SHIELD: [&str; 5] = [
    "Tabula Rasa, Simple Robe",
    "Skin of the Loyal, Simple Robe",
    "Skin of the Lords, Simple Robe",
    "The Apostate, Cabalist Regalia",
    "Geofri's Sanctuary, Revered Vestments",
];

/// PoB's socketed augment effect modifiers: how much the item's own mods raise the effect of
/// augments, of runes and of soul cores.
pub(crate) fn augment_effects(lines: &[ModLine]) -> Effects {
    let slot = SlotMods::of(lines, &[], None);
    let inc = |name| slot.local(name, ModKind::Inc, ModFlags::empty()) / 100.0;
    Effects {
        augment: inc("SocketedAugmentItemEffect"),
        rune: inc("SocketedRuneEffect"),
        soul_core: inc("SocketedSoulCoreEffect"),
    }
}

/// The copies of the rune lines' mods at their [`ModLine::rune_effect`], as `ScaleAddMod` adds
/// them: of each selected line with mods, disabled ones too, but of a bonded line only a
/// disabled one, which PoB adds to the item's own mods for want of a bonded list.
pub(crate) fn scaled_rune_mods(
    lines: &[ModLine],
    precision: &Precision,
) -> Result<Vec<Modifier>, ItemError> {
    let mut scaled = Vec::new();
    for line in lines {
        let Some(effect) = line.rune_effect else {
            continue;
        };
        let bonded_list =
            line.flags.contains(&LineFlag::Bonded) && !line.flags.contains(&LineFlag::Disabled);
        if line.active && line.extra.is_none() && !bonded_list {
            for modifier in &line.mods {
                let copy =
                    tc_moddb::scaled(modifier.clone(), effect, Rounding::Truncate, precision)
                        .map_err(|_| ItemError::UnscalableRuneMod)?;
                scaled.push(copy);
            }
        }
    }
    Ok(scaled)
}

/// The weapon and armour data of an item named `name` on `base`, with `quality` and `lines`,
/// its rune lines' mods counted once more at their effect, rounded with `precision`.
///
/// # Errors
///
/// [`ItemError::UnscalableRuneMod`] when a rune line's mod cannot be scaled.
pub(crate) fn local_data(
    base: &ItemBase,
    name: &str,
    quality: f64,
    lines: &[ModLine],
    precision: &Precision,
) -> Result<(Option<WeaponData>, Option<ArmourData>), ItemError> {
    let scaled = scaled_rune_mods(lines, precision)?;
    if let Some(weapon_base) = &base.weapon {
        let slot = SlotMods::of(lines, &scaled, Some(1.0));
        let mut data = weapon(&slot, weapon_base, &base.kind, name, quality);
        data.base_accuracy = base_accuracy(lines, &scaled);
        return Ok((Some(data), None));
    }
    let slot = SlotMods::of(lines, &scaled, None);
    let armour = base.armour.as_ref().map(|armour_base| {
        let mut data = armour(&slot, armour_base, quality);
        let mut values = slot.list("ArmourData");
        if NO_ENERGY_SHIELD.contains(&name) {
            values.push(("EnergyShield".into(), Some(ModValue::Number(0.0))));
        }
        for (key, value) in values {
            data.apply(&key, value);
        }
        data
    });
    Ok((None, armour))
}
