//! The skill state of a `trace.v2` capture (design note 0011 §2, design note 0010 §7.8): the
//! skill's flags, data and cfg, and per weapon hand its weapon data and cfg, with the `gem:` and
//! `skill:` references resolved through the game data.

use std::collections::{BTreeMap, BTreeSet};

use tc_core::calc::damage::DamageType;
use tc_core::canon::{CanonKey, CanonValue, IntKey};
use tc_core::model::{KeywordFlags, ModFlags, ModValue, SkillTypeId, VarId};
use tc_data::GameData;
use tc_engine::setup::skill_totem_id;
use tc_engine::testkit::{CfgCheckpoint, SkillCalcCheckpoint};
use tc_engine::{Hand, SkillData, SkillFlags, SupportGem, WeaponSource, gem_cfg};
use tc_moddb::SkillCfg;

use super::{Pool, table};
use crate::Error;

/// The cfg fields a capture may hold besides the references.
const CFG_FIELDS: [&str; 8] = [
    "flags",
    "keywordFlags",
    "skillName",
    "summonSkillName",
    "skillTypes",
    "skillDist",
    "slotName",
    "skillCond",
];

/// The weapons of a capture's actor, `weaponDataN`, and its weapon ranges, `weaponRangeN`.
pub(super) type Weapons = ([Option<WeaponSource>; 2], [Option<f64>; 2]);

/// The skill state `skill` of a capture of `actor`, with its `refs`: the skill's calc, and each
/// hand's weapon and weapon range.
pub(super) fn decode(
    skill: &CanonValue,
    refs: &BTreeMap<String, String>,
    pool: &Pool<'_>,
    data: &GameData,
    actor: &str,
) -> Result<(SkillCalcCheckpoint, Weapons), Error> {
    let entries = table(skill);
    let field = |name: &str| entries.get(&key(name)).unwrap_or(&CanonValue::Empty);
    let cfg_value = field("cfg");
    let (cfg, _) = cfg(cfg_value, refs, "/skill/cfg", data, None)?;
    let skill_cond = table(cfg_value).remove(&key("skillCond"));
    let mut hands = [None, None];
    let mut attached = [false, false];
    let mut weapons = [None, None];
    let mut ranges = [None, None];
    for (name, hand) in table(field("weapons")) {
        let hand_ref = Hand::ALL
            .into_iter()
            .find(|hand| matches!(&name, CanonKey::Str(text) if text == hand.pob_name()))
            .ok_or_else(|| Error::invalid("weapon hand", &format!("{name:?}")))?;
        let slot = usize::from(hand_ref == Hand::OffHand);
        let parts = table(&hand);
        if let Some(hand_cfg) = parts.get(&key("cfg")) {
            let path = format!("/skill/weapons/{}/cfg", hand_ref.pob_name());
            let stats = format!("{}/{}", output_root(actor), hand_ref.pob_name());
            let (mut hand_cfg, held) = self::cfg(hand_cfg, refs, &path, data, Some(&stats))?;
            hand_cfg.conditions = inherited(refs, pool, &path, skill_cond.as_ref())?;
            hands[slot] = Some(hand_cfg);
            attached[slot] = held;
        }
        if let Some(weapon) = parts.get(&key("data")) {
            weapons[slot] = Some(self::weapon(weapon)?);
        }
        ranges[slot] = match parts.get(&key("range")) {
            None => None,
            Some(CanonValue::Number(range)) => Some(*range),
            Some(_) => return Err(Error::invalid("weapon range", hand_ref.pob_name())),
        };
    }
    let flags = flags(field("flags"))?;
    let skill_totem_id = if flags.contains("totem") {
        Some(totem_id(cfg.skill.id.as_deref(), refs, data)?)
    } else {
        None
    };
    let calc = SkillCalcCheckpoint {
        flags,
        data: skill_data(field("data"))?,
        cfg,
        hands,
        supports: supports(field("supports"), refs, data)?,
        level: match entries.get(&key("level")) {
            None => None,
            held => Some(
                u32::try_from(bits(held, "skill level")?)
                    .map_err(|_| Error::invalid("skill level", "above u32"))?,
            ),
        },
        skill_totem_id,
        attached,
    };
    Ok((calc, (weapons, ranges)))
}

/// The name of `actor`'s output table in an `output:` reference: the minion's output is the
/// player's `output.Minion`, which names it.
// Behaviour reference: Modules/CalcPerform.lua calcs.perform (lines 1436-1437) @ 868135ae
fn output_root(actor: &str) -> String {
    match actor {
        "minion" => "minion/Minion".to_owned(),
        other => other.to_owned(),
    }
}

fn key(name: &str) -> CanonKey {
    CanonKey::Str(name.to_owned())
}

fn flags(value: &CanonValue) -> Result<SkillFlags, Error> {
    let mut names = Vec::new();
    for (name, set) in table(value) {
        match (name, set) {
            (CanonKey::Str(name), CanonValue::Bool(true)) => names.push(name),
            (CanonKey::Str(_), CanonValue::Bool(false)) => {}
            (name, _) => return Err(Error::invalid("skill flag", &format!("{name:?}"))),
        }
    }
    Ok(names.iter().map(String::as_str).collect())
}

// Behaviour reference: src/Modules/CalcActiveSkill.lua calcs.buildActiveSkillModList (lines
// 685-695) @ 868135ae
fn totem_id(
    skill: Option<&str>,
    refs: &BTreeMap<String, String>,
    data: &GameData,
) -> Result<u32, Error> {
    let record = |id: &str| {
        data.skill(id)
            .ok()
            .flatten()
            .ok_or_else(|| Error::invalid("totem skill", id))
    };
    let skill = record(skill.ok_or_else(|| Error::invalid("totem skill", "none"))?)?;
    let base = match refs.get("/skill/data/totemBase/grantedEffect") {
        Some(target) => {
            let id = target.strip_prefix("skill:");
            Some(record(
                id.ok_or_else(|| Error::invalid("totem base", target))?,
            )?)
        }
        None => None,
    };
    Ok(skill_totem_id(&skill, base.as_ref()))
}

fn skill_data(value: &CanonValue) -> Result<SkillData, Error> {
    let mut entries = BTreeMap::new();
    for (name, value) in table(value) {
        let CanonKey::Str(name) = name else {
            return Err(Error::invalid("skill data key", &format!("{name:?}")));
        };
        if name == "totemBase" {
            continue;
        }
        let value = ModValue::try_from(&value).map_err(|_| Error::invalid("skill data", &name))?;
        entries.insert(name.into_boxed_str(), value);
    }
    SkillData::try_from(entries).map_err(|name| Error::invalid("skill data", &name))
}

/// A cfg's own fields and its `gem:` and `skill:` references under `path`, without its
/// conditions for a hand cfg, whose `skillCond` is a reference, and whether its `skillStats` is
/// the output table `stats` names.
fn cfg(
    value: &CanonValue,
    refs: &BTreeMap<String, String>,
    path: &str,
    data: &GameData,
    stats: Option<&str>,
) -> Result<(CfgCheckpoint, bool), Error> {
    let entries = table(value);
    if let Some((name, _)) = entries.iter().find(
        |(name, _)| !matches!(name, CanonKey::Str(name) if CFG_FIELDS.contains(&name.as_str())),
    ) {
        return Err(Error::invalid("cfg field", &format!("{name:?}")));
    }
    let text = |name: &str| match entries.get(&key(name)) {
        None => Ok(None),
        Some(CanonValue::Str(text)) => Ok(Some(text.as_str().into())),
        Some(_) => Err(Error::invalid("cfg string", name)),
    };
    let mut skill = SkillCfg::default();
    skill.name = text("skillName")?;
    skill.summon_name = text("summonSkillName")?;
    skill.slot_name = text("slotName")?;
    skill.distance = match entries.get(&key("skillDist")) {
        None | Some(CanonValue::Bool(false)) => None,
        Some(CanonValue::Number(distance)) => Some(*distance),
        Some(_) => return Err(Error::invalid("cfg skillDist", path)),
    };
    skill.types = skill_types(entries.get(&key("skillTypes")))?;
    let attached = resolve(&mut skill, refs, path, data, stats)?;
    let conditions = conditions(entries.get(&key("skillCond")).unwrap_or(&CanonValue::Empty))?;
    let cfg = CfgCheckpoint {
        flags: ModFlags::from_bits_retain(bits(entries.get(&key("flags")), "cfg flags")?),
        keyword_flags: match entries.get(&key("keywordFlags")) {
            None => None,
            held => Some(KeywordFlags::from_bits_retain(bits(
                held,
                "cfg keywordFlags",
            )?)),
        },
        skill,
        conditions,
    };
    Ok((cfg, attached))
}

/// Resolves the references under `path`: `skillGrantedEffect` names the skill's id and, with
/// `skillGem`, its gem; a hand cfg's `skillStats` may name its hand's output table `stats`
/// (PoB attaches it when it builds the pass list). Any other reference fails. Returns whether
/// `skillStats` is that table.
fn resolve(
    skill: &mut SkillCfg,
    refs: &BTreeMap<String, String>,
    path: &str,
    data: &GameData,
    stats: Option<&str>,
) -> Result<bool, Error> {
    let prefix = format!("{path}/");
    let mut granted = None;
    let mut gem = None;
    let mut attached = false;
    for (at, target) in refs.range(prefix.clone()..) {
        let Some(field) = at.strip_prefix(&prefix) else {
            break;
        };
        match (field, target.split_once(':')) {
            ("skillGrantedEffect", Some(("skill", id))) => granted = Some(id),
            ("skillGem", Some(("gem", id))) => gem = Some(id),
            ("skillCond", _) if stats.is_some() => {}
            ("skillStats", Some(("output", table))) if Some(table) == stats => attached = true,
            _ => return Err(Error::invalid("cfg reference", at)),
        }
    }
    let Some(granted) = granted else {
        return gem.map_or(Ok(attached), |id| {
            Err(Error::invalid("cfg gem without skill", id))
        });
    };
    let record = data
        .skill(granted)
        .ok()
        .flatten()
        .ok_or_else(|| Error::invalid("cfg skill", granted))?;
    skill.id = Some(granted.into());
    if let Some(id) = gem {
        let of_gem = data.gem(id).ok_or_else(|| Error::invalid("cfg gem", id))?;
        let of_gem = gem_cfg(data, of_gem, &record).map_err(|_| Error::invalid("cfg gem", id))?;
        skill.gem = Some(of_gem);
    }
    Ok(attached)
}

/// A hand cfg's own conditions: its pooled `skillCond`, whose `index` must hold the skill cfg's
/// `skillCond`.
fn inherited(
    refs: &BTreeMap<String, String>,
    pool: &Pool<'_>,
    path: &str,
    skill_cond: Option<&CanonValue>,
) -> Result<Vec<(VarId, bool)>, Error> {
    let at = format!("{path}/skillCond");
    let reference = refs
        .get(&at)
        .ok_or_else(|| Error::invalid("hand skillCond", &at))?;
    let (object, _) = pool.object(reference)?;
    let index = object["index"]
        .as_str()
        .ok_or_else(|| Error::invalid("hand skillCond index", reference))?;
    let (parent, _) = pool.object(index)?;
    let parent = super::canon_of(&parent["data"], "skillCond")?;
    let skill_cond = skill_cond.cloned().unwrap_or(CanonValue::Empty);
    if conditions(&parent)? != conditions(&skill_cond)? {
        return Err(Error::invalid("hand skillCond index", index));
    }
    conditions(&super::canon_of(&object["data"], "skillCond")?)
}

fn conditions(value: &CanonValue) -> Result<Vec<(VarId, bool)>, Error> {
    table(value)
        .into_iter()
        .map(|(name, held)| match (name, held) {
            (CanonKey::Str(var), CanonValue::Bool(held)) => Ok((VarId::from_pob(&var), held)),
            (name, _) => Err(Error::invalid("skillCond", &format!("{name:?}"))),
        })
        .collect()
}

fn skill_types(value: Option<&CanonValue>) -> Result<BTreeSet<SkillTypeId>, Error> {
    let mut types = BTreeSet::new();
    for (name, held) in value.map(table).unwrap_or_default() {
        let id = match &name {
            CanonKey::Int(id) => u32::try_from(id.get())
                .ok()
                .and_then(|id| SkillTypeId::from_pob(f64::from(id))),
            CanonKey::Str(_) => None,
        };
        match (id, held) {
            (Some(id), CanonValue::Bool(true)) => {
                types.insert(id);
            }
            (Some(_), CanonValue::Bool(false)) => {}
            _ => return Err(Error::invalid("cfg skillTypes", &format!("{name:?}"))),
        }
    }
    Ok(types)
}

/// Flag bits: a whole number in `[0, 2^53]`; none is 0.
fn bits(value: Option<&CanonValue>, field: &'static str) -> Result<u64, Error> {
    const LIMIT: f64 = 9_007_199_254_740_992.0;
    match value {
        None => Ok(0),
        Some(CanonValue::Number(n)) if n.fract() == 0.0 && (0.0..=LIMIT).contains(n) =>
        {
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "n is a whole number in [0, 2^53], checked above, so the cast is exact"
            )]
            Ok(*n as u64)
        }
        Some(_) => Err(Error::invalid(field, "not flag bits")),
    }
}

/// The supports `supportList`, in list order: each support's level and quality, its granted
/// effect from its `skill:` reference and its colour from its `gem:` reference's first granted
/// effect.
fn supports(
    value: &CanonValue,
    refs: &BTreeMap<String, String>,
    data: &GameData,
) -> Result<Box<[SupportGem]>, Error> {
    let entries = table(value);
    let mut supports = Vec::with_capacity(entries.len());
    for (index, support) in (1..).zip(entries) {
        let at = format!("/skill/supports/#{index}");
        if support.0
            != CanonKey::Int(IntKey::try_from(index).map_err(|_| Error::invalid("support", &at))?)
        {
            return Err(Error::invalid("support index", &at));
        }
        let fields = table(&support.1);
        let number = |name: &str| match fields.get(&key(name)) {
            None => Ok(None),
            Some(CanonValue::Number(n)) => Ok(Some(*n)),
            Some(_) => Err(Error::invalid("support number", &format!("{at}/{name}"))),
        };
        let reference = |name: &str, kind: &str| {
            let target = refs.get(&format!("{at}/{name}"))?;
            target.strip_prefix(kind)?.strip_prefix(':')
        };
        let skill =
            reference("skill", "skill").ok_or_else(|| Error::invalid("support skill", &at))?;
        let colour = match reference("gem", "gem") {
            None => None,
            Some(id) => {
                let gem = data
                    .gem(id)
                    .ok_or_else(|| Error::invalid("support gem", id))?;
                let granted = data.skill(&gem.granted_effect).ok().flatten();
                granted
                    .ok_or_else(|| Error::invalid("support gem skill", id))?
                    .colour
            }
        };
        supports.push(SupportGem {
            skill: skill.into(),
            colour,
            level: number("level")?.ok_or_else(|| Error::invalid("support level", &at))?,
            quality: number("quality")?,
        });
    }
    Ok(supports.into_boxed_slice())
}

/// A weapon's data: its typed keys, and every other key as it is.
pub(super) fn weapon(value: &CanonValue) -> Result<WeaponSource, Error> {
    let mut weapon = WeaponSource::default();
    for (name, value) in table(value) {
        let CanonKey::Str(name) = name else {
            return Err(Error::invalid("weapon data key", &format!("{name:?}")));
        };
        let value = ModValue::try_from(&value).map_err(|_| Error::invalid("weapon data", &name))?;
        let number = || match &value {
            ModValue::Number(n) => Ok(Some(*n)),
            _ => Err(Error::invalid("weapon number", &name)),
        };
        let range = DamageType::ALL.into_iter().find_map(|kind| {
            let rest = name.strip_prefix(kind.name())?;
            Some((kind, rest == "Min", rest == "Max"))
        });
        match (name.as_str(), range) {
            ("type", _) => match &value {
                ModValue::Str(text) => weapon.weapon_type = Some(text.clone()),
                _ => return Err(Error::invalid("weapon type", &name)),
            },
            ("AttackRate", _) => weapon.attack_rate = number()?,
            ("AttackSpeedInc", _) => weapon.attack_speed_inc = number()?,
            ("ReloadTime", _) => weapon.reload_time = number()?,
            ("range", _) => weapon.range = number()?,
            ("CritChance", _) => weapon.crit_chance = Some(value),
            (_, Some((kind, true, _))) => weapon.damage[kind].min = number()?,
            (_, Some((kind, _, true))) => weapon.damage[kind].max = number()?,
            _ => {
                weapon.extra.insert(name.into_boxed_str(), value);
            }
        }
    }
    Ok(weapon)
}
