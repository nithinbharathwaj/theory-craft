//! The global effects of a skill mod list: mods with a `GlobalEffect` tag leave the list for
//! the skill's buffs, or are dropped when the tag's `modCond` does not hold (design note 0014
//! §3).

// Behaviour reference: src/Modules/CalcActiveSkill.lua calcs.buildActiveSkillModList
// (lines 1063-1145), src/Modules/ModTools.lua modLib.compareModParams (lines 144-157)
// @ 868135ae. No minion is created yet (M5-15), so an effect name PoB would complete with the
// minion's name is `skills.minion_buff_name`.

use tc_core::model::{EffectType, GlobalEffectTag, ModKind, ModValue, Modifier, TableKey, TagKind};
use tc_data::Skill;
use tc_moddb::{ModLookup, QueryCfg};

use super::Unsupported;
use super::instance_mods::ModSink;
use super::mod_list::SkillModList;
use crate::stages::setup::new_mod::same_params;
use crate::{CalcError, SkillBuff};

/// What becomes of a mod of the list.
enum Fate {
    Keep,
    Drop,
    Buff {
        effect_type: EffectType,
        name: Box<str>,
        tag: GlobalEffectTag,
    },
}

/// Moves the global effect mods of the list into buffs, as `skill` queried with `cfg`.
pub(super) fn separate(
    list: &mut SkillModList<'_, '_>,
    skill: &Skill,
    cfg: &QueryCfg,
    unsupported: &mut Unsupported,
) -> Result<Vec<SkillBuff>, CalcError> {
    let tags: Vec<(Option<GlobalEffectTag>, bool)> =
        (list.ctx.state().skill_mods(&list.skill)?.iter())
            .map(|m| (first_global_effect(m).cloned(), raw_warcry(m)))
            .collect();
    list.charge(tags.len())?;
    let mut fates = Vec::with_capacity(tags.len());
    for (tag, raw) in tags {
        if raw {
            unsupported.add("perform.warcry_buffs");
        }
        fates.push(fate(list, skill, cfg, tag, unsupported)?);
    }
    let keep: Vec<bool> = fates.iter().map(|f| matches!(f, Fate::Keep)).collect();
    let removed = list.ctx.remove_skill_mods(&list.skill, &keep)?;
    let moved = fates.into_iter().filter(|f| !matches!(f, Fate::Keep));
    let source = format!("Skill:{}", skill.id);
    let mut buffs: Vec<SkillBuff> = Vec::new();
    for (fate, modifier) in moved.zip(removed) {
        let Fate::Buff {
            effect_type,
            name,
            tag,
        } = fate
        else {
            continue;
        };
        let found = buffs
            .iter()
            .position(|b| b.effect_type == effect_type && b.name == name);
        let at = found.unwrap_or_else(|| {
            let from_active_skill = modifier
                .source
                .as_ref()
                .is_some_and(|s| s.as_str() == source);
            buffs.push(SkillBuff {
                effect_type,
                name,
                tag,
                from_active_skill,
                mods: Vec::new(),
            });
            buffs.len() - 1
        });
        if let Some(buff) = buffs.get_mut(at) {
            merge_into(&mut buff.mods, modifier);
        }
    }
    Ok(buffs)
}

/// The fate of a mod whose first `GlobalEffect` tag is `tag`.
fn fate(
    list: &mut SkillModList<'_, '_>,
    skill: &Skill,
    cfg: &QueryCfg,
    tag: Option<GlobalEffectTag>,
    unsupported: &mut Unsupported,
) -> Result<Fate, CalcError> {
    let Some(tag) = tag else {
        return Ok(Fate::Keep);
    };
    if let Some(var) = &tag.mod_cond {
        let store = list.store;
        let holds = list.ctx.query(|world, budget| {
            world.condition(store, var, cfg, ModLookup::VarsAndMods, budget)
        })?;
        if holds != Some(true) {
            return Ok(Fate::Drop);
        }
    }
    let Some(effect_type) = tag.effect_type else {
        return Ok(Fate::Keep);
    };
    let name: Box<str> = tag.effect_name.as_deref().unwrap_or(&skill.name).into();
    if name.contains("{0}") || name.starts_with("Companion") || name.starts_with("Spectre") {
        unsupported.add("skills.minion_buff_name");
    }
    Ok(Fate::Buff {
        effect_type,
        name,
        tag,
    })
}

/// Adds `modifier` to a `BASE` or `INC` mod of `mods` with the same parameters, else appends
/// it.
fn merge_into(mods: &mut Vec<Modifier>, modifier: Modifier) {
    let same = (mods.iter_mut())
        .find(|d| matches!(d.kind, ModKind::Base | ModKind::Inc) && same_params(d, &modifier));
    if let Some(dest) = same
        && let (ModValue::Number(a), ModValue::Number(b)) = (&dest.value, &modifier.value)
    {
        dest.value = ModValue::Number(a + b);
        return;
    }
    mods.push(modifier);
}

/// The payload of the mod's first `GlobalEffect` tag, when that tag is typed.
fn first_global_effect(modifier: &Modifier) -> Option<&GlobalEffectTag> {
    let tag = modifier.tags.iter().find(|tag| tag.is_global_effect())?;
    match &tag.kind {
        TagKind::GlobalEffect(effect) => Some(effect),
        _ => None,
    }
}

/// Whether the mod's first `GlobalEffect` tag is a warcry's that stays raw, such as one with a
/// warcry power `div`, whose buff PoB builds but the engine does not.
fn raw_warcry(modifier: &Modifier) -> bool {
    let tag = modifier.tags.iter().find(|tag| tag.is_global_effect());
    let Some(TagKind::Unknown(raw)) = tag.map(|tag| &tag.kind) else {
        return false;
    };
    let effect_type = raw.table.get(&TableKey::Str("effectType".into()));
    effect_type == Some(&ModValue::Str("Warcry".into()))
}

#[cfg(test)]
mod tests {
    use tc_core::canon;

    use super::*;

    fn modifier(kind: &str, value: f64, tag: &str) -> Modifier {
        let json = format!(
            r#"{{{tag}"flags":0,"keywordFlags":0,"name":"Life","type":"{kind}","value":{value}}}"#
        );
        Modifier::try_from(&canon::decode(json.as_bytes()).unwrap()).unwrap()
    }

    #[test]
    fn merge_into_adds_base_and_inc_mods_with_the_same_parameters() {
        let tagged = r##""#1":{"type":"Condition","var":"X"},"##;
        let mut mods = Vec::new();
        for (kind, value, tag) in [
            ("BASE", 1.0, ""),
            ("BASE", 2.0, ""),
            ("BASE", 4.0, tagged),
            ("MORE", 8.0, ""),
            ("MORE", 16.0, ""),
            ("INC", 32.0, ""),
            ("INC", 64.0, ""),
        ] {
            merge_into(&mut mods, modifier(kind, value, tag));
        }
        let got: Vec<_> = mods.iter().map(|m| (m.kind, m.value.clone())).collect();
        let n = ModValue::Number;
        assert_eq!(
            got,
            [
                (ModKind::Base, n(3.0)),
                (ModKind::Base, n(4.0)),
                (ModKind::More, n(8.0)),
                (ModKind::More, n(16.0)),
                (ModKind::Inc, n(96.0)),
            ]
        );
    }
}
