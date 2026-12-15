//! A query's `cfg` as a record writes it: absent for PoB's `nil`, else the table of the fields
//! that queries and tags read; and the items and gem ids of a record's world.

use std::collections::BTreeSet;
use std::sync::Arc;

use tc_core::canon::{CanonKey, CanonValue};
use tc_core::model::{KeywordFlags, ModFlags, OutputName, SkillTypeId, VarId};
use tc_moddb::{EquippedItem, Gem, GemIds, ItemList, QueryCfg};

use super::{Replayed, bits, entries, field, link, number, text, text_of, truthy};

/// The cfg of a query op: `nil` when `value` is absent, else a table.
pub(super) fn cfg(value: Option<&CanonValue>) -> Replayed<QueryCfg> {
    let Some(value) = value else {
        return Ok(QueryCfg::default());
    };
    let mut cfg = QueryCfg::table();
    for (name, value) in entries(Some(value))? {
        if !query_field(&mut cfg, name, value)? && !skill_field(&mut cfg, name, value)? {
            return Err(format!("unknown cfg field {name}"));
        }
    }
    Ok(cfg)
}

/// Reads a field that queries and the condition, multiplier and stat tags read; whether `name`
/// is one.
fn query_field(cfg: &mut QueryCfg, name: &str, value: &CanonValue) -> Replayed<bool> {
    match name {
        "flags" => cfg.flags = ModFlags::from_bits_retain(bits(value)?),
        "keywordFlags" => cfg.keyword_flags = Some(KeywordFlags::from_bits_retain(bits(value)?)),
        "source" => cfg.source = Some(text_of(value)?.to_owned()),
        "ignoreSourceInCheckConditions" => cfg.ignore_source_in_conditions = truthy(Some(value)),
        "overrideCond" => {
            for (var, value) in entries(Some(value))? {
                let CanonValue::Bool(value) = value else {
                    return Err(format!("bad override of {var}"));
                };
                cfg.override_condition(VarId::from_pob(var), *value);
            }
        }
        "skillStats" => {
            for (stat, value) in entries(Some(value))? {
                cfg.set_skill_stat(OutputName::from_pob(stat), number(value)?);
            }
        }
        "actor" => cfg.actor = Some(link(text_of(value)?)?),
        "skillCond" => {
            for (var, value) in entries(Some(value))? {
                cfg.set_skill_condition(VarId::from_pob(var), truthy(Some(value)));
            }
        }
        _ => return Ok(false),
    }
    Ok(true)
}

/// Reads a field that the skill-matching tags read; whether `name` is one.
fn skill_field(cfg: &mut QueryCfg, name: &str, value: &CanonValue) -> Replayed<bool> {
    let skill = &mut cfg.skill;
    let name_of = |value| Ok::<_, String>(Some(Box::from(text_of(value)?)));
    match name {
        "skillName" => skill.name = name_of(value)?,
        "summonSkillName" => skill.summon_name = name_of(value)?,
        "skillTypes" => skill.types = skill_types(value)?,
        "skillGrantedEffect" => skill.id = Some(text(value, "id")?.into()),
        "skillPart" => skill.part = Some(number(value)?),
        "skillGem" => skill.gem = Some(gem(value)?),
        "baseFlags" => skill.base_flags = truths(value)?,
        "skillDist" => skill.distance = Some(number(value)?),
        "slotName" => skill.slot_name = name_of(value)?,
        "socketColor" => skill.socket_color = name_of(value)?,
        "socketNum" => skill.socket = Some(number(value)?),
        "strengthGems" => skill.strength_gems = number(value)?,
        "dexterityGems" => skill.dexterity_gems = number(value)?,
        "intelligenceGems" => skill.intelligence_gems = number(value)?,
        "item" => cfg.item = Some(Arc::new(item(value)?)),
        _ => return Ok(false),
    }
    Ok(true)
}

/// An item of a record (crosscheck.md §8.2): it has a mod line naming `text` in `slot` exactly
/// when its `search` list holds `<text>@<slot>`, as the harness's fake item answers. ItemCondition
/// passes both in lower case, as the harness's search keys are.
#[derive(Debug)]
struct RecordItem {
    name: Box<str>,
    rarity: Option<Box<str>>,
    corrupted: bool,
    jewel: bool,
    search: BTreeSet<String>,
}

impl EquippedItem for RecordItem {
    fn name(&self) -> &str {
        &self.name
    }

    fn rarity(&self) -> Option<&str> {
        self.rarity.as_deref()
    }

    fn is_corrupted(&self) -> bool {
        self.corrupted
    }

    fn is_jewel(&self) -> bool {
        self.jewel
    }

    fn has_mod_text(&self, text: &str, slot: &str) -> bool {
        self.search.contains(&format!("{text}@{slot}"))
    }
}

fn item(value: &CanonValue) -> Replayed<RecordItem> {
    let search = match field(value, "search") {
        Some(CanonValue::Array(keys)) => keys
            .iter()
            .map(|key| Ok(text_of(key)?.to_owned()))
            .collect::<Replayed<_>>()?,
        Some(_) => return Err("search is not a list".to_owned()),
        None => BTreeSet::new(),
    };
    Ok(RecordItem {
        name: text(value, "name")?.into(),
        rarity: field(value, "rarity")
            .map(text_of)
            .transpose()?
            .map(Box::from),
        corrupted: truthy(field(value, "corrupted")),
        jewel: field(value, "type").map(text_of).transpose()? == Some("Jewel"),
        search,
    })
}

/// An actor's `items`, by slot.
pub(super) fn items(value: &CanonValue) -> Replayed<ItemList> {
    let mut items = ItemList::default();
    for (slot, spec) in entries(Some(value))? {
        items.insert(slot.into(), Arc::new(item(spec)?));
    }
    Ok(items)
}

/// A record's `gems`: the game id of each skill name, by lower-case name.
pub(super) fn gem_ids(value: Option<&CanonValue>) -> Replayed<GemIds> {
    let mut ids = GemIds::default();
    for (name, id) in entries(value)? {
        ids.insert(name.into(), text_of(id)?.into());
    }
    Ok(ids)
}

/// The names a table holds true.
fn truths(value: &CanonValue) -> Replayed<BTreeSet<Box<str>>> {
    let entries = entries(Some(value))?.into_iter();
    let held = entries.filter(|(_, value)| truthy(Some(value)));
    Ok(held.map(|(name, _)| name.into()).collect())
}

/// The skill types a `skillTypes` table, keyed by type number, holds true.
fn skill_types(value: &CanonValue) -> Replayed<BTreeSet<SkillTypeId>> {
    let pairs: Vec<(i64, &CanonValue)> = match value {
        CanonValue::Empty => Vec::new(),
        CanonValue::Array(items) => (1..).zip(items).collect(),
        CanonValue::Object(entries) => (entries.iter())
            .map(|(key, value)| match key {
                CanonKey::Int(key) => Ok((key.get(), value)),
                CanonKey::Str(name) => Err(format!("skill type {name} is not a number")),
            })
            .collect::<Replayed<_>>()?,
        _ => return Err("skillTypes is not a table".to_owned()),
    };
    let held = pairs.into_iter().filter(|(_, value)| truthy(Some(value)));
    held.map(|(key, _)| {
        let id = u32::try_from(key).ok().map(f64::from);
        id.and_then(SkillTypeId::from_pob)
            .ok_or_else(|| format!("bad skill type {key}"))
    })
    .collect()
}

/// A `skillGem`: its name, tags, corruption and first stat set's base flags.
fn gem(value: &CanonValue) -> Replayed<Gem> {
    let mut gem = Gem::default();
    gem.name = text(value, "name")?.into();
    gem.tags = match field(value, "tags") {
        Some(tags) => truths(tags)?,
        None => BTreeSet::new(),
    };
    gem.corrupted = truthy(field(value, "corrupted"));
    let stat_sets = field(value, "grantedEffect").and_then(|effect| field(effect, "statSets"));
    gem.base_flags = match stat_sets {
        Some(CanonValue::Array(sets)) => match sets.first() {
            Some(set) => Some(truths(super::required(set, "baseFlags")?)?),
            None => None,
        },
        Some(CanonValue::Empty) | None => None,
        Some(_) => return Err("statSets is not a list".to_owned()),
    };
    Ok(gem)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use tc_core::canon::IntKey;
    use tc_core::model::ActorLink;
    use tc_moddb::CfgForm;

    use super::*;

    fn obj(fields: &[(&str, CanonValue)]) -> CanonValue {
        CanonValue::Object(
            (fields.iter())
                .map(|(name, value)| (CanonKey::Str((*name).to_owned()), value.clone()))
                .collect(),
        )
    }

    fn s(text: &str) -> CanonValue {
        CanonValue::Str(text.to_owned())
    }

    fn n(x: f64) -> CanonValue {
        CanonValue::Number(x)
    }

    const TRUE: CanonValue = CanonValue::Bool(true);

    #[test]
    fn cfg_absent_is_nil_and_present_is_a_table() {
        assert_eq!(cfg(None).unwrap().form(), CfgForm::Nil);
        let empty = cfg(Some(&CanonValue::Empty)).unwrap();
        assert_eq!(empty.form(), CfgForm::Table);
        assert_eq!(empty.keyword_flags, None);
    }

    #[test]
    fn cfg_reads_every_known_field_and_rejects_the_rest() {
        let types = BTreeMap::from([
            (CanonKey::Int(IntKey::try_from(3).unwrap()), TRUE),
            (
                CanonKey::Int(IntKey::try_from(5).unwrap()),
                CanonValue::Bool(false),
            ),
        ]);
        let stat_set = obj(&[("baseFlags", obj(&[("attack", TRUE)]))]);
        let gem = obj(&[
            ("name", s("Fireball")),
            (
                "tags",
                obj(&[("fire", TRUE), ("cold", CanonValue::Bool(false))]),
            ),
            ("corrupted", TRUE),
            (
                "grantedEffect",
                obj(&[("statSets", CanonValue::Array(vec![stat_set]))]),
            ),
        ]);
        let full = obj(&[
            ("flags", n(4.0)),
            ("keywordFlags", n(2.0)),
            ("source", s("Item:1")),
            ("ignoreSourceInCheckConditions", TRUE),
            ("overrideCond", obj(&[("Moving", TRUE)])),
            ("skillStats", obj(&[("Life", n(1.0))])),
            ("actor", s("enemy")),
            ("skillCond", obj(&[("Hit", TRUE)])),
            ("skillName", s("Spark")),
            ("summonSkillName", s("Raise Zombie")),
            ("skillTypes", CanonValue::Object(types)),
            ("skillGrantedEffect", obj(&[("id", s("SparkPlayer"))])),
            ("skillPart", n(2.0)),
            ("skillGem", gem),
            ("baseFlags", obj(&[("spell", TRUE)])),
            ("skillDist", n(15.0)),
            ("slotName", s("Weapon 1")),
        ]);
        let cfg = cfg(Some(&full)).unwrap();
        assert_eq!(cfg.flags, ModFlags::from_bits_retain(4));
        assert_eq!(cfg.keyword_flags, Some(KeywordFlags::from_bits_retain(2)));
        assert_eq!(cfg.source.as_deref(), Some("Item:1"));
        assert!(cfg.ignore_source_in_conditions);
        assert_eq!(cfg.actor, Some(ActorLink::Enemy));
        let skill = &cfg.skill;
        assert_eq!(skill.name.as_deref(), Some("Spark"));
        assert_eq!(skill.summon_name.as_deref(), Some("Raise Zombie"));
        let three = SkillTypeId::from_pob(3.0).unwrap();
        assert_eq!(skill.types, BTreeSet::from([three]));
        assert_eq!(skill.id.as_deref(), Some("SparkPlayer"));
        assert_eq!((skill.part, skill.distance), (Some(2.0), Some(15.0)));
        assert_eq!(skill.base_flags, BTreeSet::from(["spell".into()]));
        assert_eq!(skill.slot_name.as_deref(), Some("Weapon 1"));
        let gem = skill.gem.as_ref().unwrap();
        assert_eq!(&*gem.name, "Fireball");
        assert_eq!(gem.tags, BTreeSet::from(["fire".into()]));
        assert!(gem.corrupted);
        assert_eq!(gem.base_flags, Some(BTreeSet::from(["attack".into()])));
        for bad in [
            obj(&[("color", s("red"))]),
            obj(&[("overrideCond", obj(&[("Moving", n(1.0))]))]),
            obj(&[("actor", s("stranger"))]),
            obj(&[("flags", n(-1.0))]),
            obj(&[("skillTypes", obj(&[("Attack", TRUE)]))]),
            obj(&[(
                "skillTypes",
                CanonValue::Object(BTreeMap::from([(
                    CanonKey::Int(IntKey::try_from(-1).unwrap()),
                    TRUE,
                )])),
            )]),
            obj(&[("skillGem", obj(&[("tags", CanonValue::Empty)]))]),
            s("not a table"),
        ] {
            assert!(super::cfg(Some(&bad)).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn cfg_reads_the_socket_and_the_item_a_gem_is_in() {
        let item = obj(&[
            ("name", s("Sapphire Ring")),
            ("rarity", s("MAGIC")),
            ("corrupted", TRUE),
            ("type", s("Jewel")),
            (
                "search",
                CanonValue::Array(vec![s("life@ring 1"), s("mana@ring 1")]),
            ),
        ]);
        let full = obj(&[
            ("socketColor", s("G")),
            ("socketNum", n(3.0)),
            ("strengthGems", n(1.0)),
            ("dexterityGems", n(2.0)),
            ("intelligenceGems", n(4.0)),
            ("item", item),
        ]);
        let cfg = cfg(Some(&full)).unwrap();
        let skill = &cfg.skill;
        assert_eq!(skill.socket_color.as_deref(), Some("G"));
        assert_eq!(skill.socket, Some(3.0));
        assert_eq!(
            (
                skill.strength_gems,
                skill.dexterity_gems,
                skill.intelligence_gems
            ),
            (1.0, 2.0, 4.0)
        );
        let item = cfg.item.as_deref().unwrap();
        assert_eq!(item.name(), "Sapphire Ring");
        assert_eq!(item.rarity(), Some("MAGIC"));
        assert!(item.is_corrupted());
        assert!(item.is_jewel());
        assert!(item.has_mod_text("life", "ring 1"));
        assert!(item.has_mod_text("mana", "ring 1"));
        assert!(!item.has_mod_text("life", "ring 2"));
        assert!(!item.has_mod_text("Life", "ring 1"));
    }

    #[test]
    fn item_with_only_a_name_has_no_rarity_corruption_or_mod_text() {
        let plain = item(&obj(&[("name", s("Iron Ring")), ("type", s("Ring"))])).unwrap();
        assert_eq!(plain.name(), "Iron Ring");
        assert_eq!(plain.rarity(), None);
        assert!(!plain.is_corrupted());
        assert!(!plain.is_jewel());
        assert!(!plain.has_mod_text("life", "ring 1"));
        let uncorrupted = obj(&[
            ("name", s("Iron Ring")),
            ("corrupted", CanonValue::Bool(false)),
        ]);
        assert!(!item(&uncorrupted).unwrap().is_corrupted());
    }

    #[test]
    fn item_rejects_a_malformed_name_rarity_type_or_search() {
        for (bad, want) in [
            (obj(&[("rarity", s("RARE"))]), "name is missing"),
            (obj(&[("name", n(1.0))]), "not a string"),
            (obj(&[("name", s("x")), ("rarity", n(1.0))]), "not a string"),
            (obj(&[("name", s("x")), ("type", TRUE)]), "not a string"),
            (
                obj(&[("name", s("x")), ("search", s("life"))]),
                "search is not a list",
            ),
            (
                obj(&[
                    ("name", s("x")),
                    ("search", CanonValue::Array(vec![n(1.0)])),
                ]),
                "not a string",
            ),
        ] {
            assert_eq!(item(&bad).unwrap_err(), want, "{bad:?}");
        }
        let in_cfg = obj(&[("item", obj(&[("search", s("life"))]))]);
        assert!(cfg(Some(&in_cfg)).is_err());
    }

    #[test]
    fn items_rejects_a_list_that_is_not_a_table_of_items() {
        assert_eq!(items(&s("x")).unwrap_err(), "not a table");
        let nameless = obj(&[("Ring 1", obj(&[("rarity", s("RARE"))]))]);
        assert_eq!(items(&nameless).unwrap_err(), "name is missing");
    }

    #[test]
    fn gem_ids_reads_each_name_and_rejects_a_non_string_id() {
        let mut want = GemIds::default();
        want.insert("spark".into(), "Spark".into());
        want.insert("spark of the nova".into(), "Spark".into());
        let gems = obj(&[("spark", s("Spark")), ("spark of the nova", s("Spark"))]);
        assert_eq!(gem_ids(Some(&gems)), Ok(want));
        assert_eq!(gem_ids(None), Ok(GemIds::default()));
        assert_eq!(gem_ids(Some(&CanonValue::Empty)), Ok(GemIds::default()));
        let bad = obj(&[("spark", n(1.0))]);
        assert_eq!(gem_ids(Some(&bad)), Err("not a string".to_owned()));
        assert_eq!(gem_ids(Some(&s("x"))), Err("not a table".to_owned()));
    }
}
