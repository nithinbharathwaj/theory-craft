//! The config section: config sets, their inputs and custom modifier blocks.

use std::collections::BTreeMap;

use tc_core::RequestBudget;
use tc_core::budget::{reserve_btree_entry, reserve_vec};

use super::{attr, elements, invalid, is_lua_space, lua_number, owned, required};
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
pub(super) fn active_config_set(
    config: &Element,
    budget: &mut RequestBudget,
) -> Result<ConfigSet, BuildError> {
    let mut sets: Vec<(f64, LoadedSet)> = Vec::new();
    for child in &config.children {
        let Node::Element(child) = child else {
            return Err(outside_sets());
        };
        if child.name != "ConfigSet" {
            return Err(outside_sets());
        }
        // `+ 0.0` folds -0 into 0, which Lua treats as the same key.
        // A nil or NaN id is a Lua table key error.
        let id = lua_number(Some(required(child, "ConfigSet", "id")?))
            .filter(|id| !id.is_nan())
            .ok_or(invalid("ConfigSet", "id"))?
            + 0.0;
        let set = config_set(child, budget)?;
        match sets
            .iter_mut()
            .find(|(seen, _)| seen.total_cmp(&id).is_eq())
        {
            Some(slot) => slot.1 = set,
            None => {
                reserve_vec(&mut sets, 1, budget)?;
                sets.push((id, set));
            }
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

/// A loaded config set, and the error PoB2 would hit building mods from it as the active set.
struct LoadedSet {
    set: ConfigSet,
    failure: Option<BuildError>,
}

/// The set `activeConfigSet` names, else the first set in document order, as PoB2 falls back to.
// Behaviour reference: src/Classes/ConfigTab.lua SetActiveConfigSet, BuildModList @ 0ed218c5
fn choose_active(config: &Element, sets: Vec<(f64, LoadedSet)>) -> Result<ConfigSet, BuildError> {
    let requested = lua_number(attr(config, "activeConfigSet")).unwrap_or(1.0) + 0.0;
    let index = sets
        .iter()
        .position(|(seen, _)| seen.total_cmp(&requested).is_eq())
        .unwrap_or(0);
    let (_, active) = sets
        .into_iter()
        .nth(index)
        .ok_or(invalid("Config", "activeConfigSet"))?;
    match active.failure {
        Some(failure) => Err(failure),
        None => Ok(active.set),
    }
}

/// Reads a config set. A block whose content is an element holds a Lua table, not text: PoB2
/// fails building mods from it when it is enabled and the table has children.
// Behaviour reference: src/Classes/ConfigTab.lua Load § CustomModifierBlock, BuildModList @ 0ed218c5
fn config_set(element: &Element, budget: &mut RequestBudget) -> Result<LoadedSet, BuildError> {
    let mut set = ConfigSet {
        custom_mods: Vec::new(),
        ..ConfigSet::default()
    };
    let mut failure = None;
    let mut opaque = Vec::new();
    for child in elements(element) {
        if child.name == "CustomModifierBlock" {
            let (block, table) = custom_mod_block(child, budget)?;
            if block.enabled && table.is_some_and(|e| !e.children.is_empty()) {
                failure.get_or_insert(invalid("CustomModifierBlock", "text"));
            }
            reserve_vec(&mut opaque, 1, budget)?;
            opaque.push(table.is_some());
            reserve_vec(&mut set.custom_mods, 1, budget)?;
            set.custom_mods.push(block);
        } else {
            read_entry(child, &mut set, budget)?;
        }
    }
    let lone_text = matches!(opaque.as_slice(), [false]);
    if let Some(moved) = move_legacy_custom_mods(&mut set, lone_text) {
        failure.get_or_insert(moved);
    }
    Ok(LoadedSet { set, failure })
}

/// Reads an `Input` or `Placeholder` into `set`. As in PoB2, an entry with
/// no name or no value is skipped, and one whose number Lua reads as nil removes the entry.
// Behaviour reference: src/Classes/ConfigTab.lua Load § setInputAndPlaceholder @ 0ed218c5
fn read_entry(
    entry: &Element,
    set: &mut ConfigSet,
    budget: &mut RequestBudget,
) -> Result<(), BuildError> {
    let name = attr(entry, "name");
    let number = lua_number(attr(entry, "number"));
    match (entry.name.as_str(), name) {
        ("Input", Some(name)) => {
            let value = if attr(entry, "number").is_some() {
                number.map(ConfigValue::Number)
            } else if let Some(text) = attr(entry, "string") {
                Some(ConfigValue::Text(input_text(name, text, budget)?))
            } else {
                attr(entry, "boolean").map(|text| ConfigValue::Boolean(text == "true"))
            };
            let clears = attr(entry, "number").is_some();
            set_or_remove(&mut set.inputs, name, value, clears, budget)?;
        }
        ("Placeholder", Some(name)) => {
            if attr(entry, "number").is_some() {
                set_or_remove(&mut set.placeholders, name, number, true, budget)?;
            } else if let Some(text) = attr(entry, "string") {
                let text = ConfigValue::Text(owned(text, budget)?);
                set_or_remove(&mut set.inputs, name, Some(text), false, budget)?;
            }
        }
        _ => {}
    }
    Ok(())
}

/// Stores `value` under `name`; a `None` value removes the entry when `clears` (Lua assigning
/// nil) and is skipped otherwise.
/// Reserves the entry and its name before inserting it.
fn set_or_remove<V>(
    map: &mut BTreeMap<String, V>,
    name: &str,
    value: Option<V>,
    clears: bool,
    budget: &mut RequestBudget,
) -> Result<(), BuildError> {
    match value {
        Some(value) => {
            reserve_btree_entry::<String, V>(budget)?;
            map.insert(owned(name, budget)?, value);
        }
        None if clears => {
            map.remove(name);
        }
        None => {}
    }
    Ok(())
}

/// The string PoB2 stores for an input, after its renames of older values.
///
/// `enemyIsBoss` holds four strings at once while it is rewritten: the title-cased text and three
/// replacements. Each is at most 1.6 times as long as the text (`Sirus` becomes `Pinnacle`), with
/// at most twice its length, or 8 bytes, in capacity, so 16 bytes per byte of text plus 32 are
/// reserved for them first. Any other input reserves its copy.
fn input_text(name: &str, text: &str, budget: &mut RequestBudget) -> Result<String, BuildError> {
    let bytes = if name == "enemyIsBoss" {
        text.len().saturating_mul(16).saturating_add(32)
    } else {
        text.len()
    };
    budget.reserve_bytes(bytes)?;
    Ok(match name {
        "enemyIsBoss" => title_case(text)
            .replace("Uber Atziri", "Boss")
            .replace("Shaper", "Pinnacle")
            .replace("Sirus", "Pinnacle"),
        "presetBossSkills" => text.strip_prefix("Uber ").unwrap_or(text).to_owned(),
        _ => text.to_owned(),
    })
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

/// A block, and the element PoB2 takes as its text when its first child is one (the block's
/// `text` is then empty).
fn custom_mod_block<'e>(
    block: &'e Element,
    budget: &mut RequestBudget,
) -> Result<(CustomModBlock, Option<&'e Element>), BuildError> {
    let (text, table) = match block.children.first() {
        None => (String::new(), None),
        Some(Node::Text(text)) => (owned(text, budget)?, None),
        Some(Node::Element(element)) => (String::new(), Some(element)),
    };
    let block = CustomModBlock {
        title: owned(attr(block, "title").unwrap_or("Default"), budget)?,
        enabled: attr(block, "enabled").is_none_or(|text| text == "true"),
        text,
    };
    Ok((block, table))
}

/// Moves the legacy `customMods` input into the blocks, as PoB2 does on load: it replaces no
/// block or a lone blank text block (whatever its title or state), and is otherwise discarded; a
/// set with no blocks gets a blank one. A number or `true` moved into a block is the error PoB2
/// hits building mods from it, returned for the caller to raise if the set is active.
// Behaviour reference: src/Classes/ConfigTab.lua Load § legacy migration @ 0ed218c5
fn move_legacy_custom_mods(set: &mut ConfigSet, lone_text: bool) -> Option<BuildError> {
    let blank = match set.custom_mods.as_slice() {
        [] => true,
        [only] => lone_text && only.text.is_empty(),
        _ => false,
    };
    let legacy = match set.inputs.remove("customMods") {
        Some(ConfigValue::Text(text)) if !text.is_empty() => Some(Ok(text)),
        Some(ConfigValue::Number(_) | ConfigValue::Boolean(true)) => Some(Err(())),
        // Lua's `false or ""` is "": a false legacy input is no text.
        Some(ConfigValue::Text(_) | ConfigValue::Boolean(false)) | None => None,
    };
    match legacy.filter(|_| blank) {
        Some(Ok(text)) => {
            set.custom_mods = vec![CustomModBlock {
                text,
                ..CustomModBlock::default()
            }];
            None
        }
        Some(Err(())) => {
            set.custom_mods = vec![CustomModBlock::default()];
            Some(invalid("Input", "customMods"))
        }
        None => {
            if set.custom_mods.is_empty() {
                set.custom_mods.push(CustomModBlock::default());
            }
            None
        }
    }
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
