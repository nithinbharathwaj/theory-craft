//! `offence.skill_data` on hand-built skills, for the branches no L4 fixture runs: each expected
//! value is worked out from the PoB lines it follows (CalcOffence.lua @ 60e8e7c4b).

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use std::fs;
use std::num::NonZeroU32;
use std::path::Path;
use std::sync::LazyLock;

use tc_core::budget::RequestBudget;
use tc_core::canon::{self, CanonKey, CanonValue};
use tc_core::model::{
    ActorLink, KeywordFlags, ModFlags, ModKind, ModName, ModValue, Modifier, SkillTypeId,
};
use tc_crosscheck::data::load_dir;
use tc_data::GameData;
use tc_engine::offence::skill_data::SkillStats;
use tc_engine::{
    ActorRef, CfgSel, DiagnosticKind, InvocationId, OutStat, PassKind, SkillCalc, SkillData,
    SkillFlags, SkillId, SkillRef, Stage, StageCtx, State,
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

fn tick() -> f64 {
    let CanonValue::Object(tables) = DATA.constants() else {
        panic!("constants")
    };
    let CanonValue::Object(misc) = &tables[&CanonKey::Str("misc".into())] else {
        panic!("misc")
    };
    let CanonValue::Number(rate) = misc[&CanonKey::Str("ServerTickRate".into())] else {
        panic!("rate")
    };
    rate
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
    mod_flags: Option<ModFlags>,
    mods: Vec<Modifier>,
    enemy: Vec<Modifier>,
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

    /// The skill mod list's `kind` total of `name`, for a cfg with `keywords`: a sum, or for
    /// `MORE` the product.
    fn total(&mut self, kind: ModKind, name: &str, keywords: KeywordFlags) -> f64 {
        self.total_for(kind, name, ModFlags::empty(), keywords)
    }

    /// [`total`](Self::total) for a cfg with `flags` as well.
    fn total_for(
        &mut self,
        kind: ModKind,
        name: &str,
        flags: ModFlags,
        keywords: KeywordFlags,
    ) -> f64 {
        let mut budget = RequestBudget::default();
        let stage = SkillStats::new(&DATA);
        let invocation = invocation(&stage, &self.skill);
        let mut ctx = StageCtx::new(&mut self.state, &mut budget, &stage, &invocation);
        let mut cfg = QueryCfg::default();
        cfg.flags = flags;
        cfg.keyword_flags = Some(keywords);
        let names = [ModName::from_pob(name)];
        let skill = self.skill.clone();
        ctx.query_skill(
            &skill,
            CfgSel::Given(&cfg),
            |world, store, cfg, budget| match kind {
                ModKind::More => world.more(store, cfg, &names, budget),
                kind => world.sum(store, kind, cfg, &names, budget),
            },
        )
        .unwrap()
    }
}

fn invocation(stage: &SkillStats<'_>, skill: &SkillRef) -> InvocationId {
    InvocationId {
        stage: stage.id(),
        actor: PLAYER,
        skill: Some(skill.clone()),
        hand: None,
        pass: PassKind::Main,
        occurrence: NonZeroU32::MIN,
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
    cfg.flags = case.mod_flags.unwrap_or(ModFlags::empty());
    let data: std::collections::BTreeMap<Box<str>, ModValue> = (case.data.iter())
        .map(|(key, value)| ((*key).into(), value.clone()))
        .collect();
    let flags = SkillFlags::from_iter(case.flags.iter().copied());
    let calc = SkillCalc::new(flags, SkillData::try_from(data).unwrap(), cfg, [None, None]);
    let stage = SkillStats::new(&DATA);
    let invocation = invocation(&stage, &skill);
    let mut ctx = StageCtx::new(&mut state, &mut budget, &stage, &invocation);
    ctx.set_skill_calc(&skill, calc).unwrap();
    for modifier in case.mods {
        ctx.add_skill_mod(&skill, modifier).unwrap();
    }
    for modifier in case.enemy {
        ctx.add_mod(ActorRef::Enemy, modifier).unwrap();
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
        ..Case::default()
    });
    let calc = ran.calc();
    assert!(calc.flags.contains("notAverage"));
    assert!(!calc.flags.contains("showAverage"));
    assert_eq!(calc.data.get("showAverage"), Some(&ModValue::Bool(false)));
    assert_eq!(ran.mechanics, ["offence.skill_type_stats"]);
    let cooled = run(Case {
        flags: &["trap"],
        data: &[("showAverage", number(1.0)), ("trapCooldown", number(4.0))],
        ..Case::default()
    });
    assert!(cooled.calc().flags.contains("showAverage"));
    assert_eq!(cooled.calc().data.get("showAverage"), Some(&number(1.0)));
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
fn stored_uses_add_cooldown_uses_but_not_the_skill_limit() {
    let ran = run(Case {
        data: &[("storedUses", number(1.0))],
        mods: vec![
            modifier("AdditionalCooldownUses", "BASE", "2"),
            modifier("SkillLimit", "BASE", "4"),
        ],
        ..Case::default()
    });
    assert_eq!(ran.get(OutStat::StoredUses), Some(3.0));
}

#[test]
fn a_cooldown_stays_ticked_with_a_skill_limit_and_unticked_with_another_use() {
    let cooldown = |extra: &str| {
        run(Case {
            data: &[("cooldown", number(1.0)), ("storedUses", number(1.0))],
            mods: vec![modifier(extra, "BASE", "1")],
            ..Case::default()
        })
        .get(OutStat::Cooldown)
    };
    assert_eq!(cooldown("SkillLimit"), Some(ticked(1.0)));
    assert_eq!(cooldown("AdditionalCooldownUses"), Some(1.0));
}

#[test]
fn durations_do_not_scale_with_damaging_ailment_duration() {
    let ran = run(Case {
        data: &[
            ("duration", number(2.0)),
            ("durationSecondary", number(3.0)),
            ("auraDuration", number(4.0)),
            ("soulPreventionDuration", number(5.0)),
        ],
        mods: vec![modifier("DamagingAilmentDuration", "INC", "50")],
        ..Case::default()
    });
    assert_eq!(ran.get(OutStat::DurationMod), Some(1.0));
    assert_eq!(ran.get(OutStat::Duration), Some(ticked(2.0)));
    assert_eq!(ran.get(OutStat::DurationSecondary), Some(ticked(3.0)));
    assert_eq!(ran.get(OutStat::AuraDuration), Some(ticked(4.0)));
    assert_eq!(
        ran.get(OutStat::SoulGainPreventionDuration),
        Some(ticked(5.0))
    );
}

#[test]
fn barrage_repeats_add_their_damage_beyond_the_original_hit() {
    let mut ran = run(Case {
        types: &["Barrageable"],
        mods: vec![
            modifier("SequentialProjectiles", "FLAG", "true"),
            modifier("BarrageRepeats", "BASE", "2"),
            modifier("BarrageRepeatDamage", "MORE", "-50"),
        ],
        ..Case::default()
    });
    let dps = ran.total(ModKind::More, "DPS", KeywordFlags::empty());
    assert_eq!(dps, 1.0 + 2.0 * 0.5 * 100.0 / 100.0);
}

#[test]
fn a_fixed_projectile_count_keeps_its_extra_base_projectiles() {
    let count = |data: &[(&str, ModValue)]| {
        let ran = run(Case {
            flags: &["projectile"],
            data,
            mods: vec![
                modifier("NoAdditionalProjectiles", "FLAG", "true"),
                modifier("ProjectileCount", "BASE", "4"),
            ],
            ..Case::default()
        });
        ran.get(OutStat::ProjectileCount)
    };
    let extra = ("extraBaseProjectiles", number(2.0));
    let fixed = ("fixedProjectileCount", ModValue::Bool(true));
    assert_eq!(count(&[fixed.clone(), extra.clone()]), Some(3.0));
    assert_eq!(count(&[extra]), Some(1.0));
    assert_eq!(count(&[fixed]), Some(1.0));
}

#[test]
fn light_radius_increases_apply_to_area_at_a_percentage_and_to_ignite_magnitude() {
    let mut ran = run(Case {
        mods: vec![
            modifier("LightRadius", "INC", "25"),
            modifier("LightRadiusAppliesToAreaOfEffect", "BASE", "38"),
            modifier("LightRadiusAppliesToIgniteMagnitude", "FLAG", "true"),
        ],
        ..Case::default()
    });
    assert!(ran.mechanics.is_empty(), "{:?}", ran.mechanics);
    let none = KeywordFlags::empty();
    assert_eq!(ran.total(ModKind::Inc, "AreaOfEffect", none), 9.0);
    assert_eq!(ran.total(ModKind::Inc, "AilmentMagnitude", none), 0.0);
    let ignite = ran.total(ModKind::Inc, "AilmentMagnitude", KeywordFlags::IGNITE);
    assert_eq!(ignite, 25.0);
    let mut unconverted = run(Case {
        mods: vec![modifier("LightRadius", "INC", "25")],
        ..Case::default()
    });
    assert_eq!(unconverted.total(ModKind::Inc, "AreaOfEffect", none), 0.0);
    let ignite = unconverted.total(ModKind::Inc, "AilmentMagnitude", KeywordFlags::IGNITE);
    assert_eq!(ignite, 0.0);
}

#[test]
fn light_radius_applied_to_ignite_alone_adds_ignite_magnitude_and_no_area() {
    let mut ran = run(Case {
        mods: vec![
            modifier("LightRadius", "INC", "25"),
            modifier("LightRadiusAppliesToIgniteMagnitude", "FLAG", "true"),
        ],
        ..Case::default()
    });
    assert!(ran.mechanics.is_empty(), "{:?}", ran.mechanics);
    let ignite = ran.total(ModKind::Inc, "AilmentMagnitude", KeywordFlags::IGNITE);
    assert_eq!(ignite, 25.0);
    let area = ran.total(ModKind::Inc, "AreaOfEffect", KeywordFlags::IGNITE);
    assert_eq!(area, 0.0);
}

#[test]
fn light_radius_applied_to_area_alone_adds_floored_area_and_no_ignite() {
    let mut ran = run(Case {
        mods: vec![
            modifier("LightRadius", "INC", "25"),
            modifier("LightRadiusAppliesToAreaOfEffect", "BASE", "38"),
        ],
        ..Case::default()
    });
    assert!(ran.mechanics.is_empty(), "{:?}", ran.mechanics);
    let area = ran.total(ModKind::Inc, "AreaOfEffect", KeywordFlags::IGNITE);
    assert_eq!(area, 9.0);
    let ignite = ran.total(ModKind::Inc, "AilmentMagnitude", KeywordFlags::IGNITE);
    assert_eq!(ignite, 0.0);
}

#[test]
fn light_radius_conversions_keep_the_increase_tags_and_flags() {
    let spell = ModFlags::SPELL;
    let mut ran = run(Case {
        mod_flags: Some(spell),
        mods: vec![
            Modifier::try_from(
                &canon::decode(
                    br##"{"#1":{"type":"Multiplier","var":"Probe"},"flags":2,"keywordFlags":0,"name":"LightRadius","source":"Test","type":"INC","value":25}"##,
                )
                .unwrap(),
            )
            .unwrap(),
            modifier("Multiplier:Probe", "BASE", "2"),
            modifier("LightRadiusAppliesToAreaOfEffect", "BASE", "38"),
            modifier("LightRadiusAppliesToIgniteMagnitude", "FLAG", "true"),
        ],
        ..Case::default()
    });
    assert!(ran.mechanics.is_empty(), "{:?}", ran.mechanics);
    let ignite = KeywordFlags::IGNITE;
    let area = ran.total_for(ModKind::Inc, "AreaOfEffect", spell, ignite);
    assert_eq!(area, (25.0_f64 * 38.0 / 100.0).floor() * 2.0);
    let magnitude = ran.total_for(ModKind::Inc, "AilmentMagnitude", spell, ignite);
    assert_eq!(magnitude, 50.0);
    let none = ModFlags::empty();
    assert_eq!(
        ran.total_for(ModKind::Inc, "AreaOfEffect", none, ignite),
        0.0
    );
    let magnitude = ran.total_for(ModKind::Inc, "AilmentMagnitude", none, ignite);
    assert_eq!(magnitude, 0.0);
}

fn limited(mods: Vec<Modifier>) -> Ran {
    run(Case {
        types: &["DetonatesAfterTime"],
        data: &[("hitRateLimitedByDetonation", ModValue::Bool(true))],
        mods,
        ..Case::default()
    })
}

#[test]
fn a_detonation_limit_floors_its_base_plus_the_skill_limit() {
    let ran = limited(vec![
        modifier("ActiveEarthquakeLimit", "BASE", "2.5"),
        modifier("SkillLimit", "BASE", "1.75"),
    ]);
    assert_eq!(ran.get(OutStat::ActiveEarthquakeLimit), Some(4.0));
    assert!(ran.mechanics.is_empty(), "{:?}", ran.mechanics);
}

#[test]
fn a_detonation_limit_without_mods_is_zero() {
    let ran = limited(Vec::new());
    assert_eq!(ran.get(OutStat::ActiveEarthquakeLimit), Some(0.0));
    assert!(ran.mechanics.is_empty(), "{:?}", ran.mechanics);
}

#[test]
fn only_a_detonating_skill_limited_by_detonation_has_a_limit() {
    let limit = || vec![modifier("ActiveEarthquakeLimit", "BASE", "3")];
    let unlimited = run(Case {
        types: &["DetonatesAfterTime"],
        mods: limit(),
        ..Case::default()
    });
    assert_eq!(unlimited.get(OutStat::ActiveEarthquakeLimit), None);
    let not_detonating = run(Case {
        data: &[("hitRateLimitedByDetonation", ModValue::Bool(true))],
        mods: limit(),
        ..Case::default()
    });
    assert_eq!(not_detonating.get(OutStat::ActiveEarthquakeLimit), None);
    assert!(unlimited.mechanics.is_empty() && not_detonating.mechanics.is_empty());
}

fn blood(mut mods: Vec<Modifier>) -> Ran {
    mods.extend([
        modifier("CorruptedBlood", "BASE", "2"),
        modifier("CorruptedBlood", "INC", "50"),
        modifier("CorruptedBlood", "MORE", "10"),
    ]);
    run(Case {
        mods,
        ..Case::default()
    })
}

#[test]
fn corrupted_blood_multiplies_base_by_increased_then_more() {
    let ran = blood(vec![modifier("MonsterPower", "BASE", "5")]);
    assert_eq!(ran.get(OutStat::CorruptedBlood), Some(2.0 * 1.5 * 1.1));
    assert!(ran.mechanics.is_empty(), "{:?}", ran.mechanics);
}

#[test]
fn corrupted_blood_scales_by_monster_power_when_flagged() {
    let multiply = || modifier("CorruptedBloodMultiplyByMonsterPower", "FLAG", "true");
    let summed = blood(vec![
        multiply(),
        modifier("MonsterPower", "BASE", "3"),
        modifier("MonsterPower", "BASE", "2"),
    ]);
    assert_eq!(
        summed.get(OutStat::CorruptedBlood),
        Some(2.0 * 1.5 * 1.1 * 5.0)
    );
    let overridden = blood(vec![
        multiply(),
        modifier("MonsterPower", "BASE", "3"),
        modifier("MonsterPower", "OVERRIDE", "8"),
    ]);
    assert_eq!(
        overridden.get(OutStat::CorruptedBlood),
        Some(2.0 * 1.5 * 1.1 * 8.0)
    );
    assert!(summed.mechanics.is_empty() && overridden.mechanics.is_empty());
}

#[test]
fn corrupted_blood_needs_a_positive_base() {
    let ran = run(Case {
        mods: vec![
            modifier("CorruptedBlood", "BASE", "-1"),
            modifier("CorruptedBlood", "INC", "50"),
        ],
        ..Case::default()
    });
    assert_eq!(ran.get(OutStat::CorruptedBlood), None);
    assert!(ran.mechanics.is_empty(), "{:?}", ran.mechanics);
}

#[test]
fn a_monster_power_override_that_is_not_a_number_is_reported() {
    let ran = blood(vec![
        modifier("CorruptedBloodMultiplyByMonsterPower", "FLAG", "true"),
        modifier("MonsterPower", "OVERRIDE", "true"),
    ]);
    assert_eq!(ran.get(OutStat::CorruptedBlood), None);
    assert_eq!(ran.mechanics, ["offence.skill_type_stats"]);
}
