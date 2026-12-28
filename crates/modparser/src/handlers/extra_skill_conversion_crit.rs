//! The "Extra skill/support" to "Crit" sections of `specialModList`
//! (design note 0007 §7.4, M2-17).

// Behaviour reference: Modules/ModParser.lua grantedExtraSkill (lines 2224-2231),
// triggerExtraSkill (lines 2233-2246), triggeredSkillVariant (lines 2248-2253), extraSupport
// (lines 2254-2288) and specialModList (lines 3671-3680, 3687, 3690, 3696, 3697, 3700, 3701,
// 3708, 3709, 3711, 3713, 3727, 3730, 3734, 3738, 3743, 3748, 3753, 3758, 3763, 3767, 3770-3779,
// 3781, 3785, 3788, 3791, 3794, 3797, 3800, 3805, 3827-3829, 3831, 3834, 3838, 3839, 3852-3854)
// @ 868135ae

use tc_core::ParseResult;
use tc_core::canon::CanonValue;
use tc_core::model::{
    HiddenTags, KeywordFlags, LuaTable, ModFlags, ModKind, ModName, ModValue, Modifier,
};

use super::combinators::Field::{Arg as Param, Bool, Camel, Concat, Str, Strs, Table, ToNumber};
use super::combinators::Source::Cap;
use super::combinators::{
    Mods, Num, Stat, TagLit, cap, convert, extra_skill, field, fields, flag, gain_as, list_mod,
    lit, num, per, skill_type, stat, stat_between, stat_upper, table, while_,
};
use super::{Arg, Args, Binding, HandlerCx, HandlerError, SpecialHandler};
use crate::tag::lua_tag;

/// `{ type = "Condition", var = "{Hand}Attack" }`.
const HAND_ATTACK: TagLit = while_("{Hand}Attack");

/// `{ type = "Condition", var = "CriticalStrike", neg = true }`.
const NOT_CRITICAL: TagLit = table(&[
    ("type", Str("Condition")),
    ("var", Str("CriticalStrike")),
    ("neg", Bool(true)),
]);

/// `{ type = "SkillName", skillNameList = { "Spectral Shield Throw", "Shield Crush" },
/// includeTransfigured = true }`.
const SHIELD_SKILLS: TagLit = table(&[
    ("type", Str("SkillName")),
    (
        "skillNameList",
        Strs(&["Spectral Shield Throw", "Shield Crush"]),
    ),
    ("includeTransfigured", Bool(true)),
]);

/// `{ type = "SkillName", skillNameList = { "Dominating Blow", "Absolution" },
/// includeTransfigured = true }`.
const DOMINATING_BLOW_OR_ABSOLUTION: TagLit = table(&[
    ("type", Str("SkillName")),
    ("skillNameList", Strs(&["Dominating Blow", "Absolution"])),
    ("includeTransfigured", Bool(true)),
]);

/// `{ type = "SkillId", skillId = "BloodbarrierPlayer" }`.
const BLOOD_BARRIER: TagLit = table(&[
    ("type", Str("SkillId")),
    ("skillId", Str("BloodbarrierPlayer")),
]);

/// `mod(from .. "DamageGainAs" .. element, "BASE", num)` for lightning, cold and fire, in that
/// order.
const fn each_element(from: &'static str) -> [Stat; 3] {
    [
        gain_as(from, "Lightning", num()),
        gain_as(from, "Cold", num()),
        gain_as(from, "Fire", num()),
    ]
}

/// [`each_element`] of physical damage with the mod flags `flags`.
const fn each_element_with(flags: ModFlags) -> Mods<3> {
    let [lightning, cold, fire] = each_element("Physical");
    Mods([lightning.flags(flags), cold.flags(flags), fire.flags(flags)])
}

/// [`each_element`] of physical damage with the tags `tags`, behind a `nil` when `gapped`.
const fn each_element_tagged(tags: &'static [TagLit], gapped: bool) -> Mods<3> {
    let [lightning, cold, fire] = each_element("Physical");
    if gapped {
        Mods([
            lightning.tags(tags).gapped(),
            cold.tags(tags).gapped(),
            fire.tags(tags).gapped(),
        ])
    } else {
        Mods([lightning.tags(tags), cold.tags(tags), fire.tags(tags)])
    }
}

/// `{ flag(name), mod("Improved" .. name, "MAX", value) }`.
const fn applies_at(name: &'static str, improved: &'static str, value: Num) -> Mods<2> {
    Mods([flag(name), stat(improved).max(value)])
}

/// `{ mod(name, "BASE", value, 0, 0, tag) }`.
const fn skill_conversion(name: &'static str, value: Num, tag: TagLit) -> Mods<1> {
    Mods([stat(name).base(value).tag(tag)])
}

/// `mod("EnemyModifier", "LIST", { mod = convert(from, to, num, tags…) })`.
const fn enemy_conversion(tags: &'static [TagLit]) -> Mods<1> {
    Mods([convert(Cap(2), Cap(3), num())
        .tags(tags)
        .inside("EnemyModifier")])
}

/// `{ mod("LinkedSupport", "LIST", { targetSlotName = "Weapon 1" }) }`.
const LINKED_TO_WEAPON: Mods<1> =
    Mods([stat("LinkedSupport").list(field(Table(&[("targetSlotName", Str("Weapon 1"))])))]);

/// `{ mod("LinkedSupport", "LIST", { targetSlotName = "Body Armour" }) }`.
const LINKED_TO_BODY_ARMOUR: Mods<1> =
    Mods([stat("LinkedSupport").list(field(Table(&[("targetSlotName", Str("Body Armour"))])))]);

/// The tags of the added lightning damage of shield crush and spectral shield throw.
const SHIELD_ADDED_TAGS: &[TagLit] = &[
    while_("OffHandAttack"),
    table(&[
        ("type", Str("PerStat")),
        ("stat", Str("EnergyShieldOnWeapon 2")),
        ("div", Param(Cap(3))),
    ]),
    SHIELD_SKILLS,
];

/// `triggerExtraSkill(skill, nil, { onCrit = true })`.
const TRIGGERED_ON_CRIT: TriggerExtraSkill = TriggerExtraSkill {
    level: None,
    no_supports: false,
    on_crit: true,
};

pub(super) const BINDINGS: &[Binding] = &[
    Binding::special(
        "^trigger (.+) on melee critical hit$",
        "c1f571b261202304",
        &TRIGGERED_ON_CRIT,
    ),
    Binding::special(
        "^trigger (.+) on critical hit with spells$",
        "6a5da3f15df7c80b",
        &TRIGGERED_ON_CRIT,
    ),
    Binding::special(
        "^trigger (.+) skill on .+$",
        "a694af59740dcc1d",
        &triggered_variant,
    ),
    Binding::special(
        "^trigger (.+) every [%d%.]+ metres travelled$",
        "4c9df5ffe231dd8b",
        &triggered_variant,
    ),
    Binding::special(
        "^grants skill: (%D+)$",
        "4769eaddc92f0de6",
        &extra_skill(Cap(1), lit(1.0)),
    ),
    Binding::special(
        "^grants skill: level (%d+) (.+)$",
        "afba95ce2c3ad4a9",
        &extra_skill(Cap(2), num()),
    ),
    Binding::special(
        "^curse enemies with (%D+) on %a+$",
        "b8d006a97f9e8fc3",
        &TriggerExtraSkill {
            level: Some(1.0),
            no_supports: true,
            on_crit: false,
        },
    ),
    Binding::special(
        "^socketed [%a+]* ?gems a?r?e? ?supported by level (%d+) (.+)$",
        "a7dc2dce81c96ef0",
        &socketed_supported,
    ),
    Binding::special(
        "^skills from equipped (.+) are supported by level (%d+) (.+)$",
        "a88a71229d1110f1",
        &equipped_supported,
    ),
    Binding::special(
        "^socketed support gems can also support skills from y?o?u?r? ?e?q?u?i?p?p?e?d? ?([%a%s]+)$",
        "9076d32eee6a2ef8",
        &linked_support_slot,
    ),
    Binding::special(
        "^socketed projectile spells have %+([%d%.]+) seconds to cooldown$",
        "2416010efa6f1c68",
        &Mods([stat("CooldownRecovery").base(num()).tags(&[
            table(&[("type", Str("SocketedIn")), ("slotName", Str("{SlotName}"))]),
            skill_type("Projectile"),
            skill_type("Spell"),
        ])]),
    ),
    Binding::special(
        "^inflict corrupted blood for ([%d%.]+) seconds on block, dealing ([%d%.]+)%% of your maximum life as physical damage per second$",
        "3b78f4c7cfbc8be8",
        &corrupted_blood,
    ),
    Binding::special(
        "^your hits treat cold resistance as (%d+)%% higher than actual value$",
        "d17af76853cfee01",
        &Mods([stat("ColdPenetration")
            .base(num().neg())
            .keyword(KeywordFlags::HIT)]),
    ),
    Binding::special(
        "^your hits can penetrate elemental resistances down to a minimum of %-(%d+)%%$",
        "76071fa925cd4ff9",
        &Mods([stat("ElementalPenetrationMinimum")
            .base(num().neg())
            .keyword(KeywordFlags::HIT)]),
    ),
    Binding::special(
        "^increases and reductions to minion damage also affects? you at (%d+)%% of their value$",
        "5a0170a93472963d",
        &applies_at(
            "MinionDamageAppliesToPlayer",
            "ImprovedMinionDamageAppliesToPlayer",
            num(),
        ),
    ),
    Binding::special(
        "^increases and reductions to minion damage also affect dominating blow and absolution at (%d+)%% of their value$",
        "142d00b98904e53c",
        &Mods([
            flag("MinionDamageAppliesToPlayer").tag(DOMINATING_BLOW_OR_ABSOLUTION),
            stat("ImprovedMinionDamageAppliesToPlayer")
                .max(num())
                .tag(DOMINATING_BLOW_OR_ABSOLUTION),
        ]),
    ),
    Binding::special(
        "^increases and reductions to cast speed apply to attack speed at (%d+)%% of their value$",
        "6ed79c9294d2ab8d",
        &applies_at(
            "CastSpeedAppliesToAttacks",
            "ImprovedCastSpeedAppliesToAttacks",
            num(),
        ),
    ),
    Binding::special(
        "^increases and reductions to cast speed apply to attack speed$",
        "ff7768d928b6eee1",
        &applies_at(
            "CastSpeedAppliesToAttacks",
            "ImprovedCastSpeedAppliesToAttacks",
            lit(100.0),
        ),
    ),
    Binding::special(
        "^increases and reductions to spell damage also apply to attacks at (%d+)%% of their value$",
        "f9b4c1b68a185577",
        &applies_at(
            "SpellDamageAppliesToAttacks",
            "ImprovedSpellDamageAppliesToAttacks",
            num(),
        ),
    ),
    Binding::special(
        "^increases and reductions to maximum mana also apply to shock effect at (%d+)%% of their value$",
        "950448f09bda1007",
        &applies_at(
            "ManaAppliesToShockEffect",
            "ImprovedManaAppliesToShockEffect",
            num(),
        ),
    ),
    Binding::special(
        "^increases and reductions to armour also apply to energy shield recharge rate at (%d+)%% of their value$",
        "effc353cd18807f1",
        &applies_at(
            "ArmourAppliesToEnergyShieldRecharge",
            "ImprovedArmourAppliesToEnergyShieldRecharge",
            num(),
        ),
    ),
    Binding::special(
        "^modifiers to maximum (%a+) resistance also [ga][rp][ap][nl][ty] ?t?o? maximum (%a+) and (%a+) resistances?$",
        "08d6c16f93bf01ae",
        &Mods([
            stat_between(Cap(1), "MaxResConvertTo", Cap(2)).base(lit(100.0)),
            stat_between(Cap(1), "MaxResConvertTo", Cap(3)).base(lit(100.0)),
        ]),
    ),
    Binding::special(
        "^modifiers to (%a+) resistance also [ga][rp][ap][nl][ty] ?t?o? (%a+) and (%a+) resistances? at (%d+)%% of their value$",
        "e8d15ad2104950c1",
        &Mods([
            stat_between(Cap(1), "ResConvertTo", Cap(2)).base(field(ToNumber(Cap(4)))),
            stat_between(Cap(1), "ResConvertTo", Cap(3)).base(field(ToNumber(Cap(4)))),
        ]),
    ),
    Binding::special(
        "^gain (%d+)%% of bow physical damage as extra damage of each element$",
        "5c9cb44ab06bd161",
        &each_element_with(ModFlags::BOW),
    ),
    Binding::special(
        "^gain (%d+)%% of weapon physical damage as extra damage of each element$",
        "daa4c03be9c3c135",
        &each_element_with(ModFlags::WEAPON),
    ),
    Binding::special(
        "^attacks with this weapon gain (%d+)%% of physical damage as extra damage of each element$",
        "4d4e226ea4e234f4",
        &each_element_tagged(&[HAND_ATTACK, skill_type("Attack")], true),
    ),
    Binding::special(
        "^gain (%d+)%% of physical damage as extra damage of each element per spirit charge$",
        "54c0be1ad7f5e1fc",
        &each_element_tagged(&[per("SpiritCharge").tag()], false),
    ),
    Binding::special(
        "^gain (%d+)%% of damage as extra damage of all elements$",
        "8f9d9645943bfc00",
        &Mods(each_element("")),
    ),
    Binding::special(
        "^attacks with this weapon have added (%a+) damage equal to (%d+)%% to (%d+)%% of maximum (%a+)$",
        "17d1b38364b13dda",
        &Mods([
            stat_upper("", Cap(1), "Min").base(lit(1.0)).tags(&[
                table(&[
                    ("type", Str("PercentStat")),
                    ("stat", Str("Mana")),
                    ("percent", Param(Cap(2))),
                ]),
                HAND_ATTACK,
                skill_type("Attack"),
            ]),
            stat_upper("", Cap(1), "Max").base(lit(1.0)).tags(&[
                table(&[
                    ("type", Str("PercentStat")),
                    ("stat", Str("Mana")),
                    ("percent", Param(Cap(3))),
                ]),
                HAND_ATTACK,
                skill_type("Attack"),
            ]),
        ]),
    ),
    Binding::special(
        "^convert (%d+)%% of (%a+) damage of (%a+) skills to (%a+) damage$",
        "da49491d1c5796cb",
        &skill_type_conversion,
    ),
    Binding::special(
        "^gain (%d+)%% of weapon physical damage as extra damage of an? r?a?n?d?o?m? ?element$",
        "0822e75c2ff65ee6",
        &Mods([gain_as("Physical", "Random", num()).flags(ModFlags::WEAPON)]),
    ),
    Binding::special(
        "^gain (%d+)%% of physical damage as extra damage of a random element$",
        "ce3ef3292c46b633",
        &Mods([gain_as("Physical", "Random", num())]),
    ),
    Binding::special(
        "^(%d+)%% chance for hits to deal (%d+)%% of physical damage as extra damage of a random element$",
        "0ac2bfdf1f80fedb",
        &random_element_chance,
    ),
    Binding::special(
        "^gain (%d+)%% of physical damage as a random element if you've cast (.-) in the past (%d+) seconds$",
        "edb2c4ff0aa62eaa",
        &Mods([gain_as("Physical", "Random", num()).tag(table(&[
            ("type", Str("Condition")),
            ("var", Concat(&[Str("SelfCast"), Camel(Cap(2))])),
        ]))]),
    ),
    Binding::special(
        "^gain (%d+)%% of physical damage as extra damage of a random element while you are ignited$",
        "695454aa97fb8839",
        &Mods([gain_as("Physical", "Random", num()).tag(while_("Ignited"))]),
    ),
    Binding::special(
        "^(%d+)%% of physical damage from hits with this weapon is converted to a random element$",
        "e8bdb5c45f1c2b31",
        &Mods([stat("PhysicalDamageConvertToRandom").base(num())]),
    ),
    Binding::special(
        "^(%d+)%% of physical damage converted to a random element$",
        "9e0eef074661c13f",
        &Mods([stat("PhysicalDamageConvertToRandom").base(num())]),
    ),
    Binding::special(
        "^nearby enemies convert (%d+)%% of their (%a+) damage to (%a+)$",
        "88220cfd6ee29547",
        &enemy_conversion(&[]),
    ),
    Binding::special(
        "^enemies ignited by you have (%d+)%% of (%a+) damage they deal converted to (%a+)$",
        "95470d188bf31e50",
        &enemy_conversion(&[while_("Ignited")]),
    ),
    Binding::special(
        "^enemies shocked by you have (%d+)%% of (%a+) damage they deal converted to (%a+)$",
        "0b77b2f00bda0ac6",
        &enemy_conversion(&[while_("Shocked")]),
    ),
    Binding::special(
        "^shield crush and spectral shield throw gains (%d+) to (%d+) added lightning damage per (%d+) energy shield on shield$",
        "0db65c1ca348af49",
        &Mods([
            stat("LightningMin").base(cap(1)).tags(SHIELD_ADDED_TAGS),
            stat("LightningMax").base(cap(2)).tags(SHIELD_ADDED_TAGS),
        ]),
    ),
    Binding::special(
        "^(%d+)%% of shield crush and spectral shield throw physical damage converted to lightning damage$",
        "0adfeaf4ebb7f321",
        &skill_conversion(
            "SkillPhysicalDamageConvertToLightning",
            num(),
            SHIELD_SKILLS,
        ),
    ),
    Binding::special(
        "^(%d+)%% of exsanguinate and reap physical damage converted to fire damage$",
        "20c3b0cab8d26a8a",
        &skill_conversion(
            "SkillPhysicalDamageConvertToFire",
            num(),
            table(&[
                ("type", Str("SkillName")),
                ("skillNameList", Strs(&["Exsanguinate", "Reap"])),
                ("includeTransfigured", Bool(true)),
            ]),
        ),
    ),
    Binding::special(
        "^%-(%d+)%% of toxic rain physical damage converted to chaos damage$",
        "e7a5f5d51ce0cfba",
        &skill_conversion(
            "SkillPhysicalDamageConvertToChaos",
            num().neg(),
            table(&[
                ("type", Str("SkillName")),
                ("skillName", Str("Toxic Rain")),
                ("includeTransfigured", Bool(true)),
            ]),
        ),
    ),
    Binding::special(
        "^cobra lash and venom gyre have %-(%d+)%% of physical damage converted to chaos damage$",
        "27d3f1d551b26ba7",
        &skill_conversion(
            "SkillPhysicalDamageConvertToChaos",
            num().neg(),
            table(&[
                ("type", Str("SkillName")),
                ("skillNameList", Strs(&["Cobra Lash", "Venom Gyre"])),
            ]),
        ),
    ),
    Binding::special(
        "^(%d+)%% of consecrated path and purifying flame fire damage converted to chaos damage$",
        "a47f7823511a3b29",
        &skill_conversion(
            "SkillFireDamageConvertToChaos",
            num(),
            table(&[
                ("type", Str("SkillName")),
                (
                    "skillNameList",
                    Strs(&["Consecrated Path", "Purifying Flame"]),
                ),
                ("includeTransfigured", Bool(true)),
            ]),
        ),
    ),
    Binding::special(
        "^(%d+)%% of manabond and stormbind lightning damage converted to cold damage$",
        "0f32eb92c6ee0c95",
        &skill_conversion(
            "SkillLightningDamageConvertToCold",
            num(),
            table(&[
                ("type", Str("SkillName")),
                ("skillNameList", Strs(&["Manabond", "Stormbind"])),
                ("includeTransfigured", Bool(true)),
            ]),
        ),
    ),
    Binding::special(
        "^convert (%d+)%% of requirements to (%a+)$",
        "cea0ffdd0d7b9093",
        &Mods([
            flag("AttributeRequirementsConverted"),
            stat_upper("AttributeRequirementsConvertedTo", Cap(2), "").base(cap(1)),
        ]),
    ),
    Binding::special(
        "^barrage and frenzy have (%d+)%% increased critical hit chance per endurance charge$",
        "fed7581e8d7d1653",
        &Mods([stat("CritChance").inc(num()).tags(&[
            per("EnduranceCharge").tag(),
            table(&[
                ("type", Str("SkillName")),
                ("skillNameList", Strs(&["Barrage", "Frenzy"])),
                ("includeTransfigured", Bool(true)),
            ]),
        ])]),
    ),
    Binding::special(
        "^%+(%d+)%% to critical damage bonus per power charge$",
        "24b260d2c67a69be",
        &Mods([stat("CritMultiplier")
            .inc(num())
            .tag(per("PowerCharge").tag())]),
    ),
    Binding::special(
        "^non%-critical hits deal (%d+)%% damage$",
        "bc483582cf685920",
        &non_critical_damage,
    ),
    Binding::special(
        "^non%-critical hits deal (%d+)%% less damage$",
        "bb00a9c2d6893aba",
        &Mods([stat("Damage")
            .more(num().neg())
            .flags(ModFlags::HIT)
            .tag(NOT_CRITICAL)]),
    ),
    Binding::special(
        "^critical hits penetrate (%d+)%% of enemy elemental resistances while affected by zealotry$",
        "781c84b49b395acf",
        &Mods([stat("ElementalPenetration")
            .base(num())
            .tags(&[while_("CriticalStrike"), while_("AffectedByZealotry")])]),
    ),
    Binding::special(
        "^([%+%-]%d+)%% to critical damage bonus if you've shattered an enemy recently$",
        "a9ced7f94d1da993",
        &Mods([stat("CritMultiplier")
            .base(num())
            .tag(while_("ShatteredEnemyRecently"))]),
    ),
    Binding::special(
        "^(%d+)%% chance to gain a flask charge when you deal a critical hit$",
        "6faacc65d6abbeaa",
        &Mods([stat("FlaskChargeOnCritChance").base(num())]),
    ),
    Binding::special(
        "^hits have (%d+)%% increased critical hit chance against you$",
        "d2655236445fb3a3",
        &Mods([stat("EnemyCritChance").inc(num())]),
    ),
    Binding::special(
        "^hits have (%d+)%% reduced critical hit chance against you$",
        "d147947258d42fb8",
        &Mods([stat("EnemyCritChance").inc(num().neg())]),
    ),
    Binding::special(
        "^stuns from critical hits have (%d+)%% increased duration$",
        "78f76e7945dbadf4",
        &Mods([stat("EnemyStunDurationOnCrit").inc(num())]),
    ),
];

/// `function(num, _, support) return extraSupport(support, num) end`.
fn socketed_supported(
    args: &Args<'_>,
    cx: &mut HandlerCx<'_>,
) -> Result<ParseResult, HandlerError> {
    extra_support(args.cap(2), args.first(), Arg::Nil, cx)
}

/// `function(_, slot, level, support) return extraSupport(support, level, slot) end`.
fn equipped_supported(
    args: &Args<'_>,
    cx: &mut HandlerCx<'_>,
) -> Result<ParseResult, HandlerError> {
    extra_support(args.cap(3), args.cap(2), args.cap(1), cx)
}

/// `extraSupport(name, level, slot)`: for the skill PoB knows by `name` (or by `name` less a
/// leading "increased " or a trailing " support"), an `ExtraSupport` mod in `slot`'s sockets of
/// its support gem's skill, and of each of that gem's additional skills (an `ExtraSkill` for an
/// active one); of the skill itself when no support gem has its name. No list for an unknown
/// name. The global `itemSlotName` is `nil` while parsing a line.
fn extra_support(
    name: Arg<'_>,
    level: Arg<'_>,
    slot: Arg<'_>,
    cx: &mut HandlerCx<'_>,
) -> Result<ParseResult, HandlerError> {
    let Arg::Text(name) = name else {
        return Err(HandlerError::Lua);
    };
    let name = utf8(name)?;
    let slot = match slot {
        Arg::Text(slot) => capitalise_words(utf8(slot)?),
        Arg::Nil => "{SlotName}".to_owned(),
        Arg::Number(_) => return Err(HandlerError::Unrepresentable),
    };
    let level = level.to_number();
    let (tables, data) = (cx.tables, cx.gems);
    let gems = &tables.gem_id_lookup;
    let skill_id = (gems.get(name))
        .or_else(|| gems.get(name.strip_prefix("increased ").unwrap_or(name)))
        .or_else(|| gems.get(name.strip_suffix(" support").unwrap_or(name)));
    let Some(skill_id) = skill_id else {
        return Ok(ParseResult {
            mods: None,
            extra: None,
        });
    };
    let skill = data.skill(skill_id).ok_or(HandlerError::Lua)?;
    let support_name = format!("{} Support", skill.name).to_ascii_lowercase();
    let socketed = || {
        let fields = [("type", "SocketedIn"), ("slotName", slot.as_str())];
        let fields = fields.map(|(key, value)| (key, CanonValue::Str(value.into())));
        lua_tag(fields)
            .map(|tag| Box::from([tag]))
            .ok_or(HandlerError::Unrepresentable)
    };
    let payload = |skill_id: &str| {
        fields([
            ("skillId", Some(ModValue::Str(skill_id.into()))),
            ("level", level.map(ModValue::Number)),
        ])
    };
    let Some(gem_id) = tables.gem_for_base_name.get(support_name.as_str()) else {
        let support = list_mod("ExtraSupport", payload(skill_id)?, socketed()?, cx)?;
        return Ok(ParseResult {
            mods: Some(vec![support]),
            extra: None,
        });
    };
    let gem = data.gem(gem_id).ok_or(HandlerError::Lua)?;
    let granted = payload(&gem.granted_effect)?;
    let mut mods = vec![list_mod("ExtraSupport", granted, socketed()?, cx)?];
    let ids = gem.additional_granted_effects.iter();
    let additional = ids.clone().filter_map(|id| data.skill(id));
    for (additional, id) in additional.zip(ids) {
        let modifier = if additional.support {
            list_mod("ExtraSupport", payload(id)?, socketed()?, cx)?
        } else {
            list_mod("ExtraSkill", payload(id)?, Box::default(), cx)?
        };
        mods.push(modifier);
    }
    Ok(ParseResult {
        mods: Some(mods),
        extra: None,
    })
}

/// `string.gsub(" " .. slot, "%W%l", string.upper):sub(2)`: each lowercase ASCII letter that
/// starts `slot` or follows a character other than an ASCII letter or digit, in upper case.
fn capitalise_words(slot: &str) -> String {
    let mut after_alphanumeric = false;
    (slot.chars())
        .map(|c| {
            let upper = !after_alphanumeric && c.is_ascii_lowercase();
            after_alphanumeric = c.is_ascii_alphanumeric();
            if upper { c.to_ascii_uppercase() } else { c }
        })
        .collect()
}

/// `text` as a string; a line that is not UTF-8 has no answer.
fn utf8(text: &[u8]) -> Result<&str, HandlerError> {
    str::from_utf8(text).map_err(|_| HandlerError::Unrepresentable)
}

/// `triggerExtraSkill(skill, level, options)`, the skill named by the first capture: an
/// `ExtraSkill` it triggers at `level`, or without a level a `triggered` `SkillData` mod of
/// the skill the "Grants Skill" line grants; with `onCrit`, a `triggerOnCrit` one as well,
/// whether or not PoB knows the skill.
#[derive(Debug)]
struct TriggerExtraSkill {
    level: Option<f64>,
    no_supports: bool,
    on_crit: bool,
}

impl SpecialHandler for TriggerExtraSkill {
    fn apply(&self, args: &Args<'_>, cx: &mut HandlerCx<'_>) -> Result<ParseResult, HandlerError> {
        let Arg::Text(name) = args.cap(1) else {
            return Err(HandlerError::Lua);
        };
        let name = utf8(name)?.replace(" skill", "");
        let skill_id = cx.tables.gem_id_lookup.get(name.as_str());
        let mut mods = Vec::with_capacity(2);
        match (skill_id, self.level) {
            (Some(skill_id), Some(level)) => {
                let value = fields([
                    ("skillId", Some(ModValue::Str(skill_id.clone()))),
                    ("level", Some(ModValue::Number(level))),
                    (
                        "noSupports",
                        self.no_supports.then_some(ModValue::Bool(true)),
                    ),
                    ("triggered", Some(ModValue::Bool(true))),
                ])?;
                mods.push(list_mod("ExtraSkill", value, Box::default(), cx)?);
            }
            (Some(skill_id), None) => mods.push(skill_data("triggered", Some(skill_id), cx)?),
            (None, _) => {}
        }
        if self.on_crit {
            let skill_id = skill_id.map(AsRef::as_ref);
            mods.push(skill_data("triggerOnCrit", skill_id, cx)?);
        }
        Ok(ParseResult {
            mods: Some(mods),
            extra: None,
        })
    }
}

/// `mod("ExtraSkillMod", "LIST", { mod = mod("SkillData", "LIST", { key = key, value = true }) },
/// { type = "SkillId", skillId = skill_id })`.
fn skill_data(
    key: &str,
    skill_id: Option<&str>,
    cx: &mut HandlerCx<'_>,
) -> Result<Modifier, HandlerError> {
    let data = fields([
        ("key", Some(ModValue::Str(key.into()))),
        ("value", Some(ModValue::Bool(true))),
    ])?;
    let mut value = LuaTable::new();
    value.set_nested_mod(Some(Modifier {
        name: ModName::from_pob("SkillData"),
        kind: ModKind::List,
        value: ModValue::Table(data),
        flags: ModFlags::empty(),
        keyword_flags: KeywordFlags::empty(),
        source: None,
        tags: Box::default(),
        hidden_tags: HiddenTags::default(),
        source_slot: None,
    }));
    let kind = ("type", CanonValue::Str("SkillId".into()));
    let skill_id = skill_id.map(|id| ("skillId", CanonValue::Str(id.into())));
    let tag = lua_tag([kind].into_iter().chain(skill_id)).ok_or(HandlerError::Unrepresentable)?;
    list_mod("ExtraSkillMod", value, Box::from([tag]), cx)
}

/// `function(_, skill) return triggeredSkillVariant(skill) end`: an `ExtraSkillVariant` swapping
/// the skill for the triggered version a unique grants; without one, no list and the skill's
/// name left over.
fn triggered_variant(args: &Args<'_>, cx: &mut HandlerCx<'_>) -> Result<ParseResult, HandlerError> {
    let Arg::Text(name) = args.cap(1) else {
        return Err(HandlerError::Unrepresentable);
    };
    let name = utf8(name)?;
    let Some(variant) = cx.tables.triggered_gem_id_lookup.get(name) else {
        return Ok(ParseResult {
            mods: None,
            extra: Some(name.into()),
        });
    };
    let skill_id = cx.tables.gem_id_lookup.get(name);
    let value = fields([
        ("skillId", skill_id.map(|id| ModValue::Str(id.clone()))),
        ("variantId", Some(ModValue::Str(variant.clone()))),
    ])?;
    Ok(ParseResult {
        mods: Some(vec![list_mod(
            "ExtraSkillVariant",
            value,
            Box::default(),
            cx,
        )?]),
        extra: None,
    })
}

/// `function(_, itemSlotName)`: support links to the main hand weapon for "main hand", to the
/// body armour for any other slot.
fn linked_support_slot(
    args: &Args<'_>,
    cx: &mut HandlerCx<'_>,
) -> Result<ParseResult, HandlerError> {
    if matches!(args.cap(1), Arg::Text(b"main hand")) {
        LINKED_TO_WEAPON.apply(args, cx)
    } else {
        LINKED_TO_BODY_ARMOUR.apply(args, cx)
    }
}

/// `function(_, duration, percent)`: the `Bloodbarrier` skill with its three stats, the duration
/// `floor(tonumber(duration) * 1000 + 0.001)` milliseconds; a duration that is not a number
/// raises, a percent that is not one leaves its value out.
fn corrupted_blood(args: &Args<'_>, cx: &mut HandlerCx<'_>) -> Result<ParseResult, HandlerError> {
    let duration = args.cap(1).to_number().ok_or(HandlerError::Lua)?;
    let duration = (duration * 1000.0 + 0.001).floor();
    let percent = args.cap(2).to_number();
    let skill = fields([
        ("skillId", Some(ModValue::Str("BloodbarrierPlayer".into()))),
        ("level", Some(ModValue::Number(1.0))),
        ("noSupports", Some(ModValue::Bool(true))),
        ("name", Some(ModValue::Str("Bloodbarrier".into()))),
    ])?;
    let mut mods = vec![list_mod("ExtraSkill", skill, Box::default(), cx)?];
    let stats = [
        (
            "unique_blood_barrier_applies_x_stacks_of_corrupted_blood_on_block",
            Some(1.0),
        ),
        ("base_skill_effect_duration", Some(duration)),
        (
            "base_physical_damage_%_of_maximum_life_to_deal_per_minute",
            percent,
        ),
    ];
    for (key, value) in stats {
        let value = fields([
            ("key", Some(ModValue::Str(key.into()))),
            ("value", value.map(ModValue::Number)),
        ])?;
        let tag = BLOOD_BARRIER.tag(args, cx.tables)?;
        mods.push(list_mod("ExtraSkillStat", value, Box::from([tag]), cx)?);
    }
    Ok(ParseResult {
        mods: Some(mods),
        extra: None,
    })
}

/// `function(num, _, fromDmg, skillType, toDmg)`: the conversion with the mod flags
/// `ModFlag[firstToUpper(skillType)]`, none for a name `ModFlag` lacks.
fn skill_type_conversion(
    args: &Args<'_>,
    cx: &mut HandlerCx<'_>,
) -> Result<ParseResult, HandlerError> {
    let Arg::Text(skill_type) = args.cap(3) else {
        return Err(HandlerError::Lua);
    };
    let mut skill_type = utf8(skill_type)?.to_owned();
    if let Some(first) = skill_type.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    let mod_flags = cx.tables.enums.get("ModFlag").ok_or(HandlerError::Lua)?;
    let flags = (mod_flags.get(skill_type.as_str()))
        .map_or(ModFlags::empty(), |&bits| ModFlags::from_bits_retain(bits));
    Mods([convert(Cap(2), Cap(4), num()).flags(flags)]).apply(args, cx)
}

/// `function(num, _, physPercent)`: `PhysicalDamageGainAsRandom` of `num * physPercent / 100`.
fn random_element_chance(
    args: &Args<'_>,
    cx: &mut HandlerCx<'_>,
) -> Result<ParseResult, HandlerError> {
    let chance = args.first().to_number().ok_or(HandlerError::Lua)?;
    let percent = args.cap(2).to_number().ok_or(HandlerError::Lua)?;
    Mods([gain_as("Physical", "Random", lit(chance * percent / 100.0))]).apply(args, cx)
}

/// `{ mod("Damage", "MORE", -100 + num, nil, ModFlag.Hit, NOT_CRITICAL) }`.
fn non_critical_damage(
    args: &Args<'_>,
    cx: &mut HandlerCx<'_>,
) -> Result<ParseResult, HandlerError> {
    let num = args.first().to_number().ok_or(HandlerError::Lua)?;
    Mods([stat("Damage")
        .more(lit(-100.0 + num))
        .flags(ModFlags::HIT)
        .tag(NOT_CRITICAL)])
    .apply(args, cx)
}

#[cfg(test)]
mod tests {
    use tc_core::RequestBudget;
    use tc_core::budget::{BudgetLimits, Counter};
    use tc_core::model::{
        HiddenTags, KeywordFlags, LuaTable, ModFlags, ModKind, ModName, Modifier, TableKey,
    };
    use tc_data::ParserTables;

    use super::*;
    use crate::handlers::gem_data::{GemRecord, SkillRecord};
    use crate::handlers::{GemData, bound_special};
    use crate::pipeline::mod_bytes;
    use crate::scan::Captured;

    fn grants(name: &str) -> ParseResult {
        grants_within(name, &mut RequestBudget::default()).unwrap()
    }

    fn grants_within(name: &str, budget: &mut RequestBudget) -> Result<ParseResult, HandlerError> {
        let mut tables = ParserTables::default();
        tables
            .gem_id_lookup
            .insert("fireball".into(), "FireballPlayer".into());
        let mut cx = HandlerCx {
            budget,
            tables: &tables,
            gems: &GemData::default(),
        };
        let captures = [Captured::Text(name.as_bytes().into())];
        let grants = bound_special(BINDINGS, "^grants skill: (%D+)$");
        grants.apply(&Args::special(&captures), &mut cx)
    }

    #[test]
    fn grants_skill_known_gem_less_skill_word_is_a_level_one_extra_skill() {
        let mut value = LuaTable::new();
        let fields = [
            ("skillId", ModValue::Str("FireballPlayer".into())),
            ("level", ModValue::Number(1.0)),
        ];
        for (key, field) in fields {
            value.insert(TableKey::Str(key.into()), field).unwrap();
        }
        let want = Modifier {
            name: ModName::from_pob("ExtraSkill"),
            kind: ModKind::List,
            value: ModValue::Table(value),
            flags: ModFlags::empty(),
            keyword_flags: KeywordFlags::empty(),
            source: None,
            tags: Box::default(),
            hidden_tags: HiddenTags::default(),
            source_slot: None,
        };
        for name in ["fireball", "fireball skill", "fire skillball"] {
            assert_eq!(grants(name).mods, Some(vec![want.clone()]), "{name}");
            assert_eq!(grants(name).extra, None);
        }
    }

    #[test]
    fn grants_skill_charges_the_budget_for_its_mod() {
        let mods = grants("fireball").mods.unwrap();
        let bytes = mod_bytes(&mods[0]);
        let limits = |bytes| BudgetLimits::default().with(Counter::Memory, bytes);
        let mut enough = RequestBudget::new(limits(u64::try_from(bytes).unwrap()));
        assert!(grants_within("fireball", &mut enough).is_ok());
        let mut short = RequestBudget::new(limits(u64::try_from(bytes - 1).unwrap()));
        let got = grants_within("fireball", &mut short);
        assert!(matches!(
            got,
            Err(HandlerError::Request(crate::Error::Budget(_)))
        ));
    }

    #[test]
    fn grants_skill_level_passes_the_level_of_its_first_capture() {
        let mut tables = ParserTables::default();
        let gem = ("fireball".into(), "FireballPlayer".into());
        tables.gem_id_lookup.insert(gem.0, gem.1);
        let mut cx = HandlerCx {
            budget: &mut RequestBudget::default(),
            tables: &tables,
            gems: &GemData::default(),
        };
        let captures = ["20", "fireball skill"].map(|text| Captured::Text(text.as_bytes().into()));
        let grants = bound_special(BINDINGS, "^grants skill: level");
        let got = grants.apply(&Args::special(&captures), &mut cx).unwrap();
        let level = TableKey::Str("level".into());
        let ModValue::Table(value) = &got.mods.unwrap()[0].value else {
            panic!("ExtraSkill holds a table");
        };
        assert_eq!(value.get(&level), Some(&ModValue::Number(20.0)));
    }

    #[test]
    fn grants_skill_unknown_gem_is_no_list() {
        let got = grants("fireballs");
        assert_eq!((got.mods, got.extra), (None, None));
    }

    fn supported(captures: &[&str], equipped: bool) -> Result<ParseResult, HandlerError> {
        let mut tables = ParserTables::default();
        let lookups = [
            ("arc", "ArcPlayer"),
            ("zap", "ZapPlayer"),
            ("bolt", "BoltPlayer"),
        ];
        for (name, id) in lookups {
            tables.gem_id_lookup.insert(name.into(), id.into());
        }
        let gem = ("arc support".into(), "Gems/ArcSupport".into());
        tables.gem_for_base_name.insert(gem.0, gem.1);
        let skills = [
            ("ArcPlayer", "Arc", false),
            ("SupportArcPlayer", "Arc", true),
            ("ArcEchoSupport", "Echo", true),
            ("ArcNova", "Nova", false),
            ("ZapPlayer", "Zap", false),
        ];
        let skills = skills.map(|(id, name, support)| SkillRecord {
            id: id.into(),
            name: name.into(),
            support,
        });
        let gem = GemRecord {
            id: "Gems/ArcSupport".into(),
            name: "Arc".into(),
            granted_effect: "SupportArcPlayer".into(),
            additional_granted_effects: ["ArcEchoSupport", "ArcMissing", "ArcNova"]
                .map(Box::from)
                .into(),
        };
        let gems = GemData::from_records(&skills, &[gem]);
        let mut cx = HandlerCx {
            budget: &mut RequestBudget::default(),
            tables: &tables,
            gems: &gems,
        };
        let captures: Vec<_> = (captures.iter())
            .map(|text| Captured::Text(text.as_bytes().into()))
            .collect();
        let args = Args::special(&captures);
        if equipped {
            equipped_supported(&args, &mut cx)
        } else {
            socketed_supported(&args, &mut cx)
        }
    }

    fn extra(name: &str, skill_id: &str, level: f64, slot: Option<&str>) -> Modifier {
        let fields = [
            ("skillId", Some(ModValue::Str(skill_id.into()))),
            ("level", Some(ModValue::Number(level))),
        ];
        let tag = slot.map(|slot| {
            let fields = [("type", "SocketedIn"), ("slotName", slot)];
            lua_tag(fields.map(|(key, value)| (key, CanonValue::Str(value.into())))).unwrap()
        });
        Modifier {
            name: ModName::from_pob(name),
            kind: ModKind::List,
            value: ModValue::Table(super::fields(fields).unwrap()),
            flags: ModFlags::empty(),
            keyword_flags: KeywordFlags::empty(),
            source: None,
            tags: tag.into_iter().collect(),
            hidden_tags: HiddenTags::default(),
            source_slot: None,
        }
    }

    #[test]
    fn extra_support_of_a_support_gem_is_each_skill_of_the_gem_in_its_index_order() {
        let slot = Some("{SlotName}");
        let want = vec![
            extra("ExtraSupport", "SupportArcPlayer", 20.0, slot),
            extra("ExtraSupport", "ArcEchoSupport", 20.0, slot),
            extra("ExtraSkill", "ArcMissing", 20.0, None),
        ];
        let got = supported(&["20", "arc"], false).unwrap();
        assert_eq!((got.mods, got.extra), (Some(want), None));
    }

    #[test]
    fn extra_support_without_a_support_gem_is_the_skill_in_the_capitalised_slot() {
        for name in ["zap", "increased zap", "zap support"] {
            let want = extra("ExtraSupport", "ZapPlayer", 3.0, Some("Main Hand"));
            let got = supported(&["main hand", "3", name], true).unwrap();
            assert_eq!(got.mods, Some(vec![want]), "{name}");
        }
        let got = supported(&["20", "increased zap support"], false).unwrap();
        assert_eq!((got.mods, got.extra), (None, None));
        let got = supported(&["20", "bolt"], false);
        assert!(matches!(got, Err(HandlerError::Lua)));
    }

    #[test]
    fn capitalise_words_uppers_lowercase_letters_after_no_letter_or_digit() {
        let cases = [
            ("body armour", "Body Armour"),
            ("off-hand", "Off-Hand"),
            ("a1b cD", "A1b CD"),
            ("\u{e9}t\u{e9} x", "\u{e9}T\u{e9} X"),
        ];
        for (slot, want) in cases {
            assert_eq!(capitalise_words(slot), want, "{slot}");
        }
    }

    /// The answer of the special bound to the pattern holding `part`, for `captures`, with the
    /// lookups and enum tables of [`tables`].
    fn answer(part: &str, captures: &[&str]) -> Result<ParseResult, HandlerError> {
        answer_with(&tables(), part, captures)
    }

    fn answer_with(
        tables: &ParserTables,
        part: &str,
        captures: &[&str],
    ) -> Result<ParseResult, HandlerError> {
        let mut cx = HandlerCx {
            budget: &mut RequestBudget::default(),
            tables,
            gems: &GemData::default(),
        };
        let captures: Vec<_> = (captures.iter())
            .map(|text| Captured::Text(text.as_bytes().into()))
            .collect();
        bound_special(BINDINGS, part).apply(&Args::special(&captures), &mut cx)
    }

    fn tables() -> ParserTables {
        let mut tables = ParserTables::default();
        let gems = [("spark", "SparkPlayer"), ("enfeeble", "EnfeeblePlayer")];
        for (name, id) in gems {
            tables.gem_id_lookup.insert(name.into(), id.into());
        }
        let variant = ("spark".into(), "UniqueSparkPlayer".into());
        tables.triggered_gem_id_lookup.insert(variant.0, variant.1);
        let flags = [("Attack".into(), 1), ("Spell".into(), 2)];
        tables
            .enums
            .insert("ModFlag".into(), flags.into_iter().collect());
        let skill_types = [("Attack".into(), 1)];
        tables
            .enums
            .insert("SkillType".into(), skill_types.into_iter().collect());
        tables
    }

    /// PoB's answer, in the corpus's JSON form, as mods.
    fn pob(json: &str) -> Vec<Modifier> {
        let CanonValue::Array(mods) = tc_core::canon::decode(json.as_bytes()).unwrap() else {
            panic!("a list of mods");
        };
        mods.iter()
            .map(|m| Modifier::try_from(m).unwrap())
            .collect()
    }

    #[test]
    fn trigger_on_crit_marks_a_known_skill_triggered_and_tags_crit_even_for_an_unknown_one() {
        let got = answer("on melee critical hit", &["spark skill"]).unwrap();
        let want = pob(r##"[
            {"flags":0,"keywordFlags":0,"name":"ExtraSkillMod","type":"LIST",
             "value":{"mod":{"flags":0,"keywordFlags":0,"name":"SkillData","type":"LIST",
                             "value":{"key":"triggered","value":true}}},
             "#1":{"type":"SkillId","skillId":"SparkPlayer"}},
            {"flags":0,"keywordFlags":0,"name":"ExtraSkillMod","type":"LIST",
             "value":{"mod":{"flags":0,"keywordFlags":0,"name":"SkillData","type":"LIST",
                             "value":{"key":"triggerOnCrit","value":true}}},
             "#1":{"type":"SkillId","skillId":"SparkPlayer"}}
        ]"##);
        assert_eq!((got.mods, got.extra), (Some(want), None));
        let unknown = answer("with spells", &["arc"]).unwrap().mods.unwrap();
        let want = pob(r##"[
            {"flags":0,"keywordFlags":0,"name":"ExtraSkillMod","type":"LIST",
             "value":{"mod":{"flags":0,"keywordFlags":0,"name":"SkillData","type":"LIST",
                             "value":{"key":"triggerOnCrit","value":true}}},
             "#1":{"type":"SkillId"}}
        ]"##);
        assert_eq!(unknown, want);
    }

    #[test]
    fn curse_enemies_with_a_known_curse_triggers_it_at_level_one_and_an_unknown_is_empty() {
        let got = answer("curse enemies", &["enfeeble"])
            .unwrap()
            .mods
            .unwrap();
        let want = pob(r#"[
            {"flags":0,"keywordFlags":0,"name":"ExtraSkill","type":"LIST",
             "value":{"skillId":"EnfeeblePlayer","level":1,"noSupports":true,"triggered":true}}
        ]"#);
        assert_eq!(got, want);
        let unknown = answer("curse enemies", &["flammability"]).unwrap();
        assert_eq!((unknown.mods, unknown.extra), (Some(vec![]), None));
    }

    #[test]
    fn triggered_variant_swaps_a_unique_triggered_skill_or_leaves_the_name_over() {
        let got = answer("skill on .+", &["spark"]).unwrap().mods.unwrap();
        let want = pob(r#"[
            {"flags":0,"keywordFlags":0,"name":"ExtraSkillVariant","type":"LIST",
             "value":{"skillId":"SparkPlayer","variantId":"UniqueSparkPlayer"}}
        ]"#);
        assert_eq!(got, want);
        let other = answer("metres travelled", &["a socketed warcry"]).unwrap();
        assert_eq!(
            (other.mods, other.extra),
            (None, Some("a socketed warcry".into()))
        );
    }

    #[test]
    fn linked_support_targets_the_main_hand_weapon_or_else_the_body_armour() {
        let slot = |capture| {
            let mods = answer("also support skills", &[capture])
                .unwrap()
                .mods
                .unwrap();
            let ModValue::Table(value) = &mods[0].value else {
                panic!("LinkedSupport holds a table");
            };
            value.get(&TableKey::Str("targetSlotName".into())).cloned()
        };
        assert_eq!(slot("main hand"), Some(ModValue::Str("Weapon 1".into())));
        assert_eq!(
            slot("body armour"),
            Some(ModValue::Str("Body Armour".into()))
        );
        assert_eq!(
            slot("main hands"),
            Some(ModValue::Str("Body Armour".into()))
        );
    }

    #[test]
    fn corrupted_blood_rounds_the_duration_to_milliseconds_and_needs_a_number() {
        let got = answer("corrupted blood", &["2.01", "x"])
            .unwrap()
            .mods
            .unwrap();
        let tag = r##""#1":{"type":"SkillId","skillId":"BloodbarrierPlayer"}"##;
        let want = pob(&format!(
            r#"[
            {{"flags":0,"keywordFlags":0,"name":"ExtraSkill","type":"LIST",
             "value":{{"skillId":"BloodbarrierPlayer","level":1,"noSupports":true,
                      "name":"Bloodbarrier"}}}},
            {{"flags":0,"keywordFlags":0,"name":"ExtraSkillStat","type":"LIST",{tag},
             "value":{{"key":"unique_blood_barrier_applies_x_stacks_of_corrupted_blood_on_block",
                      "value":1}}}},
            {{"flags":0,"keywordFlags":0,"name":"ExtraSkillStat","type":"LIST",{tag},
             "value":{{"key":"base_skill_effect_duration","value":2010}}}},
            {{"flags":0,"keywordFlags":0,"name":"ExtraSkillStat","type":"LIST",{tag},
             "value":{{"key":"base_physical_damage_%_of_maximum_life_to_deal_per_minute"}}}}
        ]"#
        ));
        assert_eq!(got, want);
        let raised = answer("corrupted blood", &["1.1.5", "2"]);
        assert!(matches!(raised, Err(HandlerError::Lua)), "{raised:?}");
    }

    #[test]
    fn skill_type_conversion_flags_by_mod_flag_name_or_none_and_raises_without_the_table() {
        let flags = |skill_type| {
            let captures = ["50", "physical", skill_type, "fire"];
            let mods = answer("skills to (%a+) damage", &captures).unwrap();
            let mods = mods.mods.unwrap();
            (mods[0].name.to_pob(), mods[0].flags)
        };
        let name = "PhysicalDamageConvertToFire".to_owned();
        assert_eq!(
            flags("attack"),
            (name.clone(), ModFlags::from_bits_retain(1))
        );
        assert_eq!(flags("minion"), (name, ModFlags::empty()));
        let captures = ["50", "physical", "attack", "fire"];
        let got = answer_with(
            &ParserTables::default(),
            "skills to (%a+) damage",
            &captures,
        );
        assert!(matches!(got, Err(HandlerError::Lua)), "{got:?}");
    }

    #[test]
    fn computed_values_follow_lua_arithmetic_on_the_captures() {
        let random = answer("chance for hits to deal", &["25", "30"]).unwrap();
        let want = pob(
            r#"[{"flags":0,"keywordFlags":0,"name":"PhysicalDamageGainAsRandom",
            "type":"BASE","value":7.5}]"#,
        );
        assert_eq!(random.mods, Some(want));
        let non_critical = answer("hits deal (%d+)%% damage", &["70"]).unwrap();
        let want = pob(
            r##"[{"flags":4,"keywordFlags":0,"name":"Damage","type":"MORE",
            "value":-30,"#1":{"type":"Condition","var":"CriticalStrike","neg":true}}]"##,
        );
        assert_eq!(non_critical.mods, Some(want));
    }

    #[test]
    fn weapon_gain_of_each_element_hides_its_tags_behind_a_nil_slot() {
        let got = answer("attacks with this weapon gain", &["50"]).unwrap();
        let mods = got.mods.unwrap();
        let tags = r##""#2":{"type":"Condition","var":"{Hand}Attack"},"#3":{"type":"SkillType","skillType":1}"##;
        let want = pob(&format!(
            r#"[
            {{"flags":0,"keywordFlags":0,"name":"PhysicalDamageGainAsLightning","type":"BASE",
             "value":50,{tags}}},
            {{"flags":0,"keywordFlags":0,"name":"PhysicalDamageGainAsCold","type":"BASE",
             "value":50,{tags}}},
            {{"flags":0,"keywordFlags":0,"name":"PhysicalDamageGainAsFire","type":"BASE",
             "value":50,{tags}}}
        ]"#
        ));
        assert_eq!(mods, want);
        assert!(mods.iter().all(|m| m.visible().is_empty() && m.is_gapped()));
    }
}
