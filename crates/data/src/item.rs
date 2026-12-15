//! Item data: bases, unique and rare item texts, item mods, and runes.
//!
//! Each type holds the identity of its record, read straight from the record's JSON: the rest of
//! the record is skipped unparsed, which keeps loading these large files cheap. A canon string is
//! a plain JSON string, so the fields read here need no canon decoding. Later tasks read more of
//! each record as they need it.

use std::collections::BTreeMap;

use serde::de::IgnoredAny;
use serde::{Deserialize, Deserializer};

/// An item base, from PoB's `data.itemBases`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[non_exhaustive]
pub struct ItemBase {
    /// PoB's key, the game's base type id, such as `Metadata/Items/Amulets/FourAmulet1`.
    pub id: Box<str>,
    /// The base's name, which several bases can share.
    pub name: Box<str>,
    /// PoB's `type`, such as `Amulet` or `One Hand Axe`.
    #[serde(rename = "type")]
    pub kind: Box<str>,
    /// PoB's `subType`, such as `Armour/Evasion`, if the base has one.
    #[serde(rename = "subType", default)]
    pub sub_type: Option<Box<str>>,
    /// Whether PoB hides the base from its base lists; a hidden base sorts after the others
    /// that share its name.
    #[serde(default)]
    pub hidden: bool,
    /// The quality the base can reach, if quality applies to it.
    #[serde(default)]
    pub quality: Option<f64>,
    /// The level and attributes the base requires.
    #[serde(default)]
    pub req: BaseRequirements,
    /// The base's implicit mod lines, in order.
    #[serde(rename = "implicitLines", default, deserialize_with = "list_or_empty")]
    pub implicit_lines: Box<[Box<str>]>,
    /// The base's tags, such as `wand`, each with whether it is set.
    #[serde(default)]
    pub tags: BTreeMap<Box<str>, bool>,
    /// Whether the base is a weapon: PoB's `weapon` table is present.
    #[serde(default, deserialize_with = "present")]
    pub weapon: bool,
    /// Whether the base is armour: PoB's `armour` table is present.
    #[serde(default, deserialize_with = "present")]
    pub armour: bool,
    /// PoB's `flask` table, if the base is a flask.
    #[serde(default)]
    pub flask: Option<Usable>,
    /// PoB's `charm` table, if the base is a charm.
    #[serde(default)]
    pub charm: Option<Usable>,
}

/// What a flask or charm base grants while it is in use, from its `flask` or `charm` table.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[non_exhaustive]
pub struct Usable {
    /// The mod lines of the buff it grants, in order.
    #[serde(default, deserialize_with = "list_or_empty")]
    pub buff: Box<[Box<str>]>,
}

impl ItemBase {
    /// Whether the base has tag `tag` set.
    #[must_use]
    pub fn has_tag(&self, tag: &str) -> bool {
        self.tags.get(tag).copied().unwrap_or(false)
    }
}

/// What an [`ItemBase`] requires, from PoB's `req`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[non_exhaustive]
pub struct BaseRequirements {
    /// The character level, if any.
    pub level: Option<u32>,
    /// Strength, if any.
    pub str: Option<u32>,
    /// Dexterity, if any.
    pub dex: Option<u32>,
    /// Intelligence, if any.
    pub int: Option<u32>,
}

/// A canon list, which an empty Lua table encodes as the marker `{"$t":"empty"}`.
fn list_or_empty<'de, D: Deserializer<'de>>(de: D) -> Result<Box<[Box<str>]>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum List {
        Items(Box<[Box<str>]>),
        Empty(BTreeMap<Box<str>, Box<str>>),
    }
    match List::deserialize(de)? {
        List::Items(items) => Ok(items),
        List::Empty(marker) if marker.get("$t").is_some_and(|t| &**t == "empty") => {
            Ok(Box::default())
        }
        List::Empty(_) => Err(serde::de::Error::custom("expected a list")),
    }
}

/// `true` for any value: a field that is present.
fn present<'de, D: Deserializer<'de>>(de: D) -> Result<bool, D::Error> {
    IgnoredAny::deserialize(de).map(|_| true)
}

/// The text of a unique item, from one of PoB's `data.uniques` lists.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[non_exhaustive]
pub struct UniqueItem {
    /// The name of the list, such as `axe`, or `generated` for the uniques PoB builds at load.
    #[serde(rename = "type")]
    pub list: Box<str>,
    /// The item, as PoB's item text.
    pub text: Box<str>,
}

/// The text of a rare item template, from PoB's `data.rares`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[non_exhaustive]
pub struct RareTemplate {
    /// The item, as PoB's item text.
    pub text: Box<str>,
}

/// An item mod, from one of PoB's `data.itemMods` sets other than `Runes`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[non_exhaustive]
pub struct ItemMod {
    /// The set, such as `Item`, `Jewel` or `Corruption`.
    pub set: Box<str>,
    /// The mod's id in its set, such as `Strength1`.
    pub id: Box<str>,
}

/// A rune or soul core, from PoB's `data.itemMods.Runes`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[non_exhaustive]
pub struct Rune {
    /// The rune's name.
    pub name: Box<str>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn item_base_reads_the_buff_of_a_flask_or_charm() {
        let charm = r#"{"id":"C","name":"Topaz Charm","req":{},"type":"Charm","charm":{"buff":["+25% to Lightning Resistance"],"duration":4}}"#;
        let got: ItemBase = serde_json::from_str(charm).unwrap();
        let buff = got.charm.unwrap().buff;
        assert_eq!(*buff, [Box::from("+25% to Lightning Resistance")]);
        assert_eq!(got.flask, None);
        let flask = r#"{"id":"F","name":"Life Flask","req":{},"type":"Flask","flask":{"life":50}}"#;
        let got: ItemBase = serde_json::from_str(flask).unwrap();
        assert_eq!(got.flask, Some(Usable::default()));
    }

    #[test]
    fn item_base_reads_its_identity_and_optional_sub_type() {
        let base = r#"{"id":"Metadata/A","name":"Iron Hat","req":{"$t":"empty"},"subType":"Armour","type":"Helmet"}"#;
        let got: ItemBase = serde_json::from_str(base).unwrap();
        assert_eq!(
            (&*got.id, &*got.name, &*got.kind, got.sub_type.as_deref()),
            ("Metadata/A", "Iron Hat", "Helmet", Some("Armour"))
        );
        assert_eq!(got.req, BaseRequirements::default());
        assert!(got.implicit_lines.is_empty() && !got.weapon && !got.hidden);
        let without = base.replacen(r#""subType":"Armour","#, "", 1);
        let got: ItemBase = serde_json::from_str(&without).unwrap();
        assert_eq!(got.sub_type, None);
        let unnamed = base.replacen(r#""name":"Iron Hat","#, "", 1);
        assert!(serde_json::from_str::<ItemBase>(&unnamed).is_err());
    }

    #[test]
    fn item_base_reads_requirements_implicits_tags_and_kind() {
        let base = r#"{"armour":{"Evasion":96},"hidden":true,"id":"Metadata/B","implicitLines":["+(5-7) to Strength"],"name":"Coat","quality":20,"req":{"dex":21,"level":11},"tags":{"armour":true,"wand":false},"type":"Body Armour"}"#;
        let got: ItemBase = serde_json::from_str(base).unwrap();
        assert_eq!(
            (got.req.level, got.req.dex, got.req.str),
            (Some(11), Some(21), None)
        );
        assert_eq!(&*got.implicit_lines, [Box::from("+(5-7) to Strength")]);
        assert_eq!(got.quality, Some(20.0));
        assert!(got.hidden && got.armour && !got.weapon);
        assert!(got.has_tag("armour") && !got.has_tag("wand") && !got.has_tag("staff"));
    }

    #[test]
    fn texts_mods_and_runes_read_their_identity_only() {
        let unique: UniqueItem =
            serde_json::from_str(r#"{"text":"The Anvil","type":"amulet"}"#).unwrap();
        assert_eq!((&*unique.list, &*unique.text), ("amulet", "The Anvil"));
        let rare: RareTemplate = serde_json::from_str(r#"{"text":"Armour Helmet"}"#).unwrap();
        assert_eq!(&*rare.text, "Armour Helmet");
        let line = r##"{"id":"Strength1","mod":{"#1":"+(5-8) to Strength","type":"Suffix"},"set":"Item"}"##;
        let got: ItemMod = serde_json::from_str(line).unwrap();
        assert_eq!((&*got.set, &*got.id), ("Item", "Strength1"));
        let rune: Rune =
            serde_json::from_str(r#"{"name":"Iron Rune","slots":{"armour":{"type":"Rune"}}}"#)
                .unwrap();
        assert_eq!(&*rune.name, "Iron Rune");
        assert!(serde_json::from_str::<RareTemplate>(r#"{"text":1}"#).is_err());
    }
}
