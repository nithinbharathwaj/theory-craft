// Behaviour reference: src/Classes/GemSelectControl.lua UpdateSortCache canSupport
// (lines 278-288) @ 868135ae.

use tc_core::RequestBudget;
use tc_core::budget::Counter;
use tc_data::{GameData, Gem, Skill};
use tc_engine::CalcError;
use tc_engine::setup::SupportTarget;

use crate::Error;
use crate::json::{Object, text};

/// The version of the [`gems_json`] payload. Fields are only ever added; a change that removes
/// or redefines one raises it.
pub const GEMS_VERSION: u32 = 1;

const SUPPORTS_STAGE: &str = "supports";

const BYTES_PER_RECORD_BYTE: usize = 4;

/// Every gem of `data` as `{"version","gems":[…]}`, ascending by id.
///
/// A gem is `{"id","name","gemType","support","tags","tagString","reqStr","reqDex","reqInt",
/// "naturalMaxLevel","skills"}`: `support` is whether the skill the gem grants first is a
/// support, `tags` ascending, the requirements PoB's attribute weights. Each skill the gem grants
/// that the data has is `{"id","name","icon","fromItem","fromTree","legacy","lineage",
/// "statSets"}`, in the gem's order, with `icon` `null` when the data gives none, `lineage` PoB's
/// `isLineage` and `statSets` the labels of its stat sets in PoB's order.
///
/// # Errors
///
/// [`Error::Data`] when a granted skill's record does not hold a skill.
pub fn gems_json(data: &GameData) -> Result<String, Error> {
    let gems = data
        .gems()
        .iter()
        .map(|gem| gem_json(data, gem))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Object::new()
        .int("version", GEMS_VERSION)
        .raw("gems", &list(gems))
        .finish())
}

fn gem_json(data: &GameData, gem: &Gem) -> Result<String, Error> {
    let skills = gem
        .skills
        .iter()
        .filter_map(|id| data.skill(id).transpose())
        .collect::<Result<Vec<_>, _>>()
        .map_err(Error::Data)?;
    let support = skills
        .iter()
        .any(|skill| skill.id == gem.granted_effect && skill.support);
    Ok(Object::new()
        .text("id", &gem.id)
        .text("name", &gem.name)
        .text("gemType", &gem.gem_type)
        .flag("support", support)
        .raw("tags", &list(gem.tags.iter().map(|tag| text(tag))))
        .text("tagString", &gem.tag_string)
        .int("reqStr", gem.requirements.strength)
        .int("reqDex", gem.requirements.dexterity)
        .int("reqInt", gem.requirements.intelligence)
        .int("naturalMaxLevel", gem.natural_max_level)
        .raw("skills", &list(skills.iter().map(skill_json)))
        .finish())
}

fn skill_json(skill: &Skill) -> String {
    let labels = skill.stat_sets.iter().map(|set| text(&set.label));
    Object::new()
        .text("id", &skill.id)
        .text("name", &skill.name)
        .raw(
            "icon",
            &skill.icon.as_deref().map_or("null".to_owned(), text),
        )
        .flag("fromItem", skill.from_item)
        .flag("fromTree", skill.from_tree)
        .flag("legacy", skill.legacy)
        .flag("lineage", skill.lineage)
        .raw("statSets", &list(labels))
        .finish()
}

/// The support gems of the data, each with the skill it grants first, read once for
/// [`supports_json`](Self::supports_json).
#[derive(Debug)]
pub struct SupportGems {
    gems: Box<[(Box<str>, Skill)]>,
}

impl SupportGems {
    /// Reads the skill of every support gem of `data`.
    ///
    /// # Errors
    ///
    /// [`Error::Data`] when a gem's skill record does not hold a skill.
    pub fn new(data: &GameData) -> Result<Self, Error> {
        let mut gems = Vec::new();
        for gem in data.gems() {
            let skill = data.skill(&gem.granted_effect).map_err(Error::Data)?;
            if let Some(skill) = skill.filter(|skill| skill.support) {
                gems.push((gem.id.clone(), skill));
            }
        }
        Ok(Self { gems: gems.into() })
    }

    /// The ids of the support gems that can support the skill `skill` of `data` beside the
    /// supports `linked`, as `[…]` ascending, or `null` when `data` has no skill `skill`.
    ///
    /// `linked` are the skill ids of the supports linked to it, in the group's order; an id that
    /// is not a support skill of `data` is passed over. The types they add count, as PoB's gem
    /// selector sees the skill, after a later support of a gem family replaces an earlier one
    /// (see [`SupportTarget::new`]). The skills read are reserved in `budget`, and the passes
    /// over `linked` charged as iterations, before they run.
    ///
    /// # Errors
    ///
    /// [`Error::Calc`] with [`CalcError::BudgetExceeded`] when `budget` runs out, and
    /// [`Error::Data`] when a skill's record does not hold a skill.
    pub fn supports_json(
        &self,
        data: &GameData,
        skill: &str,
        linked: &[&str],
        budget: &mut RequestBudget,
    ) -> Result<String, Error> {
        let previous = budget.enter_stage(SUPPORTS_STAGE);
        let supports = self.supports(data, skill, linked, budget);
        budget.enter_stage(previous);
        Ok(supports?.map_or_else(|| "null".to_owned(), |ids| list(ids.into_iter().map(text))))
    }

    fn supports(
        &self,
        data: &GameData,
        skill: &str,
        linked: &[&str],
        budget: &mut RequestBudget,
    ) -> Result<Option<Vec<&str>>, Error> {
        let Some(active) = read(data, skill, budget)? else {
            return Ok(None);
        };
        let mut supports = Vec::new();
        for id in linked {
            supports.extend(read(data, id, budget)?.filter(|support| support.support));
        }
        let passes = supports.len().saturating_mul(2).saturating_add(2);
        budget
            .charge_iter(Counter::Iterations, supports.len().saturating_mul(passes))
            .map_err(budget_exceeded)?;
        let linked: Vec<&Skill> = supports.iter().collect();
        let target = SupportTarget::new(&active, &linked);
        let ids = self
            .gems
            .iter()
            .filter(|(_, support)| target.accepts(support))
            .map(|(id, _)| &**id)
            .collect();
        Ok(Some(ids))
    }
}

fn read(data: &GameData, id: &str, budget: &mut RequestBudget) -> Result<Option<Skill>, Error> {
    let len = data.skill_record_len(id).unwrap_or(0);
    budget
        .reserve_bytes(len.saturating_mul(BYTES_PER_RECORD_BYTE))
        .map_err(budget_exceeded)?;
    data.skill(id).map_err(Error::Data)
}

fn budget_exceeded(exceeded: tc_core::budget::BudgetExceeded) -> Error {
    Error::Calc(CalcError::BudgetExceeded(exceeded))
}

fn list(items: impl IntoIterator<Item = String>) -> String {
    format!("[{}]", items.into_iter().collect::<Vec<_>>().join(","))
}
