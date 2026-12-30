// Behaviour reference: src/Classes/PartyTab.lua PartyTabClass:ParseBuffs § the buff lists and
// their labels (lines 793-981), PartyTabClass:Load (lines 524-535) @ 868135ae

use std::collections::BTreeMap;

use tc_core::calc::pob_math::lua::{Scalar, tonumber};
use tc_core::model::Modifier;

use super::Unreadable;
use super::formatted::{FlagNames, FormattedMod, TagField};
use super::text::{is_alnum, lua_fields, match_name_then};

/// Which buff list a text fills: PoB's `buffType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BuffType {
    Aura,
    Curse,
    Warcry,
    Link,
}

/// An entry's `effectMult`: `tonumber` of its effect line, nil when that fails, or the effect
/// text of an `otherEffects` line.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Effect {
    Nil,
    Number(f64),
    Text(Box<str>),
}

impl Effect {
    fn of(line: &str) -> Self {
        tonumber(Scalar::String(line.as_bytes())).map_or(Self::Nil, Self::Number)
    }

    /// The number Lua's arithmetic reads; `None` where it raises.
    pub(crate) fn number(&self) -> Option<f64> {
        match self {
            Self::Nil => None,
            Self::Number(number) => Some(*number),
            Self::Text(text) => tonumber(Scalar::String(text.as_bytes())),
        }
    }

    /// `self < other`; `Err` where Lua raises.
    fn less(&self, other: &Self) -> Result<bool, Unreadable> {
        match (self, other) {
            (Self::Number(a), Self::Number(b)) => Ok(a < b),
            (Self::Text(a), Self::Text(b)) => Ok(a.as_bytes() < b.as_bytes()),
            _ => Err(Unreadable),
        }
    }
}

/// One named entry of a group: its effect, whether a mark, and its mods the model holds.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct AllyBuff {
    pub(crate) effect: Effect,
    pub(crate) mark: bool,
    pub(crate) mods: Vec<Modifier>,
}

impl AllyBuff {
    fn new(effect: Effect, mark: bool) -> Self {
        Self {
            effect,
            mark,
            mods: Vec::new(),
        }
    }
}

/// The entries of one mod type: by name, and the `Vaal` subgroup.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Group {
    pub(crate) named: BTreeMap<String, AllyBuff>,
    pub(crate) vaal: BTreeMap<String, AllyBuff>,
}

/// A group's key: a `GlobalEffect`'s `effectType`, which may be `true`, or a list's own type.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum GroupKey {
    Name(String),
    True,
}

impl GroupKey {
    fn name(name: &str) -> Self {
        Self::Name(name.to_owned())
    }

    /// Whether a `GlobalEffect` tag no longer changes the mod type.
    fn sticky(key: Option<&Self>) -> bool {
        matches!(key, Some(Self::Name(name)) if ["Link", "Warcry", "otherEffects"].contains(&name.as_str()))
    }
}

/// One of the party actor's buff lists: its groups by mod type, the curse limit, and whether a
/// mod the model cannot hold was left out.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct BuffList {
    groups: BTreeMap<GroupKey, Group>,
    limit: Option<f64>,
    pub(crate) untyped: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    CurseLimit,
    Name,
    Effect,
    IsMark,
    Stats,
}

/// What `ParseBuffs` carries from line to line.
struct Cursor {
    mode: Mode,
    name: Option<String>,
    effect: Effect,
    mark: bool,
    mod_type: Option<GroupKey>,
}

/// What a read needs besides the text: the flag tables, and the data's skill ids, ascending.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ReadWith<'a> {
    pub(crate) flags: FlagNames<'a>,
    pub(crate) skills: &'a [&'a str],
}

impl BuffList {
    /// The group of mod type `name`.
    pub(crate) fn group(&self, name: &str) -> Option<&Group> {
        self.groups.get(&GroupKey::name(name))
    }

    /// `ParseBuffs(list, text, kind, label)`: the text's entries added to the list, then the
    /// label PoB builds from the whole list. `Err` where either raises.
    pub(crate) fn read(
        &mut self,
        text: &str,
        kind: BuffType,
        with: ReadWith<'_>,
    ) -> Result<(), Unreadable> {
        let mut cursor = Cursor {
            mode: if kind == BuffType::Curse {
                Mode::CurseLimit
            } else {
                Mode::Name
            },
            name: None,
            effect: Effect::Nil,
            mark: false,
            mod_type: Some(GroupKey::name(match kind {
                BuffType::Link => "Link",
                BuffType::Warcry => "Warcry",
                BuffType::Aura | BuffType::Curse => "Unknown",
            })),
        };
        for line in lua_fields(text, '\n') {
            if line != "---" && line.contains("---") {
                continue;
            }
            match cursor.mode {
                Mode::CurseLimit if !line.is_empty() => {
                    self.groups.remove(&GroupKey::name("limit"));
                    self.limit = tonumber(Scalar::String(line.as_bytes()));
                    cursor.mode = Mode::Name;
                }
                Mode::Name if !line.is_empty() => {
                    cursor.name = Some(line.replace("_Debuff", ""));
                    cursor.effect = Effect::Number(0.0);
                    if line == "extraAura" || line == "otherEffects" {
                        cursor.mod_type = Some(GroupKey::name(line));
                        cursor.mode = Mode::Stats;
                    } else {
                        cursor.mod_type = Some(GroupKey::name("Unknown"));
                        cursor.mode = Mode::Effect;
                    }
                }
                Mode::Effect => {
                    cursor.effect = Effect::of(line);
                    cursor.mode = if kind == BuffType::Curse {
                        Mode::IsMark
                    } else {
                        Mode::Stats
                    };
                }
                Mode::IsMark => {
                    cursor.mark = line == "true";
                    cursor.mode = Mode::Stats;
                }
                _ if line == "---" => cursor.mode = Mode::Name,
                _ => self.stat_line(line, kind, with, &mut cursor)?,
            }
        }
        self.check_label(kind)
    }

    fn stat_line(
        &mut self,
        line: &str,
        kind: BuffType,
        with: ReadWith<'_>,
        cursor: &mut Cursor,
    ) -> Result<(), Unreadable> {
        if !line.contains('|')
            || cursor.name.as_deref() == Some("SKIP")
            || line.contains("MinionModifier|LIST")
        {
            return Ok(());
        }
        let mut line = line;
        if cursor.mod_type == Some(GroupKey::name("otherEffects")) {
            let (name, (effect, rest)) =
                match_name_then(line, b" '", b'|', effect_then_rest).ok_or(Unreadable)?;
            cursor.name = Some(name.to_owned());
            cursor.effect = Effect::Text(effect.into());
            line = rest;
        }
        let Some(mut read) = FormattedMod::read(line, with.flags) else {
            return Ok(());
        };
        let global = TagField::Str("GlobalEffect".to_owned());
        for tag in &read.tags {
            if tag.get("type") == Some(&global) && !GroupKey::sticky(cursor.mod_type.as_ref()) {
                cursor.mod_type = match tag.get("effectType") {
                    Some(TagField::Str(name)) => Some(GroupKey::name(name)),
                    Some(TagField::True) => Some(GroupKey::True),
                    Some(TagField::Number(_)) | None => None,
                };
            }
        }
        let key = cursor.mod_type.clone().ok_or(Unreadable)?;
        if key == GroupKey::name("limit") && self.limit.is_some() {
            return Err(Unreadable);
        }
        let name = cursor.name.clone().ok_or(Unreadable)?;
        let group = self.groups.entry(key).or_default();
        let entries = if name.starts_with("Vaal") {
            &mut group.vaal
        } else {
            &mut group.named
        };
        let effect = &cursor.effect;
        let entry = match entries.get(&name) {
            Some(held) if held.effect != *effect && !held.effect.less(effect)? => {
                cursor.name = Some("SKIP".to_owned());
                return Ok(());
            }
            Some(held) if held.effect != *effect => {
                entries.insert(name.clone(), AllyBuff::new(effect.clone(), false));
                entries.get_mut(&name)
            }
            Some(_) => entries.get_mut(&name),
            None => {
                entries.insert(name.clone(), AllyBuff::new(effect.clone(), cursor.mark));
                entries.get_mut(&name)
            }
        };
        let entry = entry.ok_or(Unreadable)?;
        read.source = rewrite_source(read.source, &name, with.skills)?;
        if kind == BuffType::Link {
            read.name = read.name.replace("Parent", "PartyMember");
            let parent = TagField::Str("parent".to_owned());
            for tag in &mut read.tags {
                if tag.get("actor") == Some(&parent) {
                    tag.insert("actor".to_owned(), TagField::Str("partyMembers".to_owned()));
                }
            }
        }
        match read.typed() {
            Ok(modifier) => entry.mods.push(modifier),
            Err(_) => self.untyped = true,
        }
        Ok(())
    }

    /// The label PoB builds after each read: it concatenates the effect of every entry it
    /// lists, and the mods of every `otherEffects` entry, raising on a nil.
    fn check_label(&self, kind: BuffType) -> Result<(), Unreadable> {
        let fine = match kind {
            BuffType::Aura => {
                let aura = self.group("Aura");
                let shadowed =
                    |name: &String| aura.is_some_and(|aura| aura.named.contains_key(name));
                let debuff = self.group("AuraDebuff");
                aura.is_none_or(|aura| {
                    numbered(aura.named.values()) && numbered(aura.vaal.values())
                }) && debuff.is_none_or(|debuff| {
                    let alone = debuff.named.iter().filter(|(name, _)| !shadowed(name));
                    numbered(alone.map(|(_, entry)| entry)) && numbered(debuff.vaal.values())
                }) && self
                    .group("otherEffects")
                    .is_none_or(|other| other.vaal.is_empty())
            }
            BuffType::Curse | BuffType::Warcry | BuffType::Link => {
                let name = match kind {
                    BuffType::Curse => "Curse",
                    BuffType::Warcry => "Warcry",
                    BuffType::Aura | BuffType::Link => "Link",
                };
                self.group(name)
                    .is_none_or(|group| group.vaal.is_empty() && numbered(group.named.values()))
            }
        };
        if fine { Ok(()) } else { Err(Unreadable) }
    }
}

/// Whether no entry's effect is nil.
fn numbered<'e>(mut entries: impl Iterator<Item = &'e AllyBuff>) -> bool {
    entries.all(|entry| entry.effect != Effect::Nil)
}

/// `(%w+)|(.+)` from the start of `text`.
fn effect_then_rest(text: &str) -> Option<(&str, &str)> {
    let run = text.bytes().take_while(|byte| is_alnum(*byte)).count();
    let effect = text.get(..run).filter(|effect| !effect.is_empty())?;
    let rest = text.get(run..)?.strip_prefix('|')?;
    (!rest.is_empty()).then_some((effect, rest))
}

/// The source rewrites: `Item:<n>:<rest>` to `Party - <rest>`, and a `Skill:<id>` whose id the
/// data lacks to the skill of the entry's name, else the bare id. `Err` where PoB raises.
fn rewrite_source(
    source: Option<String>,
    name: &str,
    skills: &[&str],
) -> Result<Option<String>, Unreadable> {
    let mut source = source.ok_or(Unreadable)?;
    if source.contains("Item") {
        source = format!("Party - {}", item_rest(&source).ok_or(Unreadable)?);
    }
    if !source.contains("Skill") {
        return Ok(Some(source));
    }
    let known = |id: &str| skills.binary_search(&id).is_ok();
    let id = source
        .find("Skill:")
        .and_then(|at| source.get(at + "Skill:".len()..))
        .filter(|id| !id.is_empty());
    if id.is_some_and(known) {
        return Ok(Some(source));
    }
    let minimised = minimise(name);
    Ok(if known(&minimised) {
        Some(format!("Skill:{minimised}"))
    } else {
        id.map(str::to_owned)
    })
}

/// `source:match("Item:(%d+):(.+)")`'s second capture.
fn item_rest(source: &str) -> Option<&str> {
    source.match_indices("Item:").find_map(|(at, _)| {
        let after = source.get(at + "Item:".len()..)?;
        let digits = after.bytes().take_while(u8::is_ascii_digit).count();
        let rest = after.get(digits..)?.strip_prefix(':')?;
        (digits > 0 && !rest.is_empty()).then_some(rest)
    })
}

/// `name:gsub(" %l", string.upper):gsub(" ", "")`.
fn minimise(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut after_space = false;
    for c in name.chars() {
        if c == ' ' {
            after_space = true;
            continue;
        }
        out.push(if after_space {
            c.to_ascii_uppercase()
        } else {
            c
        });
        after_space = false;
    }
    out
}

#[cfg(test)]
mod tests {
    use tc_core::canon::CanonValue;
    use tc_core::model::{ModName, ModValue};

    use super::*;

    const ENUMS: CanonValue = CanonValue::Empty;

    fn with(skills: &[&'static str]) -> ReadWith<'static> {
        let skills: &'static [&'static str] = skills.to_vec().leak();
        ReadWith {
            flags: FlagNames::new(&ENUMS),
            skills,
        }
    }

    fn read(kind: BuffType, text: &str) -> Result<BuffList, Unreadable> {
        let mut list = BuffList::default();
        list.read(text, kind, with(&["Hatred"]))?;
        Ok(list)
    }

    fn entry<'l>(list: &'l BuffList, group: &str, name: &str) -> Option<&'l AllyBuff> {
        let group = list.group(group)?;
        group.named.get(name).or_else(|| group.vaal.get(name))
    }

    fn values(entry: &AllyBuff) -> Vec<(String, ModValue)> {
        (entry.mods.iter())
            .map(|m| (m.name.to_pob(), m.value.clone()))
            .collect()
    }

    fn sources(entry: &AllyBuff) -> Vec<Option<String>> {
        (entry.mods.iter())
            .map(|m| m.source.as_ref().map(|s| s.as_str().to_owned()))
            .collect()
    }

    const AURA: &str = "type=GlobalEffect/effectType=Aura";

    #[test]
    fn read_groups_mods_by_their_global_effect_type_and_keeps_the_rest_unknown() {
        let text = format!(
            "Hatred\n120\n10|Skill:Hatred|ColdMin|BASE|-|-|{AURA}\n5|Skill:Hatred|Life|BASE|-|-|-\n---\nPurity\n90\n1|S|Armour|BASE|-|-|-"
        );
        let list = read(BuffType::Aura, &text).unwrap();
        let hatred = entry(&list, "Aura", "Hatred").unwrap();
        assert_eq!(hatred.effect, Effect::Number(120.0));
        let want = [
            ("ColdMin".to_owned(), ModValue::Number(10.0)),
            ("Life".to_owned(), ModValue::Number(5.0)),
        ];
        assert_eq!(values(hatred), want);
        let purity = entry(&list, "Unknown", "Purity").unwrap();
        assert_eq!(purity.effect, Effect::Number(90.0));
    }

    #[test]
    fn read_link_and_warcry_types_stay_until_a_name_line() {
        let list = read(BuffType::Link, "X\n50\n1|S|A|BASE|-|-|-").unwrap();
        assert!(entry(&list, "Unknown", "X").is_some());
        let text = "X\n50\n1|S|A|BASE|-|-|type=GlobalEffect/effectType=Warcry\n1|S|B|BASE|-|-|type=GlobalEffect/effectType=Aura";
        let list = read(BuffType::Warcry, text).unwrap();
        let names: Vec<_> = values(entry(&list, "Warcry", "X").unwrap());
        assert_eq!(names.len(), 2);
        assert!(list.group("Aura").is_none());
    }

    #[test]
    fn read_a_repeated_name_takes_the_larger_effect_and_skips_a_smaller_one() {
        let text = "Hatred\n100\n1|S|A|BASE|-|-|-\n---\nHatred\n150\n2|S|B|BASE|-|-|-\n---\nHatred\n120\n3|S|C|BASE|-|-|-\n---\nHatred\n150\n4|S|D|BASE|-|-|-";
        let list = read(BuffType::Aura, text).unwrap();
        let hatred = entry(&list, "Unknown", "Hatred").unwrap();
        assert_eq!(hatred.effect, Effect::Number(150.0));
        let names: Vec<_> = values(hatred).into_iter().map(|(name, _)| name).collect();
        assert_eq!(names, ["B", "D"]);
    }

    #[test]
    fn read_curses_take_the_limit_line_and_a_mark_flag_kept_until_replaced() {
        let text = "--- Curse Limit ---\n2\nMark\n100\ntrue\n1|S|A|BASE|-|-|type=GlobalEffect/effectType=Curse\n---\nOther\n100\nfalse\n1|S|A|BASE|-|-|type=GlobalEffect/effectType=Curse";
        let list = read(BuffType::Curse, text).unwrap();
        assert_eq!(list.limit, Some(2.0));
        assert!(entry(&list, "Curse", "Mark").unwrap().mark);
        assert!(!entry(&list, "Curse", "Other").unwrap().mark);
        let text = "1\nMark\n100\ntrue\n1|S|A|BASE|-|-|type=GlobalEffect/effectType=Curse\n---\nMark\n120\ntrue\n1|S|A|BASE|-|-|type=GlobalEffect/effectType=Curse";
        let list = read(BuffType::Curse, text).unwrap();
        assert!(!entry(&list, "Curse", "Mark").unwrap().mark);
    }

    #[test]
    fn read_other_effects_take_name_and_effect_from_each_line() {
        let text =
            "otherEffects\nOnslaught|50|1|S|Speed|INC|-|-|-\n-x Fury's Edge|7|2|S|Damage|INC|-|-|-";
        let list = read(BuffType::Aura, text).unwrap();
        let onslaught = entry(&list, "otherEffects", "Onslaught").unwrap();
        assert_eq!(onslaught.effect, Effect::Text("50".into()));
        assert_eq!(onslaught.effect.number(), Some(50.0));
        let edge = entry(&list, "otherEffects", "x Fury's Edge").unwrap();
        assert_eq!(values(edge), [("Damage".to_owned(), ModValue::Number(2.0))]);
        assert_eq!(
            read(BuffType::Aura, "otherEffects\nNo|effect here"),
            Err(Unreadable)
        );
    }

    #[test]
    fn read_vaal_names_go_to_the_vaal_subgroup() {
        let text = format!("Vaal Haste\n100\n1|S|A|BASE|-|-|{AURA}");
        let list = read(BuffType::Aura, &text).unwrap();
        let aura = list.group("Aura").unwrap();
        assert!(aura.named.is_empty());
        assert!(aura.vaal.contains_key("Vaal Haste"));
    }

    #[test]
    fn read_rewrites_item_and_unknown_skill_sources() {
        let text = "Hatred\n100\n1|Item:3:Ring|A|BASE|-|-|-\n1|Skill:Gone|A|BASE|-|-|-\n1|Skill:Hatred|A|BASE|-|-|-\n---\nZap it\n100\n1|Skill:Gone|A|BASE|-|-|-\n1|Skill:|A|BASE|-|-|-\n1|Tree|A|BASE|-|-|-";
        let list = read(BuffType::Aura, text).unwrap();
        let hatred = entry(&list, "Unknown", "Hatred").unwrap();
        let want = ["Party - Ring", "Skill:Hatred", "Skill:Hatred"].map(|s| Some(s.to_owned()));
        assert_eq!(sources(hatred), want);
        let zap = entry(&list, "Unknown", "Zap it").unwrap();
        assert_eq!(
            sources(zap),
            [Some("Gone".to_owned()), None, Some("Tree".to_owned())]
        );
        assert_eq!(
            read(BuffType::Aura, "X\n1\n1|Item:x|A|BASE"),
            Err(Unreadable)
        );
    }

    #[test]
    fn read_links_rename_parent_mods_and_drop_parent_actor_tags() {
        let text = "Link\n100\n1|S|ParentLife|BASE|-|-|type=GlobalEffect/effectType=Link\n1|S|A|BASE|-|-|type=Condition/var=X/actor=parent";
        let list = read(BuffType::Link, text).unwrap();
        let link = entry(&list, "Link", "Link").unwrap();
        assert_eq!(link.mods.len(), 1);
        assert_eq!(link.mods[0].name, ModName::from_pob("PartyMemberLife"));
        assert!(list.untyped);
    }

    #[test]
    fn read_skips_comments_minion_lists_and_lines_without_fields() {
        let text =
            "X\n100\n-- note --- here\n1|S|MinionModifier|LIST|-|-|-\n1|S|A\n1|S|B|BASE|-|-|-";
        let list = read(BuffType::Aura, text).unwrap();
        let x = entry(&list, "Unknown", "X").unwrap();
        assert_eq!(values(x), [("B".to_owned(), ModValue::Number(1.0))]);
    }

    #[test]
    fn read_fails_where_pob_raises() {
        let nil_effect = format!("Hatred\nx\n1|S|A|BASE|-|-|{AURA}");
        assert_eq!(read(BuffType::Aura, &nil_effect), Err(Unreadable));
        let nil_then_number = "X\nx\n1|S|A|BASE|-|-|-\n---\nX\n5\n1|S|A|BASE|-|-|-";
        assert_eq!(read(BuffType::Aura, nil_then_number), Err(Unreadable));
        let vaal_warcry = "Vaal Cry\n100\n1|S|A|BASE|-|-|type=GlobalEffect/effectType=Warcry";
        assert_eq!(read(BuffType::Warcry, vaal_warcry), Err(Unreadable));
        let nil_type = "X\n100\n1|S|A|BASE|-|-|type=GlobalEffect";
        assert_eq!(read(BuffType::Aura, nil_type), Err(Unreadable));
        let vaal_other = "otherEffects\nVaal X|5|1|S|A|BASE|-|-|-";
        assert_eq!(read(BuffType::Aura, vaal_other), Err(Unreadable));
        let limit_group = "1\nX\n100\nfalse\n1|S|A|BASE|-|-|type=GlobalEffect/effectType=limit";
        assert_eq!(read(BuffType::Curse, limit_group), Err(Unreadable));
    }

    #[test]
    fn read_a_nil_effect_outside_a_labelled_group_loads() {
        let text = "X\nx\n1|S|A|BASE|-|-|-";
        let list = read(BuffType::Aura, text).unwrap();
        assert_eq!(entry(&list, "Unknown", "X").unwrap().effect, Effect::Nil);
        let shadowed = format!(
            "X\n10\n1|S|A|BASE|-|-|{AURA}\n---\nX\nx\n1|S|A|BASE|-|-|type=GlobalEffect/effectType=AuraDebuff"
        );
        assert!(read(BuffType::Aura, &shadowed).is_ok());
    }

    #[test]
    fn effect_less_compares_numbers_and_texts_and_fails_across() {
        let (n, t) = (Effect::Number(5.0), Effect::Text("50".into()));
        assert_eq!(Effect::Number(4.0).less(&n), Ok(true));
        assert_eq!(Effect::Text("100".into()).less(&t), Ok(true));
        assert_eq!(n.less(&t), Err(Unreadable));
        assert_eq!(Effect::Nil.less(&n), Err(Unreadable));
        assert_eq!(Effect::Text("x".into()).number(), None);
        assert_eq!(Effect::Text("0x10".into()).number(), Some(16.0));
    }

    #[test]
    fn minimise_uppercases_letters_after_spaces_and_drops_spaces() {
        assert_eq!(minimise("wrath of  the 9 gods"), "wrathOfThe9Gods");
    }

    #[test]
    fn item_rest_takes_the_first_item_with_digits_and_a_rest() {
        assert_eq!(item_rest("Item:x Item:12:Ring"), Some("Ring"));
        assert_eq!(item_rest("Item:12:"), None);
    }
}
