//! The minion of an active skill: its list, type, level and weapon, the damage multiplier of its
//! data, and the gem's saved choices (design note 0028 §3).

// Behaviour reference: src/Modules/CalcActiveSkill.lua calcs.buildActiveSkillModList § damage
// fixup (lines 727-736), skill data (lines 932-938), create minion (lines 940-1050) @ 868135ae.
// No minion record has `hostile` or `damageFixup` and no support has `addMinionList`: tc-data
// reads none of them, so a record with one fails to load. No gem instance has a `supportEffect`,
// so `minionLevelIsTriggeredSkillLevel` never sets the level.

use tc_core::calc::damage::DamageType;
use tc_core::calc::pob_math::{helpers, lua};
use tc_core::model::{
    ModFlags, ModKind, ModValue, NameMatch, OneOrList, SkillNameTag, TableKey, TagKind, VarId,
};
use tc_data::{GameData, Minion, Skill};
use tc_moddb::QueryCfg;

use super::Unsupported;
use super::gems::MinionChoice;
use super::mod_list::{SkillModList, store_list_values};
use crate::minion::SummoningSkill;
use crate::stages::setup::new_mod::NewMod;
use crate::stages::setup::tables::Tables;
use crate::{CalcError, HitRange, MinionSpec, WeaponSource};

/// What a skill's minion is created with besides the skill: the build's spectre and companion
/// lists, kept to the minions the data has, and the character and enemy levels.
#[derive(Clone, Copy, Debug)]
pub(super) struct Minions<'d> {
    pub(super) spectres: &'d [Box<str>],
    pub(super) beasts: &'d [Box<str>],
    pub(super) character_level: u32,
    pub(super) enemy_level: u32,
}

/// Where a skill's minion list comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Listed {
    /// The skill's own `minionList`.
    Skill,
    /// The build's spectres, for a `Spectre` skill.
    Spectre,
    /// The build's companions, for a `Companion` skill.
    Companion,
}

/// The skill being built, as its minion reads it.
pub(super) struct Summoner<'s> {
    pub(super) skill: &'s Skill,
    /// The level of the active effect, as `validateGemLevel` leaves it.
    pub(super) level: f64,
    pub(super) choice: Option<&'s MinionChoice>,
}

/// The minion the skill summons, if its minion list has one: the saved minion if the list holds
/// it, else the first. Notes the minion mechanics the engine does not model, and
/// `minion.level` for a level the minion tables cannot be read at, on which PoB fails.
pub(super) fn create(
    list: &mut SkillModList<'_, '_>,
    cfg: &QueryCfg,
    summoner: &Summoner<'_>,
    (data, minions): (&GameData, &Minions<'_>),
    unsupported: &mut Unsupported,
) -> Result<Option<MinionSpec>, CalcError> {
    let skill = summoner.skill;
    let Some((ids, listed)) = minion_list(skill, minions) else {
        return Ok(None);
    };
    let saved = summoner.choice.and_then(|choice| choice.minion.as_deref());
    list.ctx.charge_iter(ids.len())?;
    let chosen = ids.iter().find(|id| Some(&***id) == saved).or(ids.first());
    let Some(id) = chosen else {
        return Ok(None);
    };
    let skill_data = SkillData::read(list, cfg)?;
    note_unmodelled(skill, listed, &skill_data, unsupported);
    let tables = Tables::new(data);
    let Some(level) = level(&skill_data, minions, summoner.level, tables)? else {
        unsupported.add("minion.level");
        return Ok(None);
    };
    let minion = data.minion(id).ok_or(CalcError::MissingData {
        table: "minions",
        key: "minionList",
    })?;
    let mut spec = spec(minion, level, listed != Listed::Skill, tables)?;
    let corrupted = VarId::from_pob("GemCorrupted");
    (list.ctx).charge_iter(cfg.skill.types.len() + skill.minion_skill_types.len())?;
    spec.summoner = SummoningSkill {
        name: skill.name.clone(),
        cfg: cfg.skill.clone(),
        gem_corrupted: cfg
            .skill_conditions()
            .any(|(var, held)| held && *var == corrupted),
        skill_types: cfg.skill.types.iter().copied().collect(),
        minion_skill_types: skill.minion_skill_types.clone(),
    };
    if let Some(choice) = summoner.choice {
        spec.main_skill = choice.main_skill;
        list.ctx.charge_iter(choice.stat_sets.len())?;
        if let Some(stat_sets) = choice.stat_sets(&skill.id) {
            spec.stat_sets = stat_sets.clone();
        }
    }
    Ok(Some(spec))
}

/// The skill's minion list and where it comes from: the build's spectres or companions for a
/// skill with a list whose name starts `Spectre` or `Companion`, else the skill's own list.
fn minion_list<'a>(skill: &'a Skill, minions: &Minions<'a>) -> Option<(&'a [Box<str>], Listed)> {
    let own = skill.minion_list.as_deref()?;
    Some(if skill.name.starts_with("Spectre") {
        (minions.spectres, Listed::Spectre)
    } else if skill.name.starts_with("Companion") {
        (minions.beasts, Listed::Companion)
    } else {
        (own, Listed::Skill)
    })
}

/// Notes the minion mechanics the skill uses that the engine does not model: spectres and
/// companions, the minion's item set, and weapons it takes from the player.
fn note_unmodelled(
    skill: &Skill,
    listed: Listed,
    skill_data: &SkillData,
    unsupported: &mut Unsupported,
) {
    match listed {
        Listed::Spectre => unsupported.add("minion.spectre"),
        Listed::Companion => unsupported.add("minion.companion"),
        Listed::Skill => {}
    }
    if skill.minion_has_item_set {
        unsupported.add("minion.item_set");
    }
    if !skill.minion_uses.is_empty() || truthy(skill_data.bow_and_quiver.as_ref()) {
        unsupported.add("minion.player_weapon");
    }
}

/// The skill data keys the minion reads, each as the last `SkillData` mod of the skill's list
/// and its parents set it; nil when that mod has no value.
#[derive(Debug, Default)]
struct SkillData {
    enemy_level: Option<ModValue>,
    player_level: Option<ModValue>,
    level: Option<ModValue>,
    bow_and_quiver: Option<ModValue>,
}

impl SkillData {
    fn read(list: &mut SkillModList<'_, '_>, cfg: &QueryCfg) -> Result<Self, CalcError> {
        let values = store_list_values(list.ctx, list.store, cfg, "SkillData")?;
        list.ctx.charge_iter(values.len())?;
        let mut data = Self::default();
        for value in values {
            let ModValue::Table(table) = value else {
                continue;
            };
            let Some(ModValue::Str(key)) = table.get(&TableKey::Str("key".into())) else {
                continue;
            };
            let slot = match &**key {
                "minionLevelIsEnemyLevel" => &mut data.enemy_level,
                "minionLevelIsPlayerLevel" => &mut data.player_level,
                "minionLevel" => &mut data.level,
                "minionUseBowAndQuiver" => &mut data.bow_and_quiver,
                _ => continue,
            };
            *slot = table.get(&TableKey::Str("value".into())).cloned();
        }
        Ok(data)
    }
}

/// Whether Lua reads `value` as true: set and not `false`.
fn truthy(value: Option<&ModValue>) -> bool {
    !matches!(value, None | Some(ModValue::Bool(false)))
}

/// The minion's level, clamped to 1 to 100: the enemy level, else the character level capped by
/// `minionLevelIsPlayerLevel`, else `minionLevel`, else the minion level table at the effect's
/// level, else 1. `None` where PoB fails: a cap or level that is not a number, or a level the
/// monster tables have no entry for.
fn level(
    data: &SkillData,
    minions: &Minions<'_>,
    effect_level: f64,
    tables: Tables<'_>,
) -> Result<Option<u32>, CalcError> {
    let level = if truthy(data.enemy_level.as_ref()) {
        f64::from(minions.enemy_level)
    } else if truthy(data.player_level.as_ref()) {
        let Some(ModValue::Number(cap)) = data.player_level else {
            return Ok(None);
        };
        lua::min(f64::from(minions.character_level), cap)
    } else if truthy(data.level.as_ref()) {
        let Some(ModValue::Number(level)) = data.level else {
            return Ok(None);
        };
        level
    } else {
        let table = tables.optional_entry("minionLevelTable", effect_level)?;
        table.unwrap_or(1.0)
    };
    let level = lua::min(lua::max(level, 1.0), 100.0);
    if level.fract() != 0.0 {
        return Ok(None);
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "level is an integer from 1 to 100, clamped and checked above"
    )]
    Ok(Some(level as u32))
}

/// The minion `minion` at `level`: its weapon from the monster damage table, the hostile one for
/// a spectre or companion (`monster_damage`), and its data's damage multiplier.
fn spec(
    minion: &Minion,
    level: u32,
    monster_damage: bool,
    tables: Tables<'_>,
) -> Result<MinionSpec, CalcError> {
    let ally = tables.entry("monsterAllyDamageTable", level)?;
    let (table, hidden_damage_fixup) = if monster_damage {
        let monster = tables.entry("monsterDamageTable", level)?;
        let fixup = tables.constant("misc", "SpectreBeastDamageFixup")?;
        (
            monster,
            helpers::round_to(ally / monster * fixup, 2.0) - 1.0,
        )
    } else {
        (ally, 0.0)
    };
    let mut damage = lua::floor(table) * minion.damage;
    if !minion.base_damage_ignores_attack_speed {
        damage *= minion.attack_time;
    }
    let mut weapon = WeaponSource {
        weapon_type: Some(minion.main_hand.as_deref().unwrap_or("None").into()),
        attack_rate: Some(1.0 / minion.attack_time),
        crit_chance: Some(ModValue::Number(minion.crit_chance)),
        range: Some(minion.attack_range),
        ..WeaponSource::default()
    };
    weapon.damage[DamageType::Physical] = HitRange {
        min: Some(lua::floor(damage * (1.0 - minion.damage_spread))),
        max: Some(lua::floor(damage * (1.0 + minion.damage_spread))),
    };
    Ok(MinionSpec {
        id: minion.id.clone(),
        level,
        weapon,
        hidden_damage_fixup,
        skill_mods: damage_multiplier(minion).into_iter().collect(),
        main_skill: None,
        stat_sets: tc_build::MinionStatSets::default(),
        summoner: SummoningSkill::default(),
    })
}

/// The `AddedDamage` the minion's attacks take from its data's damage multiplier when that is
/// not 1, except for the skills a `Spectre` or `Companion` skill summons.
fn damage_multiplier(minion: &Minion) -> Option<tc_core::model::Modifier> {
    if minion.damage.total_cmp(&1.0).is_eq() {
        return None;
    }
    let names = ["Spectre", "Companion"].map(Into::into).to_vec();
    let tag = TagKind::SkillName(SkillNameTag {
        names: OneOrList::List(names),
        matching: NameMatch::Partial,
        summon: true,
        neg: true,
    });
    let value = (minion.damage - 1.0) * 100.0;
    let added = NewMod::new("AddedDamage", ModKind::More, value)
        .source(&format!("{} Damage Multiplier", minion.name))
        .flags(ModFlags::ATTACK)
        .tag(tag);
    Some(added.build())
}

#[cfg(test)]
mod tests {
    use tc_core::canon;
    use tc_core::model::Modifier;

    use super::*;
    use crate::test_data::DATA;

    const WHEEL: &str = "Metadata/Monsters/CorpseWheel/PlagueCorpseWheel";

    fn minions() -> Minions<'static> {
        static SPECTRES: [Box<str>; 0] = [];
        Minions {
            spectres: &SPECTRES,
            beasts: &SPECTRES,
            character_level: 50,
            enemy_level: 70,
        }
    }

    fn skill(id: &str) -> Skill {
        DATA.skill(id).unwrap().unwrap()
    }

    fn minion(id: &str) -> &'static Minion {
        DATA.minion(id).unwrap()
    }

    fn number(value: f64) -> Option<ModValue> {
        Some(ModValue::Number(value))
    }

    #[test]
    fn level_follows_the_skill_data_rules_in_order_and_is_clamped() {
        let data = |enemy, player, level| SkillData {
            enemy_level: enemy,
            player_level: player,
            level,
            bow_and_quiver: None,
        };
        let yes = || Some(ModValue::Bool(true));
        let text = Some(ModValue::Str("x".into()));
        let rows = [
            (
                "enemy level first",
                data(yes(), number(30.0), number(7.0)),
                5.0,
                Some(70),
            ),
            (
                "false enemy flag",
                data(Some(ModValue::Bool(false)), None, number(7.0)),
                5.0,
                Some(7),
            ),
            (
                "player level capped",
                data(None, number(30.0), number(7.0)),
                5.0,
                Some(30),
            ),
            (
                "player level under the cap",
                data(None, number(90.0), None),
                5.0,
                Some(50),
            ),
            ("minion level", data(None, None, number(7.0)), 5.0, Some(7)),
            (
                "level table at the effect level",
                data(None, None, None),
                5.0,
                Some(10),
            ),
            (
                "effect level beyond the table",
                data(None, None, None),
                41.0,
                Some(1),
            ),
            (
                "clamped to 100",
                data(None, None, number(150.0)),
                5.0,
                Some(100),
            ),
            ("clamped to 1", data(None, None, number(-3.0)), 5.0, Some(1)),
            (
                "a cap that is not a number",
                data(None, text, None),
                5.0,
                None,
            ),
            (
                "a fractional level",
                data(None, None, number(2.5)),
                5.0,
                None,
            ),
        ];
        for (name, data, effect_level, want) in rows {
            let got = level(&data, &minions(), effect_level, Tables::new(&DATA)).unwrap();
            assert_eq!(got, want, "{name}");
        }
    }

    #[test]
    fn spec_of_an_ally_minion_reads_the_ally_damage_table_without_attack_time() {
        let zombie = minion("RaisedZombie");
        let spec = spec(zombie, 10, false, Tables::new(&DATA)).unwrap();
        assert_eq!((&*spec.id, spec.level), ("RaisedZombie", 10));
        let weapon = &spec.weapon;
        assert_eq!(weapon.weapon_type.as_deref(), Some("One Hand Axe"));
        assert_eq!(weapon.attack_rate, Some(0.8));
        assert_eq!(weapon.crit_chance, number(5.0));
        assert_eq!(weapon.range, Some(9.0));
        let physical = weapon.damage[DamageType::Physical];
        assert_eq!((physical.min, physical.max), (Some(9.0), Some(17.0)));
        assert_eq!(weapon.damage[DamageType::Fire], HitRange::default());
        assert_eq!(spec.hidden_damage_fixup, 0.0);
        let want = Modifier::try_from(&canon::decode(concat!(
            r##"{"#1":{"neg":true,"partialMatch":true,"skillNameList":["Spectre","Companion"],"##,
            r#""summonSkill":true,"type":"SkillName"},"flags":1,"keywordFlags":0,"#,
            r#""name":"AddedDamage","source":"Raised Zombie Damage Multiplier","type":"MORE","value":-25}"#
        ).as_bytes()).unwrap())
        .unwrap();
        assert_eq!(&*spec.skill_mods, [want]);
    }

    #[test]
    fn spec_of_a_spectre_reads_the_monster_table_with_attack_time_and_the_fixup() {
        let wheel = minion(WHEEL);
        assert!(!wheel.base_damage_ignores_attack_speed);
        let spec = spec(wheel, 70, true, Tables::new(&DATA)).unwrap();
        let physical = spec.weapon.damage[DamageType::Physical];
        assert_eq!((physical.min, physical.max), (Some(296.0), Some(444.0)));
        assert_eq!(spec.weapon.attack_rate, Some(1.0 / 1.5));
        assert_eq!(spec.hidden_damage_fixup, 4.41);
        assert!(spec.skill_mods.is_empty(), "damage 1 adds no multiplier");
    }

    #[test]
    fn spec_of_a_minion_without_a_main_hand_type_holds_none() {
        let spirit = spec(minion("SummonedRagingSpirit"), 1, false, Tables::new(&DATA)).unwrap();
        assert_eq!(spirit.weapon.weapon_type.as_deref(), Some("None"));
    }

    #[test]
    fn minion_list_takes_the_builds_lists_for_spectres_and_companions() {
        let spectres: [Box<str>; 1] = [WHEEL.into()];
        let beasts: [Box<str>; 1] = ["RaisedZombie".into()];
        let minions = Minions {
            spectres: &spectres,
            beasts: &beasts,
            ..minions()
        };
        let list = |id: &str| {
            let skill = skill(id);
            minion_list(&skill, &minions).map(|(ids, listed)| (ids.to_vec(), listed))
        };
        assert_eq!(
            list("SummonSpectrePlayer"),
            Some((spectres.to_vec(), Listed::Spectre))
        );
        assert_eq!(
            list("SummonBeastPlayer"),
            Some((beasts.to_vec(), Listed::Companion))
        );
        let zombie = vec!["RaisedZombie".into()];
        assert_eq!(list("RaiseZombiePlayer"), Some((zombie, Listed::Skill)));
        assert_eq!(list("FireballPlayer"), None);
    }

    #[test]
    fn note_unmodelled_reports_item_sets_player_weapons_and_build_lists() {
        let notes = |id: &str, listed, data: &SkillData| {
            let mut unsupported = Unsupported::default();
            note_unmodelled(&skill(id), listed, data, &mut unsupported);
            unsupported.0
        };
        let none = SkillData::default();
        assert_eq!(notes("RaiseZombiePlayer", Listed::Skill, &none), [""; 0]);
        assert_eq!(
            notes("ManifestWeaponPlayer", Listed::Skill, &none),
            ["minion.item_set", "minion.player_weapon"]
        );
        let bow = SkillData {
            bow_and_quiver: Some(ModValue::Bool(true)),
            ..SkillData::default()
        };
        assert_eq!(
            notes("RaiseZombiePlayer", Listed::Skill, &bow),
            ["minion.player_weapon"]
        );
        assert_eq!(
            notes("SummonSpectrePlayer", Listed::Spectre, &none),
            ["minion.spectre"]
        );
        assert_eq!(
            notes("SummonBeastPlayer", Listed::Companion, &none),
            ["minion.companion"]
        );
    }
}
