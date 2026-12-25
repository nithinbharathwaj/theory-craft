//! Which variant, version, base variant and variant group selections include a line.
//!
//! Behaviour reference: Classes/Item.lua ItemClass:CheckModLineVariant,
//! NormaliseVariantSelections @ 868135ae

use std::collections::BTreeSet;

use std::mem::size_of;

use tc_core::RequestBudget;
use tc_core::budget::Counter;

use super::Reader;
use crate::ItemError;
use crate::model::{IdSet, LineSelection};

impl<'k, 'c> Reader<'k, 'c> {
    pub(super) fn uses_versions_or_groups(&self) -> bool {
        !self.variants.versions.is_empty() || !self.groups.is_empty()
    }

    fn has_independent_variants(&self) -> bool {
        !self.variants.versions.is_empty()
            && !self.variants.names.is_empty()
            && self.groups.is_empty()
    }

    /// `GetModLineVariantCount`: how many times the item adds the mods of a line limited to
    /// `selection` and `active` as it is. An item that allows duplicate variants and uses no
    /// versions or groups adds them once per selected variant of the line's.
    pub(super) fn copies(&self, selection: &LineSelection, active: bool) -> u32 {
        let variants = selection
            .variants
            .as_ref()
            .filter(|_| self.allow_duplicate_variants && !self.uses_versions_or_groups());
        let Some(variants) = variants else {
            return u32::from(active);
        };
        let v = &self.variants;
        let selected = v.selected.is_some_and(|s| variants.contains(&s));
        let alternates = v
            .alternates
            .iter()
            .zip(self.alternates_enabled)
            .filter(|(alt, on)| *on && alt.is_some_and(|a| variants.contains(&a)));
        alternates.fold(u32::from(selected), |count, _| count.saturating_add(1))
    }

    /// Whether the item's selections include a line limited to `selection`.
    pub(super) fn includes(&self, selection: &LineSelection) -> bool {
        let v = &self.variants;
        if !self.uses_versions_or_groups() {
            if !v.bases.is_empty() && !allows_strictly(selection.bases.as_ref(), v.selected_base) {
                return false;
            }
            let Some(variants) = &selection.variants else {
                return true;
            };
            let alternates = v.alternates.iter().zip(self.alternates_enabled);
            return v.selected.is_some_and(|s| variants.contains(&s))
                || alternates
                    .into_iter()
                    .any(|(alt, on)| on && alt.is_some_and(|a| variants.contains(&a)));
        }
        if !allows_strictly(selection.versions.as_ref(), v.selected_version)
            || !allows_strictly(selection.bases.as_ref(), v.selected_base)
        {
            return false;
        }
        if let Some(groups) = &selection.groups {
            let Some(variants) = &selection.variants else {
                return false;
            };
            return groups
                .iter()
                .any(|g| v.groups.get(g).is_some_and(|s| variants.contains(s)));
        }
        match &selection.variants {
            Some(variants) if self.has_independent_variants() => {
                v.selected.is_some_and(|s| variants.contains(&s))
            }
            Some(_) => false,
            None => true,
        }
    }

    fn group_eligible(&self, group: u32, variant: u32) -> bool {
        let versions = self.groups.get(&group).and_then(|g| g.get(&variant));
        versions.is_some_and(|versions| {
            versions.contains(&0)
                || self
                    .variants
                    .selected_version
                    .is_some_and(|v| versions.contains(&v))
        })
    }

    fn group_options(&self, group: u32) -> Vec<u32> {
        let count = u32::try_from(self.variants.names.len()).unwrap_or(u32::MAX);
        (1..=count)
            .filter(|&v| self.group_eligible(group, v))
            .collect()
    }

    /// Clamps the version and independent variant and gives each variant group an eligible
    /// variant no other group has.
    pub(super) fn normalise_selections(
        &mut self,
        budget: &mut RequestBudget,
    ) -> Result<(), ItemError> {
        let options = self.groups.len().saturating_mul(self.variants.names.len());
        budget.charge_iter(Counter::Iterations, options.saturating_mul(2))?;
        budget.reserve_bytes(self.variants.names.len().saturating_mul(size_of::<u32>()))?;
        let clamp = |selected: Option<u32>, len: usize| {
            let len = u32::try_from(len).unwrap_or(u32::MAX);
            (len > 0).then(|| selected.unwrap_or(len).clamp(1, len))
        };
        let v = &mut self.variants;
        v.selected_version = clamp(v.selected_version, v.versions.len());
        if self.has_independent_variants() {
            self.variants.selected = clamp(self.variants.selected, self.variants.names.len());
        }
        let groups = &self.groups;
        self.variants
            .groups
            .retain(|group, _| groups.contains_key(group));
        let mut used = BTreeSet::new();
        let mut needs = Vec::new();
        for &group in self.groups.keys() {
            if self.group_options(group).is_empty() {
                continue;
            }
            match self.variants.groups.get(&group) {
                Some(&s) if self.group_eligible(group, s) && used.insert(s) => {}
                _ => needs.push(group),
            }
        }
        for group in needs {
            match self
                .group_options(group)
                .into_iter()
                .find(|v| !used.contains(v))
            {
                Some(selected) => {
                    self.variants.groups.insert(group, selected);
                    used.insert(selected);
                }
                None => {
                    self.variants.groups.remove(&group);
                }
            }
        }
        Ok(())
    }
}

/// Whether a selection list allows `selected`: no list, no selection, or a list holding it.
pub(super) fn allows(list: Option<&IdSet>, selected: Option<u32>) -> bool {
    match (list, selected) {
        (Some(list), Some(selected)) => list.contains(&selected),
        _ => true,
    }
}

/// Whether a selection list allows `selected`: no list, or a list holding the selection.
fn allows_strictly(list: Option<&IdSet>, selected: Option<u32>) -> bool {
    list.is_none_or(|list| selected.is_some_and(|s| list.contains(&s)))
}
