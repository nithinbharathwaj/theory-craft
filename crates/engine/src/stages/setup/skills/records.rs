//! The skill records a resolution reads, each decoded once and shared.

use std::collections::BTreeMap;
use std::sync::Arc;

use tc_core::RequestBudget;
use tc_data::{GameData, Skill};

use crate::CalcError;

/// The bytes reserved per byte of a skill's record before decoding it: the decoded record and
/// the skill it builds.
const BYTES_PER_RECORD_BYTE: usize = 4;

/// The game data and the skills read from it so far, by id; `None` for an id the data lacks.
#[derive(Debug)]
pub(super) struct SkillRecords<'d> {
    data: &'d GameData,
    read: BTreeMap<Box<str>, Option<Arc<Skill>>>,
}

impl<'d> SkillRecords<'d> {
    /// No skill read yet from `data`.
    pub(super) fn new(data: &'d GameData) -> Self {
        Self {
            data,
            read: BTreeMap::new(),
        }
    }

    /// The game data.
    pub(super) fn data(&self) -> &'d GameData {
        self.data
    }

    /// The skill `id`: decoded on its first read, after reserving what decoding it and keeping
    /// it allocates, and shared afterwards.
    pub(super) fn skill(
        &mut self,
        id: &str,
        budget: &mut RequestBudget,
    ) -> Result<Option<Arc<Skill>>, CalcError> {
        if let Some(skill) = self.read.get(id) {
            return Ok(skill.clone());
        }
        let len = self.data.skill_record_len(id).unwrap_or(0);
        let entry = size_of::<(Box<str>, Option<Arc<Skill>>)>().saturating_add(id.len());
        budget.reserve_bytes(
            len.saturating_mul(BYTES_PER_RECORD_BYTE)
                .saturating_add(entry),
        )?;
        let skill = self
            .data
            .skill(id)
            .map_err(CalcError::SkillData)?
            .map(Arc::new);
        self.read.insert(id.into(), skill.clone());
        Ok(skill)
    }
}
