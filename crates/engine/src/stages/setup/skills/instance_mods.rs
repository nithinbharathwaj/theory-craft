//! A skill instance's mods from its stat sets: each stat's stat-map mods scaled by the stat's
//! value, and the stat sets' base mods (design note 0014 §4).

// Behaviour reference: src/Modules/CalcActiveSkill.lua mergeLevelMod, checkForScalarMultiplier,
// isGlobalEffect, mergeStatSet and calcs.mergeSkillInstanceMods (lines 21-142);
// src/Modules/Data.lua processMod and skillStatMapMeta (lines 74-99, 961-977) @ 868135ae.
// PoB visits the stats in `pairs` order, which LuaJIT's string hash seed varies per process;
// the engine visits them ascending by stat.

use std::collections::btree_map::Entry as Slot;
use std::collections::{BTreeMap, BTreeSet};

use tc_core::model::{
    ActorConditionTag, ActorLink, HiddenTags, ModName, ModTemplate, ModValue, Modifier, Source,
    TableKey, Tag, TagKind, TemplateValue, VarId,
};
use tc_data::{Instance, MapPart, Scale, Skill, StatMap, StatMapping, StatSet};

use super::Unsupported;
use super::supports::has_type;
use crate::CalcError;

/// PoB's `SkillType.Buff`.
const BUFF: f64 = 5.0;

const STAT_SET_WRITE_ORDER: &str = "skills.stat_set_write_order";

/// Where a skill instance's mods go: the skill mod list, which also answers the charge
/// multipliers a `scalar` scales by.
pub(super) trait ModSink {
    /// Appends `modifier`.
    fn add(&mut self, modifier: Modifier) -> Result<(), CalcError>;
    /// `Sum("BASE", nil, "Multiplier:<var>")` over the mods added so far and their parents.
    fn multiplier(&mut self, var: &str) -> Result<f64, CalcError>;
    /// Charges `n` iterations before a loop over data.
    fn charge(&mut self, n: usize) -> Result<(), CalcError>;
}

/// The stat sets whose mods an instance gives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Sets {
    /// Every stat set, in order.
    All,
    /// The stat set at this index, then the global effects of the others.
    Chosen(usize),
}

/// A skill instance and the skill stat map its stat sets fall back to.
#[derive(Clone, Copy, Debug)]
pub(super) struct SkillInstance<'s> {
    pub(super) skill: &'s Skill,
    pub(super) instance: Instance,
    pub(super) global: &'s StatMap,
}

/// `mergeSkillInstanceMods` for `of`: the mods of `sets`, with `extra` added to the stats of
/// each set, into `sink`. A chosen set the skill does not have chooses every set, as a nil stat
/// set does in PoB.
pub(super) fn merge<'a>(
    of: SkillInstance<'a>,
    sets: Sets,
    extra: &'a [(Box<str>, f64)],
    sink: &mut dyn ModSink,
    unsupported: &mut Unsupported,
) -> Result<(), CalcError> {
    let source = Source::new(&format!("Skill:{}", of.skill.id));
    let merger = Merger {
        of,
        extra,
        source: &source,
        not_minion: not_minion_stats(of.skill),
    };
    let all = &of.skill.stat_sets;
    let chosen = match sets {
        Sets::Chosen(index) if index < all.len() => Some(index),
        Sets::Chosen(_) | Sets::All => None,
    };
    let mut selected = BTreeSet::new();
    let indexed = all.iter().enumerate();
    for (_, set) in indexed
        .clone()
        .filter(|&(at, _)| chosen.is_none_or(|c| c == at))
    {
        merger.merge_set(set, false, &mut selected, sink, unsupported)?;
        add_base_mods(set, false, sink)?;
    }
    if let Some(chosen) = chosen {
        for (_, set) in indexed.filter(|&(at, _)| at != chosen) {
            merger.merge_set(set, true, &mut selected, sink, unsupported)?;
            add_base_mods(set, true, sink)?;
        }
    }
    Ok(())
}

/// The base mods of `set`, or with `only_globals` those that are global effects.
fn add_base_mods(
    set: &StatSet,
    only_globals: bool,
    sink: &mut dyn ModSink,
) -> Result<(), CalcError> {
    sink.charge(set.base_mods.len())?;
    for modifier in &set.base_mods {
        if !only_globals || modifier.tags.iter().any(is_global_effect) {
            sink.add(modifier.clone())?;
        }
    }
    Ok(())
}

/// The stats a support or buff skill's minion does not take: those its stat sets list as
/// `notMinionStat`.
fn not_minion_stats(skill: &Skill) -> BTreeSet<&str> {
    if !skill.support && !has_type(&skill.skill_types, BUFF) {
        return BTreeSet::new();
    }
    let sets = skill.stat_sets.iter();
    sets.flat_map(|set| set.not_minion_stats.iter().map(|stat| &**stat))
        .collect()
}

struct Merger<'a, 'e> {
    of: SkillInstance<'a>,
    extra: &'a [(Box<str>, f64)],
    source: &'e Source,
    not_minion: BTreeSet<&'a str>,
}

/// A stat's entry: the stat set's own, or a copy of the skill stat map's, which takes the tag a
/// `notMinionStat` adds to each of its parts.
struct Entry<'s> {
    stat: &'s str,
    mapping: &'s StatMapping,
    added_tag: Option<Tag>,
}

impl<'a> Merger<'a, '_> {
    /// `mergeStatSet` for `set`; `selected` holds the stats whose global effects an earlier set
    /// merged.
    fn merge_set(
        &self,
        set: &'a StatSet,
        only_globals: bool,
        selected: &mut BTreeSet<&'a str>,
        sink: &mut dyn ModSink,
        unsupported: &mut Unsupported,
    ) -> Result<(), CalcError> {
        let Ok(stats) = self.of.skill.instance_stats(set, self.of.instance) else {
            unsupported.add("skills.instance_stats");
            return Ok(());
        };
        let mut stats: BTreeMap<&'a str, f64> = stats;
        if !self.extra.is_empty() {
            sink.charge(self.extra.len())?;
            for (stat, value) in self.extra {
                *stats.entry(stat).or_insert(0.0) += value;
            }
        }
        sink.charge(stats.len())?;
        let mut writes = DataWrites::new();
        for (stat, value) in stats {
            let Some(entry) = self.entry(set, stat) else {
                continue;
            };
            sink.charge(entry.mapping.parts.len())?;
            for part in &entry.mapping.parts {
                let global = part_is_global(part);
                if global && !only_globals {
                    selected.insert(stat);
                }
                let wanted = !only_globals || global;
                if wanted && !(only_globals && selected.contains(stat)) {
                    self.apply(part, &entry, value, sink, &mut writes, unsupported)?;
                }
            }
        }
        if writes.order_dependent {
            unsupported.add(STAT_SET_WRITE_ORDER);
        }
        Ok(())
    }

    fn entry(&self, set: &'a StatSet, stat: &'a str) -> Option<Entry<'a>> {
        if let Some(mapping) = set.stat_map.get(stat) {
            return Some(Entry {
                stat,
                mapping,
                added_tag: None,
            });
        }
        let mapping = self.of.global.get(stat)?;
        let added_tag = self.not_minion.contains(stat).then(parent_absent_tag);
        Some(Entry {
            stat,
            mapping,
            added_tag,
        })
    }

    /// Adds the mods of `part` for a stat of `value`.
    fn apply(
        &self,
        part: &MapPart,
        entry: &Entry<'a>,
        value: f64,
        sink: &mut dyn ModSink,
        writes: &mut DataWrites<'a>,
        unsupported: &mut Unsupported,
    ) -> Result<(), CalcError> {
        let untagged = entry.added_tag.is_none();
        let (templates, scale) = match part {
            MapPart::Mod(template) => (std::slice::from_ref(template), Some(entry.mapping.scale)),
            MapPart::Group { mods, scale } if untagged => (&**mods, Some(*scale)),
            MapPart::FlagGroup { mods } if untagged => (&**mods, None),
            MapPart::Group { .. } | MapPart::FlagGroup { .. } | MapPart::Invalid { .. } => {
                unsupported.add("skills.stat_map");
                return Ok(());
            }
        };
        for template in templates {
            let scalar = match scalar_var(template) {
                Some(var) => 1.0 + sink.multiplier(var)? / 100.0,
                None => 1.0,
            };
            let merged = scale.map_or(ModValue::Bool(true), |scale| {
                ModValue::Number(scaled(scale, value, scalar))
            });
            match instantiate(template, merged, self.source, entry.added_tag.as_ref()) {
                Some(modifier) => {
                    writes.note(entry.stat, &modifier);
                    sink.add(modifier)?;
                }
                None => unsupported.add("skills.stat_map"),
            }
        }
        Ok(())
    }
}

struct DataWrites<'s> {
    name: ModName,
    by_key: BTreeMap<Box<str>, (&'s str, ModValue)>,
    order_dependent: bool,
}

impl<'s> DataWrites<'s> {
    fn new() -> Self {
        Self {
            name: ModName::from_pob("SkillData"),
            by_key: BTreeMap::new(),
            order_dependent: false,
        }
    }

    fn note(&mut self, stat: &'s str, modifier: &Modifier) {
        if modifier.name != self.name {
            return;
        }
        let ModValue::Table(table) = &modifier.value else {
            return;
        };
        let Some(ModValue::Str(key)) = table.get(&TableKey::Str("key".into())) else {
            return;
        };
        let Some(value) = table.get(&TableKey::Str("value".into())) else {
            return;
        };
        match self.by_key.entry(key.clone()) {
            Slot::Vacant(slot) => {
                slot.insert((stat, value.clone()));
            }
            Slot::Occupied(slot) => {
                let (first, written) = slot.get();
                self.order_dependent |= *first != stat && written != value;
            }
        }
    }
}

/// `map.value or statValue * (map.mult or 1) * scalar / (map.div or 1) + (map.base or 0)`, in
/// Lua's order of operations.
fn scaled(scale: Scale, value: f64, scalar: f64) -> f64 {
    scale.value.unwrap_or_else(|| {
        value * scale.mult.unwrap_or(1.0) * scalar / scale.div.unwrap_or(1.0)
            + scale.base.unwrap_or(0.0)
    })
}

/// The `scalar` of the first of the template's tags that has one: PoB's charge-effect variable,
/// which only `Multiplier` and `MultiplierThreshold` tags carry.
fn scalar_var(template: &ModTemplate) -> Option<&str> {
    template
        .tags
        .iter()
        .find_map(|tag| match &tag.kind {
            TagKind::Multiplier(tag) => tag.scalar.as_ref(),
            TagKind::MultiplierThreshold(tag) => tag.scalar.as_ref(),
            _ => None,
        })
        .map(VarId::pob_name)
}

/// `mergeLevelMod`: the template as a mod with `value` in place of its value, the source
/// `source` and `added` after its tags. `None` for a template without a type.
fn instantiate(
    template: &ModTemplate,
    value: ModValue,
    source: &Source,
    added: Option<&Tag>,
) -> Option<Modifier> {
    let value = match &template.value {
        Some(TemplateValue::Value(ModValue::Table(table))) => {
            let mut table = table.clone();
            table.insert(TableKey::Str("value".into()), value).ok()?;
            ModValue::Table(table)
        }
        Some(TemplateValue::Nested { table, template }) => {
            let mut table = table.clone();
            table.set_nested_mod(Some(instantiate(template, value, source, None)?));
            ModValue::Table(table)
        }
        Some(TemplateValue::Value(_)) | None => value,
    };
    Some(Modifier {
        name: template.name.clone(),
        kind: template.kind?,
        value,
        flags: template.flags,
        keyword_flags: template.keyword_flags,
        source: Some(source.clone()),
        source_slot: None,
        tags: template.tags.iter().chain(added).cloned().collect(),
        hidden_tags: HiddenTags::default(),
    })
}

/// `{ type = "ActorCondition", actor = "parent", neg = true }`.
fn parent_absent_tag() -> Tag {
    Tag {
        kind: TagKind::ActorCondition(ActorConditionTag {
            actor: Some(ActorLink::Parent),
            vars: None,
            neg: true,
        }),
        global_limit: None,
        unscalable: false,
    }
}

/// `isGlobalEffect`: whether a mod of the part has a `GlobalEffect` tag.
fn part_is_global(part: &MapPart) -> bool {
    let tags_global = |template: &ModTemplate| template.tags.iter().any(is_global_effect);
    match part {
        MapPart::Mod(template) => tags_global(template),
        MapPart::Group { mods, .. } | MapPart::FlagGroup { mods } => mods.iter().any(tags_global),
        MapPart::Invalid { .. } => false,
    }
}

/// Whether `tag` is PoB's `GlobalEffect`, which the tag model keeps raw.
pub(super) fn is_global_effect(tag: &Tag) -> bool {
    matches!(&tag.kind, TagKind::Unknown(raw)
        if raw.table.get(&TableKey::Str("type".into()))
            == Some(&ModValue::Str("GlobalEffect".into())))
}

#[cfg(test)]
mod tests {
    use tc_core::canon;
    use tc_data::AltQuality;

    use super::*;
    use crate::test_data::DATA;

    /// A sink that keeps the mods and answers every charge multiplier with `multiplier`.
    #[derive(Default)]
    struct Kept {
        mods: Vec<Modifier>,
        multiplier: f64,
        asked: Vec<String>,
    }

    impl ModSink for Kept {
        fn add(&mut self, modifier: Modifier) -> Result<(), CalcError> {
            self.mods.push(modifier);
            Ok(())
        }

        fn multiplier(&mut self, var: &str) -> Result<f64, CalcError> {
            self.asked.push(var.to_owned());
            Ok(self.multiplier)
        }

        fn charge(&mut self, _: usize) -> Result<(), CalcError> {
            Ok(())
        }
    }

    fn template(json: &str) -> ModTemplate {
        ModTemplate::try_from(&canon::decode(json.as_bytes()).unwrap()).unwrap()
    }

    fn modifier(json: &str) -> Modifier {
        Modifier::try_from(&canon::decode(json.as_bytes()).unwrap()).unwrap()
    }

    fn encode(modifier: &Modifier) -> String {
        canon::encode(&canon::CanonValue::from(modifier))
    }

    fn instance(skill: &Skill, level: f64) -> SkillInstance<'_> {
        SkillInstance {
            skill,
            instance: Instance {
                level,
                quality: 0.0,
                actor_level: None,
                alt_quality: AltQuality::Without,
                base_effectiveness: 1.0,
            },
            global: DATA.skill_stat_map(),
        }
    }

    #[test]
    fn scaled_takes_a_fixed_value_else_scales_in_lua_order() {
        let scale = |value, mult, div, base| Scale {
            value,
            mult,
            div,
            base,
        };
        let cases = [
            (scale(Some(7.0), Some(2.0), None, None), 7.0),
            (scale(None, None, None, None), 3.0),
            (
                scale(None, Some(2.0), Some(4.0), Some(-1.0)),
                3.0 * 2.0 * 1.5 / 4.0 - 1.0,
            ),
        ];
        for (scale, want) in cases {
            let scalar = if scale.mult.is_some() { 1.5 } else { 1.0 };
            assert_eq!(scaled(scale, 3.0, scalar), want, "{scale:?}");
        }
    }

    #[test]
    fn instantiate_puts_the_value_where_merge_level_mod_does() {
        let source = Source::new("Skill:X");
        let flag = template(
            r#"{"flags":0,"keywordFlags":0,"name":"CannotChain","type":"FLAG","value":true}"#,
        );
        let data = template(
            r#"{"flags":0,"keywordFlags":0,"name":"SkillData","type":"LIST","value":{"key":"radius"}}"#,
        );
        let nested = template(
            r#"{"flags":0,"keywordFlags":0,"name":"MinionModifier","type":"LIST","value":{"mod":{"flags":0,"keywordFlags":0,"name":"Life","type":"INC"}}}"#,
        );
        let got = [flag, data, nested]
            .map(|t| encode(&instantiate(&t, ModValue::Number(2.5), &source, None).unwrap()));
        assert_eq!(
            got,
            [
                r#"{"flags":0,"keywordFlags":0,"name":"CannotChain","source":"Skill:X","type":"FLAG","value":2.5}"#,
                r#"{"flags":0,"keywordFlags":0,"name":"SkillData","source":"Skill:X","type":"LIST","value":{"key":"radius","value":2.5}}"#,
                r#"{"flags":0,"keywordFlags":0,"name":"MinionModifier","source":"Skill:X","type":"LIST","value":{"mod":{"flags":0,"keywordFlags":0,"name":"Life","source":"Skill:X","type":"INC","value":2.5}}}"#,
            ]
        );
    }

    #[test]
    fn instantiate_appends_the_added_tag_and_needs_a_type() {
        let source = Source::new("Skill:X");
        let life = template(r#"{"flags":0,"keywordFlags":0,"name":"Life","type":"BASE"}"#);
        let tagged = instantiate(
            &life,
            ModValue::Number(1.0),
            &source,
            Some(&parent_absent_tag()),
        )
        .unwrap();
        assert_eq!(
            encode(&tagged),
            r##"{"#1":{"actor":"parent","neg":true,"type":"ActorCondition"},"flags":0,"keywordFlags":0,"name":"Life","source":"Skill:X","type":"BASE","value":1}"##
        );
        let untyped = template(r#"{"flags":0,"keywordFlags":0,"name":"Life"}"#);
        assert_eq!(
            instantiate(&untyped, ModValue::Number(1.0), &source, None),
            None
        );
    }

    #[test]
    fn merge_scales_a_mod_by_the_charge_multiplier_of_its_scalar() {
        let flicker = DATA.skill("FlickerStrikePlayer").unwrap().unwrap();
        let merged = |multiplier| {
            let mut sink = Kept {
                multiplier,
                ..Kept::default()
            };
            let of = instance(&flicker, 1.0);
            merge(of, Sets::All, &[], &mut sink, &mut Unsupported::default()).unwrap();
            sink
        };
        let (plain, doubled) = (merged(0.0), merged(100.0));
        assert!(
            plain
                .asked
                .iter()
                .any(|var| var == "ConsumedPowerChargeEffect")
        );
        let changed: Vec<_> = plain
            .mods
            .iter()
            .zip(&doubled.mods)
            .filter(|(a, b)| a != b)
            .collect();
        assert!(!changed.is_empty());
        for (a, b) in changed {
            let (ModValue::Number(a), ModValue::Number(b)) = (&a.value, &b.value) else {
                panic!("{a:?} {b:?}");
            };
            assert_eq!(*b, 2.0 * a);
        }
    }

    #[test]
    fn merge_scales_pinnacle_of_power_damage_by_the_consumed_power_charge_effect() {
        let pinnacle = DATA.skill("PinnacleOfPowerPlayer").unwrap().unwrap();
        let damage = |multiplier| {
            let mut sink = Kept {
                multiplier,
                ..Kept::default()
            };
            let of = instance(&pinnacle, 20.0);
            merge(of, Sets::All, &[], &mut sink, &mut Unsupported::default()).unwrap();
            let name = tc_core::model::ModName::from_pob("Damage");
            let found = sink.mods.iter().find(|m| m.name == name).unwrap();
            assert!(
                sink.asked
                    .iter()
                    .any(|var| var == "ConsumedPowerChargeEffect")
            );
            found.value.clone()
        };
        assert_eq!(damage(0.0), ModValue::Number(15.0));
        assert_eq!(damage(25.0), ModValue::Number(15.0 * 1.25));
    }

    #[test]
    fn merge_gives_each_mod_of_a_flag_group_the_value_true() {
        let parry = DATA.skill("ParryPlayer").unwrap().unwrap();
        let mut sink = Kept::default();
        let mut unsupported = Unsupported::default();
        merge(
            instance(&parry, 1.0),
            Sets::All,
            &[],
            &mut sink,
            &mut unsupported,
        )
        .unwrap();
        assert_eq!(unsupported.0, Vec::<&str>::new());
        let value = |name: &str| {
            let name = ModName::from_pob(name);
            let found = sink.mods.iter().find(|m| m.name == name).unwrap();
            found.value.clone()
        };
        assert_eq!(value("CannotEvade"), ModValue::Bool(true));
        assert_eq!(value("CanParry"), ModValue::Bool(true));
        assert_eq!(value("DamageTaken"), ModValue::Number(50.0));
        let mut beside = parry.clone();
        let fireball = DATA.skill("FireballPlayer").unwrap().unwrap();
        beside.stat_sets = Box::new([fireball.stat_sets[0].clone(), parry.stat_sets[0].clone()]);
        let mut sink = Kept::default();
        merge(
            instance(&beside, 1.0),
            Sets::Chosen(0),
            &[],
            &mut sink,
            &mut unsupported,
        )
        .unwrap();
        let names: Vec<_> = sink.mods.iter().map(|m| m.name.clone()).collect();
        assert!(
            names.contains(&ModName::from_pob("CannotEvade")),
            "{names:?}"
        );
        assert!(!names.contains(&ModName::from_pob("CanParry")), "{names:?}");
    }

    #[test]
    fn merge_tags_a_copied_entry_of_a_not_minion_stat() {
        let armour = DATA.skill("ArcticArmourPlayer").unwrap().unwrap();
        let mut sink = Kept::default();
        let of = instance(&armour, 1.0);
        merge(of, Sets::All, &[], &mut sink, &mut Unsupported::default()).unwrap();
        let tag = parent_absent_tag();
        let tagged: Vec<_> = sink.mods.iter().filter(|m| m.tags.contains(&tag)).collect();
        assert!(!tagged.is_empty(), "{:?}", sink.mods);
        for m in tagged {
            assert_eq!(m.source, Some(Source::new("Skill:ArcticArmourPlayer")));
        }
    }

    #[test]
    fn merge_of_a_chosen_set_takes_only_the_global_effects_of_the_others() {
        let mut fireball = DATA.skill("FireballPlayer").unwrap().unwrap();
        let mut other = fireball.stat_sets[0].clone();
        let global = modifier(
            r##"{"#1":{"effectName":"X","effectType":"Buff","type":"GlobalEffect"},"flags":0,"keywordFlags":0,"name":"Life","type":"BASE","value":1}"##,
        );
        let local =
            modifier(r#"{"flags":0,"keywordFlags":0,"name":"Mana","type":"BASE","value":1}"#);
        other.base_mods = Box::new([local.clone(), global.clone()]);
        fireball.stat_sets = Box::new([fireball.stat_sets[0].clone(), other]);
        let merged = |sets| {
            let mut sink = Kept::default();
            let of = instance(&fireball, 1.0);
            merge(of, sets, &[], &mut sink, &mut Unsupported::default()).unwrap();
            sink.mods
        };
        let chosen = merged(Sets::Chosen(0));
        assert!(chosen.contains(&global) && !chosen.contains(&local));
        let first = merged(Sets::Chosen(0)).len();
        let all = merged(Sets::All);
        assert!(all.contains(&local) && all.len() > first);
        assert_eq!(merged(Sets::Chosen(9)), all);
    }

    #[test]
    fn merge_notes_two_stats_of_a_set_writing_different_skill_data_to_one_key() {
        let earthquake = DATA.skill("EarthquakePlayer").unwrap().unwrap();
        let noted = |extra: &[(Box<str>, f64)]| {
            let mut unsupported = Unsupported::default();
            let of = instance(&earthquake, 1.0);
            merge(
                of,
                Sets::Chosen(1),
                extra,
                &mut Kept::default(),
                &mut unsupported,
            )
            .unwrap();
            unsupported.0
        };
        assert_eq!(noted(&[]), [STAT_SET_WRITE_ORDER]);
        let equal = [("active_skill_base_area_of_effect_radius".into(), -6.0)];
        assert_eq!(noted(&equal), [] as [&str; 0]);
    }

    #[test]
    fn merge_adds_extra_stats_and_notes_a_set_without_instance_stats() {
        let fireball = DATA.skill("FireballPlayer").unwrap().unwrap();
        let extra = [("base_skill_effect_duration".into(), 1500.0)];
        let mut sink = Kept::default();
        let of = instance(&fireball, 1.0);
        merge(
            of,
            Sets::Chosen(0),
            &extra,
            &mut sink,
            &mut Unsupported::default(),
        )
        .unwrap();
        let duration = modifier(
            r#"{"flags":0,"keywordFlags":0,"name":"SkillData","source":"Skill:FireballPlayer","type":"LIST","value":{"key":"duration","value":1.5}}"#,
        );
        assert!(sink.mods.contains(&duration), "{:?}", sink.mods);
        let mut unsupported = Unsupported::default();
        let mut of = instance(&fireball, 1.0);
        of.instance.quality = f64::NAN;
        merge(of, Sets::All, &[], &mut Kept::default(), &mut unsupported).unwrap();
        assert_eq!(unsupported.0, ["skills.instance_stats"]);
    }
}
