//! The `jewelFuncList` functions PoB calls at parse time (design note 0007 §7.6, M5-20). Each
//! returns a closure without raising for any captures of its pattern; the binding states where
//! that closure is defined. An entry matched by its key is never called and needs no binding.

// Behaviour reference: Modules/ModParser.lua jewelOtherFuncs (lines 7309-7473), getThreshold and
// jewelThresholdFuncs (lines 7538-7628), the jewelFuncList wrappers (lines 7630-7652) @ 60e8e7c4

use super::Binding;

/// The closure the `jewelOtherFuncs` wrapper returns: it calls the entry's function with the
/// captures first, then hands each node to what that returned.
const IN_RADIUS: &str = "Modules/ModParser.lua:7638";

/// The closure `getThreshold` returns.
const THRESHOLD: &str = "Modules/ModParser.lua:7540";

pub(super) const BINDINGS: &[Binding] = &[
    Binding::jewel(
        "^(%d+)%% (%a+) effect of small passive skills in radius$",
        "c5c1ed93c6cb8e86",
        IN_RADIUS,
    ),
    Binding::jewel(
        "^(%d+)%% increased effect of non%-keystone passive skills in radius",
        "593b26a2ee4c1025",
        IN_RADIUS,
    ),
    Binding::jewel(
        "^(%d+)%% increased effect of notable passive skills in radius$",
        "2c754a78ecd446ce",
        IN_RADIUS,
    ),
    Binding::jewel(
        "^(%w+) passive skills in radius also grant (.*)$",
        "ed9c77a75ad52e3e",
        IN_RADIUS,
    ),
    Binding::jewel(
        "conquered (%w+) passive skills also grant (.*)$",
        "3e862cecb7955baa",
        IN_RADIUS,
    ),
    Binding::jewel(
        "increases and reductions to energy shield in radius are transformed to apply to armour at (%d+)%% of their value",
        "a642da10f941e8c8",
        IN_RADIUS,
    ),
    Binding::jewel(
        "increases and reductions to life in radius are transformed to apply to mana at (%d+)%% of their value",
        "f4b66afa14cfec8d",
        IN_RADIUS,
    ),
    Binding::jewel(
        "notable passive skills in radius are transformed to instead grant: (%d+)%% increased mana cost of skills and (%d+)%% increased spell damage",
        "2510eac1473012a9",
        IN_RADIUS,
    ),
    Binding::jewel(
        "notable passive skills in radius are transformed to instead grant: minions have (%d+)%% reduced movement speed",
        "5c1550bfafd193b2",
        IN_RADIUS,
    ),
    Binding::jewel(
        "notable passive skills in radius are transformed to instead grant: minions take (%d+)%% increased damage",
        "a8c12b72825c09e1",
        IN_RADIUS,
    ),
    Binding::jewel(
        "passives granting cold resistance or all elemental resistances in radius also grant chance to dodge attack hits at (%d+)%% of its value",
        "32419fd4e770e382",
        IN_RADIUS,
    ),
    Binding::jewel(
        "passives granting cold resistance or all elemental resistances in radius also grant chance to dodge attacks at (%d+)%% of its value",
        "dcc51f7815d13c40",
        IN_RADIUS,
    ),
    Binding::jewel(
        "passives granting cold resistance or all elemental resistances in radius also grant chance to suppress spell damage at (%d+)%% of its value",
        "10e0d85a12f211c0",
        IN_RADIUS,
    ),
    Binding::jewel(
        "passives granting fire resistance or all elemental resistances in radius also grant chance to block at (%d+)%% of its value",
        "c1b15a71ba5313b8",
        IN_RADIUS,
    ),
    Binding::jewel(
        "passives granting fire resistance or all elemental resistances in radius also grant chance to block attack damage at (%d+)%% of its value",
        "376bc31632f8eacb",
        IN_RADIUS,
    ),
    Binding::jewel(
        "passives granting lightning resistance or all elemental resistances in radius also grant chance to block spell damage at (%d+)%% of its value",
        "5f002a2173095766",
        IN_RADIUS,
    ),
    Binding::jewel(
        "passives granting lightning resistance or all elemental resistances in radius also grant chance to block spells at (%d+)%% of its value",
        "616cd24e75cdbe7c",
        IN_RADIUS,
    ),
    Binding::jewel(
        "with at least 40 dexterity in radius, dual strike has %+(%d+)%% to critical strike multiplier while wielding a dagger",
        "e28c70d826593778",
        THRESHOLD,
    ),
    Binding::jewel(
        "with at least 40 dexterity in radius, dual strike has (%d+)%% increased accuracy rating while wielding a sword",
        "c8696b37d0c2a618",
        THRESHOLD,
    ),
    Binding::jewel(
        "with at least 40 dexterity in radius, dual strike has (%d+)%% increased attack speed while wielding a claw",
        "49639f343d6e3842",
        THRESHOLD,
    ),
    Binding::jewel(
        "with at least 40 intelligence in radius, (%d+)%% of damage taken recouped as mana if you've warcried recently",
        "f6dba24f7e788e95",
        THRESHOLD,
    ),
    Binding::jewel(
        "with at least 40 intelligence in radius, fireball has %+(%d+)%% chance to inflict scorch",
        "957802f7ddf7feb3",
        THRESHOLD,
    ),
    Binding::jewel(
        "with at least 40 intelligence in radius, fireball projectiles gain radius as they travel farther, up to %+(%d+) radius",
        "712604a1d8718d85",
        THRESHOLD,
    ),
];

#[cfg(test)]
mod tests {
    use std::sync::LazyLock;

    use tc_core::ParseResult;
    use tc_core::model::{
        HiddenTags, JEWEL_FUNC_ARGS, JewelFunc, JewelFuncKind, JewelFuncStage, KeywordFlags,
        ModFlags, ModKind, ModName, ModValue, Modifier,
    };

    use crate::Rules;
    use crate::handlers::GemData;
    use crate::testing::{committed_files, load, parse};

    static RULES: LazyLock<Rules> = LazyLock::new(|| {
        let (data, tables) = load(&committed_files());
        Rules::compile(tables, GemData::new(&data).unwrap())
            .unwrap()
            .0
    });

    /// PoB's answer as traced at the pin: the closure's site and `type`, the entry, and the
    /// arguments PoB passed the entry's function, if it called it.
    fn traced(
        kind: JewelFuncKind,
        entry: &str,
        captures: Option<[Option<&str>; JEWEL_FUNC_ARGS]>,
        site: &str,
    ) -> Option<ParseResult> {
        let stage = captures.map_or(JewelFuncStage::Entry, |captures| JewelFuncStage::Called {
            captures: captures.map(|capture| capture.map(Box::from)),
        });
        let value = JewelFunc {
            kind,
            stage,
            entry: entry.into(),
            site: site.into(),
        };
        let modifier = Modifier {
            name: ModName::from_pob("JewelFunc"),
            kind: ModKind::List,
            value: ModValue::JewelFunc(Box::new(value)),
            flags: ModFlags::empty(),
            keyword_flags: KeywordFlags::empty(),
            source: None,
            tags: Box::default(),
            hidden_tags: HiddenTags::default(),
            source_slot: None,
        };
        Some(ParseResult {
            mods: Some(vec![modifier]),
            extra: None,
        })
    }

    tc_crosscheck::at_pin!(jewel_in_radius_closure_holds_the_captures_pob_passed);
    fn jewel_in_radius_closure_holds_the_captures_pob_passed() {
        assert_eq!(
            parse(
                &RULES,
                "Small Passive Skills in Radius also grant 2% increased Flask Effect Duration"
            ),
            traced(
                JewelFuncKind::Other,
                "^(%w+) passive skills in radius also grant (.*)$",
                Some([
                    Some("small"),
                    Some("2% increased flask effect duration"),
                    None,
                    None,
                    None
                ]),
                "Modules/ModParser.lua:7638",
            )
        );
    }

    tc_crosscheck::at_pin!(jewel_in_radius_effect_closure_holds_the_captures_pob_passed);
    fn jewel_in_radius_effect_closure_holds_the_captures_pob_passed() {
        assert_eq!(
            parse(
                &RULES,
                "20% increased Effect of Small Passive Skills in Radius"
            ),
            traced(
                JewelFuncKind::Other,
                "^(%d+)%% (%a+) effect of small passive skills in radius$",
                Some([Some("20"), Some("increased"), None, None, None]),
                "Modules/ModParser.lua:7638",
            )
        );
    }

    tc_crosscheck::at_pin!(jewel_other_entry_by_key_is_its_uncalled_wrapper);
    fn jewel_other_entry_by_key_is_its_uncalled_wrapper() {
        assert_eq!(
            parse(&RULES, "Notable Passive Skills in Radius grant nothing"),
            traced(
                JewelFuncKind::Other,
                "notable passive skills in radius grant nothing",
                None,
                "Modules/ModParser.lua:7632",
            )
        );
    }

    tc_crosscheck::at_pin!(jewel_self_entry_by_key_is_its_per_stat_closure);
    fn jewel_self_entry_by_key_is_its_per_stat_closure() {
        assert_eq!(
            parse(
                &RULES,
                "1% increased Evasion Rating per 3 Dexterity Allocated in Radius"
            ),
            traced(
                JewelFuncKind::Itself,
                "1% increased evasion rating per 3 dexterity allocated in radius",
                None,
                "Modules/ModParser.lua:7477",
            )
        );
    }

    tc_crosscheck::at_pin!(jewel_self_unallocated_entry_by_key_is_its_function);
    fn jewel_self_unallocated_entry_by_key_is_its_function() {
        assert_eq!(
            parse(
                &RULES,
                "Grants all bonuses of Unallocated Small Passive Skills in Radius"
            ),
            traced(
                JewelFuncKind::ItselfUnallocated,
                "grants all bonuses of unallocated small passive skills in radius",
                None,
                "Modules/ModParser.lua:7519",
            )
        );
    }

    tc_crosscheck::at_pin!(jewel_threshold_entry_by_key_is_its_uncalled_closure);
    fn jewel_threshold_entry_by_key_is_its_uncalled_closure() {
        assert_eq!(
            parse(
                &RULES,
                "With 40 total Intelligence and Dexterity in Radius, Prismatic Skills deal 50% \
                 less Fire Damage"
            ),
            traced(
                JewelFuncKind::Threshold,
                "with 40 total intelligence and dexterity in radius, prismatic skills deal 50% \
                 less fire damage",
                None,
                "Modules/ModParser.lua:7540",
            )
        );
    }

    tc_crosscheck::at_pin!(jewel_threshold_closure_by_call_holds_the_captures_pob_passed);
    fn jewel_threshold_closure_by_call_holds_the_captures_pob_passed() {
        assert_eq!(
            parse(
                &RULES,
                "With at least 40 Intelligence in Radius, Fireball has +5% chance to inflict \
                 Scorch"
            ),
            traced(
                JewelFuncKind::Threshold,
                "with at least 40 intelligence in radius, fireball has %+(%d+)%% chance to \
                 inflict scorch",
                Some([Some("5"), None, None, None, None]),
                "Modules/ModParser.lua:7540",
            )
        );
    }

    #[test]
    fn jewel_unbound_call_that_can_raise_is_unanswered() {
        let line = "With at least 40 Intelligence in Radius, Projectiles gain radius as they \
                    travel farther, up to a maximum of +1.2.3 metres to radius";
        assert_eq!(parse(&RULES, line), None);
    }
}
