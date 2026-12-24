//! Gem properties: the `GemProperty` LIST mods that add to the level or quality of the effects
//! of the gems they match (design note 0012 §4).

// Behaviour reference: src/Modules/CalcSetup.lua applyGemMods (lines 547-572),
// src/Modules/CalcTools.lua gemIsType (lines 136-149), getGameIdFromGemName and isGemIdSame
// (lines 259-283), src/Modules/Data.lua setupGem (lines 1035-1054) @ 868135ae. No gem in the
// data is a Vaal gem, so `getGameIdFromGemName` never drops one.

use std::collections::BTreeMap;

use tc_core::model::{ModValue, TableKey};
use tc_data::{GameData, Gem};

/// What a gem property adds to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum GemKey {
    /// The effect's level.
    Level,
    /// The effect's quality.
    Quality,
}

/// A gem attribute requirement a property demands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Requirement {
    Strength,
    Dexterity,
    Intelligence,
}

/// The keywords a property matches gems by.
#[derive(Clone, Debug, PartialEq)]
enum Keywords {
    /// `keyword`, which matches nothing when absent.
    One(Option<Box<str>>),
    /// `keywordList`, every one of which must match.
    All(Vec<Box<str>>),
}

/// A `GemProperty` mod's value.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct GemProperty {
    key: GemKey,
    keywords: Keywords,
    requirements: Vec<(Requirement, f64)>,
    value: f64,
}

/// A property's payload does not read as one PoB can apply.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Unreadable;

impl TryFrom<&ModValue> for GemProperty {
    type Error = Unreadable;

    fn try_from(value: &ModValue) -> Result<Self, Unreadable> {
        let ModValue::Table(table) = value else {
            return Err(Unreadable);
        };
        let field = |name: &str| table.get(&TableKey::Str(name.into()));
        let key = match field("key") {
            Some(ModValue::Str(key)) if &**key == "level" => GemKey::Level,
            Some(ModValue::Str(key)) if &**key == "quality" => GemKey::Quality,
            _ => return Err(Unreadable),
        };
        let Some(&ModValue::Number(amount)) = field("value") else {
            return Err(Unreadable);
        };
        let keywords = match (field("keywordList"), field("keyword")) {
            (Some(ModValue::Table(list)), _) => Keywords::All(
                list.iter()
                    .map(|(_, item)| text(item))
                    .collect::<Result<_, _>>()?,
            ),
            (Some(_), _) => return Err(Unreadable),
            (None, None) => Keywords::One(None),
            (None, Some(keyword)) => Keywords::One(Some(text(keyword)?)),
        };
        let requirements = match field("gemRequirements") {
            None => Vec::new(),
            Some(ModValue::Table(list)) => list
                .iter()
                .map(|(name, value)| Ok((requirement(name)?, number(value)?)))
                .collect::<Result<_, _>>()?,
            Some(_) => return Err(Unreadable),
        };
        Ok(Self {
            key,
            keywords,
            requirements,
            value: amount,
        })
    }
}

fn text(value: &ModValue) -> Result<Box<str>, Unreadable> {
    match value {
        ModValue::Str(text) => Ok(text.clone()),
        _ => Err(Unreadable),
    }
}

fn number(value: &ModValue) -> Result<f64, Unreadable> {
    match value {
        ModValue::Number(number) => Ok(*number),
        _ => Err(Unreadable),
    }
}

fn requirement(key: &TableKey) -> Result<Requirement, Unreadable> {
    match key {
        TableKey::Str(name) => match &**name {
            "reqStr" => Ok(Requirement::Strength),
            "reqDex" => Ok(Requirement::Dexterity),
            "reqInt" => Ok(Requirement::Intelligence),
            _ => Err(Unreadable),
        },
        TableKey::Int(_) => Err(Unreadable),
    }
}

/// An effect a property may apply to: its gem, and whether that gem is corrupted, which only an
/// active effect records.
#[derive(Clone, Copy, Debug)]
pub(super) struct Target<'d> {
    pub(super) gem: &'d Gem,
    pub(super) corrupted: bool,
}

/// A level and a quality, as an effect holds them; a quality Lua holds as nil is NaN.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Grade {
    pub(super) level: f64,
    pub(super) quality: f64,
}

/// A keyword match that depends on the order `pairs` visits the gems in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Ambiguous;

impl GemProperty {
    /// `applyGemMods` for one mod: adds the value to `grade` when every keyword matches
    /// `target` and the gem exceeds every requirement.
    pub(super) fn apply(
        &self,
        target: Target<'_>,
        names: &BaseNames,
        grade: &mut Grade,
    ) -> Result<(), Ambiguous> {
        let matches = match &self.keywords {
            Keywords::One(keyword) => match keyword {
                Some(keyword) => is_type(target, keyword, names)?,
                None => false,
            },
            Keywords::All(keywords) => {
                let mut all = true;
                for keyword in keywords {
                    if !is_type(target, keyword, names)? {
                        all = false;
                        break;
                    }
                }
                all
            }
        };
        let required = &target.gem.requirements;
        let exceeds = self.requirements.iter().all(|&(requirement, value)| {
            let has = match requirement {
                Requirement::Strength => required.strength,
                Requirement::Dexterity => required.dexterity,
                Requirement::Intelligence => required.intelligence,
            };
            f64::from(has) > value
        });
        if matches && exceeds {
            let field = match self.key {
                GemKey::Level => &mut grade.level,
                GemKey::Quality => &mut grade.quality,
            };
            let base = if field.is_nan() { 0.0 } else { *field };
            *field = base + self.value;
        }
        Ok(())
    }
}

/// `gemIsType(effect, keyword, true)`.
fn is_type(target: Target<'_>, keyword: &str, names: &BaseNames) -> Result<bool, Ambiguous> {
    let gem = target.gem;
    let tag = |name: &str| gem.tags.iter().any(|tag| &**tag == name);
    let name = gem.name.to_ascii_lowercase();
    let active_skill = matches!(keyword, "active skill" | "grants_active_skill" | "skill");
    let matched = keyword == "all"
        || (keyword == "corrupted" && target.corrupted)
        || (keyword == "elemental" && (tag("fire") || tag("cold") || tag("lightning")))
        || (keyword == "aoe" && tag("area"))
        || (keyword == "trap or mine" && (tag("trap") || tag("mine")))
        || (active_skill && tag("grants_active_skill") && !tag("support"))
        || (keyword == "non-vaal" && !tag("vaal"))
        || keyword == name
        || keyword == name.strip_prefix("vaal ").unwrap_or(&name)
        || (!active_skill && tag(keyword));
    if matched {
        return Ok(true);
    }
    names.same_game_id(&name, &keyword.to_ascii_lowercase())
}

/// PoB's `data.gemForBaseName` as game ids: each gem's base name (its name, with ` Support` for
/// a support but Barrage) and its base type name, lower-cased, with the game ids of the gems
/// that write it. PoB keeps the last gem `pairs` visits, so a name of several game ids is
/// ambiguous.
#[derive(Debug, Default)]
pub(super) struct BaseNames(BTreeMap<Box<str>, Vec<Box<str>>>);

impl BaseNames {
    /// The base names of `data`'s gems, but those of a unique item's own triggered skills.
    pub(super) fn new(data: &GameData) -> Self {
        let mut names: BTreeMap<Box<str>, Vec<Box<str>>> = BTreeMap::new();
        for gem in data.gems().iter().filter(|gem| !gem.unique_triggered) {
            let support = gem.tags.iter().any(|tag| &**tag == "support");
            let base = if support && &*gem.granted_effect != "SupportBarrage" {
                format!("{} Support", gem.name)
            } else {
                gem.name.to_string()
            };
            let type_name = gem.base_type_name.as_deref().filter(|name| *name != base);
            for name in std::iter::once(base.as_str()).chain(type_name) {
                let ids = names.entry(name.to_ascii_lowercase().into()).or_default();
                if !ids.contains(&gem.game_id) {
                    ids.push(gem.game_id.clone());
                }
            }
        }
        Self(names)
    }

    /// The bytes [`new`](Self::new) allocates at most for `data`.
    pub(super) fn bytes(data: &GameData) -> usize {
        let per_gem = |gem: &Gem| {
            let names = gem.name.len() + gem.base_type_name.as_deref().map_or(0, str::len);
            2 * (names + gem.game_id.len() + 128)
        };
        data.gems().iter().map(per_gem).sum()
    }

    /// `isGemIdSame(name, keyword, true)`: whether both names are base names of the same game
    /// id.
    fn same_game_id(&self, name: &str, keyword: &str) -> Result<bool, Ambiguous> {
        let (Some(of_name), Some(of_keyword)) = (self.0.get(name), self.0.get(keyword)) else {
            return Ok(false);
        };
        if !of_name.iter().any(|id| of_keyword.contains(id)) {
            return Ok(false);
        }
        if of_name.len() == 1 && of_keyword.len() == 1 {
            Ok(true)
        } else {
            Err(Ambiguous)
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::fs;
    use std::path::Path;
    use std::sync::LazyLock;

    use tc_core::canon;
    use tc_core::model::Modifier;
    use tc_data::Manifest;

    use super::*;

    static DATA: LazyLock<GameData> = LazyLock::new(|| {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        let dir = fs::read_dir(&root)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .find(|path| {
                path.file_name()
                    .unwrap()
                    .to_str()
                    .unwrap()
                    .starts_with("pob-")
            })
            .unwrap();
        let manifest = fs::read(dir.join("manifest.json")).unwrap();
        let files: BTreeMap<String, Vec<u8>> = Manifest::parse(&manifest)
            .unwrap()
            .files
            .into_iter()
            .map(|entry| (entry.path.clone(), fs::read(dir.join(&entry.path)).unwrap()))
            .collect();
        GameData::load(&manifest, |path| files.get(path).map(Vec::as_slice)).unwrap()
    });

    static NAMES: LazyLock<BaseNames> = LazyLock::new(|| BaseNames::new(&DATA));

    /// The `GemProperty` LIST mod whose value is the canon JSON `value`, read.
    fn property(value: &str) -> Result<GemProperty, Unreadable> {
        let json = format!(
            r#"{{"flags":0,"keywordFlags":0,"name":"GemProperty","type":"LIST","value":{value}}}"#
        );
        let modifier = Modifier::try_from(&canon::decode(json.as_bytes()).unwrap()).unwrap();
        GemProperty::try_from(&modifier.value)
    }

    fn gem(name: &str) -> &'static Gem {
        let mut gems = DATA.gems().iter().filter(|gem| &*gem.name == name);
        gems.find(|gem| !gem.unique_triggered).unwrap()
    }

    /// The grade of an effect of gem `name` at level 10 and quality 5 after `value` applies.
    fn applied(value: &str, name: &str, corrupted: bool) -> Grade {
        let target = Target {
            gem: gem(name),
            corrupted,
        };
        let mut grade = Grade {
            level: 10.0,
            quality: 5.0,
        };
        property(value)
            .unwrap()
            .apply(target, &NAMES, &mut grade)
            .unwrap();
        grade
    }

    /// Whether keyword `keyword` matches gem `name`, uncorrupted.
    fn matches(keyword: &str, name: &str) -> bool {
        let value = format!(r#"{{"key":"level","keyword":"{keyword}","value":1}}"#);
        applied(&value, name, false).level.total_cmp(&11.0).is_eq()
    }

    #[test]
    fn gem_property_keyword_matches_as_gem_is_type() {
        for (keyword, name, want) in [
            ("all", "Abiding Hex", true),
            ("elemental", "Fireball", true),
            ("elemental", "Barrage", false),
            ("aoe", "Fireball", true),
            ("aoe", "Spark", false),
            ("trap or mine", "Fire Trap", true),
            ("trap or mine", "Fireball", false),
            ("grants_active_skill", "Fireball", true),
            ("active skill", "Fireball", true),
            ("skill", "Abiding Hex", false),
            ("non-vaal", "Vaal Standard", true),
            ("fireball", "Fireball", true),
            ("standard", "Vaal Standard", true),
            ("vaal standard", "Vaal Standard", true),
            ("load ice shards", "Ice Shards", true),
            ("abiding hex support", "Abiding Hex", false),
            ("spark", "Fireball", false),
            ("spell", "Fireball", true),
            ("attack", "Fireball", false),
            ("Fireball", "Fireball", true),
            ("Spark", "Fireball", false),
        ] {
            assert_eq!(matches(keyword, name), want, "{keyword} on {name}");
        }
    }

    #[test]
    fn gem_property_corrupted_matches_only_a_corrupted_effect() {
        let value = r#"{"key":"level","keyword":"corrupted","value":1}"#;
        assert_eq!(applied(value, "Fireball", true).level, 11.0);
        assert_eq!(applied(value, "Fireball", false).level, 10.0);
    }

    #[test]
    fn gem_property_keyword_list_needs_every_keyword_and_a_missing_keyword_matches_nothing() {
        let both = r#"{"key":"level","keywordList":["fire","spell"],"value":2}"#;
        assert_eq!(applied(both, "Fireball", false).level, 12.0);
        let one = r#"{"key":"level","keywordList":["fire","attack"],"value":2}"#;
        assert_eq!(applied(one, "Fireball", false).level, 10.0);
        let none = r#"{"key":"level","value":2}"#;
        assert_eq!(applied(none, "Fireball", false).level, 10.0);
    }

    #[test]
    fn gem_property_requirements_must_be_exceeded() {
        let int = r#"{"gemRequirements":{"reqInt":1},"key":"level","keyword":"all","value":2}"#;
        assert_eq!(applied(int, "Fireball", false).level, 12.0);
        let dex = r#"{"gemRequirements":{"reqDex":1},"key":"level","keyword":"all","value":2}"#;
        assert_eq!(applied(dex, "Fireball", false).level, 10.0);
        let at = r#"{"gemRequirements":{"reqInt":100},"key":"level","keyword":"all","value":2}"#;
        assert_eq!(applied(at, "Fireball", false).level, 10.0);
    }

    #[test]
    fn gem_property_quality_adds_to_quality_and_to_nil_as_zero() {
        let value = r#"{"key":"quality","keyword":"all","value":2}"#;
        assert_eq!(
            applied(value, "Fireball", false),
            Grade {
                level: 10.0,
                quality: 7.0
            }
        );
        let target = Target {
            gem: gem("Fireball"),
            corrupted: false,
        };
        let mut grade = Grade {
            level: 1.0,
            quality: f64::NAN,
        };
        let property = property(value).unwrap();
        property.apply(target, &NAMES, &mut grade).unwrap();
        assert_eq!(grade.quality, 2.0);
    }

    #[test]
    fn gem_property_unreadable_payloads_are_rejected() {
        for value in [
            r#""all""#,
            r#"{"key":"corruptLevel","keyword":"all","value":1}"#,
            r#"{"key":"level","keyword":"all"}"#,
            r#"{"key":"level","keyword":3,"value":1}"#,
            r#"{"key":"level","keywordList":"all","value":1}"#,
            r#"{"key":"level","keywordList":["all",2],"value":1}"#,
            r#"{"gemRequirements":{"reqLevel":1},"key":"level","keyword":"all","value":1}"#,
            r#"{"gemRequirements":{"reqInt":"1"},"key":"level","keyword":"all","value":1}"#,
        ] {
            assert_eq!(property(value), Err(Unreadable), "{value}");
        }
    }

    #[test]
    fn gem_property_base_name_shared_by_several_game_ids_is_ambiguous() {
        let id = |id: &str| -> Box<str> { id.into() };
        let names = BaseNames(BTreeMap::from([
            (id("a"), vec![id("1"), id("2")]),
            (id("b"), vec![id("2")]),
            (id("c"), vec![id("3")]),
            (id("d"), vec![id("3")]),
        ]));
        assert_eq!(names.same_game_id("a", "b"), Err(Ambiguous));
        assert_eq!(names.same_game_id("a", "c"), Ok(false));
        assert_eq!(names.same_game_id("c", "d"), Ok(true));
        assert_eq!(names.same_game_id("c", "e"), Ok(false));
    }
}
