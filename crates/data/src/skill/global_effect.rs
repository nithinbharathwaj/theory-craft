//! A skill's `hasGlobalEffect` as PoB's calculation sees it.

// Behaviour reference: Data.lua processMod (lines 74-99) and skillStatMapMeta (lines 964-977),
// CalcActiveSkill.lua mergeStatSet (lines 87-88) @ 868135ae

use tc_core::model::{ModValue, TableKey, Tag, TagKind};

use crate::skill::StatSet;
use crate::stat_map::{MapPart, StatMap, StatMapping};

/// Whether a stat of `stat_sets` that its stat set does not map itself maps through the skill
/// stat map `global` to a mod with a `GlobalEffect` tag.
///
/// PoB copies such a global entry into the stat set the first time the calculation looks the
/// stat up, and the copy marks the skill as having a global effect. The calculation looks up
/// every stat and constant stat of a stat set, so the skill has the effect once calculated.
/// As PoB's copy checks only the entry's own mods, the mods of a group do not count, nor do
/// invalid mod tables.
pub(super) fn inherits_global_effect(stat_sets: &[StatSet], global: &StatMap) -> bool {
    stat_sets.iter().any(|set| {
        set.stats
            .iter()
            .map(|stat| &**stat)
            .chain(set.constant_stats.iter().map(|constant| &*constant.stat))
            .filter(|stat| set.stat_map.get(stat).is_none())
            .filter_map(|stat| global.get(stat))
            .any(maps_to_global_effect)
    })
}

/// Whether one of the entry's own mods has a `GlobalEffect` tag.
fn maps_to_global_effect(mapping: &StatMapping) -> bool {
    mapping.parts.iter().any(|part| match part {
        MapPart::Mod(template) => template.tags.iter().any(is_global_effect),
        MapPart::Group { .. } | MapPart::FlagGroup { .. } | MapPart::Invalid { .. } => false,
    })
}

/// Whether `tag` is PoB's `GlobalEffect`, which stays an untyped tag.
fn is_global_effect(tag: &Tag) -> bool {
    matches!(&tag.kind, TagKind::Unknown(raw)
        if raw.table.get(&TableKey::Str("type".into())) == Some(&ModValue::Str("GlobalEffect".into())))
}
