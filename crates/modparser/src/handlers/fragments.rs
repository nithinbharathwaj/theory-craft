//! The functions of `preFlagList` and `modTagList` (design note 0007 §7.4, M2-10).

// Behaviour reference: Modules/ModParser.lua preFlagList and modTagList, the functions at
// lines 1421 to 2186 bound below @ 868135ae

use super::Binding;
use super::combinators::Field::{Arg, Bool, Num, Str, Strs, Times, ToNumber, Upper};
use super::combinators::Source::{Cap, First};
use super::combinators::Tags;

pub(super) const BINDINGS: &[Binding] = &[
    Binding::pre_flag(
        "^every (%d+) rage also grants ",
        "3677eac662bf382e",
        &Tags::One(&[
            ("type", Str("Multiplier")),
            ("var", Str("RageEffect")),
            ("div", ToNumber(First)),
        ]),
    ),
    Binding::mod_tag(
        "if you've consumed an? (%D+) charge recently",
        "577fcb5e719bb2aa",
        &Tags::One(&[
            ("type", Str("Multiplier")),
            ("var", Upper("Removable", First, "Charge")),
            ("limit", Num(1.0)),
        ]),
    ),
    Binding::mod_tag(
        "if you[' ]h?a?ve consumed an? (%a+) charge in the past %d+ seconds?",
        "ccc70e2ce2661acc",
        &Tags::One(&[
            ("type", Str("Multiplier")),
            ("var", Upper("Removable", First, "Charge")),
            ("limit", Num(1.0)),
        ]),
    ),
    Binding::mod_tag(
        "per (%d+) rage",
        "911c58205c861178",
        &Tags::One(&[
            ("type", Str("Multiplier")),
            ("var", Str("Rage")),
            ("div", Arg(First)),
        ]),
    ),
    Binding::mod_tag(
        "per (%d+) (%a+) support gems socketed",
        "51914c344b3245bb",
        &Tags::One(&[
            ("type", Str("Multiplier")),
            ("var", Upper("", Cap(2), "SupportGems")),
            ("div", Arg(First)),
        ]),
    ),
    Binding::mod_tag(
        "for each poison you have inflicted recently, up to a maximum of (%d+)%%",
        "234153bf514004ba",
        &Tags::One(&[
            ("type", Str("Multiplier")),
            ("var", Str("PoisonAppliedRecently")),
            ("globalLimit", ToNumber(First)),
            ("globalLimitKey", Str("NoxiousStrike")),
        ]),
    ),
    Binding::mod_tag(
        "per enemy killed recently, up to a maximum of (%d+)%%",
        "94ba4f5c59b75203",
        &Tags::One(&[
            ("type", Str("Multiplier")),
            ("var", Str("EnemyKilledRecently")),
            ("limit", ToNumber(First)),
            ("limitTotal", Bool(true)),
        ]),
    ),
    Binding::mod_tag(
        "for each minion in your presence, up to a maximum of (%d+)%%",
        "5512a0717ed8fb7a",
        &Tags::One(&[
            ("type", Str("Multiplier")),
            ("var", Str("MinionPresenceCount")),
            ("limit", ToNumber(First)),
            ("limitTotal", Bool(true)),
        ]),
    ),
    Binding::mod_tag(
        "for each hazard triggered in the [lp]ast 8 seconds, up to (%d+)%%",
        "f3537ceffa600044",
        &Tags::One(&[
            ("type", Str("Multiplier")),
            ("var", Str("HazardsTriggeredPast8s")),
            ("limit", ToNumber(First)),
            ("limitTotal", Bool(true)),
        ]),
    ),
    Binding::mod_tag(
        "per hazard triggered in the [lp]ast 8 seconds, up to (%d+)%%",
        "f105be3400b1c153",
        &Tags::One(&[
            ("type", Str("Multiplier")),
            ("var", Str("HazardsTriggeredPast8s")),
            ("limit", ToNumber(First)),
            ("limitTotal", Bool(true)),
        ]),
    ),
    Binding::mod_tag(
        "per enemy within (%d+) ?me?t?r?e?s?",
        "4b47482569243fb5",
        &Tags::List(&[
            &[
                ("type", Str("MultiplierThreshold")),
                ("var", Str("enemyDistance")),
                ("threshold", Times(First, 10.0)),
                ("upper", Bool(true)),
            ],
            &[("type", Str("Multiplier")), ("var", Str("NearbyEnemies"))],
        ]),
    ),
    Binding::mod_tag(
        "per (%d+) strength",
        "16ee1590b445de41",
        &Tags::One(&[
            ("type", Str("PerStat")),
            ("stat", Str("Str")),
            ("div", Arg(First)),
        ]),
    ),
    Binding::mod_tag(
        "per (%d+) dexterity",
        "c7396c01a185f227",
        &Tags::One(&[
            ("type", Str("PerStat")),
            ("stat", Str("Dex")),
            ("div", Arg(First)),
        ]),
    ),
    Binding::mod_tag(
        "per (%d+) dexterity, up to a maximum of (%d+)%%",
        "9aaa2894e5528da3",
        &Tags::One(&[
            ("type", Str("PerStat")),
            ("stat", Str("Dex")),
            ("div", Arg(First)),
            ("limit", ToNumber(Cap(2))),
            ("limitTotal", Bool(true)),
        ]),
    ),
    Binding::mod_tag(
        "per (%d+) intelligence",
        "c109266491b12bc2",
        &Tags::One(&[
            ("type", Str("PerStat")),
            ("stat", Str("Int")),
            ("div", Arg(First)),
        ]),
    ),
    Binding::mod_tag(
        "per (%d+) of your lowest attribute",
        "4ad9737aa0f8b1cc",
        &Tags::One(&[
            ("type", Str("PerStat")),
            ("stat", Str("LowestAttribute")),
            ("div", Arg(First)),
        ]),
    ),
    Binding::mod_tag(
        "per (%d+) armour",
        "191fd91acb7e2037",
        &Tags::One(&[
            ("type", Str("PerStat")),
            ("stat", Str("Armour")),
            ("div", Arg(First)),
        ]),
    ),
    Binding::mod_tag(
        "per (%d+) maximum life",
        "ee8959ff2fa1149f",
        &Tags::One(&[
            ("type", Str("PerStat")),
            ("stat", Str("Life")),
            ("div", Arg(First)),
        ]),
    ),
    Binding::mod_tag(
        "per (%d+) maximum mana",
        "d76b517bd89a10e5",
        &Tags::One(&[
            ("type", Str("PerStat")),
            ("stat", Str("Mana")),
            ("div", Arg(First)),
        ]),
    ),
    Binding::mod_tag(
        "equal to (%d+)%% of maximum life",
        "6038794ca86979ec",
        &Tags::One(&[
            ("type", Str("PercentStat")),
            ("stat", Str("Life")),
            ("percent", Arg(First)),
        ]),
    ),
    Binding::mod_tag(
        "equal to (%d+)%% of (i?t?e?m? ?)armour on equipped body armour",
        "59f41b57db15c0a0",
        &Tags::One(&[
            ("type", Str("PercentStat")),
            ("stat", Str("ArmourOnBody Armour")),
            ("percent", Arg(First)),
        ]),
    ),
    Binding::mod_tag(
        "per (%d+)%% chance to block",
        "d9cdc794bf70233a",
        &Tags::One(&[
            ("type", Str("PerStat")),
            ("stat", Str("BlockChance")),
            ("div", Arg(First)),
        ]),
    ),
    Binding::mod_tag(
        "per (%d+)%% chance to block attack damage",
        "4d90dff8221e9e41",
        &Tags::One(&[
            ("type", Str("PerStat")),
            ("stat", Str("BlockChance")),
            ("div", Arg(First)),
        ]),
    ),
    Binding::mod_tag(
        "per (%d+) (i?t?e?m? ?)energy shield on equipped helmet",
        "aa9234b369e5e99a",
        &Tags::One(&[
            ("type", Str("PerStat")),
            ("stat", Str("EnergyShieldOnHelmet")),
            ("div", Arg(First)),
        ]),
    ),
    Binding::mod_tag(
        "per (%d+) (i?t?e?m? ?)evasion r?a?t?i?n?g? ?on equipped body armour",
        "daa3a31a31d25a8e",
        &Tags::One(&[
            ("type", Str("PerStat")),
            ("stat", Str("EvasionOnBody Armour")),
            ("div", Arg(First)),
        ]),
    ),
    Binding::mod_tag(
        "for every (%d+) (i?t?e?m? ?)evasion rating on equipped body armour",
        "a4a443f07d2cd084",
        &Tags::One(&[
            ("type", Str("PerStat")),
            ("stat", Str("EvasionOnBody Armour")),
            ("div", Arg(First)),
        ]),
    ),
    Binding::mod_tag(
        "for every (%d+) (i?t?e?m? ?)energy shield on equipped body armour",
        "9184fba1e8c661dd",
        &Tags::One(&[
            ("type", Str("PerStat")),
            ("stat", Str("EnergyShieldOnBody Armour")),
            ("div", Arg(First)),
        ]),
    ),
    Binding::mod_tag(
        "per (%d+) (i?t?e?m? ?)armour [ao][nr]d? evasion r?a?t?i?n?g? ?on equipped shield",
        "26e875bbf8704db2",
        &Tags::List(&[
            &[
                ("type", Str("PerStat")),
                ("statList", Strs(&["ArmourOnWeapon 2", "EvasionOnWeapon 2"])),
                ("div", Arg(First)),
            ],
            &[("type", Str("Condition")), ("var", Str("UsingShield"))],
        ]),
    ),
    Binding::mod_tag(
        "per (%d+) (i?t?e?m? ?)energy shield on equipped boots",
        "fa4f8af99091f2ca",
        &Tags::One(&[
            ("type", Str("PerStat")),
            ("stat", Str("EnergyShieldOnBoots")),
            ("div", Arg(First)),
        ]),
    ),
    Binding::mod_tag(
        "per (%d+) (i?t?e?m? ?)armour on equipped gloves",
        "0bdc3e40c476819e",
        &Tags::One(&[
            ("type", Str("PerStat")),
            ("stat", Str("ArmourOnGloves")),
            ("div", Arg(First)),
        ]),
    ),
    Binding::mod_tag(
        "per (%d+) (i?t?e?m? ?)armour on equipped helmet",
        "052973cb88086b65",
        &Tags::One(&[
            ("type", Str("PerStat")),
            ("stat", Str("ArmourOnHelmet")),
            ("div", Arg(First)),
        ]),
    ),
    Binding::mod_tag(
        "if you have at least (%d+) (%a+) support gems socketed",
        "189babfb17d863eb",
        &Tags::One(&[
            ("type", Str("MultiplierThreshold")),
            ("var", Upper("", Cap(2), "SupportGems")),
            ("threshold", Arg(First)),
        ]),
    ),
    Binding::mod_tag(
        "if you have at least (%d+) red, green and blue support gems socketed",
        "1b2ba0656e9fcd2d",
        &Tags::List(&[
            &[
                ("type", Str("MultiplierThreshold")),
                ("var", Str("RedSupportGems")),
                ("threshold", Arg(First)),
            ],
            &[
                ("type", Str("MultiplierThreshold")),
                ("var", Str("GreenSupportGems")),
                ("threshold", Arg(First)),
            ],
            &[
                ("type", Str("MultiplierThreshold")),
                ("var", Str("BlueSupportGems")),
                ("threshold", Arg(First)),
            ],
        ]),
    ),
    Binding::mod_tag(
        "while at least (%d+) buried blades are in your presence",
        "fd957fc96a188266",
        &Tags::One(&[
            ("type", Str("MultiplierThreshold")),
            ("var", Str("BuriedBladesInPresence")),
            ("threshold", Arg(First)),
        ]),
    ),
    Binding::mod_tag(
        "for each time you've been hit by an enemy recently, up to (%d+)%%",
        "1bdc30c2229dafa9",
        &Tags::One(&[
            ("type", Str("Multiplier")),
            ("var", Str("BeenHitRecently")),
            ("limit", Arg(First)),
            ("limitTotal", Bool(true)),
        ]),
    ),
    Binding::mod_tag(
        "against enemies further than (%d+)m",
        "82b162041348b646",
        &Tags::One(&[
            ("type", Str("MultiplierThreshold")),
            ("var", Str("enemyDistance")),
            ("threshold", Times(First, 10.0)),
        ]),
    ),
    Binding::mod_tag(
        "against enemies within (%d+) ?me?t?r?e?s?",
        "a07d45694a807085",
        &Tags::One(&[
            ("type", Str("MultiplierThreshold")),
            ("var", Str("enemyDistance")),
            ("threshold", Times(First, 10.0)),
            ("upper", Bool(true)),
        ]),
    ),
    Binding::mod_tag(
        "on targets within (%d+) ?me?t?r?e?s?",
        "cd135b12d8750fda",
        &Tags::One(&[
            ("type", Str("MultiplierThreshold")),
            ("var", Str("enemyDistance")),
            ("threshold", Times(First, 10.0)),
            ("upper", Bool(true)),
        ]),
    ),
];
