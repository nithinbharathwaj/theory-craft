// Behaviour reference: Modules/ModParser.lua parseMod, "Combine flags and tags" and "Generate
// modifier list" to its final return (lines 7175-7291) @ 60e8e7c4

use std::borrow::Cow;

use tc_core::canon::CanonValue;
use tc_core::model::{
    ActorLink, HiddenTags, KeywordFlags, LuaTable, ModFlags, ModKind, ModName, ModValue, Modifier,
    OneOrList, TableKey, Tag, TagKind,
};
use tc_core::{ParseResult, RequestBudget};
use tc_data::{Fragment, Misc, ParserTables, TagSpec};

use crate::handlers::skill_type_tag;
use crate::line::LineBuf;
use crate::pipeline::{Scanned, Stop, mod_bytes};
use crate::tag::tag;

/// What a form's value logic hands assembly: PoB's `modName`, `modType`, `modValue`,
/// `modSuffix` and `modExtraTags` after the form's branch.
pub(crate) struct Formed<'r> {
    pub(crate) names: Cow<'r, OneOrList<ModName>>,
    /// The fields of the `modName` table, merged first; `None` when it is a string.
    pub(crate) name_fragment: Option<Cow<'r, Fragment>>,
    pub(crate) kinds: PerMod<ModKind>,
    /// `None` is a `nil` value, which no mod can hold.
    pub(crate) values: PerMod<Option<ModValue>>,
    pub(crate) suffix: Option<&'r str>,
    /// `modExtraTags`, merged last.
    pub(crate) extra_tags: Option<Fragment>,
    /// What `modFlag or { … }` gives when no flag phrase matched.
    pub(crate) default_mod_flag: Option<Fragment>,
}

impl<'r> Formed<'r> {
    /// Mods of `names`, all of `kind` and `value`, with nothing else.
    pub(crate) fn new(
        names: Cow<'r, OneOrList<ModName>>,
        kind: ModKind,
        value: Option<ModValue>,
    ) -> Self {
        Self {
            names,
            name_fragment: None,
            kinds: PerMod::All(kind),
            values: PerMod::All(value),
            suffix: None,
            extra_tags: None,
            default_mod_flag: None,
        }
    }
}

/// A mod field PoB sets once for every mod, or as a table read by the mod's index.
pub(crate) enum PerMod<T> {
    /// The same for every mod.
    All(T),
    /// The `i`-th for the `i`-th mod.
    Each(Vec<T>),
}

impl<T> PerMod<T> {
    /// `type(t) == "table" and t[i] or t`; `None` where PoB falls back to the whole table,
    /// which no mod field can hold.
    fn at(&self, index: usize) -> Option<&T> {
        match self {
            Self::All(value) => Some(value),
            Self::Each(values) => values.get(index),
        }
    }
}

/// The flags, tags and `misc` of every fragment of a line, merged in PoB's order.
#[derive(Debug)]
struct Merged<'f> {
    flags: ModFlags,
    keyword_flags: KeywordFlags,
    tags: Vec<&'f Tag>,
    per_mod: Option<&'f [Box<[Tag]>]>,
    misc: Misc,
}

impl<'f> Merged<'f> {
    /// Merges `fragments` in order, as PoB's loop over
    /// `{ modName, preFlag, modFlag, modTag, modTag2, skillTag, modExtraTags }` does, skipping the
    /// `nil` ones: later per-mod tags replace earlier ones, later `misc` fields win.
    fn new(fragments: impl IntoIterator<Item = &'f Fragment>) -> Self {
        let mut merged = Self {
            flags: ModFlags::empty(),
            keyword_flags: KeywordFlags::empty(),
            tags: Vec::new(),
            per_mod: None,
            misc: Misc::default(),
        };
        for fragment in fragments {
            merged.flags |= fragment.flags;
            merged.keyword_flags |= fragment.keyword_flags;
            match &fragment.tags {
                TagSpec::None => {}
                TagSpec::One(tag) => merged.tags.push(tag),
                TagSpec::List(tags) => merged.tags.extend(tags.iter()),
                TagSpec::PerMod(per_mod) => merged.per_mod = Some(per_mod),
            }
            overlay(&mut merged.misc, &fragment.misc);
        }
        merged
    }
}

fn overlay(misc: &mut Misc, over: &Misc) {
    fn set<T: Clone>(slot: &mut Option<T>, over: &Option<T>) {
        if over.is_some() {
            slot.clone_from(over);
        }
    }
    set(&mut misc.mod_suffix, &over.mod_suffix);
    set(&mut misc.add_to_aura, &over.add_to_aura);
    set(&mut misc.only_add_to_banners, &over.only_add_to_banners);
    set(&mut misc.new_aura, &over.new_aura);
    set(&mut misc.new_aura_only_allies, &over.new_aura_only_allies);
    set(&mut misc.add_to_minion, &over.add_to_minion);
    set(&mut misc.add_to_minion_tag, &over.add_to_minion_tag);
    set(&mut misc.player_tag, &over.player_tag);
    set(&mut misc.player_tag_list, &over.player_tag_list);
    set(&mut misc.add_to_skill, &over.add_to_skill);
    set(&mut misc.apply_to_enemy, &over.apply_to_enemy);
    set(&mut misc.actor_enemy, &over.actor_enemy);
}

/// PoB's answer from the scans and the form's values: one mod per name, and the line left over
/// unless it is only whitespace, each mod wrapped as `misc` asks; `tables` holds the globals the
/// wrappers read.
pub(crate) fn assemble(
    tables: &ParserTables,
    scanned: &Scanned<'_>,
    formed: &Formed<'_>,
    budget: &mut RequestBudget,
) -> Result<ParseResult, Stop> {
    let fragments = [
        formed.name_fragment.as_deref(),
        scanned.pre_flag.as_deref(),
        scanned.mod_flag.or(formed.default_mod_flag.as_ref()),
        scanned.mod_tag.as_deref(),
        scanned.mod_tag2.as_deref(),
        scanned.skill,
        formed.extra_tags.as_ref(),
    ];
    let merged = Merged::new(fragments.into_iter().flatten());
    let names: &[ModName] = match &*formed.names {
        OneOrList::One(name) => std::slice::from_ref(name),
        OneOrList::List(names) => names,
    };
    let suffix = (formed.suffix)
        .or(merged.misc.mod_suffix.as_deref())
        .unwrap_or_default();
    let mut mods = Vec::new();
    for (index, name) in names.iter().enumerate() {
        let modifier = Modifier {
            name: suffixed(name, suffix, budget)?,
            kind: *formed.kinds.at(index).ok_or(Stop::Unanswered)?,
            value: (formed.values.at(index).cloned().flatten()).ok_or(Stop::Unanswered)?,
            flags: merged.flags,
            keyword_flags: merged.keyword_flags,
            source: None,
            tags: tags(&merged, index)?,
            hidden_tags: HiddenTags::default(),
            source_slot: None,
        };
        budget.reserve_bytes(mod_bytes(&modifier))?;
        mods.push(modifier);
    }
    if !mods.is_empty() {
        mods = wrap(&merged.misc, mods, tables)?;
        for modifier in &mods {
            budget.reserve_bytes(mod_bytes(modifier))?;
        }
    }
    Ok(ParseResult {
        mods: Some(mods),
        extra: final_extra(&scanned.line, budget)?,
    })
}

/// PoB's special handling of `misc`: the first wrapper that applies wraps every mod in a LIST
/// mod holding it as `value.mod`.
fn wrap(misc: &Misc, mods: Vec<Modifier>, tables: &ParserTables) -> Result<Vec<Modifier>, Stop> {
    let truthy = |flag: Option<bool>| flag == Some(true);
    if truthy(misc.add_to_aura) {
        let tags = if truthy(misc.only_add_to_banners) {
            let planted = [
                ("type", CanonValue::Str("Condition".into())),
                ("var", CanonValue::Str("BannerPlanted".into())),
            ];
            let banner = skill_type_tag("Banner", tables).map_err(|_| Stop::Unanswered)?;
            vec![tag(planted)?, banner]
        } else {
            Vec::new()
        };
        mods.into_iter()
            .map(|effect| wrapper("ExtraAuraEffect", nested(effect), tags.clone()))
            .collect()
    } else if truthy(misc.new_aura) {
        mods.into_iter()
            .map(|mut effect| {
                let tags = std::mem::take(&mut effect.tags).into_vec();
                let mut table = nested(effect);
                if let Some(only) = misc.new_aura_only_allies {
                    let key = TableKey::Str("onlyAllies".into());
                    table
                        .insert(key, ModValue::Bool(only))
                        .map_err(|_| Stop::Unanswered)?;
                }
                wrapper("ExtraAura", table, tags)
            })
            .collect()
    } else if truthy(misc.add_to_minion) {
        let minion = misc.player_tag.iter().chain(&misc.add_to_minion_tag);
        let tags: Vec<Tag> = minion.chain(player_list(misc)).cloned().collect();
        mods.into_iter()
            .map(|effect| wrapper("MinionModifier", nested(effect), tags.clone()))
            .collect()
    } else if let Some(skill) = &misc.add_to_skill {
        mods.into_iter()
            .map(|effect| wrapper("ExtraSkillMod", nested(effect), vec![skill.clone()]))
            .collect()
    } else if truthy(misc.apply_to_enemy) {
        let tags: Vec<Tag> = misc
            .player_tag
            .iter()
            .chain(player_list(misc))
            .cloned()
            .collect();
        mods.into_iter()
            .map(|mut effect| {
                if truthy(misc.actor_enemy)
                    && let Some(first) = effect.tags.first_mut()
                {
                    against_enemy(first)?;
                }
                wrapper("EnemyModifier", nested(effect), tags.clone())
            })
            .collect()
    } else {
        Ok(mods)
    }
}

fn player_list(misc: &Misc) -> &[Tag] {
    misc.player_tag_list.as_deref().unwrap_or_default()
}

/// `{ mod = effect }`.
fn nested(effect: Modifier) -> LuaTable {
    let mut table = LuaTable::new();
    table.set_nested_mod(Some(effect));
    table
}

/// `mod(name, "LIST", table, unpack(tags))`.
fn wrapper(name: &str, table: LuaTable, tags: Vec<Tag>) -> Result<Modifier, Stop> {
    Ok(Modifier {
        name: ModName::from_pob(name),
        kind: ModKind::List,
        value: ModValue::Table(table),
        flags: ModFlags::empty(),
        keyword_flags: KeywordFlags::empty(),
        source: None,
        tags: tags.into(),
        hidden_tags: HiddenTags::default(),
        source_slot: None,
    })
}

/// `newMod[1]["actor"] = "enemy"`; a tag type the model holds no actor for is unanswered.
fn against_enemy(tag: &mut Tag) -> Result<(), Stop> {
    let actor = match &mut tag.kind {
        TagKind::Condition(condition) => &mut condition.actor,
        TagKind::ActorCondition(condition) => &mut condition.actor,
        TagKind::Multiplier(multiplier) => &mut multiplier.actor,
        TagKind::MultiplierThreshold(threshold) => &mut threshold.actor,
        TagKind::PerStat(per_stat) => &mut per_stat.actor,
        TagKind::PercentStat(percent) => &mut percent.actor,
        _ => return Err(Stop::Unanswered),
    };
    *actor = Some(ActorLink::Enemy);
    Ok(())
}

/// `name .. suffix`, interned with the budget when the suffix is not empty.
fn suffixed(name: &ModName, suffix: &str, budget: &mut RequestBudget) -> Result<ModName, Stop> {
    if suffix.is_empty() {
        return Ok(name.clone());
    }
    let joined = format!("{}{suffix}", name.to_pob());
    Ok(ModName::intern(&joined, budget)?)
}

/// The merged tags, then the mod's own per-mod tag: PoB's `t_insert(modList[i],
/// unpack(modTagList[i]))` raises unless it holds exactly one.
fn tags(merged: &Merged<'_>, index: usize) -> Result<Box<[Tag]>, Stop> {
    let own = match merged.per_mod.and_then(|per_mod| per_mod.get(index)) {
        None => None,
        Some(own) => match &**own {
            [tag] => Some(tag),
            _ => return Err(Stop::Unanswered),
        },
    };
    Ok(merged.tags.iter().copied().chain(own).cloned().collect())
}

/// `line:match("%S") and line`: the line, unless every byte is C whitespace.
fn final_extra(line: &LineBuf, budget: &mut RequestBudget) -> Result<Option<Box<str>>, Stop> {
    let original = line.original();
    if original
        .iter()
        .all(|&byte| byte == b' ' || (b'\t'..=b'\r').contains(&byte))
    {
        return Ok(None);
    }
    let extra = str::from_utf8(original).map_err(|_| Stop::Unanswered)?;
    budget.reserve_bytes(extra.len())?;
    Ok(Some(extra.into()))
}

#[cfg(test)]
mod tests {
    use tc_core::budget::{BudgetLimits, Counter};
    use tc_core::canon;
    use tc_data::NameEntry;
    use tc_luapat::Search;

    use super::*;
    use crate::handlers::Bound;
    use crate::pipeline::{Order, parse_mod};
    use crate::testing::{answer, list_mod, parse, rules, table};
    use crate::{Error, Rules};

    fn tag(var: &str) -> Tag {
        let text = format!(r#"{{"type":"Condition","var":"{var}"}}"#);
        Tag::try_from(&canon::decode(text.as_bytes()).unwrap()).unwrap()
    }

    fn tagged(tags: TagSpec, misc: Misc) -> Fragment {
        Fragment {
            tags,
            misc,
            ..Fragment::default()
        }
    }

    fn suffix(text: &str) -> Misc {
        Misc {
            mod_suffix: Some(text.into()),
            ..Misc::default()
        }
    }

    fn minion(add: bool) -> Misc {
        Misc {
            add_to_minion: Some(add),
            ..Misc::default()
        }
    }

    fn names(names: &[&str], fragment: Fragment) -> NameEntry {
        let names = names.iter().map(|name| ModName::from_pob(name)).collect();
        NameEntry {
            names: OneOrList::List(names),
            fragment,
        }
    }

    fn inc(name: &str, tags: &[Tag]) -> Modifier {
        let mut modifier = list_mod(name, ModKind::Inc, ModValue::Number(10.0));
        modifier.tags = tags.into();
        modifier
    }

    #[test]
    fn assemble_merges_fragments_in_pob_order_and_the_last_misc_wins() {
        let mut rules = rules();
        let pre = Fragment {
            flags: ModFlags::from_bits_retain(2),
            ..tagged(TagSpec::One(tag("A")), suffix("X"))
        };
        rules.pre_flags = table(vec![("^hits ", Bound::Static(pre))], Search::Pattern);
        let axes = Fragment {
            flags: ModFlags::from_bits_retain(4),
            keyword_flags: KeywordFlags::from_bits_retain(8),
            ..tagged(
                TagSpec::List(Box::from([tag("B"), tag("C")])),
                Misc::default(),
            )
        };
        rules.mod_flags = table(vec![("with axes", axes)], Search::Plain);
        let life = tagged(TagSpec::One(tag("D")), suffix("Y"));
        rules.mod_tags = table(
            vec![(" on full life", Bound::Static(life))],
            Search::Pattern,
        );
        let damage = names(&["Damage"], tagged(TagSpec::One(tag("N")), Misc::default()));
        rules.mod_names = table(vec![("damage", damage)], Search::Plain);
        let mut want = inc(
            "DamageY",
            &[tag("N"), tag("A"), tag("B"), tag("C"), tag("D")],
        );
        want.flags = ModFlags::from_bits_retain(6);
        want.keyword_flags = KeywordFlags::from_bits_retain(8);
        let line = "Hits 10% increased Damage with Axes on Full Life";
        assert_eq!(parse(&rules, line), answer(Some(vec![want]), None));
        let extra = Some("  and more ");
        let and_more = "10% increased Damage and more";
        assert_eq!(
            parse(&rules, and_more),
            answer(Some(vec![inc("Damage", &[tag("N")])]), extra)
        );
    }

    /// Rules whose pre-flag `^w ` sets `misc` and whose tag ` not` clears `addToMinion`.
    fn wrapping(misc: Misc) -> Rules {
        let mut rules = rules();
        let pre = tagged(TagSpec::One(tag("A")), misc);
        rules.pre_flags = table(vec![("^w ", Bound::Static(pre))], Search::Pattern);
        let not = tagged(TagSpec::None, minion(false));
        rules.mod_tags = table(vec![(" not", Bound::Static(not))], Search::Pattern);
        let none = names(&[], Fragment::default());
        rules.mod_names = table(vec![("damage", name_one()), ("zero", none)], Search::Plain);
        rules
    }

    fn wrapped(name: &str, table: LuaTable, tags: &[Tag]) -> Option<ParseResult> {
        let mut modifier = list_mod(name, ModKind::List, ModValue::Table(table));
        modifier.tags = tags.into();
        answer(Some(vec![modifier]), None)
    }

    fn effect(tags: &[Tag]) -> LuaTable {
        nested(inc("Damage", tags))
    }

    #[test]
    fn assemble_wraps_by_the_first_misc_wrapper_that_applies() {
        let line = "W 10% increased Damage";
        let aura = Misc {
            add_to_aura: Some(true),
            add_to_minion: Some(true),
            ..Misc::default()
        };
        let got = parse(&wrapping(aura.clone()), line);
        assert_eq!(got, wrapped("ExtraAuraEffect", effect(&[tag("A")]), &[]));
        let banners = Misc {
            only_add_to_banners: Some(true),
            ..aura
        };
        let mut banner_rules = wrapping(banners);
        assert_eq!(parse(&banner_rules, line), None);
        let skill_types = [("Banner".into(), 89)].into_iter().collect();
        (banner_rules.tables.enums).insert("SkillType".into(), skill_types);
        let lua = |tag: &str| Tag::try_from(&canon::decode(tag.as_bytes()).unwrap()).unwrap();
        let planted = lua(r#"{"type":"Condition","var":"BannerPlanted"}"#);
        let banner = lua(r#"{"skillType":89,"type":"SkillType"}"#);
        assert_eq!(
            parse(&banner_rules, line),
            wrapped("ExtraAuraEffect", effect(&[tag("A")]), &[planted, banner])
        );
        let new_aura = Misc {
            new_aura: Some(true),
            new_aura_only_allies: Some(false),
            ..Misc::default()
        };
        let mut table = effect(&[]);
        table
            .insert(TableKey::Str("onlyAllies".into()), ModValue::Bool(false))
            .unwrap();
        assert_eq!(
            parse(&wrapping(new_aura), line),
            wrapped("ExtraAura", table, &[tag("A")])
        );
        let minion = Misc {
            player_tag: Some(tag("P")),
            add_to_minion_tag: Some(tag("M")),
            player_tag_list: Some(Box::from([tag("L")])),
            ..minion(true)
        };
        let want = wrapped(
            "MinionModifier",
            effect(&[tag("A")]),
            &[tag("P"), tag("M"), tag("L")],
        );
        assert_eq!(parse(&wrapping(minion.clone()), line), want);
        assert_eq!(
            parse(&wrapping(minion.clone()), "W 10% increased Damage not"),
            answer(Some(vec![inc("Damage", &[tag("A")])]), None)
        );
        assert_eq!(
            parse(&wrapping(minion), "W 10% increased Zero"),
            answer(Some(vec![]), None)
        );
        let skill = Misc {
            add_to_skill: Some(tag("S")),
            ..Misc::default()
        };
        assert_eq!(
            parse(&wrapping(skill), line),
            wrapped("ExtraSkillMod", effect(&[tag("A")]), &[tag("S")])
        );
    }

    #[test]
    fn assemble_apply_to_enemy_sets_the_enemy_actor_on_the_first_tag() {
        let line = "W 10% increased Damage";
        let enemy = Misc {
            apply_to_enemy: Some(true),
            actor_enemy: Some(true),
            player_tag: Some(tag("P")),
            ..Misc::default()
        };
        let mut against = tag("A");
        against_enemy(&mut against).unwrap();
        assert!(
            matches!(&against.kind, TagKind::Condition(c) if c.actor == Some(ActorLink::Enemy))
        );
        let want = wrapped("EnemyModifier", effect(&[against]), &[tag("P")]);
        assert_eq!(parse(&wrapping(enemy.clone()), line), want);
        let plain = Misc {
            actor_enemy: None,
            ..enemy
        };
        assert_eq!(
            parse(&wrapping(plain), line),
            wrapped("EnemyModifier", effect(&[tag("A")]), &[tag("P")])
        );
    }

    fn name_one() -> NameEntry {
        names(&["Damage"], Fragment::default())
    }

    #[test]
    fn assemble_per_mod_tags_append_exactly_one_tag_to_their_mod() {
        let mut rules = rules();
        let per_mod = |tags: Vec<Box<[Tag]>>| {
            Bound::Static(tagged(TagSpec::PerMod(tags.into()), Misc::default()))
        };
        let tags = vec![
            (" one", per_mod(vec![Box::from([tag("X")])])),
            (" none", per_mod(vec![Box::default()])),
            (" two", per_mod(vec![Box::from([tag("X"), tag("Y")])])),
        ];
        rules.mod_tags = table(tags, Search::Pattern);
        let both = names(&["Life", "Mana"], Fragment::default());
        rules.mod_names = table(vec![("both", both)], Search::Plain);
        let want = vec![inc("Life", &[tag("X")]), inc("Mana", &[])];
        assert_eq!(
            parse(&rules, "10% increased Both one"),
            answer(Some(want), None)
        );
        assert_eq!(parse(&rules, "10% increased Both none"), None);
        assert_eq!(parse(&rules, "10% increased Both two"), None);
    }

    #[test]
    fn assemble_suffixed_name_charges_its_bytes_and_fails_one_byte_short() {
        let text = "10% increased Damage on Full Life";
        let run = |misc: Misc, budget: &mut RequestBudget| {
            let mut rules = rules();
            let life = Bound::Static(tagged(TagSpec::None, misc));
            rules.mod_tags = table(vec![(" on full life", life)], Search::Pattern);
            parse_mod(&rules, text, Order::First, budget)
        };
        let reserved = |modifier: &Modifier| 2 * u64::try_from(mod_bytes(modifier)).unwrap();
        let plain = inc("Damage", &[]);
        let mut budget = RequestBudget::default();
        let got = run(Misc::default(), &mut budget).unwrap();
        assert_eq!(got, answer(Some(vec![plain.clone()]), None));
        let scan_bytes = budget.used(Counter::Memory) - reserved(&plain);
        let want = inc("DamageOnFullLife", &[]);
        let mut budget = RequestBudget::default();
        let got = run(suffix("OnFullLife"), &mut budget).unwrap();
        assert_eq!(got, answer(Some(vec![want.clone()]), None));
        let name_bytes = u64::try_from("DamageOnFullLife".len()).unwrap();
        let used = scan_bytes + name_bytes + reserved(&want);
        assert_eq!(budget.used(Counter::Memory), used);
        let limits = BudgetLimits::default().with(Counter::Memory, scan_bytes + name_bytes - 1);
        let got = run(suffix("OnFullLife"), &mut RequestBudget::new(limits));
        assert!(
            matches!(got, Err(Error::Budget(e)) if e.counter == Counter::Memory),
            "{got:?}"
        );
    }
}
