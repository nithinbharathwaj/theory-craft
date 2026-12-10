//! The config section: config sets, their inputs and custom modifier blocks.

use std::collections::BTreeMap;

use super::{attr, elements, integer, invalid, missing, required};
use crate::{BuildError, Element, Node};

/// A config set: the inputs, placeholders and custom modifier blocks.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct ConfigSet {
    /// Config inputs by name, without `customMods` (moved into [`Self::custom_mods`]). As in PoB2,
    /// a placeholder with a string value is an input.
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

// Behaviour reference: src/Classes/ConfigTab.lua Load @ 0ed218c5
pub(super) fn active_config_set(config: &Element) -> Result<ConfigSet, BuildError> {
    let mut sets: Vec<(u32, ConfigSet)> = Vec::new();
    for child in elements(config) {
        match child.name.as_str() {
            "ConfigSet" => {
                let id = integer(required(child, "ConfigSet", "id")?)
                    .filter(|id| sets.iter().all(|(seen, _)| seen != id))
                    .ok_or(invalid("ConfigSet", "id"))?;
                sets.push((id, config_set(child)?));
            }
            "Input" | "Placeholder" | "CustomModifierBlock" => {
                return Err(BuildError::Unsupported {
                    feature: "config outside a config set",
                });
            }
            _ => {}
        }
    }
    if sets.is_empty() {
        return Ok(ConfigSet::default());
    }
    let active = attr(config, "activeConfigSet").map_or(Some(1), integer);
    sets.into_iter()
        .find(|(id, _)| Some(*id) == active)
        .map(|(_, set)| set)
        .ok_or(invalid("Config", "activeConfigSet"))
}

fn config_set(set: &Element) -> Result<ConfigSet, BuildError> {
    let mut out = ConfigSet {
        custom_mods: Vec::new(),
        ..ConfigSet::default()
    };
    for child in elements(set) {
        match child.name.as_str() {
            "Input" => {
                let (name, value) = input(child)?;
                out.inputs.insert(name.to_owned(), value);
            }
            "Placeholder" => {
                const PLACEHOLDER: &str = "Placeholder";
                let name = required(child, PLACEHOLDER, "name")?.to_owned();
                if let Some(text) = attr(child, "number") {
                    let value = number(text).ok_or(invalid(PLACEHOLDER, "number"))?;
                    out.placeholders.insert(name, value);
                } else if let Some(text) = attr(child, "string") {
                    out.inputs.insert(name, ConfigValue::Text(text.to_owned()));
                } else {
                    return Err(missing(PLACEHOLDER, "number"));
                }
            }
            "CustomModifierBlock" => out.custom_mods.push(custom_mod_block(child)?),
            _ => {}
        }
    }
    move_legacy_custom_mods(&mut out)?;
    Ok(out)
}

fn input(input: &Element) -> Result<(&str, ConfigValue), BuildError> {
    const INPUT: &str = "Input";
    let name = required(input, INPUT, "name")?;
    let value = if let Some(text) = attr(input, "number") {
        ConfigValue::Number(number(text).ok_or(invalid(INPUT, "number"))?)
    } else if let Some(text) = attr(input, "string") {
        ConfigValue::Text(input_text(name, text))
    } else if let Some(text) = attr(input, "boolean") {
        ConfigValue::Boolean(boolean(text).ok_or(invalid(INPUT, "boolean"))?)
    } else {
        return Err(missing(INPUT, "value"));
    };
    Ok((name, value))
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
    let enabled = match attr(block, "enabled") {
        None => true,
        Some(text) => boolean(text).ok_or(invalid(BLOCK, "enabled"))?,
    };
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
        Some(ConfigValue::Number(_) | ConfigValue::Boolean(_)) => {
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

/// Lua's `%s`: space, tab, line feed, vertical tab, form feed and carriage return.
fn is_lua_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\x0b' | '\x0c' | '\r')
}

/// A finite number in Rust's float syntax, which covers every number PoB2 writes.
fn number(text: &str) -> Option<f64> {
    text.parse().ok().filter(|n: &f64| n.is_finite())
}

fn boolean(text: &str) -> Option<bool> {
    match text {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}
