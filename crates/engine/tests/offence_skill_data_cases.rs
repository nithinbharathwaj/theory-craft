//! `offence.skill_data` on hand-built skills, for the branches no L4 fixture runs: each expected
//! value is worked out from the PoB lines it follows (CalcOffence.lua @ 868135ae).

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use std::fs;
use std::num::NonZeroU32;
use std::path::Path;
use std::sync::LazyLock;

use tc_core::budget::RequestBudget;
use tc_core::canon::{self, CanonKey, CanonValue};
use tc_core::model::{ActorLink, ModValue, Modifier, SkillTypeId};
use tc_crosscheck::data::load_dir;
use tc_data::{Colour, GameData};
use tc_engine::offence::skill_data::SkillStats;
use tc_engine::{
    ActorRef, CalcError, DiagnosticKind, InvocationId, OutFamily, OutStat, PassKind, SkillCalc,
    SkillData, SkillFlags, SkillId, SkillRef, Stage, StageCtx, StageId, State, SupportGem,
};
use tc_moddb::{Precision, QueryCfg};

const PLAYER: ActorRef = ActorRef::Player;

static DATA: LazyLock<GameData> = LazyLock::new(|| {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
    let dir = fs::read_dir(root)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| {
            path.file_name()
                .unwrap()
                .to_str()
                .unwrap()
                .starts_with("pob-")
        })
        .unwrap();
    load_dir(&dir).unwrap()
});

fn misc(name: &str) -> f64 {
    let CanonValue::Object(tables) = DATA.constants() else {
        panic!("constants")
    };
    let CanonValue::Object(misc) = &tables[&CanonKey::Str("misc".into())] else {
        panic!("misc")
    };
    let CanonValue::Number(value) = misc[&CanonKey::Str(name.into())] else {
        panic!("{name}")
    };
    value
}

fn tick() -> f64 {
    misc("ServerTickRate")
}

fn ticked(seconds: f64) -> f64 {
    (seconds * tick()).ceil() / tick()
}

fn skill_type(name: &str) -> SkillTypeId {
    let CanonValue::Object(enums) = DATA.enums() else {
        panic!("enums")
    };
    let CanonValue::Object(types) = &enums[&CanonKey::Str("SkillType".into())] else {
        panic!("SkillType")
    };
    let CanonValue::Number(value) = types[&CanonKey::Str(name.into())] else {
        panic!("{name}")
    };
    SkillTypeId::from_pob(value).unwrap()
}

fn modifier(name: &str, kind: &str, value: &str) -> Modifier {
    let json = format!(
        r#"{{"flags":0,"keywordFlags":0,"name":"{name}","source":"Test","type":"{kind}","value":{value}}}"#
    );
    Modifier::try_from(&canon::decode(json.as_bytes()).unwrap()).unwrap()
}

#[derive(Default)]
struct Case<'a> {
    types: &'a [&'a str],
    flags: &'a [&'a str],
    data: &'a [(&'a str, ModValue)],
    mods: Vec<Modifier>,
    enemy: Vec<Modifier>,
    player: Vec<Modifier>,
    supports: Vec<Option<Colour>>,
    stats: Vec<(OutStat, f64)>,
    totem_id: Option<u32>,
}

struct Ran {
    state: State,
    skill: SkillRef,
    mechanics: Vec<&'static str>,
}

impl Ran {
    fn get(&self, stat: OutStat) -> Option<f64> {
        self.state.stats(PLAYER).unwrap().get(stat)
    }

    fn calc(&self) -> &SkillCalc {
        self.state.skill_calc(&self.skill).unwrap()
    }
}

/// A stage that writes the speed mods, as `perform.speed` does.
struct SetsSpeed;

impl Stage for SetsSpeed {
    fn id(&self) -> StageId {
        StageId::new("speed")
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[OutFamily::SpeedMods]
    }

    fn run(&self, _: &mut StageCtx<'_>, _: &InvocationId) -> Result<(), CalcError> {
        Ok(())
    }
}

fn run(case: Case<'_>) -> Ran {
    let mut budget = RequestBudget::default();
    let mut state = State::new(Precision::new(2).unwrap());
    state.add_actor(PLAYER, &mut budget).unwrap();
    state.add_actor(ActorRef::Enemy, &mut budget).unwrap();
    state
        .link(PLAYER, ActorLink::Enemy, ActorRef::Enemy, &mut budget)
        .unwrap();
    let skill = state
        .add_skill(PLAYER, SkillId::new("Probe").unwrap(), &mut budget)
        .unwrap();
    let mut cfg = QueryCfg::table();
    cfg.skill.types = case.types.iter().map(|name| skill_type(name)).collect();
    let data: std::collections::BTreeMap<Box<str>, ModValue> = (case.data.iter())
        .map(|(key, value)| ((*key).into(), value.clone()))
        .collect();
    let flags = SkillFlags::from_iter(case.flags.iter().copied());
    let mut calc = SkillCalc::new(flags, SkillData::try_from(data).unwrap(), cfg, [None, None]);
    calc.supports = (case.supports.iter())
        .map(|&colour| SupportGem {
            skill: "SupportProbe".into(),
            colour,
            level: 1.0,
            quality: None,
        })
        .collect();
    calc.skill_totem_id = case.totem_id;
    let stage = SkillStats::new(&DATA);
    let invocation = InvocationId {
        stage: stage.id(),
        actor: PLAYER,
        skill: Some(skill.clone()),
        hand: None,
        pass: PassKind::Main,
        occurrence: NonZeroU32::MIN,
    };
    let mut ctx = StageCtx::new(&mut state, &mut budget, &SetsSpeed, &invocation);
    for (stat, value) in case.stats {
        ctx.set_stat(PLAYER, stat, value).unwrap();
    }
    let mut ctx = StageCtx::new(&mut state, &mut budget, &stage, &invocation);
    ctx.set_skill_calc(&skill, calc).unwrap();
    for modifier in case.mods {
        ctx.add_skill_mod(&skill, modifier).unwrap();
    }
    for modifier in case.enemy {
        ctx.add_mod(ActorRef::Enemy, modifier).unwrap();
    }
    for modifier in case.player {
        ctx.add_mod(PLAYER, modifier).unwrap();
    }
    stage.run(&mut ctx, &invocation).unwrap();
    let mechanics = state
        .diagnostics()
        .iter()
        .map(|diagnostic| match diagnostic.kind {
            DiagnosticKind::Unsupported { mechanic } => mechanic,
            _ => panic!("{diagnostic:?}"),
        })
        .collect();
    Ran {
        state,
        skill,
        mechanics,
    }
}

fn number(value: f64) -> ModValue {
    ModValue::Number(value)
}

#[test]
fn a_curse_scales_its_effect_and_ticks_its_delay_after_activation() {
    let ran = run(Case {
        types: &["AppliesCurse"],
        data: &[("curseDelay", number(0.5))],
        mods: vec![
            modifier("CurseEffect", "INC", "20"),
            modifier("CurseActivation", "INC", "25"),
            modifier("CurseDelay", "MORE", "-20"),
            modifier("CurseDelayBase", "BASE", "0.1"),
        ],
        ..Case::default()
    });
    assert_eq!(ran.get(OutStat::CurseEffectMod), Some(1.2));
    assert_eq!(ran.get(OutStat::CurseDelayBase), Some(0.6));
    assert_eq!(ran.get(OutStat::CurseDelay), Some(ticked(0.6 / 1.25 * 0.8)));
    assert_eq!(ran.get(OutStat::CurseDelay), Some(12.0 / tick()));
}

#[test]
fn an_aura_multiplies_its_effect_on_self_by_magnitude() {
    let mods = || {
        vec![
            modifier("AuraEffect", "INC", "30"),
            modifier("SkillAuraEffectOnSelf", "INC", "10"),
            modifier("Magnitude", "INC", "50"),
        ]
    };
    let ran = run(Case {
        types: &["Aura"],
        mods: mods(),
        ..Case::default()
    });
    assert_eq!(ran.get(OutStat::AuraEffectMod), Some(1.4 * 1.5));
    let not_self = run(Case {
        types: &["Aura"],
        data: &[("auraCannotAffectSelf", ModValue::Bool(true))],
        mods: mods(),
        ..Case::default()
    });
    assert_eq!(not_self.get(OutStat::AuraEffectMod), Some(1.3 * 1.5));
}

#[test]
fn spirit_reservation_floors_the_multiplier_to_four_places_over_efficiency() {
    let ran = run(Case {
        types: &["HasReservation"],
        mods: vec![
            modifier("ReservationMultiplier", "INC", "33.333"),
            modifier("SpiritReserved", "INC", "-10"),
            modifier("ReservationEfficiency", "INC", "25"),
        ],
        ..Case::default()
    });
    assert_eq!(
        ran.get(OutStat::SpiritReservedMod),
        Some(0.9 * 1.3333 / 1.25)
    );
    let free = run(Case {
        types: &["HasReservation"],
        mods: vec![modifier("SpiritReserved", "MORE", "-100")],
        ..Case::default()
    });
    assert_eq!(free.get(OutStat::SpiritReservedMod), Some(0.0));
}

#[test]
fn marks_links_perfect_timing_and_ice_crystals_scale_their_bases() {
    let ran = run(Case {
        types: &["Mark", "Link", "PerfectTiming", "IceCrystal"],
        mods: vec![
            modifier("MarkEffect", "INC", "15"),
            modifier("LinkEffect", "INC", "10"),
            modifier("BuffEffect", "INC", "20"),
            modifier("PerfectTimingBase", "BASE", "0.4"),
            modifier("PerfectTiming", "INC", "50"),
            modifier("IceCrystalLifeBase", "BASE", "100"),
            modifier("IceCrystalLife", "INC", "20"),
        ],
        ..Case::default()
    });
    assert_eq!(ran.get(OutStat::MarkEffectMod), Some(1.15));
    assert_eq!(ran.get(OutStat::LinkEffectMod), Some(1.3));
    assert_eq!(ran.get(OutStat::PerfectTiming), Some(0.4 * 1.5));
    assert_eq!(ran.get(OutStat::IceCrystalLife), Some(120.0));
}

#[test]
fn detonation_time_multiplies_base_by_increased_then_more() {
    let ran = run(Case {
        types: &["DetonatesAfterTime"],
        mods: vec![
            modifier("DetonationTime", "BASE", "1.5"),
            modifier("DetonationTime", "INC", "-20"),
            modifier("DetonationTime", "MORE", "10"),
        ],
        ..Case::default()
    });
    assert_eq!(ran.get(OutStat::DetonationTime), Some(1.5 * 0.8 * 1.1));
}

#[test]
fn forking_caps_at_one_or_two_and_counts_what_remains() {
    let fork = |twice: bool| {
        let mut mods = vec![
            modifier("ForkOnce", "FLAG", "true"),
            modifier("ForkCountMax", "BASE", "3"),
            modifier("ForkedCount", "BASE", "0.5"),
        ];
        if twice {
            mods.push(modifier("ForkTwice", "FLAG", "true"));
        }
        run(Case {
            flags: &["projectile"],
            mods,
            ..Case::default()
        })
    };
    let once = fork(false);
    assert_eq!(once.get(OutStat::ForkCountMax), Some(1.0));
    assert_eq!(once.get(OutStat::ForkedCount), Some(0.5));
    assert_eq!(once.get(OutStat::ForkRemaining), Some(0.5));
    assert!(once.calc().flags.contains("forking"));
    let twice = fork(true);
    assert_eq!(twice.get(OutStat::ForkCountMax), Some(2.0));
    assert_eq!(twice.get(OutStat::ForkRemaining), Some(1.5));
}

#[test]
fn projectiles_that_add_bounces_count_them_with_the_projectile_more() {
    let ran = run(Case {
        flags: &["projectile"],
        mods: vec![
            modifier("AdditionalProjectilesAddBouncesInstead", "FLAG", "true"),
            modifier("ProjectileCount", "BASE", "3"),
            modifier("ProjectileCount", "MORE", "50"),
            modifier("BounceCount", "BASE", "2"),
        ],
        ..Case::default()
    });
    assert_eq!(ran.get(OutStat::ProjectileCount), Some(4.5));
    assert_eq!(ran.get(OutStat::BounceCount), Some((3.0 + 2.0 - 1.0) * 1.5));
}

#[test]
fn secondary_tertiary_aura_and_reserve_durations_use_their_own_bases_and_mods() {
    let ran = run(Case {
        data: &[
            ("durationSecondary", number(2.0)),
            ("debuffSecondary", ModValue::Bool(true)),
            ("durationTertiary", number(3.0)),
            ("auraDuration", number(4.0)),
            ("reserveDuration", number(5.0)),
        ],
        mods: vec![
            modifier("Duration", "INC", "50"),
            modifier("SecondaryDuration", "INC", "50"),
            modifier("TertiaryDuration", "BASE", "1"),
        ],
        enemy: vec![modifier("BuffExpireFaster", "INC", "100")],
        ..Case::default()
    });
    assert_eq!(ran.get(OutStat::DurationMod), Some(1.5));
    assert_eq!(ran.get(OutStat::Duration), None);
    assert_eq!(
        ran.get(OutStat::DurationSecondary),
        Some(ticked(2.0 * 2.0 * 0.5))
    );
    assert_eq!(
        ran.get(OutStat::DurationTertiary),
        Some(ticked((3.0 + 1.0) * 1.5))
    );
    assert_eq!(ran.get(OutStat::AuraDuration), Some(ticked(4.0 * 1.5)));
    assert_eq!(ran.get(OutStat::ReserveDuration), Some(ticked(5.0 * 1.5)));
}

#[test]
fn soul_gain_prevention_lasts_at_least_one_tick() {
    let ran = run(Case {
        data: &[("soulPreventionDuration", number(2.0))],
        mods: vec![modifier("SoulGainPreventionDuration", "MORE", "-100")],
        ..Case::default()
    });
    assert_eq!(
        ran.get(OutStat::SoulGainPreventionDuration),
        Some(1.0 / tick())
    );
    let scaled = run(Case {
        data: &[
            ("soulPreventionDuration", number(2.0)),
            (
                "skillEffectAppliesToSoulGainPrevention",
                ModValue::Bool(true),
            ),
        ],
        mods: vec![modifier("Duration", "INC", "50")],
        ..Case::default()
    });
    assert_eq!(
        scaled.get(OutStat::SoulGainPreventionDuration),
        Some(ticked(3.0))
    );
}

#[test]
fn duration_uptime_is_its_share_of_the_cooldown_or_of_both_without_recovery() {
    let data = [("duration", number(4.0)), ("cooldown", number(10.0))];
    let case = |mods: Vec<Modifier>| Case {
        data: &data,
        mods,
        ..Case::default()
    };
    let ran = run(case(vec![]));
    let (duration, cooldown) = (ticked(4.0), ticked(10.0));
    assert_eq!(ran.get(OutStat::Duration), Some(duration));
    assert_eq!(ran.get(OutStat::Cooldown), Some(cooldown));
    assert_eq!(
        ran.get(OutStat::DurationUptime),
        Some(duration / cooldown * 100.0)
    );
    let waiting = run(case(vec![modifier(
        "NoCooldownRecoveryInDuration",
        "FLAG",
        "true",
    )]));
    let uptime = duration / (cooldown + duration) * 100.0;
    assert_eq!(waiting.get(OutStat::DurationUptime), Some(uptime));
}

#[test]
fn a_trap_without_a_cooldown_stops_showing_its_average() {
    let ran = run(Case {
        flags: &["trap"],
        data: &[("showAverage", number(1.0))],
        stats: vec![(OutStat::ActionSpeedMod, 1.0)],
        mods: vec![modifier("TrapThrowingTime", "BASE", "0.6")],
        ..Case::default()
    });
    let calc = ran.calc();
    assert!(calc.flags.contains("notAverage"));
    assert!(!calc.flags.contains("showAverage"));
    assert_eq!(calc.data.get("showAverage"), Some(&ModValue::Bool(false)));
    assert_eq!(ran.mechanics, Vec::<&str>::new());
    let cooled = run(Case {
        flags: &["trap"],
        data: &[("showAverage", number(1.0)), ("trapCooldown", number(4.0))],
        stats: vec![(OutStat::ActionSpeedMod, 1.0)],
        mods: vec![modifier("TrapThrowingTime", "BASE", "0.6")],
        ..Case::default()
    });
    assert!(cooled.calc().flags.contains("showAverage"));
    assert_eq!(cooled.calc().data.get("showAverage"), Some(&number(1.0)));
}

fn totem(mods: Vec<Modifier>, player: Vec<Modifier>) -> Case<'static> {
    Case {
        flags: &["totem"],
        data: &[("totemLevel", ModValue::Number(30.0))],
        mods,
        player,
        stats: vec![(OutStat::ActionSpeedMod, 0.8)],
        totem_id: Some(19),
        ..Case::default()
    }
}

#[test]
fn a_totem_places_at_its_speed_and_sums_its_limit_life_and_defences() {
    let ran = run(totem(
        vec![
            modifier("TotemPlacementTime", "BASE", "0.5"),
            modifier("TotemPlacementSpeed", "INC", "25"),
            modifier("ActiveTotemLimit", "BASE", "1"),
            modifier("ActiveBallistaLimit", "BASE", "2"),
            modifier("ActiveTotemLimit", "INC", "50"),
            modifier("TotemLife", "INC", "30"),
            modifier("TotemEnergyShield", "BASE", "40"),
            modifier("TotemBlockChance", "BASE", "15"),
            modifier("TotemArmour", "BASE", "300"),
        ],
        vec![],
    ));
    assert_eq!(ran.get(OutStat::TotemPlacementSpeed), Some(2.0));
    assert_eq!(ran.get(OutStat::TotemPlacementTime), Some(0.5));
    assert_eq!(ran.get(OutStat::ActiveTotemLimit), Some(4.5));
    assert_eq!(ran.get(OutStat::TotemsSummoned), Some(4.5));
    assert_eq!(ran.get(OutStat::TotemLifeMod), Some(1.3));
    assert_eq!(ran.get(OutStat::TotemLife), Some(1327.0));
    assert_eq!(ran.get(OutStat::TotemEnergyShield), Some(40.0));
    assert_eq!(ran.get(OutStat::TotemBlockChance), Some(15.0));
    assert_eq!(ran.get(OutStat::TotemArmour), Some(300.0));
    assert_eq!(ran.mechanics, Vec::<&str>::new());
}

#[test]
fn a_ballista_places_at_its_own_time_and_overrides_win_over_the_limit_sum() {
    let mut case = totem(
        vec![
            modifier("TotemPlacementTime", "BASE", "0.5"),
            modifier("BallistaPlacementTime", "BASE", "0.25"),
            modifier("ActiveTotemLimit", "BASE", "1"),
            modifier("ActiveBallistaLimit", "OVERRIDE", "7"),
        ],
        vec![modifier("TotemsSummoned", "OVERRIDE", "2")],
    );
    case.flags = &["totem", "ballista"];
    let ran = run(case);
    assert_eq!(ran.get(OutStat::TotemPlacementSpeed), Some(4.0 * 0.8));
    assert_eq!(ran.get(OutStat::ActiveTotemLimit), Some(7.0));
    assert_eq!(ran.get(OutStat::TotemsSummoned), Some(2.0));
}

#[test]
fn a_totem_without_a_totem_base_has_no_life() {
    let mut case = totem(vec![modifier("TotemPlacementTime", "BASE", "1")], vec![]);
    case.data = &[];
    let ran = run(case);
    assert_eq!(ran.get(OutStat::TotemLifeMod), Some(1.0));
    assert_eq!(ran.get(OutStat::TotemLife), None);
}

#[test]
fn skill_data_mods_set_their_key_or_keep_the_larger_with_max() {
    let entry = |key: &str, value: f64, merge: &str| {
        let value = format!(r#"{{"key":"{key}","value":{value}{merge}}}"#);
        modifier("SkillData", "LIST", &value)
    };
    let ran = run(Case {
        data: &[("radiusExtra", number(4.0)), ("storedUses", number(3.0))],
        mods: vec![
            entry("radiusExtra", 2.0, r#","merge":"MAX""#),
            entry("hitTimeOverride", 0.5, r#","merge":"MAX""#),
            entry("storedUses", 1.0, ""),
        ],
        ..Case::default()
    });
    let data = &ran.calc().data;
    assert_eq!(data.number("radiusExtra"), Some(4.0));
    assert_eq!(data.number("hitTimeOverride"), Some(0.5));
    assert_eq!(data.number("storedUses"), Some(1.0));
    assert_eq!(ran.get(OutStat::StoredUses), Some(1.0));
}

#[test]
fn a_mod_reading_a_flask_output_is_reported() {
    let read = r##"{"#1":{"stat":"LifeFlaskRecovery","type":"PerStat"},"flags":0,"keywordFlags":0,"name":"Damage","source":"Test","type":"INC","value":1}"##;
    let reads = Modifier::try_from(&canon::decode(read.as_bytes()).unwrap()).unwrap();
    let ran = run(Case {
        mods: vec![reads],
        ..Case::default()
    });
    assert_eq!(ran.mechanics, ["offence.skill_mod_conversion"]);
    assert!(run(Case::default()).mechanics.is_empty());
}

#[test]
fn integrated_efficiency_adds_each_flag_value_per_support_of_its_colour() {
    let (red, green, blue) = (Some(Colour::Red), Some(Colour::Green), Some(Colour::Blue));
    let ran = run(Case {
        player: vec![
            modifier("SkillDamageIncreasedPerRedSupport", "FLAG", "15"),
            modifier("SkillSpeedIncreasedPerGreenSupport", "FLAG", "4"),
            modifier("SkillCritChanceIncreasedPerBlueSupport", "FLAG", "7"),
        ],
        supports: vec![red, blue, red, None, Some(Colour::White), green, red],
        ..Case::default()
    });
    let added: Vec<(String, f64)> = (ran.state.skill_mods(&ran.skill).unwrap().iter())
        .map(|m| match (&m.value, &m.source) {
            (ModValue::Number(value), Some(source)) if source.as_str() == "Test" => {
                (m.name.to_pob(), *value)
            }
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(
        added,
        [
            ("Damage", 45.0),
            ("Speed", 4.0),
            ("WarcrySpeed", 4.0),
            ("TotemPlacementSpeed", 4.0),
            ("CritChance", 7.0),
        ]
        .map(|(name, value)| (name.to_owned(), value))
    );
    assert!(ran.mechanics.is_empty());
}

#[test]
fn integrated_efficiency_without_supports_of_its_colour_adds_zero() {
    let ran = run(Case {
        player: vec![modifier("SkillDamageIncreasedPerRedSupport", "FLAG", "15")],
        supports: vec![Some(Colour::Blue)],
        ..Case::default()
    });
    let mods = ran.state.skill_mods(&ran.skill).unwrap();
    let added: Vec<_> = mods.iter().map(|m| (m.name.to_pob(), &m.value)).collect();
    assert_eq!(added, [("Damage".to_owned(), &number(0.0))]);
}

#[test]
fn integrated_efficiency_flag_only_on_the_skill_is_reported() {
    let ran = run(Case {
        mods: vec![modifier("SkillDamageIncreasedPerRedSupport", "FLAG", "15")],
        supports: vec![Some(Colour::Red)],
        ..Case::default()
    });
    assert_eq!(ran.mechanics, ["offence.skill_mod_conversion"]);
    assert_eq!(ran.state.skill_mods(&ran.skill).unwrap().len(), 1);
}

fn placed(flags: &'static [&'static str], mods: Vec<Modifier>) -> Case<'static> {
    Case {
        flags,
        mods,
        stats: vec![(OutStat::ActionSpeedMod, 0.8)],
        ..Case::default()
    }
}

#[test]
fn a_trap_throws_at_its_speed_over_its_time_modifier_and_counts_its_traps() {
    let ran = run(placed(
        &["trap"],
        vec![
            modifier("TrapThrowingTime", "BASE", "0.6"),
            modifier("SkillTrapThrowingTime", "INC", "-50"),
            modifier("TrapThrowingSpeed", "INC", "20"),
            modifier("TrapThrowCount", "BASE", "2"),
            modifier("TrapThrowCount", "INC", "50"),
            modifier("TrapTriggerAreaOfEffect", "INC", "44"),
            modifier("CooldownRecovery", "BASE", "2"),
        ],
    ));
    let speed = 1.0 / 0.6 * (1.0 / 0.5) * 1.2 * 0.8;
    assert_eq!(ran.get(OutStat::TrapThrowingSpeed), Some(speed));
    assert_eq!(ran.get(OutStat::TrapThrowCount), Some(3.0));
    assert_eq!(ran.get(OutStat::TrapThrowingTime), Some(1.0 / speed));
    assert_eq!(
        ran.calc().data.number("timeOverride"),
        Some(1.0 / speed / 3.0)
    );
    assert_eq!(ran.get(OutStat::TrapCooldown), Some(ticked(2.0)));
    assert_eq!(ran.get(OutStat::Cooldown), None);
    let trigger = (misc("TrapTriggerRadiusBase") * 120.0 / 100.0).floor();
    assert_eq!(ran.get(OutStat::TrapTriggerRadius), Some(trigger));
    assert_eq!(
        ran.get(OutStat::TrapTriggerRadiusMetre),
        Some(trigger / 10.0)
    );
}

#[test]
fn a_trap_with_a_cooldown_throws_one_trap_unless_overridden_and_caps_at_the_tick() {
    let mut case = placed(
        &["trap"],
        vec![
            modifier("TrapThrowingTime", "BASE", "0.001"),
            modifier("TrapThrowCount", "BASE", "3"),
            modifier("CooldownRecovery", "INC", "30"),
        ],
    );
    case.data = &[("trapCooldown", ModValue::Number(4.0))];
    let ran = run(case);
    assert_eq!(ran.get(OutStat::TrapThrowCount), Some(1.0));
    assert_eq!(ran.get(OutStat::TrapThrowingSpeed), Some(tick()));
    assert_eq!(ran.get(OutStat::TrapCooldown), Some(ticked(4.0 / 1.3)));
    let mut case = placed(&["trap"], vec![modifier("TrapThrowingTime", "BASE", "1")]);
    case.player = vec![modifier("TrapThrowCount", "OVERRIDE", "5")];
    let ran = run(case);
    assert_eq!(ran.get(OutStat::TrapThrowCount), Some(5.0));
    assert_eq!(ran.get(OutStat::TrapCooldown), None);
}

#[test]
fn a_mine_slows_per_additional_mine_and_a_mine_throwing_traps_splits_its_time() {
    let mut case = placed(
        &["mine", "trap"],
        vec![
            modifier("MineLayingTime", "BASE", "0.3"),
            modifier("MineThrowCount", "BASE", "3"),
            modifier("TrapThrowingTime", "BASE", "0.6"),
            modifier("TrapThrowCount", "BASE", "2"),
            modifier("MineDetonationAreaOfEffect", "INC", "21"),
        ],
    );
    case.types = &["Aura"];
    let ran = run(case);
    let speed = 1.0 / 0.3 * 0.8 / 1.2;
    assert_eq!(ran.get(OutStat::MineThrowCount), Some(3.0));
    assert_eq!(ran.get(OutStat::MineLayingSpeed), Some(speed));
    assert_eq!(ran.get(OutStat::MineLayingTime), Some(1.0 / speed));
    let per_use = 1.0 / speed / 3.0 / 2.0;
    assert_eq!(ran.calc().data.number("timeOverride"), Some(per_use));
    let detonation = (misc("MineDetonationRadiusBase") * 110.0 / 100.0).floor();
    assert_eq!(ran.get(OutStat::MineDetonationRadius), Some(detonation));
    assert_eq!(
        ran.get(OutStat::MineDetonationRadiusMetre),
        Some(detonation / 10.0)
    );
    let aura = misc("MineAuraRadiusBase");
    assert_eq!(ran.get(OutStat::MineAuraRadius), Some(aura));
    assert_eq!(ran.get(OutStat::MineAuraRadiusMetre), Some(aura / 10.0));
}

#[test]
fn a_warcry_scales_its_effect_by_its_uptime_unless_max_hit_is_configured() {
    let data = [("duration", number(4.0)), ("cooldown", number(8.0))];
    let warcry = |player: Vec<Modifier>| Case {
        types: &["Warcry"],
        data: &data,
        mods: vec![
            modifier("WarcryEffect", "INC", "20"),
            modifier("Duration", "INC", "10"),
        ],
        player,
        ..Case::default()
    };
    let ran = run(warcry(vec![]));
    let uptime = 4.0 * 1.1 / ticked(8.0);
    assert_eq!(ran.get(OutStat::WarcryEffectMod), Some(1.2 * uptime));
    assert_eq!(ran.mechanics, Vec::<&str>::new());
    let max_hit = run(warcry(vec![modifier(
        "Condition:WarcryMaxHit",
        "FLAG",
        "true",
    )]));
    assert_eq!(max_hit.get(OutStat::WarcryEffectMod), Some(1.2));
}
