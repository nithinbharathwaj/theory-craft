//! The conditions `doActorAttribsConditions` sets before it evaluates the attributes, from the
//! actor's loadout, its main skill and its ModDb (design note 0004 §3).

// Behaviour reference: CalcPerform.lua doActorAttribsConditions (lines 273-486),
// hasExposureSource (lines 188-199) @ 0ed218c5
// Behaviour reference: CalcPerform.lua doActorAttribsConditions (lines 587-595) @ 60e8e7c4b
// Behaviour reference: CalcPerform.lua doActorAttribsConditions § set conditions (lines 472-571)
// @ 60e8e7c4b

use std::slice;

use tc_core::budget::Counter;
use tc_core::model::{ActorLink, ModKind, ModValue, Modifier, OneOrList, TagKind, VarId, VarSet};
use tc_data::{GameData, WeaponType};

use super::{Db, NewMod};
use crate::loadout::{Held, Loadout, Worn};
use crate::{CalcError, DiagnosticKind, StageCtx};

/// The item types that set `UsingShield` in the off hand.
const SHIELDS: [&str; 4] = ["Targe", "Buckler", "Crest Shield", "Tower Shield"];

/// The weapon type of an empty hand's weapon data.
const UNARMED: &str = "None";

/// The weapon types a weapon counting as every one-handed type also sets, by their flags.
const ALL_ONE_HANDED: [&str; 6] = ["Axe", "Sword", "Dagger", "Mace", "Claw", "Spear"];

/// The conditions PoB sets from the main skill's flags and types (`AttackedRecently` when it is
/// an attack, and so on). Skill setup is not modelled yet, so none is set.
const MAIN_SKILL_CONDITIONS: [&str; 19] = [
    "AttackedRecently",
    "CastSpellRecently",
    "UsedMovementSkillRecently",
    "UsedMinionSkillRecently",
    "UsedVaalSkillRecently",
    "UsedGlorySkillInPast20Sec",
    "Channelling",
    "Shapeshifted",
    "BearForm",
    "WolfForm",
    "WyvernForm",
    "HitRecently",
    "HitSpellRecently",
    "HaveTotem",
    "SummonedTotemRecently",
    "TotemsHitRecently",
    "TotemsSpellHitRecently",
    "DetonatedMinesRecently",
    "TriggeredTrapsRecently",
];

/// The flags that apply a shrine or `Gigantic`, whose mods are not modelled yet.
const SHRINES: [&str; 5] = [
    "LesserMassiveShrine",
    "LesserBrutalShrine",
    "DiamondShrine",
    "MassiveShrine",
    "Gigantic",
];

/// The ailment conditions: each holds when the chance's `BASE` sum is above 0 or the flag (if
/// any) is set, and otherwise depends on the main skill when `CritAlwaysAltAilments` is set.
const AILMENTS: [(&str, &str, Option<&str>); 3] = [
    (
        "CanInflictScorch",
        "EnemyScorchChance",
        Some("IgniteCanScorch"),
    ),
    ("CanInflictBrittle", "EnemyBrittleChance", None),
    ("CanInflictSap", "EnemySapChance", None),
];

/// The exposure conditions: the condition, the chance that applies it, and its `FLAG` mod.
const EXPOSURES: [(&str, &str, &str); 3] = [
    (
        "CanApplyFireExposure",
        "FireExposureChance",
        "Condition:CanApplyFireExposure",
    ),
    (
        "CanApplyColdExposure",
        "ColdExposureChance",
        "Condition:CanApplyColdExposure",
    ),
    (
        "CanApplyLightningExposure",
        "LightningExposureChance",
        "Condition:CanApplyLightningExposure",
    ),
];

/// The conditions this stage could not decide, because they depend on the main skill.
#[derive(Debug, Default)]
pub(super) struct Undecided(Vec<VarId>);

/// Sets the conditions that come before the attributes, and returns those that depend on the
/// main skill: the loadout's, then, in combat, the main skill's and the ailments', then, in
/// effective mode, the exposures'. A shrine flag is reported unsupported.
pub(super) fn before_attributes(
    ctx: &mut StageCtx<'_>,
    db: Db,
    data: &GameData,
) -> Result<Undecided, CalcError> {
    let mut undecided = Undecided::default();
    let hollow_palm = db.condition(ctx, "HollowPalm")?;
    let wielding = Wielding::of(ctx.state().loadout(db.actor)?, hollow_palm);
    let (names, all_one_handed) = (
        loadout_conditions(&wielding, data)?,
        wielding.all_one_handed(),
    );
    for name in names {
        ctx.set_condition(db.actor, VarId::from_pob(&name), true)?;
    }
    if all_one_handed {
        let mechanic = "perform.all_one_handed";
        ctx.diagnose(DiagnosticKind::Unsupported { mechanic })?;
    }
    if db.condition(ctx, "Combat")? {
        undecided
            .0
            .extend(MAIN_SKILL_CONDITIONS.map(VarId::from_pob));
        for (condition, chance, flag) in AILMENTS {
            ailment(ctx, db, &mut undecided, condition, chance, flag)?;
        }
        for shrine in SHRINES {
            if db.flag(ctx, shrine)? {
                let mechanic = "perform.shrines";
                ctx.diagnose(DiagnosticKind::Unsupported { mechanic })?;
                break;
            }
        }
    }
    if db.condition(ctx, "Effective")? {
        for names in EXPOSURES {
            exposure(ctx, db, &mut undecided, names)?;
        }
    }
    Ok(undecided)
}

/// A hand's weapon data as the conditions read it: its type, `None` for the unarmed weapon, and
/// `countsAsAll1H`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Weapon<'l> {
    kind: &'l str,
    all_one_handed: bool,
}

impl<'l> Weapon<'l> {
    const UNARMED: Self = Self {
        kind: UNARMED,
        all_one_handed: false,
    };

    fn of(held: &'l Held) -> Option<Self> {
        held.weapon.map(|weapon| Self {
            kind: &held.kind,
            all_one_handed: weapon.counts_as_all_1h,
        })
    }

    /// Whether the weapon is of type `kind` or counts as every one-handed type.
    fn counts_as(self, kind: &str) -> bool {
        self.kind == kind || self.all_one_handed
    }
}

/// The loadout with PoB's `weaponData1` and `weaponData2`: the main hand's weapon, else the
/// unarmed weapon; the main hand's second weapon when it counts as dual wielding, else the off
/// hand's weapon, the unarmed weapon for Hollow Palm Technique with both hands empty, or none.
struct Wielding<'l> {
    loadout: &'l Loadout,
    main: Weapon<'l>,
    off: Option<Weapon<'l>>,
}

impl<'l> Wielding<'l> {
    fn of(loadout: &'l Loadout, hollow_palm: bool) -> Self {
        let main_held = loadout.main_hand.as_ref();
        let main = main_held.and_then(Weapon::of);
        let dual = main_held
            .and_then(|held| held.weapon)
            .is_some_and(|weapon| weapon.counts_as_dual_wielding);
        let off = match &loadout.off_hand {
            _ if dual => main,
            None => (main_held.is_none() && hollow_palm).then_some(Weapon::UNARMED),
            Some(held) => Weapon::of(held),
        };
        Self {
            loadout,
            main: main.unwrap_or(Weapon::UNARMED),
            off,
        }
    }

    /// Whether a hand's weapon counts as every one-handed type, whose added conditions PoB's
    /// negated `Condition` tags pass over.
    fn all_one_handed(&self) -> bool {
        self.main.all_one_handed || self.off.is_some_and(|off| off.all_one_handed)
    }
}

/// The conditions the loadout sets. Fails as PoB does for a weapon type without
/// `weaponTypeInfo`.
fn loadout_conditions(wielding: &Wielding<'_>, data: &GameData) -> Result<Vec<String>, CalcError> {
    let info = |kind: &str| {
        data.weapon_type(kind).ok_or(CalcError::MissingData {
            table: "weaponTypeInfo",
            key: "type",
        })
    };
    let Wielding { loadout, main, off } = *wielding;
    let mut set: Vec<String> = Vec::new();
    match loadout.off_hand.as_ref().map(|held| &*held.kind) {
        Some(kind) if SHIELDS.contains(&kind) => set.push("UsingShield".into()),
        Some("Focus") => set.push("UsingFocus".into()),
        Some(_) => {}
        None => set.push("OffHandIsEmpty".into()),
    }
    if main.kind == UNARMED {
        set.push("Unarmed".into());
        if loadout.off_hand.is_none() && !loadout.wears(Worn::Gloves) {
            set.push("Unencumbered".into());
        }
    } else {
        wield(&mut set, main, info(main.kind)?);
        set.push("UsingMartialWeapon".into());
    }
    set.extend(
        loadout
            .worn
            .iter()
            .map(|worn| format!("Using{}", worn.slot())),
    );
    if let Some(off) = off {
        if off.kind != UNARMED {
            wield(&mut set, off, info(off.kind)?);
        }
        set.push("DualWielding".into());
        for (kind, condition) in [
            ("Claw", "DualWieldingClaws"),
            ("Dagger", "DualWieldingDaggers"),
        ] {
            if main.counts_as(kind) && off.counts_as(kind) {
                set.push(condition.into());
            }
        }
        let (main_info, off_info) = (info(main.kind)?, info(off.kind)?);
        if label(main.kind, main_info) != label(off.kind, off_info)
            && main_info.one_hand
            && off_info.one_hand
        {
            set.push("WieldingDifferentWeaponTypes".into());
        }
    }
    Ok(set)
}

/// The name PoB compares weapon types by: the type's label, else its name.
fn label<'a>(kind: &'a str, info: &'a WeaponType) -> &'a str {
    info.label.as_deref().unwrap_or(kind)
}

/// The conditions a hand's weapon sets: its type's, every one-handed type's when it counts as
/// all of them, then its handedness and whether it is a melee weapon.
fn wield(set: &mut Vec<String>, weapon: Weapon<'_>, info: &WeaponType) {
    set.push(format!("Using{}", info.flag));
    if weapon.all_one_handed {
        set.extend(ALL_ONE_HANDED.map(|flag| format!("Using{flag}")));
        set.push("WieldingDifferentWeaponTypes".into());
    }
    if info.melee {
        set.push("UsingMeleeWeapon".into());
    }
    let hands = if info.one_hand { "One" } else { "Two" };
    set.push(format!("Using{hands}HandedWeapon"));
}

/// One ailment condition: `chance > 0 or (CritAlwaysAltAilments and not NeverCrit) or flag`,
/// where `NeverCrit` is read with the main skill's cfg.
fn ailment(
    ctx: &mut StageCtx<'_>,
    db: Db,
    undecided: &mut Undecided,
    condition: &str,
    chance: &str,
    flag: Option<&str>,
) -> Result<(), CalcError> {
    let var = VarId::from_pob(condition);
    let mut holds = db.sum(ctx, ModKind::Base, chance)? > 0.0;
    if !holds && let Some(flag) = flag {
        holds = db.flag(ctx, flag)?;
    }
    if holds {
        ctx.set_condition(db.actor, var, true)
    } else {
        if db.flag(ctx, "CritAlwaysAltAilments")? {
            undecided.0.push(var);
        }
        Ok(())
    }
}

/// An exposure condition with its `FLAG` mod, when the actor's own mods give a chance to inflict
/// the exposure or `InflictExposure`. Otherwise PoB also looks in the active skills' mod lists,
/// which are not modelled yet, so the condition is undecided.
fn exposure(
    ctx: &mut StageCtx<'_>,
    db: Db,
    undecided: &mut Undecided,
    (condition, chance, flag): (&str, &str, &str),
) -> Result<(), CalcError> {
    let var = VarId::from_pob(condition);
    let chance = db.sum(ctx, ModKind::Base, chance)? > 0.0;
    if !chance && !db.has_mod(ctx, ModKind::Flag, "InflictExposure")? {
        undecided.0.push(var);
        return Ok(());
    }
    ctx.set_condition(db.actor, var, true)?;
    let modifier = NewMod::new(flag, ModKind::Flag, true).source("Exposure");
    ctx.add_mod(db.actor, modifier.build())
}

/// Reports `perform.main_skill_conditions` unsupported when a mod of the actor or of its enemy
/// has a `Condition` or `ActorCondition` tag that reads one of the actor's undecided conditions:
/// a `Condition` tag or an `ActorCondition` tag without an actor on the actor's own mods, or an
/// `ActorCondition` tag whose actor link reaches the actor. A mod nested in a value is applied to
/// an actor its consumer chooses, so any such tag in it counts.
pub(super) fn report_read(
    ctx: &mut StageCtx<'_>,
    db: Db,
    undecided: &Undecided,
) -> Result<(), CalcError> {
    if undecided.0.is_empty() {
        return Ok(());
    }
    let enemy = ctx.state().resolve(db.actor, ActorLink::Enemy);
    let actors = [Some(db.actor), enemy.filter(|enemy| *enemy != db.actor)];
    for owner in actors.into_iter().flatten() {
        let reach = Reach {
            own: owner == db.actor,
            links: ActorLink::ALL.map(|link| ctx.state().resolve(owner, link) == Some(db.actor)),
        };
        let store = ctx.state().mod_db(owner)?;
        let read = ctx.query(|world, budget| {
            for (_, bucket) in world.buckets(store)? {
                for modifier in bucket {
                    budget.charge_iter(Counter::ModEvals, 1)?;
                    if reach.reads(modifier, &undecided.0) {
                        return Ok(true);
                    }
                }
            }
            Ok(false)
        })?;
        if read {
            let mechanic = "perform.main_skill_conditions";
            return ctx.diagnose(DiagnosticKind::Unsupported { mechanic });
        }
    }
    Ok(())
}

/// Which condition tags on one actor's mods read the stage's actor: its own `Condition` tags
/// when it is that actor, and its `ActorCondition` tags whose link, by position in
/// [`ActorLink::ALL`], reaches that actor.
struct Reach {
    own: bool,
    links: [bool; ActorLink::ALL.len()],
}

impl Reach {
    /// Whether `modifier`, or a mod nested in its value, has a tag that reads one of `vars` on
    /// the stage's actor.
    fn reads(&self, modifier: &Modifier, vars: &[VarId]) -> bool {
        let mut next = Some(modifier);
        let mut nested = false;
        while let Some(modifier) = next {
            let tags = modifier.tags.iter().filter_map(|tag| match &tag.kind {
                TagKind::Condition(tag) => (nested || self.own).then_some(&tag.vars),
                TagKind::ActorCondition(tag) => {
                    let reaches = match tag.actor {
                        None => self.own,
                        Some(link) => self.reaches(link),
                    };
                    (nested || reaches).then_some(tag.vars.as_ref()).flatten()
                }
                _ => None,
            });
            if tags.flat_map(names).any(|var| vars.contains(var)) {
                return true;
            }
            nested = true;
            next = match &modifier.value {
                ModValue::Table(table) => table.nested_mod(),
                _ => None,
            };
        }
        false
    }

    fn reaches(&self, link: ActorLink) -> bool {
        ActorLink::ALL
            .iter()
            .zip(self.links)
            .any(|(each, reaches)| *each == link && reaches)
    }
}

fn names(vars: &VarSet) -> &[VarId] {
    match vars {
        OneOrList::One(var) => slice::from_ref(var),
        OneOrList::List(vars) => vars,
    }
}

#[cfg(test)]
pub(super) mod tests {
    use std::num::NonZeroU32;

    use tc_core::RequestBudget;

    use super::*;
    use crate::loadout::{WeaponBaseStats, WeaponTraits};
    use crate::perform::Attributes;
    use crate::setup::new_state;
    use crate::test_data::DATA;
    use crate::{ActorRef, InvocationId, PassKind, Stage};

    fn item(kind: &str) -> Option<Held> {
        Some(Held {
            kind: kind.into(),
            weapon: None,
            base_stats: None,
        })
    }

    fn weapon_with(kind: &str, traits: WeaponTraits) -> Option<Held> {
        Some(Held {
            kind: kind.into(),
            weapon: Some(traits),
            base_stats: Some(WeaponBaseStats::default()),
        })
    }

    fn weapon(kind: &str) -> Option<Held> {
        weapon_with(kind, WeaponTraits::default())
    }

    fn hands(main_hand: Option<Held>, off_hand: Option<Held>) -> Loadout {
        Loadout {
            main_hand,
            off_hand,
            worn: Vec::new(),
        }
    }

    fn conditions(loadout: &Loadout, hollow_palm: bool) -> (Vec<String>, bool) {
        let wielding = Wielding::of(loadout, hollow_palm);
        let mut names = loadout_conditions(&wielding, &DATA).unwrap();
        names.sort();
        names.dedup();
        (names, wielding.all_one_handed())
    }

    const ONE_HANDED_MELEE: [&str; 3] = [
        "UsingMartialWeapon",
        "UsingMeleeWeapon",
        "UsingOneHandedWeapon",
    ];

    #[test]
    #[expect(clippy::too_many_lines, reason = "one table row per case")]
    fn loadout_conditions_follow_the_hands_and_armour_slots() {
        let all_one_handed = WeaponTraits {
            counts_as_all_1h: true,
            counts_as_dual_wielding: false,
        };
        let dual = WeaponTraits {
            counts_as_all_1h: false,
            counts_as_dual_wielding: true,
        };
        let one_handed = |extra: &[&'static str]| {
            let mut names = ONE_HANDED_MELEE.to_vec();
            names.extend(extra);
            names
        };
        let cases: [(&str, Loadout, bool, Vec<&str>); 17] = [
            (
                "nothing equipped",
                Loadout::default(),
                false,
                vec!["OffHandIsEmpty", "Unarmed", "Unencumbered"],
            ),
            (
                "gloves only",
                Loadout {
                    worn: vec![Worn::Gloves],
                    ..Loadout::default()
                },
                false,
                vec!["OffHandIsEmpty", "Unarmed", "UsingGloves"],
            ),
            (
                "every armour slot with a mace",
                Loadout {
                    worn: Worn::ALL.to_vec(),
                    ..hands(weapon("One Hand Mace"), None)
                },
                false,
                one_handed(&[
                    "OffHandIsEmpty",
                    "UsingBody Armour",
                    "UsingBoots",
                    "UsingGloves",
                    "UsingHelmet",
                    "UsingMace",
                ]),
            ),
            (
                "a mace and a tower shield",
                hands(weapon("One Hand Mace"), item("Tower Shield")),
                false,
                one_handed(&["UsingMace", "UsingShield"]),
            ),
            (
                "a buckler without a weapon",
                hands(None, item("Buckler")),
                false,
                vec!["Unarmed", "UsingShield"],
            ),
            (
                "a targe",
                hands(None, item("Targe")),
                false,
                vec!["Unarmed", "UsingShield"],
            ),
            (
                "a crest shield",
                hands(None, item("Crest Shield")),
                false,
                vec!["Unarmed", "UsingShield"],
            ),
            (
                "the shield type before 0.28.1",
                hands(None, item("Shield")),
                false,
                vec!["Unarmed"],
            ),
            (
                "a sceptre and a focus",
                hands(item("Sceptre"), item("Focus")),
                false,
                vec!["Unarmed", "UsingFocus"],
            ),
            (
                "a bow and a quiver",
                hands(weapon("Bow"), item("Quiver")),
                false,
                vec!["UsingBow", "UsingMartialWeapon", "UsingTwoHandedWeapon"],
            ),
            (
                "two claws",
                hands(weapon("Claw"), weapon("Claw")),
                false,
                one_handed(&["DualWielding", "DualWieldingClaws", "UsingClaw"]),
            ),
            (
                "a mace and an axe",
                hands(weapon("One Hand Mace"), weapon("One Hand Axe")),
                false,
                one_handed(&[
                    "DualWielding",
                    "UsingAxe",
                    "UsingMace",
                    "WieldingDifferentWeaponTypes",
                ]),
            ),
            (
                "a two-handed mace and a one-handed axe",
                hands(weapon("Two Hand Mace"), weapon("One Hand Axe")),
                false,
                one_handed(&[
                    "DualWielding",
                    "UsingAxe",
                    "UsingMace",
                    "UsingTwoHandedWeapon",
                ]),
            ),
            (
                "two swords of one label",
                hands(weapon("Thrusting One Hand Sword"), weapon("One Hand Sword")),
                false,
                one_handed(&["DualWielding", "UsingSword"]),
            ),
            (
                "a dagger in the off hand only",
                hands(None, weapon("Dagger")),
                false,
                vec![
                    "DualWielding",
                    "Unarmed",
                    "UsingDagger",
                    "UsingMeleeWeapon",
                    "UsingOneHandedWeapon",
                    "WieldingDifferentWeaponTypes",
                ],
            ),
            (
                "a main hand counting as dual wielding ignores the off hand",
                hands(weapon_with("Dagger", dual), item("Focus")),
                false,
                one_handed(&[
                    "DualWielding",
                    "DualWieldingDaggers",
                    "UsingDagger",
                    "UsingFocus",
                ]),
            ),
            (
                "a weapon counting as every one-handed type",
                hands(
                    weapon_with("One Hand Sword", all_one_handed),
                    weapon("Claw"),
                ),
                false,
                one_handed(&[
                    "DualWielding",
                    "DualWieldingClaws",
                    "UsingAxe",
                    "UsingClaw",
                    "UsingDagger",
                    "UsingMace",
                    "UsingSpear",
                    "UsingSword",
                    "WieldingDifferentWeaponTypes",
                ]),
            ),
        ];
        for (case, loadout, hollow_palm, mut want) in cases {
            want.sort_unstable();
            let (got, all) = conditions(&loadout, hollow_palm);
            assert_eq!(got, want, "{case}");
            let counts = case == "a weapon counting as every one-handed type";
            assert_eq!(all, counts, "{case}");
        }
    }

    #[test]
    fn loadout_conditions_with_hollow_palm_dual_wield_only_empty_hands() {
        let empty = conditions(&Loadout::default(), true).0;
        let want = ["DualWielding", "OffHandIsEmpty", "Unarmed", "Unencumbered"];
        assert_eq!(empty, want);
        let armed = conditions(&hands(weapon("Claw"), None), true).0;
        assert!(!armed.contains(&"DualWielding".to_owned()), "{armed:?}");
    }

    #[test]
    fn loadout_conditions_weapon_type_without_info_is_pobs_lua_error() {
        let loadout = hands(weapon("Fishing Net"), None);
        let result = loadout_conditions(&Wielding::of(&loadout, false), &DATA);
        assert!(matches!(
            result,
            Err(CalcError::MissingData {
                table: "weaponTypeInfo",
                key: "type"
            })
        ));
    }

    #[test]
    fn loadout_names_every_using_condition_a_weapon_type_sets() {
        let mut names: Vec<String> = DATA
            .weapon_types()
            .iter()
            .filter(|info| &*info.name != UNARMED)
            .map(|info| format!("Using{}", info.flag))
            .collect();
        names.extend(ALL_ONE_HANDED.map(|flag| format!("Using{flag}")));
        let missing: Vec<_> = names
            .iter()
            .filter(|name| !super::super::super::unmodelled::LOADOUT.contains(&name.as_str()))
            .collect();
        assert!(missing.is_empty(), "{missing:?}");
    }

    pub(in super::super) fn run_stage(loadout: Loadout, hollow_palm: bool) -> crate::State {
        let mut budget = RequestBudget::default();
        let mut state = new_state(&DATA, &mut budget).unwrap();
        state
            .set_loadout(ActorRef::Player, loadout, &mut budget)
            .unwrap();
        let stage = Attributes::new(&DATA);
        let invocation = InvocationId {
            stage: stage.id(),
            actor: ActorRef::Player,
            skill: None,
            hand: None,
            pass: PassKind::Main,
            occurrence: NonZeroU32::MIN,
        };
        let mut ctx = StageCtx::new(&mut state, &mut budget, &stage, &invocation);
        if hollow_palm {
            ctx.set_condition(ActorRef::Player, VarId::from_pob("HollowPalm"), true)
                .unwrap();
        }
        stage.run(&mut ctx, &invocation).unwrap();
        state
    }

    fn held(state: &crate::State, var: &str) -> bool {
        state
            .condition(ActorRef::Player, &VarId::from_pob(var))
            .unwrap()
    }

    #[test]
    fn before_attributes_sets_the_stored_loadout_and_reports_all_one_handed() {
        let traits = WeaponTraits {
            counts_as_all_1h: true,
            counts_as_dual_wielding: false,
        };
        let state = run_stage(hands(weapon_with("One Hand Sword", traits), None), false);
        let got =
            ["UsingSword", "UsingClaw", "OffHandIsEmpty", "Unarmed"].map(|var| held(&state, var));
        assert_eq!(got, [true, true, true, false]);
        let kinds: Vec<_> = state.diagnostics().iter().map(|d| &d.kind).collect();
        let mechanic = "perform.all_one_handed";
        assert_eq!(kinds, [&DiagnosticKind::Unsupported { mechanic }]);
    }

    #[test]
    fn before_attributes_reads_hollow_palm_from_the_condition() {
        let state = run_stage(Loadout::default(), true);
        assert!(held(&state, "DualWielding"));
        assert!(state.diagnostics().is_empty());
    }
}
