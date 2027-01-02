// Behaviour reference: Classes/Item.lua calcLocal, ItemClass:GetPrimarySlot, BuildModList,
// BuildModListForSlotNum, GetActiveModListForSlotNum @ 868135ae
// Behaviour reference: Classes/Item.lua ItemClass:GetPrimarySlot (line 2635) @ 60e8e7c4

use tc_core::calc::pob_math::helpers::round;
use tc_core::canon::{CanonKey, CanonValue};
use tc_core::model::{
    ConditionTag, KeywordFlags, LuaTable, ModFlags, ModKind, ModName, ModValue, Modifier,
    OneOrList, Source, SourceSlot, TableKey, Tag, TagKind, VarId,
};
use tc_data::ItemBase;

use crate::local::{NO_ENERGY_SHIELD, WeaponData, scaled_rune_mods, slot_tag, weapon_data};
use crate::model::{Item, LineFlag, ModLine};
use crate::{ItemData, ItemError};

/// What an item adds in one equipment slot: PoB's slot mod list, and the spirit and charm slots
/// it grants there.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct SlotMods {
    /// The mods, in order.
    pub mods: Vec<Modifier>,
    /// The spirit the item grants, for a base with spirit.
    pub spirit: Option<f64>,
    /// The charm slots the item grants, for a base with charm slots.
    pub charm_limit: Option<f64>,
    /// Whether the item lets its socketed Idols use their bonded mods, which these mods leave
    /// out, and has an Idol with bonded lines.
    pub bonded_idols: bool,
}

type Local = (&'static str, ModKind, ModFlags);

const NONE: ModFlags = ModFlags::empty();

const WEAPON_LOCALS: [Local; 24] = [
    ("Speed", ModKind::Inc, ModFlags::ATTACK),
    (
        "AlternateQualityLocalAttackSpeedPer8Quality",
        ModKind::Inc,
        NONE,
    ),
    ("WeaponRange", ModKind::Base, NONE),
    ("WeaponRangeMetre", ModKind::Base, NONE),
    (
        "AlternateQualityLocalWeaponRangePer10Quality",
        ModKind::Base,
        NONE,
    ),
    ("LocalElementalDamage", ModKind::Inc, NONE),
    ("PhysicalMin", ModKind::Base, NONE),
    ("PhysicalMax", ModKind::Base, NONE),
    ("PhysicalDamage", ModKind::Inc, NONE),
    ("AlternateQualityWeapon", ModKind::Base, NONE),
    ("LightningMin", ModKind::Base, NONE),
    ("LightningMax", ModKind::Base, NONE),
    ("LocalLightningDamage", ModKind::Inc, NONE),
    ("ColdMin", ModKind::Base, NONE),
    ("ColdMax", ModKind::Base, NONE),
    ("LocalColdDamage", ModKind::Inc, NONE),
    ("FireMin", ModKind::Base, NONE),
    ("FireMax", ModKind::Base, NONE),
    ("LocalFireDamage", ModKind::Inc, NONE),
    ("ChaosMin", ModKind::Base, NONE),
    ("ChaosMax", ModKind::Base, NONE),
    ("CritChance", ModKind::Base, NONE),
    ("CritChance", ModKind::Inc, NONE),
    (
        "AlternateQualityLocalCritChancePer4Quality",
        ModKind::Inc,
        NONE,
    ),
];

const RELOAD_LOCAL: Local = ("ReloadSpeed", ModKind::Inc, ModFlags::ATTACK);

const ARMOUR_LOCALS: [Local; 19] = [
    ("Armour", ModKind::Base, NONE),
    ("ArmourAndEvasion", ModKind::Base, NONE),
    ("Evasion", ModKind::Base, NONE),
    ("EvasionAndEnergyShield", ModKind::Base, NONE),
    ("EnergyShield", ModKind::Base, NONE),
    ("ArmourAndEnergyShield", ModKind::Base, NONE),
    ("Ward", ModKind::Base, NONE),
    ("EvasionPerLevel", ModKind::Base, NONE),
    ("EnergyShieldPerLevel", ModKind::Base, NONE),
    ("WardPerLevel", ModKind::Base, NONE),
    ("Armour", ModKind::Inc, NONE),
    ("ArmourAndEvasion", ModKind::Inc, NONE),
    ("Evasion", ModKind::Inc, NONE),
    ("EvasionAndEnergyShield", ModKind::Inc, NONE),
    ("EnergyShield", ModKind::Inc, NONE),
    ("Ward", ModKind::Inc, NONE),
    ("ArmourAndEnergyShield", ModKind::Inc, NONE),
    ("Defences", ModKind::Inc, NONE),
    ("AlternateQualityArmour", ModKind::Base, NONE),
];

const BLOCK_LOCALS: [Local; 2] = [
    ("BlockChance", ModKind::Base, NONE),
    ("BlockChance", ModKind::Inc, NONE),
];

const IDOL_UNLOCK: Local = ("SocketedIdolsUseBondedModifiers", ModKind::Flag, NONE);

const NO_SPIRIT: Local = ("NoSpirit", ModKind::Flag, NONE);

const ITEM_LOCALS: [Local; 4] = [
    ("SocketedSoulCoreEffect", ModKind::Inc, NONE),
    ("SocketedRuneEffect", ModKind::Inc, NONE),
    ("SocketedAugmentItemEffect", ModKind::Inc, NONE),
    ("SocketedJewelEffect", ModKind::Inc, NONE),
];

const JEWEL_BASE_LOCALS: [Local; 4] = [
    ("CanSocketJewelBaseDiamond", ModKind::Flag, NONE),
    ("CanSocketJewelBaseSapphire", ModKind::Flag, NONE),
    ("CanSocketJewelBaseEmerald", ModKind::Flag, NONE),
    ("CanSocketJewelBaseRuby", ModKind::Flag, NONE),
];

const REQUIREMENT_LOCALS: [Local; 6] = [
    ("StrRequirement", ModKind::Base, NONE),
    ("StrRequirement", ModKind::Inc, NONE),
    ("DexRequirement", ModKind::Base, NONE),
    ("DexRequirement", ModKind::Inc, NONE),
    ("IntRequirement", ModKind::Base, NONE),
    ("IntRequirement", ModKind::Inc, NONE),
];

const CONVERSION_LOCALS: [Local; 3] = [
    (
        "AttributeRequirementsConvertedToStrength",
        ModKind::Base,
        NONE,
    ),
    (
        "AttributeRequirementsConvertedToDexterity",
        ModKind::Base,
        NONE,
    ),
    (
        "AttributeRequirementsConvertedToIntelligence",
        ModKind::Base,
        NONE,
    ),
];

#[derive(Clone, Copy, Debug, Default)]
struct Found {
    sum: f64,
    any_true: bool,
}

fn is_local(m: &Modifier, name: &ModName, (_, kind, flags): Local) -> bool {
    m.name == *name
        && m.kind == kind
        && m.flags == flags
        && m.keyword_flags == KeywordFlags::empty()
        && m.tags
            .first()
            .is_none_or(|tag| slot_tag(tag).is_some_and(|(kind, _)| kind == "InSlot"))
}

fn has_flag(mods: &[Modifier], local: Local) -> bool {
    let name = ModName::from_pob(local.0);
    mods.iter()
        .any(|m| is_local(m, &name, local) && !matches!(m.value, ModValue::Bool(false)))
}

fn take(mods: &mut Vec<Modifier>, local: Local) -> Found {
    let name = ModName::from_pob(local.0);
    let mut found = Found::default();
    mods.retain(|m| {
        let local = is_local(m, &name, local);
        if local {
            match &m.value {
                ModValue::Number(value) => found.sum += value,
                ModValue::Bool(value) => found.any_true |= value,
                _ => found.any_true = true,
            }
        }
        !local
    });
    found
}

fn take_all(mods: &mut Vec<Modifier>, locals: &[Local]) {
    for &local in locals {
        take(mods, local);
    }
}

fn has_slot_lists(base: &ItemBase) -> bool {
    base.weapon.is_some() || matches!(&*base.kind, "Wand" | "Sceptre" | "Staff" | "Ring")
}

fn slot_count(base: &ItemBase) -> u32 {
    if &*base.kind == "Ring" { 3 } else { 2 }
}

fn primary_slot(base: &ItemBase) -> &str {
    let sub_type = base.sub_type.as_deref();
    match &*base.kind {
        _ if base.weapon.is_some() => "Weapon 1",
        "Wand" | "Sceptre" | "Staff" => "Weapon 1",
        "Quiver" => "Weapon 2",
        _ if base.has_tag("shield") => "Weapon 2",
        "Ring" => "Ring 1",
        "Flask" => "Flask 1",
        _ if sub_type == Some("Transcendent Leg") => "Leg 1",
        _ if sub_type == Some("Transcendent Arm") => "Arm 1",
        kind => kind,
    }
}

fn list_mod(name: &str, key: &str, value: f64) -> Modifier {
    let mut table = LuaTable::new();
    for (field, value) in [
        ("key", ModValue::Str(key.into())),
        ("value", ModValue::Number(value)),
    ] {
        let inserted = table.insert(TableKey::Str(field.into()), value);
        debug_assert!(inserted.is_ok(), "only `mod` is refused");
    }
    new_mod(name, ModKind::List, ModValue::Table(table), None)
}

fn new_mod(name: &str, kind: ModKind, value: ModValue, source: Option<&str>) -> Modifier {
    Modifier {
        name: ModName::from_pob(name),
        kind,
        value,
        flags: ModFlags::empty(),
        keyword_flags: KeywordFlags::empty(),
        source: source.map(Source::new),
        tags: Box::default(),
        hidden_tags: Default::default(),
        source_slot: None,
    }
}

fn condition(var: &str, neg: bool) -> Tag {
    Tag {
        kind: TagKind::Condition(ConditionTag {
            actor: None,
            vars: OneOrList::One(VarId::from_pob(var)),
            neg,
        }),
        global_limit: None,
        unscalable: false,
    }
}

fn fill_slot_names(modifier: Modifier, slot_name: &str, slot: Option<u32>) -> Modifier {
    let hand = if slot == Some(1) {
        "MainHand"
    } else {
        "OffHand"
    };
    let other = if slot == Some(1) { "2" } else { "1" };
    let replace = |text: &str| {
        text.replace("{SlotName}", slot_name)
            .replace("{Hand}", hand)
            .replace("{OtherSlotNum}", other)
    };
    let visible = modifier.tags.len();
    let mut table = CanonValue::from(&modifier);
    let mut changed = false;
    if let CanonValue::Object(entries) = &mut table {
        for (key, tag) in entries.iter_mut() {
            let (CanonKey::Int(index), CanonValue::Object(fields)) = (key, tag) else {
                continue;
            };
            if usize::try_from(index.get()).is_ok_and(|index| index > visible) {
                continue;
            }
            for value in fields.values_mut() {
                if let CanonValue::Str(text) = value
                    && text.contains('{')
                {
                    let filled = replace(text);
                    changed |= filled != *text;
                    *text = filled;
                }
            }
        }
    }
    if !changed {
        return modifier;
    }
    // The filled table holds the same fields, so it decodes as the mod did; a string a tag
    // payload no longer accepts keeps the mod as it was.
    Modifier::try_from(&table).unwrap_or(modifier)
}

fn in_other_slot(modifier: &Modifier, slot: Option<u32>) -> bool {
    modifier.tags.iter().any(|tag| match slot_tag(tag) {
        Some(("InSlot" | "SlotNumber", num)) => num != slot.map(f64::from),
        _ => false,
    })
}

fn tie_to_hand(modifier: &mut Modifier, slot: Option<u32>) {
    let var = if slot == Some(1) {
        "MainHandAttack"
    } else {
        "OffHandAttack"
    };
    let name = modifier.name.to_pob();
    let flags = modifier.flags;
    let keyword_flags = modifier.keyword_flags;
    let hand_only = match &*name {
        "Accuracy" | "CritMultiplier" => flags == NONE,
        "ImpaleChance" => flags != ModFlags::SPELL,
        "LifeOnHit" | "ManaOnHit" | "PhysicalDamageLifeLeech" | "PhysicalDamageManaLeech" => {
            flags == ModFlags::ATTACK
        }
        _ => false,
    };
    let any_keyword = keyword_flags.is_empty() || keyword_flags == KeywordFlags::ATTACK;
    if hand_only && any_keyword && modifier.tags.is_empty() {
        modifier.fill_first_slot(condition(var, false));
    } else if matches!(&*name, "PoisonChance" | "BleedChance") && flags != ModFlags::SPELL {
        match &*modifier.tags {
            [] => modifier.fill_first_slot(condition(var, false)),
            [first] if is_critical_strike(first) && !modifier.is_gapped() => {
                let mut tags = modifier.tags.to_vec();
                tags.push(condition(var, false));
                modifier.tags = tags.into();
            }
            _ => {}
        }
    }
}

fn is_critical_strike(tag: &Tag) -> bool {
    matches!(&tag.kind, TagKind::Condition(condition)
        if condition.vars == OneOrList::One(VarId::from_pob("CriticalStrike")))
}

impl Item {
    /// Whether a mod of a line the item adds keeps to one slot by an `InSlot` or `SlotNumber`
    /// tag, so its slots' local stats may differ.
    #[must_use]
    pub fn keeps_to_a_slot(&self) -> bool {
        self.lines
            .iter()
            .filter(|line| line.copies > 0)
            .flat_map(|line| &line.mods)
            .flat_map(|modifier| modifier.tags.iter())
            .any(|tag| matches!(slot_tag(tag), Some(("InSlot" | "SlotNumber", _))))
    }

    /// The mods the item adds in slot `slot`, with `source` as their source, as PoB's
    /// `GetActiveModListForSlotNum` gives them without bonded mods: one list per slot for a
    /// weapon, wand, sceptre, staff or ring, which `slot` picks, and one list for any other
    /// item. `None` for a slot the item has no list for, and for flasks, charms and jewels,
    /// whose lists PoB does not add this way.
    ///
    /// # Errors
    ///
    /// [`ItemError::NoBase`] when `data` has no base of the item's id and
    /// [`ItemError::UnscalableRuneMod`] when a rune line's mod cannot be scaled.
    pub fn slot_mods(
        &self,
        data: &ItemData<'_>,
        slot: Option<u32>,
        source: &str,
    ) -> Result<Option<SlotMods>, ItemError> {
        let base = data.bases.by_id(&self.base).ok_or(ItemError::NoBase)?;
        if base.flask.is_some() || base.charm.is_some() || &*base.kind == "Jewel" {
            return Ok(None);
        }
        let slot = if has_slot_lists(base) {
            match slot {
                Some(slot) if (1..=slot_count(base)).contains(&slot) => Some(slot),
                _ => return Ok(None),
            }
        } else {
            None
        };
        let (base_list, unlocks_idols) = self.base_list(data, source)?;
        let mut mods = self.for_slot(base, base_list, slot, source);
        mods.bonded_idols = unlocks_idols && self.has_bonded_idol_lines();
        Ok(Some(mods))
    }

    fn has_bonded_idol_lines(&self) -> bool {
        self.lines.iter().any(|line| {
            line.flags.contains(&LineFlag::Bonded)
                && !line.flags.contains(&LineFlag::Disabled)
                && line.augment.as_deref() == Some("Idol")
                && line.extra.is_none()
                && !line.mods.is_empty()
        })
    }

    /// The item's mods before they are split by slot, with `source` as their source.
    ///
    /// # Errors
    ///
    /// [`ItemError::UnscalableRuneMod`] when a rune line's mod cannot be scaled.
    pub fn base_mods(&self, data: &ItemData<'_>, source: &str) -> Result<Vec<Modifier>, ItemError> {
        self.base_list(data, source).map(|(mods, _)| mods)
    }

    /// The weapon's stats in slot `slot`; none for an item that is no weapon.
    ///
    /// # Errors
    ///
    /// [`ItemError::NoBase`] when `data` has no base of the item's id and
    /// [`ItemError::UnscalableRuneMod`] when a rune line's mod cannot be scaled.
    pub fn weapon_in_slot(
        &self,
        data: &ItemData<'_>,
        slot: u32,
    ) -> Result<Option<WeaponData>, ItemError> {
        let base = data.bases.by_id(&self.base).ok_or(ItemError::NoBase)?;
        let quality = self.quality.unwrap_or(0.0);
        let precision = data.precision.scaling();
        weapon_data(
            base,
            &self.name,
            quality,
            &self.lines,
            precision,
            f64::from(slot),
        )
    }

    /// Whether the item grants a skill, as PoB's `grantedSkills` reads its base mod list: an
    /// `ExtraSkill` or `ExtraSkillVariant` mod of a line `BuildModList` adds there, a socketed
    /// rune's or soul core's included. An `ExtraSkill` named `Unknown`, which PoB skips, still
    /// counts, so a caller reporting the skill as unmodelled errs on the side of reporting.
    #[must_use]
    pub fn grants_skill(&self) -> bool {
        let names = ["ExtraSkill", "ExtraSkillVariant"].map(ModName::from_pob);
        self.base_lines()
            .flat_map(|line| &line.mods)
            .any(|modifier| names.contains(&modifier.name))
    }

    /// The lines whose mods `BuildModList` adds to the base mod list: included, fully parsed,
    /// not disabled and not bonded.
    fn base_lines(&self) -> impl Iterator<Item = &ModLine> {
        self.lines.iter().filter(|line| {
            line.copies > 0
                && line.extra.is_none()
                && !line.flags.contains(&LineFlag::Disabled)
                && !line.flags.contains(&LineFlag::Bonded)
        })
    }

    fn base_list(
        &self,
        data: &ItemData<'_>,
        source: &str,
    ) -> Result<(Vec<Modifier>, bool), ItemError> {
        let mut mods: Vec<Modifier> = self
            .base_lines()
            .flat_map(|line| {
                let copies = usize::try_from(line.copies).unwrap_or(0);
                line.mods
                    .iter()
                    .flat_map(move |m| std::iter::repeat_n(m.clone(), copies))
            })
            .chain(scaled_rune_mods(&self.lines, data.precision.scaling())?)
            .collect();
        for modifier in &mut mods {
            modifier.set_source(source);
        }
        if NO_ENERGY_SHIELD.contains(&&*self.name) {
            mods.push(list_mod("ArmourData", "EnergyShield", 0.0));
        }
        let unlocks_idols = take(&mut mods, IDOL_UNLOCK).any_true;
        take_all(&mut mods, &ITEM_LOCALS);
        let restricted = mods.iter().any(|m| {
            m.name == ModName::from_pob("JewelSocketRestriction")
                && m.kind == ModKind::Flag
                && m.tags.is_empty()
                && matches!(m.value, ModValue::Bool(true))
        });
        if restricted {
            take_all(&mut mods, &JEWEL_BASE_LOCALS);
        }
        let none = take(&mut mods, ("NoAttributeRequirements", ModKind::Flag, NONE));
        if !none.any_true {
            let converted = take(
                &mut mods,
                ("AttributeRequirementsConverted", ModKind::Flag, NONE),
            );
            if converted.any_true {
                take_all(&mut mods, &CONVERSION_LOCALS);
            }
            take_all(&mut mods, &REQUIREMENT_LOCALS);
        }
        Ok((mods, unlocks_idols))
    }

    fn for_slot(
        &self,
        base: &ItemBase,
        base_list: Vec<Modifier>,
        slot: Option<u32>,
        source: &str,
    ) -> SlotMods {
        let primary = primary_slot(base);
        let slot_name = if slot == Some(2) {
            primary.replace('1', "2")
        } else {
            primary.to_owned()
        };
        let mut mods: Vec<Modifier> = base_list
            .into_iter()
            .filter(|m| !in_other_slot(m, slot))
            .map(|m| {
                let mut m = fill_slot_names(m, &slot_name, slot);
                m.source_slot = Some(Box::new(SourceSlot {
                    name: Some(slot_name.as_str().into()),
                    num: None,
                }));
                m
            })
            .collect();
        take(&mut mods, ("Quality", ModKind::Base, NONE));
        if let Some(quality) = self.quality {
            let name = format!("Multiplier:QualityOn{slot_name}");
            mods.push(new_mod(
                &name,
                ModKind::Base,
                ModValue::Number(quality),
                Some("Quality"),
            ));
        }
        let spirit = match base.spirit {
            Some(_) if slot == Some(2) && has_flag(&mods, NO_SPIRIT) => None,
            Some(_) if take(&mut mods, NO_SPIRIT).any_true => None,
            Some(spirit) => {
                let flat = spirit + take(&mut mods, ("Spirit", ModKind::Base, NONE)).sum;
                let inc = take(&mut mods, ("Spirit", ModKind::Inc, NONE)).sum;
                Some(round(flat * (1.0 + inc / 100.0)))
            }
            None => None,
        };
        let charm_limit = base
            .charm_limit
            .map(|limit| limit + take(&mut mods, ("CharmLimit", ModKind::Base, NONE)).sum);
        if let Some(weapon) = &base.weapon {
            take_all(&mut mods, &WEAPON_LOCALS);
            if weapon.reload_time.is_some() {
                take(&mut mods, RELOAD_LOCAL);
            }
            for modifier in &mut mods {
                tie_to_hand(modifier, slot);
            }
        } else if let Some(armour) = &base.armour {
            take_all(&mut mods, &ARMOUR_LOCALS);
            if armour.block_chance.is_some() {
                take_all(&mut mods, &BLOCK_LOCALS);
            }
            if let Some(penalty) = armour.movement_penalty {
                let mut movement = new_mod(
                    "MovementSpeed",
                    ModKind::Base,
                    ModValue::Number(-penalty),
                    Some(source),
                );
                movement.tags = Box::new([condition("IgnoreMovementPenalties", true)]);
                mods.push(movement);
            }
        }
        SlotMods {
            mods,
            spirit,
            charm_limit,
            bonded_idols: false,
        }
    }
}
