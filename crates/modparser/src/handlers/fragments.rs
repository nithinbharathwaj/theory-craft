//! The functions of `preFlagList` and `modTagList` (design note 0007 §7.4, M2-10).

// Behaviour reference: Modules/ModParser.lua preFlagList and modTagList, the functions at
// lines 1408 to 2240 bound below @ 60e8e7c4

use super::Binding;
use super::combinators::Field::{
    Arg, Bool, ConditionVar, List, Num, Over, SkillType, Str, Strs, Times, ToNumber, Upper,
};
use super::combinators::Source::{Cap, First};
use super::combinators::{OnEnemy, Tags};

pub(super) const BINDINGS: &[Binding] = &[
    Binding::pre_flag(
        "^enemies (%a+) by you take ",
        "30f994df5f4ef39c",
        &OnEnemy {
            tags: Tags::One(&[("type", Str("Condition")), ("var", Upper("", First, ""))]),
            mod_suffix: Some("Taken"),
        },
    ),
    Binding::pre_flag(
        "^enemies (%a+) by ",
        "696e8134a5b44e5d",
        &OnEnemy {
            tags: Tags::One(&[("type", Str("Condition")), ("var", Upper("", First, ""))]),
            mod_suffix: None,
        },
    ),
    Binding::pre_flag(
        "^enemies (%a+) by you have ",
        "2dd8b95b043ff0bd",
        &OnEnemy {
            tags: Tags::One(&[("type", Str("Condition")), ("var", Upper("", First, ""))]),
            mod_suffix: None,
        },
    ),
    Binding::pre_flag(
        "^enemies you (%a+) have ",
        "d4fd84ec034cfb93",
        &OnEnemy {
            tags: Tags::One(&[("type", Str("Condition")), ("var", ConditionVar(First))]),
            mod_suffix: None,
        },
    ),
    Binding::pre_flag(
        "^every (%d+) rage also grants ",
        "f3e8e3202fc87d70",
        &Tags::One(&[
            ("type", Str("Multiplier")),
            ("var", Str("RageEffect")),
            ("div", ToNumber(First)),
        ]),
    ),
    Binding::mod_tag(
        "if you've consumed an? (%D+) charge recently",
        "38ac6e724a2cca0f",
        &Tags::One(&[
            ("type", Str("Multiplier")),
            ("var", Upper("Removable", First, "Charge")),
            ("limit", Num(1.0)),
        ]),
    ),
    Binding::mod_tag(
        "if you[' ]h?a?ve consumed an? (%a+) charge in the past %d+ seconds?",
        "2698b875f91440ad",
        &Tags::One(&[
            ("type", Str("Multiplier")),
            ("var", Upper("Removable", First, "Charge")),
            ("limit", Num(1.0)),
        ]),
    ),
    Binding::mod_tag(
        "per (%d+) rage",
        "20cd57f5a876ac95",
        &Tags::One(&[
            ("type", Str("Multiplier")),
            ("var", Str("Rage")),
            ("div", Arg(First)),
        ]),
    ),
    Binding::mod_tag(
        "per (%d+) (%a+) support gems socketed",
        "f236c17ae9c87767",
        &Tags::One(&[
            ("type", Str("Multiplier")),
            ("var", Upper("", Cap(2), "SupportGems")),
            ("div", Arg(First)),
        ]),
    ),
    Binding::mod_tag(
        "for each poison you have inflicted recently, up to a maximum of (%d+)%%",
        "6b67a19fa23faa0f",
        &Tags::One(&[
            ("type", Str("Multiplier")),
            ("var", Str("PoisonAppliedRecently")),
            ("globalLimit", ToNumber(First)),
            ("globalLimitKey", Str("NoxiousStrike")),
        ]),
    ),
    Binding::mod_tag(
        "per enemy killed recently, up to a maximum of (%d+)%%",
        "b3133ef7ee5c6cc6",
        &Tags::One(&[
            ("type", Str("Multiplier")),
            ("var", Str("EnemyKilledRecently")),
            ("limit", ToNumber(First)),
            ("limitTotal", Bool(true)),
        ]),
    ),
    Binding::mod_tag(
        "for each minion in your presence, up to a maximum of (%d+)%%",
        "f588195d3ea3f035",
        &Tags::One(&[
            ("type", Str("Multiplier")),
            ("var", Str("MinionPresenceCount")),
            ("limit", ToNumber(First)),
            ("limitTotal", Bool(true)),
        ]),
    ),
    Binding::mod_tag(
        "for each hazard triggered in the [lp]ast 8 seconds, up to (%d+)%%",
        "860d8dc54c9a4c00",
        &Tags::One(&[
            ("type", Str("Multiplier")),
            ("var", Str("HazardsTriggeredPast8s")),
            ("limit", ToNumber(First)),
            ("limitTotal", Bool(true)),
        ]),
    ),
    Binding::mod_tag(
        "per hazard triggered in the [lp]ast 8 seconds, up to (%d+)%%",
        "7463c95e586a1784",
        &Tags::One(&[
            ("type", Str("Multiplier")),
            ("var", Str("HazardsTriggeredPast8s")),
            ("limit", ToNumber(First)),
            ("limitTotal", Bool(true)),
        ]),
    ),
    Binding::mod_tag(
        "per enemy within (%d+) ?me?t?r?e?s?",
        "0e23a4b3967321ea",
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
        "0f8c4543e6091185",
        &Tags::One(&[
            ("type", Str("PerStat")),
            ("stat", Str("Str")),
            ("div", Arg(First)),
        ]),
    ),
    Binding::mod_tag(
        "per (%d+) dexterity",
        "4272a580e807a218",
        &Tags::One(&[
            ("type", Str("PerStat")),
            ("stat", Str("Dex")),
            ("div", Arg(First)),
        ]),
    ),
    Binding::mod_tag(
        "per (%d+) dexterity, up to a maximum of (%d+)%%",
        "dfaa51e96a7ae9ca",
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
        "8f38fa74cd3cd33d",
        &Tags::One(&[
            ("type", Str("PerStat")),
            ("stat", Str("Int")),
            ("div", Arg(First)),
        ]),
    ),
    Binding::mod_tag(
        "per (%d+) of your lowest attribute",
        "08e79d7f5eda2f10",
        &Tags::One(&[
            ("type", Str("PerStat")),
            ("stat", Str("LowestAttribute")),
            ("div", Arg(First)),
        ]),
    ),
    Binding::mod_tag(
        "per (%d+) armour",
        "4155c6f04c471f5d",
        &Tags::One(&[
            ("type", Str("PerStat")),
            ("stat", Str("Armour")),
            ("div", Arg(First)),
        ]),
    ),
    Binding::mod_tag(
        "per (%d+) maximum life",
        "acae9a45426ee1de",
        &Tags::One(&[
            ("type", Str("PerStat")),
            ("stat", Str("Life")),
            ("div", Arg(First)),
        ]),
    ),
    Binding::mod_tag(
        "per (%d+) maximum mana",
        "434675de94f22589",
        &Tags::One(&[
            ("type", Str("PerStat")),
            ("stat", Str("Mana")),
            ("div", Arg(First)),
        ]),
    ),
    Binding::mod_tag(
        "equal to (%d+)%% of maximum life",
        "8ac39aa7ce3748b2",
        &Tags::One(&[
            ("type", Str("PercentStat")),
            ("stat", Str("Life")),
            ("percent", Arg(First)),
        ]),
    ),
    Binding::mod_tag(
        "equal to (%d+)%% of (i?t?e?m? ?)armour on equipped body armour",
        "976a560367908791",
        &Tags::One(&[
            ("type", Str("PercentStat")),
            ("stat", Str("ArmourOnBody Armour")),
            ("percent", Arg(First)),
        ]),
    ),
    Binding::mod_tag(
        "per (%d+)%% chance to block",
        "f1ad44ebb0242bab",
        &Tags::One(&[
            ("type", Str("PerStat")),
            ("stat", Str("BlockChance")),
            ("div", Arg(First)),
        ]),
    ),
    Binding::mod_tag(
        "per (%d+)%% chance to block attack damage",
        "6f6e9e07a2497968",
        &Tags::One(&[
            ("type", Str("PerStat")),
            ("stat", Str("BlockChance")),
            ("div", Arg(First)),
        ]),
    ),
    Binding::mod_tag(
        "per (%d+) (i?t?e?m? ?)energy shield on equipped helmet",
        "17ac2a838044c6fe",
        &Tags::One(&[
            ("type", Str("PerStat")),
            ("stat", Str("EnergyShieldOnHelmet")),
            ("div", Arg(First)),
        ]),
    ),
    Binding::mod_tag(
        "per (%d+) (i?t?e?m? ?)evasion r?a?t?i?n?g? ?on equipped body armour",
        "4ad755ae5e9a2f03",
        &Tags::One(&[
            ("type", Str("PerStat")),
            ("stat", Str("EvasionOnBody Armour")),
            ("div", Arg(First)),
        ]),
    ),
    Binding::mod_tag(
        "for every (%d+) (i?t?e?m? ?)evasion rating on equipped body armour",
        "8d2a57a59b086c69",
        &Tags::One(&[
            ("type", Str("PerStat")),
            ("stat", Str("EvasionOnBody Armour")),
            ("div", Arg(First)),
        ]),
    ),
    Binding::mod_tag(
        "for every (%d+) (i?t?e?m? ?)energy shield on equipped body armour",
        "a8ffc5b83a1926ce",
        &Tags::One(&[
            ("type", Str("PerStat")),
            ("stat", Str("EnergyShieldOnBody Armour")),
            ("div", Arg(First)),
        ]),
    ),
    Binding::mod_tag(
        "per (%d+) (i?t?e?m? ?)armour [ao][nr]d? evasion r?a?t?i?n?g? ?on equipped shield",
        "7941005e2609b7f0",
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
        "b53b8effa7c08195",
        &Tags::One(&[
            ("type", Str("PerStat")),
            ("stat", Str("EnergyShieldOnBoots")),
            ("div", Arg(First)),
        ]),
    ),
    Binding::mod_tag(
        "per (%d+) (i?t?e?m? ?)armour on equipped gloves",
        "81deabf626280a9b",
        &Tags::One(&[
            ("type", Str("PerStat")),
            ("stat", Str("ArmourOnGloves")),
            ("div", Arg(First)),
        ]),
    ),
    Binding::mod_tag(
        "per (%d+) (i?t?e?m? ?)armour on equipped helmet",
        "d227b1d3153f0d22",
        &Tags::One(&[
            ("type", Str("PerStat")),
            ("stat", Str("ArmourOnHelmet")),
            ("div", Arg(First)),
        ]),
    ),
    Binding::mod_tag(
        "if you have at least (%d+) (%a+) support gems socketed",
        "38bbb36f7743ce69",
        &Tags::One(&[
            ("type", Str("MultiplierThreshold")),
            ("var", Upper("", Cap(2), "SupportGems")),
            ("threshold", Arg(First)),
        ]),
    ),
    Binding::mod_tag(
        "if you have at least (%d+) red, green and blue support gems socketed",
        "7adb139779b905a1",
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
        "176cadf2da47cabd",
        &Tags::One(&[
            ("type", Str("MultiplierThreshold")),
            ("var", Str("BuriedBladesInPresence")),
            ("threshold", Arg(First)),
        ]),
    ),
    Binding::mod_tag(
        "for each time you've been hit by an enemy recently, up to (%d+)%%",
        "011a7d17673afce8",
        &Tags::One(&[
            ("type", Str("Multiplier")),
            ("var", Str("BeenHitRecently")),
            ("limit", Arg(First)),
            ("limitTotal", Bool(true)),
        ]),
    ),
    Binding::mod_tag(
        "against enemies further than (%d+)m",
        "eafb9e1adbf89f4f",
        &Tags::One(&[
            ("type", Str("MultiplierThreshold")),
            ("var", Str("enemyDistance")),
            ("threshold", Times(First, 10.0)),
        ]),
    ),
    Binding::mod_tag(
        "against enemies within (%d+) ?me?t?r?e?s?",
        "5745b3233da8048d",
        &Tags::One(&[
            ("type", Str("MultiplierThreshold")),
            ("var", Str("enemyDistance")),
            ("threshold", Times(First, 10.0)),
            ("upper", Bool(true)),
        ]),
    ),
    Binding::mod_tag(
        "on targets within (%d+) ?me?t?r?e?s?",
        "4aab89080e4a03ea",
        &Tags::One(&[
            ("type", Str("MultiplierThreshold")),
            ("var", Str("enemyDistance")),
            ("threshold", Times(First, 10.0)),
            ("upper", Bool(true)),
        ]),
    ),
    Binding::mod_tag(
        "per combo consumed, up to (%d+)%%",
        "9fc615055919039c",
        &Tags::List(&[
            &[
                ("type", Str("Multiplier")),
                ("var", Str("ComboStacks")),
                ("limit", ToNumber(First)),
                ("limitTotal", Bool(true)),
            ],
            &[
                ("type", Str("SkillType")),
                ("skillType", SkillType("ComboStacking")),
            ],
        ]),
    ),
    Binding::mod_tag(
        "per (%d+) player levels",
        "81636a46c53f5a34",
        &Tags::One(&[
            ("type", Str("Multiplier")),
            ("var", Str("Level")),
            ("div", Arg(First)),
        ]),
    ),
    Binding::mod_tag(
        "per equipped item with a (%a+) resistance modifier",
        "f6d2e221ff17b608",
        &Tags::One(&[
            ("type", Str("Multiplier")),
            ("var", Upper("", First, "ResistModItem")),
        ]),
    ),
    Binding::mod_tag(
        "for each poison on you up to a maximum of (%d+)%%",
        "75a67c708d91418b",
        &Tags::One(&[
            ("type", Str("Multiplier")),
            ("var", Str("PoisonStacks")),
            ("limit", ToNumber(First)),
            ("limitTotal", Bool(true)),
        ]),
    ),
    Binding::mod_tag(
        "per (%d+) rampage kills",
        "ce852d84b73e80bc",
        &Tags::One(&[
            ("type", Str("Multiplier")),
            ("var", Str("Rampage")),
            ("div", Arg(First)),
            ("limit", Over(1000.0, First)),
            ("limitTotal", Bool(true)),
        ]),
    ),
    Binding::mod_tag(
        "for each (%d+) total mana y?o?u? ?h?a?v?e? ?spent recently",
        "c4ed9a6cb9babe65",
        &Tags::One(&[
            ("type", Str("Multiplier")),
            ("var", Str("ManaSpentRecently")),
            ("div", Arg(First)),
        ]),
    ),
    Binding::mod_tag(
        "per (%d+) life spent in the past 4 seconds",
        "f3421977292fc8d7",
        &Tags::One(&[
            ("type", Str("Multiplier")),
            ("var", Str("LifeSpentRecently")),
            ("div", Arg(First)),
        ]),
    ),
    Binding::mod_tag(
        "for every (%d+) intelligence",
        "8d0239bc8e80a020",
        &Tags::One(&[
            ("type", Str("PerStat")),
            ("stat", Str("Int")),
            ("div", Arg(First)),
        ]),
    ),
    Binding::mod_tag(
        "per (%d+) total attributes",
        "487a70f02477d04e",
        &Tags::One(&[
            ("type", Str("PerStat")),
            ("statList", Strs(&["Str", "Dex", "Int"])),
            ("div", Arg(First)),
        ]),
    ),
    Binding::mod_tag(
        "per (%d+) evasion rating",
        "8881dad1215903fa",
        &Tags::One(&[
            ("type", Str("PerStat")),
            ("stat", Str("Evasion")),
            ("div", Arg(First)),
        ]),
    ),
    Binding::mod_tag(
        "per (%d+) evasion rating, up to (%d+)%%",
        "0c43ed57dc757f5e",
        &Tags::One(&[
            ("type", Str("PerStat")),
            ("stat", Str("Evasion")),
            ("div", Arg(First)),
            ("limit", ToNumber(Cap(2))),
            ("limitTotal", Bool(true)),
        ]),
    ),
    Binding::mod_tag(
        "per (%d+) life cost",
        "2c9c92a27e4f6d5d",
        &Tags::One(&[
            ("type", Str("PerStat")),
            ("stat", Str("LifeCost")),
            ("div", Arg(First)),
        ]),
    ),
    Binding::mod_tag(
        "per (%d+) runic ward cost",
        "f0468ab6c1585a37",
        &Tags::One(&[
            ("type", Str("PerStat")),
            ("stat", Str("WardCost")),
            ("div", Arg(First)),
        ]),
    ),
    Binding::mod_tag(
        "equal to (%d+)%% of (y?o?u?r? ?) maximum mana",
        "4c5613f306a187ad",
        &Tags::One(&[
            ("type", Str("PercentStat")),
            ("stat", Str("Mana")),
            ("percent", Arg(First)),
        ]),
    ),
    Binding::mod_tag(
        "per (%d+) spirit",
        "76f9bcaddfa19f97",
        &Tags::One(&[
            ("type", Str("PerStat")),
            ("stat", Str("Spirit")),
            ("div", Arg(First)),
        ]),
    ),
    Binding::mod_tag(
        "per (%d+) accuracy rating",
        "6ef49d2819058b38",
        &Tags::One(&[
            ("type", Str("PerStat")),
            ("stat", Str("Accuracy")),
            ("div", Arg(First)),
        ]),
    ),
    Binding::mod_tag(
        "per (%d+)%% block chance",
        "34fa06342b8d7409",
        &Tags::One(&[
            ("type", Str("PerStat")),
            ("stat", Str("BlockChance")),
            ("div", Arg(First)),
        ]),
    ),
    Binding::mod_tag(
        "per (%d+) of the lowest of armour and evasion rating",
        "4e1e378fd909447a",
        &Tags::One(&[
            ("type", Str("PerStat")),
            ("stat", Str("LowestOfArmourAndEvasion")),
            ("div", Arg(First)),
        ]),
    ),
    Binding::mod_tag(
        "per (%d+) t?o?t?a?l? ?(i?t?e?m? ?)armour on equipped armour items",
        "d39bb609968cd7ad",
        &Tags::One(&[
            ("type", Str("PerStat")),
            ("stat", Str("ArmourOnAllArmourItems")),
            ("div", Arg(First)),
        ]),
    ),
    Binding::mod_tag(
        "per (%d+)%% (%a+) resistance above 75%%",
        "dec5ccf34d66b26f",
        &Tags::One(&[
            ("type", Str("PerStat")),
            ("stat", Upper("", Cap(2), "ResistOver75")),
            ("div", Arg(First)),
        ]),
    ),
    Binding::mod_tag(
        "per (%d+) devotion",
        "f3051738ecf29aea",
        &Tags::One(&[
            ("type", Str("PerStat")),
            ("stat", Str("Devotion")),
            ("actor", Str("parent")),
            ("div", Arg(First)),
        ]),
    ),
    Binding::mod_tag(
        "per (%d+) tribute",
        "0abdc986fc383dff",
        &Tags::One(&[
            ("type", Str("PerStat")),
            ("stat", Str("Tribute")),
            ("actor", Str("parent")),
            ("div", Arg(First)),
        ]),
    ),
    Binding::mod_tag(
        "w?h?i[lf]e? you have at least (%d+) strength",
        "a6f0342117097ab7",
        &Tags::One(&[
            ("type", Str("StatThreshold")),
            ("stat", Str("Str")),
            ("threshold", Arg(First)),
        ]),
    ),
    Binding::mod_tag(
        "w?h?i[lf]e? you have at least (%d+) dexterity",
        "8bdfb93d6b364da5",
        &Tags::One(&[
            ("type", Str("StatThreshold")),
            ("stat", Str("Dex")),
            ("threshold", Arg(First)),
        ]),
    ),
    Binding::mod_tag(
        "w?h?i[lf]e? you have at least (%d+) intelligence",
        "52bd40c88ac8727a",
        &Tags::One(&[
            ("type", Str("StatThreshold")),
            ("stat", Str("Int")),
            ("threshold", Arg(First)),
        ]),
    ),
    Binding::mod_tag(
        "w?h?i[lf]e? you have at least (%d+) devotion",
        "009fadb062067fc0",
        &Tags::One(&[
            ("type", Str("StatThreshold")),
            ("stat", Str("Devotion")),
            ("threshold", Arg(First)),
        ]),
    ),
    Binding::mod_tag(
        "while holding a (%w+)",
        "6521c9fd6e7ff4d9",
        &Tags::One(&[
            ("type", Str("Condition")),
            ("varList", List(&[Upper("Using", Cap(1), "")])),
        ]),
    ),
    Binding::mod_tag(
        "if you have (%d+) primordial items socketed or equipped",
        "1b70ff2d24849a16",
        &Tags::One(&[
            ("type", Str("MultiplierThreshold")),
            ("var", Str("PrimordialItem")),
            ("threshold", Arg(First)),
        ]),
    ),
    Binding::mod_tag(
        "against enemies affected by at least (%d+) poisons",
        "2f4fdd8667495c11",
        &Tags::One(&[
            ("type", Str("MultiplierThreshold")),
            ("actor", Str("enemy")),
            ("var", Str("PoisonStacks")),
            ("threshold", Arg(First)),
        ]),
    ),
    Binding::mod_tag(
        "per (%d+)%% chill magnitude on enemy",
        "d230dd846e9346bd",
        &Tags::One(&[
            ("type", Str("Multiplier")),
            ("var", Str("ChillEffect")),
            ("actor", Str("enemy")),
            ("div", Arg(First)),
        ]),
    ),
];
