//! The `jewelFuncList` functions PoB calls at parse time (design note 0007 §7.6, M5-20). Each
//! returns a closure without raising for any captures of its pattern; the binding states where
//! that closure is defined. An entry matched by its key is never called and needs no binding.

// Behaviour reference: Modules/ModParser.lua jewelOtherFuncs (lines 7128-7290), getThreshold and
// jewelThresholdFuncs (lines 7356-7446), the jewelFuncList wrappers (lines 7448-7471) @ 868135ae

use super::Binding;

/// The closure the `jewelOtherFuncs` wrapper returns: it calls the entry's function with the
/// captures first, then hands each node to what that returned.
const IN_RADIUS: &str = "Modules/ModParser.lua:7456";

/// The closure `getThreshold` returns.
const THRESHOLD: &str = "Modules/ModParser.lua:7358";

pub(super) const BINDINGS: &[Binding] = &[
    Binding::jewel(
        "(%d+)%% increased effect of non%-keystone passive skills in radius",
        "45f6d5233821a843",
        IN_RADIUS,
    ),
    Binding::jewel(
        "(%d+)%% increased effect of notable passive skills in radius$",
        "6e1f3d7342ea5c7e",
        IN_RADIUS,
    ),
    Binding::jewel(
        "(%d+)%% increased effect of small passive skills in radius$",
        "3caa1f1f877276d6",
        IN_RADIUS,
    ),
    Binding::jewel(
        "^(%w+) passive skills in radius also grant (.*)$",
        "e05a06c9b3c730b7",
        IN_RADIUS,
    ),
    Binding::jewel(
        "conquered (%w+) passive skills also grant (.*)$",
        "f76e438452700737",
        IN_RADIUS,
    ),
    Binding::jewel(
        "increases and reductions to energy shield in radius are transformed to apply to armour at (%d+)%% of their value",
        "2379053946c389d2",
        IN_RADIUS,
    ),
    Binding::jewel(
        "increases and reductions to life in radius are transformed to apply to mana at (%d+)%% of their value",
        "dc55fc045ee5a55b",
        IN_RADIUS,
    ),
    Binding::jewel(
        "notable passive skills in radius are transformed to instead grant: (%d+)%% increased mana cost of skills and (%d+)%% increased spell damage",
        "d66019ab7e6a6bb7",
        IN_RADIUS,
    ),
    Binding::jewel(
        "notable passive skills in radius are transformed to instead grant: minions have (%d+)%% reduced movement speed",
        "4356bf0d45f71832",
        IN_RADIUS,
    ),
    Binding::jewel(
        "notable passive skills in radius are transformed to instead grant: minions take (%d+)%% increased damage",
        "087c67756aa77838",
        IN_RADIUS,
    ),
    Binding::jewel(
        "passives granting cold resistance or all elemental resistances in radius also grant chance to dodge attack hits at (%d+)%% of its value",
        "2d924fb406e39b09",
        IN_RADIUS,
    ),
    Binding::jewel(
        "passives granting cold resistance or all elemental resistances in radius also grant chance to dodge attacks at (%d+)%% of its value",
        "c3803c9e4f570180",
        IN_RADIUS,
    ),
    Binding::jewel(
        "passives granting cold resistance or all elemental resistances in radius also grant chance to suppress spell damage at (%d+)%% of its value",
        "fb1f1ddc4046575d",
        IN_RADIUS,
    ),
    Binding::jewel(
        "passives granting fire resistance or all elemental resistances in radius also grant chance to block at (%d+)%% of its value",
        "38cb5caa27bc0b3a",
        IN_RADIUS,
    ),
    Binding::jewel(
        "passives granting fire resistance or all elemental resistances in radius also grant chance to block attack damage at (%d+)%% of its value",
        "4eb0bf2ea970c015",
        IN_RADIUS,
    ),
    Binding::jewel(
        "passives granting lightning resistance or all elemental resistances in radius also grant chance to block spell damage at (%d+)%% of its value",
        "3bc0b2f7fa81dfff",
        IN_RADIUS,
    ),
    Binding::jewel(
        "passives granting lightning resistance or all elemental resistances in radius also grant chance to block spells at (%d+)%% of its value",
        "3690162d26a254b8",
        IN_RADIUS,
    ),
    Binding::jewel(
        "with at least 40 dexterity in radius, dual strike has %+(%d+)%% to critical strike multiplier while wielding a dagger",
        "39ec7ae19f2699db",
        THRESHOLD,
    ),
    Binding::jewel(
        "with at least 40 dexterity in radius, dual strike has (%d+)%% increased accuracy rating while wielding a sword",
        "35dbc3d09b6dbedc",
        THRESHOLD,
    ),
    Binding::jewel(
        "with at least 40 dexterity in radius, dual strike has (%d+)%% increased attack speed while wielding a claw",
        "f696711c540314cd",
        THRESHOLD,
    ),
    Binding::jewel(
        "with at least 40 intelligence in radius, (%d+)%% of damage taken recouped as mana if you've warcried recently",
        "7a4115cfbf8e0afc",
        THRESHOLD,
    ),
    Binding::jewel(
        "with at least 40 intelligence in radius, fireball has %+(%d+)%% chance to inflict scorch",
        "e0e288cc5dff8895",
        THRESHOLD,
    ),
    Binding::jewel(
        "with at least 40 intelligence in radius, fireball projectiles gain radius as they travel farther, up to %+(%d+) radius",
        "9f1b952ad1c6e861",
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

    fn at_pin(test: &str, body: fn()) {
        let known = tc_crosscheck::pin_divergences::PinDivergences::committed().unwrap();
        if let Err(drift) = known.run(&format!("{}::{test}", file!()), body) {
            panic!("{drift}");
        }
    }

    #[test]
    fn jewel_in_radius_closure_holds_the_captures_pob_passed() {
        at_pin(
            "jewel_in_radius_closure_holds_the_captures_pob_passed",
            jewel_in_radius_closure_holds_the_captures_pob_passed_at_pin,
        );
    }

    fn jewel_in_radius_closure_holds_the_captures_pob_passed_at_pin() {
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
                "Modules/ModParser.lua:7456",
            )
        );
        assert_eq!(
            parse(
                &RULES,
                "20% increased Effect of Small Passive Skills in Radius"
            ),
            traced(
                JewelFuncKind::Other,
                "(%d+)%% increased effect of small passive skills in radius$",
                Some([Some("20"), None, None, None, None]),
                "Modules/ModParser.lua:7456",
            )
        );
    }

    #[test]
    fn jewel_other_entry_by_key_is_its_uncalled_wrapper() {
        at_pin(
            "jewel_other_entry_by_key_is_its_uncalled_wrapper",
            jewel_other_entry_by_key_is_its_uncalled_wrapper_at_pin,
        );
    }

    fn jewel_other_entry_by_key_is_its_uncalled_wrapper_at_pin() {
        assert_eq!(
            parse(&RULES, "Notable Passive Skills in Radius grant nothing"),
            traced(
                JewelFuncKind::Other,
                "notable passive skills in radius grant nothing",
                None,
                "Modules/ModParser.lua:7450",
            )
        );
    }

    #[test]
    fn jewel_self_entry_by_key_is_its_per_stat_closure() {
        at_pin(
            "jewel_self_entry_by_key_is_its_per_stat_closure",
            jewel_self_entry_by_key_is_its_per_stat_closure_at_pin,
        );
    }

    fn jewel_self_entry_by_key_is_its_per_stat_closure_at_pin() {
        assert_eq!(
            parse(
                &RULES,
                "1% increased Evasion Rating per 3 Dexterity Allocated in Radius"
            ),
            traced(
                JewelFuncKind::Itself,
                "1% increased evasion rating per 3 dexterity allocated in radius",
                None,
                "Modules/ModParser.lua:7295",
            )
        );
    }

    #[test]
    fn jewel_self_unallocated_entry_by_key_is_its_function() {
        at_pin(
            "jewel_self_unallocated_entry_by_key_is_its_function",
            jewel_self_unallocated_entry_by_key_is_its_function_at_pin,
        );
    }

    fn jewel_self_unallocated_entry_by_key_is_its_function_at_pin() {
        assert_eq!(
            parse(
                &RULES,
                "Grants all bonuses of Unallocated Small Passive Skills in Radius"
            ),
            traced(
                JewelFuncKind::ItselfUnallocated,
                "grants all bonuses of unallocated small passive skills in radius",
                None,
                "Modules/ModParser.lua:7337",
            )
        );
    }

    #[test]
    fn jewel_threshold_closure_by_key_or_call_holds_the_captures_pob_passed() {
        at_pin(
            "jewel_threshold_closure_by_key_or_call_holds_the_captures_pob_passed",
            jewel_threshold_closure_by_key_or_call_holds_the_captures_pob_passed_at_pin,
        );
    }

    fn jewel_threshold_closure_by_key_or_call_holds_the_captures_pob_passed_at_pin() {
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
                "Modules/ModParser.lua:7358",
            )
        );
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
                "Modules/ModParser.lua:7358",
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
