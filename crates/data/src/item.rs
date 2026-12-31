//! Item data: bases, unique and rare item texts, item mods, and runes.
//!
//! Each type holds the identity of its record, read straight from the record's JSON: the rest of
//! the record is skipped unparsed, which keeps loading these large files cheap. A canon string is
//! a plain JSON string, so the fields read here need no canon decoding. Later tasks read more of
//! each record as they need it.

// Behaviour reference: src/Modules/CalcPerform.lua doActorAttribsConditions (line 473),
// src/Classes/ItemsTab.lua IsItemValidForSlot (line 2900) @ 60e8e7c4, which name the shield types
// that replace `Shield`.

use std::collections::BTreeMap;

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
    /// The base's weapon stats, when it is a weapon.
    #[serde(default)]
    pub weapon: Option<WeaponBase>,
    /// The base's defences, when it is armour.
    #[serde(default)]
    pub armour: Option<ArmourBase>,
    /// The spirit the base grants, if any.
    #[serde(default)]
    pub spirit: Option<f64>,
    /// `charmLimit`: the charm slots the base grants, for belts.
    #[serde(rename = "charmLimit", default)]
    pub charm_limit: Option<f64>,
    /// PoB's `flask` table, if the base is a flask.
    #[serde(default)]
    pub flask: Option<Usable>,
    /// PoB's `charm` table, if the base is a charm.
    #[serde(default)]
    pub charm: Option<Usable>,
    /// The names the base had before 1.0 that PoB still reads as its name
    /// (`data.renamedBases`).
    #[serde(rename = "renamedFrom", default, deserialize_with = "list_or_empty")]
    pub renamed_from: Box<[Box<str>]>,
}

/// What a flask or charm base grants while it is in use, from its `flask` or `charm` table.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[non_exhaustive]
pub struct Usable {
    /// The mod lines of the buff it grants, in order.
    #[serde(default, deserialize_with = "list_or_empty")]
    pub buff: Box<[Box<str>]>,
}

/// The item types of shields: `Shield` before PoB 0.28.1, the other four from it on.
const SHIELD_KINDS: [&str; 5] = ["Shield", "Buckler", "Targe", "Crest Shield", "Tower Shield"];

impl ItemBase {
    /// Whether the base has tag `tag` set.
    #[must_use]
    pub fn has_tag(&self, tag: &str) -> bool {
        self.tags.get(tag).copied().unwrap_or(false)
    }

    /// Whether the base's type is a shield type.
    #[must_use]
    pub fn is_shield(&self) -> bool {
        SHIELD_KINDS.contains(&&*self.kind)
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

/// A weapon base's stats: PoB's `base.weapon`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[non_exhaustive]
pub struct WeaponBase {
    /// `AttackRateBase`: attacks per second.
    #[serde(rename = "AttackRateBase")]
    pub attack_rate: f64,
    /// `CritChanceBase`: the critical hit chance, in percent.
    #[serde(rename = "CritChanceBase")]
    pub crit_chance: f64,
    /// `Range`.
    #[serde(rename = "Range")]
    pub range: f64,
    /// `ReloadTimeBase`, for crossbows.
    #[serde(rename = "ReloadTimeBase", default)]
    pub reload_time: Option<f64>,
    /// `PhysicalMin`.
    #[serde(rename = "PhysicalMin", default)]
    pub physical_min: Option<f64>,
    /// `PhysicalMax`.
    #[serde(rename = "PhysicalMax", default)]
    pub physical_max: Option<f64>,
    /// `LightningMin`.
    #[serde(rename = "LightningMin", default)]
    pub lightning_min: Option<f64>,
    /// `LightningMax`.
    #[serde(rename = "LightningMax", default)]
    pub lightning_max: Option<f64>,
    /// `ColdMin`.
    #[serde(rename = "ColdMin", default)]
    pub cold_min: Option<f64>,
    /// `ColdMax`.
    #[serde(rename = "ColdMax", default)]
    pub cold_max: Option<f64>,
    /// `FireMin`.
    #[serde(rename = "FireMin", default)]
    pub fire_min: Option<f64>,
    /// `FireMax`.
    #[serde(rename = "FireMax", default)]
    pub fire_max: Option<f64>,
    /// `ChaosMin`.
    #[serde(rename = "ChaosMin", default)]
    pub chaos_min: Option<f64>,
    /// `ChaosMax`.
    #[serde(rename = "ChaosMax", default)]
    pub chaos_max: Option<f64>,
}

impl WeaponBase {
    /// The base's minimum and maximum damage of each type, in PoB's order: physical, lightning,
    /// cold, fire, chaos.
    #[must_use]
    pub fn damage(&self) -> [(Option<f64>, Option<f64>); 5] {
        [
            (self.physical_min, self.physical_max),
            (self.lightning_min, self.lightning_max),
            (self.cold_min, self.cold_max),
            (self.fire_min, self.fire_max),
            (self.chaos_min, self.chaos_max),
        ]
    }
}

/// An armour base's defences: PoB's `base.armour`, each absent field nil.
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[non_exhaustive]
pub struct ArmourBase {
    /// `Armour`.
    #[serde(rename = "Armour", default)]
    pub armour: Option<f64>,
    /// `Evasion`.
    #[serde(rename = "Evasion", default)]
    pub evasion: Option<f64>,
    /// `EnergyShield`.
    #[serde(rename = "EnergyShield", default)]
    pub energy_shield: Option<f64>,
    /// `Ward`.
    #[serde(rename = "Ward", default)]
    pub ward: Option<f64>,
    /// `BlockChance`, for shields.
    #[serde(rename = "BlockChance", default)]
    pub block_chance: Option<f64>,
    /// `MovementPenalty`, in percent.
    #[serde(rename = "MovementPenalty", default)]
    pub movement_penalty: Option<f64>,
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
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(from = "RawItemMod")]
#[non_exhaustive]
pub struct ItemMod {
    /// The set, such as `Item`, `Jewel` or `Corruption`.
    pub set: Box<str>,
    /// The mod's id in its set, such as `Strength1`.
    pub id: Box<str>,
    /// The mod's lines, in order, such as `+(5-8) to Strength`.
    pub lines: Box<[Box<str>]>,
    /// PoB's `statOrder`: the display order of each line's stat.
    pub stat_order: Box<[f64]>,
    /// The affix name, such as `Hale` or `of the Lynx`.
    pub affix: Box<str>,
    /// Whether the mod is a prefix or a suffix; `None` for mods of other kinds.
    pub affix_type: Option<AffixType>,
    /// PoB's `weightKey` and `weightVal`: each base tag the mod spawns weighted by, in order.
    pub weights: Box<[(Box<str>, f64)]>,
}

/// Whether an item mod is a prefix or a suffix.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum AffixType {
    /// A prefix.
    Prefix,
    /// A suffix.
    Suffix,
}

/// An item mod record as the data holds it: the mod's lines are its `#1`, `#2`, … fields.
#[derive(Deserialize)]
struct RawItemMod {
    set: Box<str>,
    id: Box<str>,
    #[serde(rename = "mod")]
    body: RawModBody,
}

/// The `mod` table of an item mod record.
#[derive(Deserialize)]
struct RawModBody {
    #[serde(rename = "statOrder", default)]
    stat_order: Box<[f64]>,
    #[serde(flatten)]
    fields: BTreeMap<String, serde_json::Value>,
}

impl From<RawItemMod> for ItemMod {
    fn from(raw: RawItemMod) -> Self {
        let fields = &raw.body.fields;
        let text = |key: &str| match fields.get(key) {
            Some(serde_json::Value::String(text)) => Some(Box::from(text.as_str())),
            _ => None,
        };
        let list = |key: &str| match fields.get(key) {
            Some(serde_json::Value::Array(items)) => items.as_slice(),
            _ => &[],
        };
        let weights = list("weightKey")
            .iter()
            .zip(list("weightVal"))
            .filter_map(|(key, value)| Some((Box::from(key.as_str()?), value.as_f64()?)))
            .collect();
        let affix_type = match fields.get("type").and_then(serde_json::Value::as_str) {
            Some("Prefix") => Some(AffixType::Prefix),
            Some("Suffix") => Some(AffixType::Suffix),
            _ => None,
        };
        Self {
            lines: (1..).map_while(|at| text(&format!("#{at}"))).collect(),
            affix: text("affix").unwrap_or_default(),
            affix_type,
            weights,
            set: raw.set,
            id: raw.id,
            stat_order: raw.body.stat_order,
        }
    }
}

/// A rune or soul core, from PoB's `data.itemMods.Runes`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[non_exhaustive]
pub struct Rune {
    /// The rune's name.
    pub name: Box<str>,
    /// What it grants socketed in each kind of item, by PoB's slot type, such as `armour`,
    /// `wand` or `body armour`.
    #[serde(default)]
    pub slots: BTreeMap<Box<str>, RuneSlot>,
}

/// What a rune grants socketed in one kind of item.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(from = "RawRuneSlot")]
#[non_exhaustive]
pub struct RuneSlot {
    /// PoB's `type`: the kind of augment, such as `Rune`, `SoulCore` or `Idol`.
    pub kind: Box<str>,
    /// The lines and their stat orders.
    pub lines: RuneLines,
    /// The `bonded` lines and their stat orders, if any.
    pub bonded: Option<RuneLines>,
}

/// A rune slot's lines, in order, with the stat order of each.
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct RuneLines {
    /// The lines, from `#1`, `#2`, ….
    pub lines: Box<[Box<str>]>,
    /// PoB's `statOrder`: the stat order of each line, where given.
    pub stat_order: Box<[f64]>,
}

/// A rune slot record as the data holds it.
#[derive(Deserialize)]
struct RawRuneSlot {
    #[serde(rename = "type", default)]
    kind: Box<str>,
    bonded: Option<RawModBody>,
    #[serde(flatten)]
    lines: RawModBody,
}

impl From<RawModBody> for RuneLines {
    fn from(raw: RawModBody) -> Self {
        let text = |key: &str| raw.fields.get(key)?.as_str().map(Box::from);
        Self {
            lines: (1..).map_while(|at| text(&format!("#{at}"))).collect(),
            stat_order: raw.stat_order,
        }
    }
}

impl From<RawRuneSlot> for RuneSlot {
    fn from(raw: RawRuneSlot) -> Self {
        Self {
            kind: raw.kind,
            lines: raw.lines.into(),
            bonded: raw.bonded.map(Into::into),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn item_mod_reads_its_lines_in_order_and_its_stat_order() {
        let text = r##"{"id":"X1","mod":{"#2":"Gain 1 Life","#1":"+(5-8) to Strength","statOrder":[10,12.5]},"set":"Exclusive"}"##;
        let got: ItemMod = serde_json::from_str(text).unwrap();
        let lines = [Box::from("+(5-8) to Strength"), "Gain 1 Life".into()];
        assert_eq!(
            (&*got.lines, &*got.stat_order),
            (&lines[..], &[10.0, 12.5][..])
        );
        let bare =
            r#"{"id":"Y","mod":{"type":"Corrupted","weightKey":{"$t":"empty"}},"set":"Item"}"#;
        let got: ItemMod = serde_json::from_str(bare).unwrap();
        assert!(got.lines.is_empty() && got.stat_order.is_empty() && got.weights.is_empty());
        assert_eq!((&*got.affix, got.affix_type), ("", None));
    }

    #[test]
    fn item_mod_reads_its_affix_and_spawn_weights() {
        let text = r#"{"id":"Z","mod":{"affix":"Hale","type":"Suffix","weightKey":["ring","default"],"weightVal":[1,0]},"set":"Item"}"#;
        let got: ItemMod = serde_json::from_str(text).unwrap();
        assert_eq!(
            (&*got.affix, got.affix_type),
            ("Hale", Some(AffixType::Suffix))
        );
        let weights = [(Box::from("ring"), 1.0), ("default".into(), 0.0)];
        assert_eq!(*got.weights, weights);
    }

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
        assert!(got.implicit_lines.is_empty() && got.weapon.is_none() && !got.hidden);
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
        assert!(got.hidden && got.weapon.is_none());
        let armour = got.armour.unwrap();
        assert_eq!((armour.evasion, armour.armour), (Some(96.0), None));
        assert!(got.has_tag("armour") && !got.has_tag("wand") && !got.has_tag("staff"));
    }

    #[test]
    fn item_base_is_shield_holds_for_the_old_and_new_shield_types_only() {
        let kinds = [
            ("Shield", true),
            ("Buckler", true),
            ("Targe", true),
            ("Crest Shield", true),
            ("Tower Shield", true),
            ("Focus", false),
            ("Quiver", false),
            ("shield", false),
        ];
        for (kind, want) in kinds {
            let base = format!(r#"{{"id":"S","name":"S","type":"{kind}"}}"#);
            let got: ItemBase = serde_json::from_str(&base).unwrap();
            assert_eq!(got.is_shield(), want, "{kind}");
        }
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
        let text = r##"{"name":"R","slots":{"armour":{"#1":"+9 to Dexterity","#2":"+1 to Strength","bonded":{"#1":"+20 to maximum Life","statOrder":[1048]},"statOrder":[1158,1160],"tradeHashes":{"$t":"empty"},"type":"Rune"},"staff":{"bonded":{"#1":"+80 to Evasion Rating","statOrder":[1044]},"type":"SoulCore"}}}"##;
        let rune: Rune = serde_json::from_str(text).unwrap();
        let armour = &rune.slots[&Box::from("armour")];
        assert_eq!(&*armour.kind, "Rune");
        assert_eq!(
            &*armour.lines.lines,
            [Box::from("+9 to Dexterity"), "+1 to Strength".into()]
        );
        assert_eq!(&*armour.lines.stat_order, [1158.0, 1160.0]);
        let bonded = armour.bonded.as_ref().unwrap();
        assert_eq!(
            (&*bonded.lines, &*bonded.stat_order),
            (&[Box::from("+20 to maximum Life")][..], &[1048.0][..])
        );
        let staff = &rune.slots[&Box::from("staff")];
        assert!(staff.lines.lines.is_empty() && staff.bonded.is_some());
        assert!(serde_json::from_str::<RareTemplate>(r#"{"text":1}"#).is_err());
    }
}
