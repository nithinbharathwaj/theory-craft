use tc_core::RequestBudget;
use tc_core::calc::pob_math::lua::{Scalar, tonumber};

use super::json::{self, Lua, Table};
use crate::model::reserve_items;
use crate::{BuildError, Limits, PlannerFault, WeaponSet};

// Behaviour reference: src/Modules/BuildExportPoE2.lua ReadFile, finalEntries, ImportTree,
// ImportSkills; src/Classes/ImportTab.lua (name) @ 60e8e7c4

const STAGE: &str = "import.planner";

/// A BuildPlanner file, reduced to the fields PoB2 imports. Strings are bytes, as Lua keeps
/// them.
#[derive(Clone, Debug, PartialEq)]
pub struct File {
    /// `name`, when it is a string.
    pub name: Option<Vec<u8>>,
    /// `ascendancy`, as Lua sees it.
    pub ascendancy: Value,
    /// The `passives` entries of the plan's final stage, in file order.
    pub passives: Vec<Passive>,
    /// The `skills` entries of the plan's final stage, in file order.
    pub skills: Vec<Skill>,
}

/// A passive entry.
#[derive(Clone, Debug, PartialEq)]
pub struct Passive {
    /// `id`, as Lua sees it.
    pub id: Value,
    /// `weapon_set`, read with Lua's `tonumber`.
    pub weapon_set: WeaponSetChoice,
    /// `additional_text`, when it is a string.
    pub note: Option<Vec<u8>>,
}

/// A skill entry.
#[derive(Clone, Debug, PartialEq)]
pub struct Skill {
    /// `id`, as Lua sees it.
    pub id: Value,
    /// The `id`s of the `support_skills` entries of the plan's final stage, in file order.
    pub supports: Vec<Value>,
}

/// A field as Lua sees it after decoding.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    /// Missing, or `null`.
    Nil,
    /// `true` or `false`.
    Boolean(bool),
    /// A number.
    Number(f64),
    /// A string.
    String(Vec<u8>),
    /// An array or object.
    Table,
}

/// A passive's `weapon_set` as PoB2 reads it: `tonumber(weapon_set) or 0`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WeaponSetChoice {
    /// 0, or a value `tonumber` does not read.
    None,
    /// 1, 2 or 3.
    Set(WeaponSet),
    /// Any other number.
    Unsupported,
}

/// Reads a BuildPlanner file as PoB2 does, with dkjson's lenient grammar and PoB2's type
/// coercions, as stage `import.planner` of `budget`.
///
/// # Errors
///
/// [`BuildError::InvalidPlanner`] for a file over a [`Limits`] cap, one that does not decode,
/// or a root that is not a table; [`BuildError::BudgetExceeded`] or [`BuildError::OutOfMemory`].
pub fn read(bytes: &[u8], limits: &Limits, budget: &mut RequestBudget) -> Result<File, BuildError> {
    let outer = budget.enter_stage(STAGE);
    let file = read_root(bytes, limits, budget);
    budget.enter_stage(outer);
    file
}

fn read_root(
    bytes: &[u8],
    limits: &Limits,
    budget: &mut RequestBudget,
) -> Result<File, BuildError> {
    let Some(Lua::Table(root)) = json::decode(bytes, limits, budget)? else {
        return Err(BuildError::InvalidPlanner(PlannerFault::NotABuild));
    };
    let mut passives = Vec::new();
    for entry in final_entries(root.field("passives")) {
        reserve_items(&mut passives, 1, budget)?;
        passives.push(Passive {
            id: value(entry.field("id"), budget)?,
            weapon_set: weapon_set(entry.field("weapon_set")),
            note: string(entry.field("additional_text"), budget)?,
        });
    }
    let mut skills = Vec::new();
    for entry in final_entries(root.field("skills")) {
        let mut supports = Vec::new();
        for support in final_entries(entry.field("support_skills")) {
            reserve_items(&mut supports, 1, budget)?;
            supports.push(value(support.field("id"), budget)?);
        }
        reserve_items(&mut skills, 1, budget)?;
        skills.push(Skill {
            id: value(entry.field("id"), budget)?,
            supports,
        });
    }
    Ok(File {
        name: string(root.field("name"), budget)?,
        ascendancy: value(root.field("ascendancy"), budget)?,
        passives,
        skills,
    })
}

/// A list entry: a string `s` stands for `{id = s}`.
#[derive(Clone, Copy)]
enum Entry<'a> {
    Id(&'a Lua),
    Table(&'a Table),
}

impl<'a> Entry<'a> {
    fn field(self, name: &str) -> Option<&'a Lua> {
        match self {
            Entry::Id(id) => (name == "id").then_some(id),
            Entry::Table(table) => table.field(name),
        }
    }

    /// `tonumber(level_interval[2])` when `level_interval` is a table, else infinity.
    fn level(self) -> f64 {
        match self.field("level_interval") {
            Some(Lua::Table(interval)) => interval.item(2).and_then(number),
            _ => None,
        }
        .unwrap_or(f64::INFINITY)
    }
}

/// `finalEntries`: the string and table items up to the first hole, then those whose level is
/// at least the highest finite level, or 0 when there is none.
fn final_entries(list: Option<&Lua>) -> Vec<Entry<'_>> {
    let Some(Lua::Table(list)) = list else {
        return Vec::new();
    };
    let entries: Vec<(Entry<'_>, f64)> = list
        .ipairs()
        .filter_map(|item| match item {
            Lua::String(_) => Some(Entry::Id(item)),
            Lua::Table(table) => Some(Entry::Table(table)),
            Lua::Boolean(_) | Lua::Number(_) => None,
        })
        .map(|entry| (entry, entry.level()))
        .collect();
    let top = entries
        .iter()
        .map(|&(_, level)| level)
        .filter(|&level| level < f64::INFINITY)
        .fold(0.0, f64::max);
    entries
        .into_iter()
        .filter(|&(_, level)| level >= top)
        .map(|(entry, _)| entry)
        .collect()
}

fn value(field: Option<&Lua>, budget: &mut RequestBudget) -> Result<Value, BuildError> {
    Ok(match field {
        None => Value::Nil,
        Some(Lua::Boolean(b)) => Value::Boolean(*b),
        Some(Lua::Number(x)) => Value::Number(*x),
        Some(Lua::String(text)) => Value::String(copy(text, budget)?),
        Some(Lua::Table(_)) => Value::Table,
    })
}

fn string(field: Option<&Lua>, budget: &mut RequestBudget) -> Result<Option<Vec<u8>>, BuildError> {
    match field {
        Some(Lua::String(text)) => copy(text, budget).map(Some),
        _ => Ok(None),
    }
}

fn copy(text: &[u8], budget: &mut RequestBudget) -> Result<Vec<u8>, BuildError> {
    budget.reserve_bytes(text.len())?;
    Ok(text.to_vec())
}

fn number(field: &Lua) -> Option<f64> {
    match field {
        Lua::Number(x) => tonumber(Scalar::Number(*x)),
        Lua::String(text) => tonumber(Scalar::String(text)),
        Lua::Boolean(_) | Lua::Table(_) => None,
    }
}

fn weapon_set(field: Option<&Lua>) -> WeaponSetChoice {
    match field.and_then(number).unwrap_or(0.0) {
        0.0 => WeaponSetChoice::None,
        1.0 => WeaponSetChoice::Set(WeaponSet::First),
        2.0 => WeaponSetChoice::Set(WeaponSet::Second),
        3.0 => WeaponSetChoice::Set(WeaponSet::Third),
        _ => WeaponSetChoice::Unsupported,
    }
}
