//! Item data: bases, unique and rare item texts, item mods, and runes.
//!
//! Each type holds the identity of its record, read straight from the record's JSON: the rest of
//! the record is skipped unparsed, which keeps loading these large files cheap. A canon string is
//! a plain JSON string, so the fields read here need no canon decoding. Later tasks read more of
//! each record as they need it.

use serde::Deserialize;

/// An item base, from PoB's `data.itemBases`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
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
    fn item_base_reads_its_identity_and_optional_sub_type() {
        let base = r#"{"id":"Metadata/A","name":"Iron Hat","req":{"$t":"empty"},"subType":"Armour","type":"Helmet"}"#;
        let got: ItemBase = serde_json::from_str(base).unwrap();
        assert_eq!(
            (&*got.id, &*got.name, &*got.kind, got.sub_type.as_deref()),
            ("Metadata/A", "Iron Hat", "Helmet", Some("Armour"))
        );
        let without = base.replacen(r#""subType":"Armour","#, "", 1);
        let got: ItemBase = serde_json::from_str(&without).unwrap();
        assert_eq!(got.sub_type, None);
        let unnamed = base.replacen(r#""name":"Iron Hat","#, "", 1);
        assert!(serde_json::from_str::<ItemBase>(&unnamed).is_err());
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
