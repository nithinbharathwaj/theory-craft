//! The config section: config sets, their inputs and custom modifier blocks.

use std::collections::BTreeMap;

use super::{attr, elements, invalid, is_lua_space, lua_number, missing};
use crate::{BuildError, Element, Node};

/// A config set: the inputs, placeholders and custom modifier blocks.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct ConfigSet {
    /// Config inputs by name, as saved, without `customMods` (moved into [`Self::custom_mods`]). As
    /// in PoB2, a placeholder with a string value is an input. The per-option defaults PoB2 fills
    /// in when it creates a set are not included; the caller layers them under these.
    pub inputs: BTreeMap<String, ConfigValue>,
    /// Numeric placeholders by name: the defaults shown for inputs left empty.
    pub placeholders: BTreeMap<String, f64>,
    /// The custom modifier blocks, in order; never empty.
    pub custom_mods: Vec<CustomModBlock>,
}

impl Default for ConfigSet {
    /// An empty set with one empty, enabled `Default` block, as PoB2 creates it.
    fn default() -> Self {
        Self {
            inputs: BTreeMap::new(),
            placeholders: BTreeMap::new(),
            custom_mods: vec![CustomModBlock::default()],
        }
    }
}

/// A config input value.
#[derive(Clone, Debug, PartialEq)]
pub enum ConfigValue {
    /// A number.
    Number(f64),
    /// A string.
    Text(String),
    /// A boolean.
    Boolean(bool),
}

/// A titled block of custom modifier lines.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct CustomModBlock {
    /// The title; PoB2 names the mods' source `Custom:<title>`.
    pub title: String,
    /// Whether the block's mods apply.
    pub enabled: bool,
    /// The block text, one modifier per line.
    pub text: String,
}

impl Default for CustomModBlock {
    /// An empty, enabled block titled `Default`.
    fn default() -> Self {
        Self {
            title: "Default".to_owned(),
            enabled: true,
            text: String::new(),
        }
    }
}

impl CustomModBlock {
    /// The modifier lines as PoB2 parses them: colour escapes (`^7`, `^xRRGGBB`) removed, then
    /// trimmed; blank lines are skipped.
    ///
    /// ```
    /// let mut block = tc_build::CustomModBlock::default();
    /// block.text = " ^7+10 to Strength\r\n\n^xFF0000a".to_owned();
    /// assert_eq!(block.lines().collect::<Vec<_>>(), ["+10 to Strength", "a"]);
    /// ```
    // Behaviour reference: src/Classes/ConfigTab.lua BuildModList § custom modifier groups @ 0ed218c5
    pub fn lines(&self) -> impl Iterator<Item = String> + '_ {
        self.text
            .split('\n')
            .map(|line| strip_escapes(line).trim_matches(is_lua_space).to_owned())
            .filter(|line| !line.is_empty())
    }
}

/// Reads the active config set. A set id seen twice keeps the later set, as in PoB2.
///
/// Anything else inside `Config` (entries in the format before sets, or text) leaves a gap in
/// PoB2's set order, after which it skips moving legacy custom mods; that is not modelled.
// Behaviour reference: src/Classes/ConfigTab.lua Load § configSetOrderList, legacy migration @ 0ed218c5
pub(super) fn active_config_set(config: &Element) -> Result<ConfigSet, BuildError> {
    let mut sets: Vec<(f64, ConfigSet)> = Vec::new();
    for child in &config.children {
        let Node::Element(child) = child else {
            return Err(outside_sets());
        };
        if child.name != "ConfigSet" {
            return Err(outside_sets());
        }
        // `+ 0.0` folds -0 into 0, which Lua treats as the same key.
        let id = lua_number(attr(child, "id"), "ConfigSet", "id")?
            .ok_or(missing("ConfigSet", "id"))?
            + 0.0;
        let set = config_set(child)?;
        match sets
            .iter_mut()
            .find(|(seen, _)| seen.total_cmp(&id).is_eq())
        {
            Some(slot) => slot.1 = set,
            None => sets.push((id, set)),
        }
    }
    if sets.is_empty() {
        return Ok(ConfigSet::default());
    }
    choose_active(config, sets)
}

fn outside_sets() -> BuildError {
    BuildError::Unsupported {
        feature: "config outside a config set",
    }
}

/// The set `activeConfigSet` names, else the first set in document order, as PoB2 falls back to.
// Behaviour reference: src/Classes/ConfigTab.lua SetActiveConfigSet @ 0ed218c5
fn choose_active(config: &Element, sets: Vec<(f64, ConfigSet)>) -> Result<ConfigSet, BuildError> {
    let requested = lua_number(attr(config, "activeConfigSet"), "Config", "activeConfigSet")?
        .unwrap_or(1.0)
        + 0.0;
    let index = sets
        .iter()
        .position(|(seen, _)| seen.total_cmp(&requested).is_eq())
        .unwrap_or(0);
    sets.into_iter()
        .nth(index)
        .map(|(_, set)| set)
        .ok_or(invalid("Config", "activeConfigSet"))
}

fn config_set(set: &Element) -> Result<ConfigSet, BuildError> {
    let mut out = ConfigSet {
        custom_mods: Vec::new(),
        ..ConfigSet::default()
    };
    for child in elements(set) {
        read_entry(child, &mut out)?;
    }
    move_legacy_custom_mods(&mut out)?;
    Ok(out)
}

/// Reads an `Input`, `Placeholder` or `CustomModifierBlock` into `set`. As in PoB2, an entry with
/// no name or no value is skipped, and one whose number Lua reads as nil removes the entry.
// Behaviour reference: src/Classes/ConfigTab.lua Load § setInputAndPlaceholder @ 0ed218c5
fn read_entry(entry: &Element, set: &mut ConfigSet) -> Result<(), BuildError> {
    let name = attr(entry, "name");
    let number = |element| lua_number(attr(entry, "number"), element, "number");
    match (entry.name.as_str(), name) {
        ("CustomModifierBlock", _) => set.custom_mods.push(custom_mod_block(entry)?),
        ("Input", Some(name)) => {
            let value = if attr(entry, "number").is_some() {
                number("Input")?.map(ConfigValue::Number)
            } else if let Some(text) = attr(entry, "string") {
                Some(ConfigValue::Text(input_text(name, text)))
            } else {
                attr(entry, "boolean").map(|text| ConfigValue::Boolean(text == "true"))
            };
            set_or_remove(
                &mut set.inputs,
                name,
                value,
                attr(entry, "number").is_some(),
            );
        }
        ("Placeholder", Some(name)) => {
            if attr(entry, "number").is_some() {
                let value = number("Placeholder")?;
                set_or_remove(&mut set.placeholders, name, value, true);
            } else if let Some(text) = attr(entry, "string") {
                set.inputs
                    .insert(name.to_owned(), ConfigValue::Text(text.to_owned()));
            }
        }
        _ => {}
    }
    Ok(())
}

/// Stores `value` under `name`; a `None` value removes the entry when `clears` (Lua assigning
/// nil) and is skipped otherwise.
fn set_or_remove<V>(map: &mut BTreeMap<String, V>, name: &str, value: Option<V>, clears: bool) {
    match value {
        Some(value) => {
            map.insert(name.to_owned(), value);
        }
        None if clears => {
            map.remove(name);
        }
        None => {}
    }
}

/// The string PoB2 stores for an input, after its renames of older values.
fn input_text(name: &str, text: &str) -> String {
    match name {
        "enemyIsBoss" => title_case(text)
            .replace("Uber Atziri", "Boss")
            .replace("Shaper", "Pinnacle")
            .replace("Sirus", "Pinnacle"),
        "presetBossSkills" => text.strip_prefix("Uber ").unwrap_or(text).to_owned(),
        _ => text.to_owned(),
    }
}

/// ASCII-lowercases `text`, then uppercases the first letter of each run of a lowercase letter
/// and following letters or digits (Lua `lower():gsub("(%l)(%w*)", …)`).
fn title_case(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_word = false;
    for c in text.chars().map(|c| c.to_ascii_lowercase()) {
        if in_word && c.is_ascii_alphanumeric() {
            out.push(c);
        } else {
            in_word = c.is_ascii_lowercase();
            out.push(c.to_ascii_uppercase());
        }
    }
    out
}

fn custom_mod_block(block: &Element) -> Result<CustomModBlock, BuildError> {
    const BLOCK: &str = "CustomModifierBlock";
    let enabled = attr(block, "enabled").is_none_or(|text| text == "true");
    let text = match block.children.first() {
        None => String::new(),
        Some(Node::Text(text)) => text.clone(),
        Some(Node::Element(_)) => return Err(invalid(BLOCK, "text")),
    };
    Ok(CustomModBlock {
        title: attr(block, "title").unwrap_or("Default").to_owned(),
        enabled,
        text,
    })
}

/// Moves the legacy `customMods` input into the blocks, as PoB2 does on load: it replaces a
/// lone blank block (whatever its title or state), and a set with no blocks gets a blank one.
fn move_legacy_custom_mods(set: &mut ConfigSet) -> Result<(), BuildError> {
    let legacy = match set.inputs.remove("customMods") {
        None => String::new(),
        Some(ConfigValue::Text(text)) => text,
        // Lua's `false or ""` is "": a false legacy input is no text.
        Some(ConfigValue::Boolean(false)) => String::new(),
        Some(ConfigValue::Number(_) | ConfigValue::Boolean(true)) => {
            return Err(invalid("Input", "customMods"));
        }
    };
    let blank = match set.custom_mods.as_slice() {
        [] => true,
        [only] => only.text.is_empty(),
        _ => false,
    };
    if !legacy.is_empty() && blank {
        set.custom_mods = vec![CustomModBlock {
            text: legacy,
            ..CustomModBlock::default()
        }];
    } else if set.custom_mods.is_empty() {
        set.custom_mods.push(CustomModBlock::default());
    }
    Ok(())
}

/// Removes `^` + digit, then `^x` + six hex digits, each in one left-to-right pass (PoB2's
/// `StripEscapes`).
fn strip_escapes(line: &str) -> String {
    let digits = remove_escapes(line.as_bytes(), 1, |b| {
        b.first().is_some_and(u8::is_ascii_digit)
    });
    let colours = remove_escapes(&digits, 7, |b| {
        b.first() == Some(&b'x')
            && b.get(1..7)
                .is_some_and(|hex| hex.iter().all(u8::is_ascii_hexdigit))
    });
    // Only ASCII is removed, so the bytes stay valid UTF-8 and nothing is replaced.
    String::from_utf8_lossy(&colours).into_owned()
}

/// `text` without each `^` whose following bytes satisfy `escape`, nor those `len` bytes.
fn remove_escapes(text: &[u8], len: usize, escape: impl Fn(&[u8]) -> bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    let mut i = 0;
    while let Some(&b) = text.get(i) {
        if b == b'^' && text.get(i + 1..).is_some_and(&escape) {
            i += 1 + len;
        } else {
            out.push(b);
            i += 1;
        }
    }
    out
}
