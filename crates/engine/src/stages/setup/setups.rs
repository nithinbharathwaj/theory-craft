//! The resolved setups of one calculation, one per setup key (design note 0030 §3).

// Behaviour reference: src/Modules/Calcs.lua getSocketGroupOverride (lines 261-266),
// src/Modules/CalcSetup.lua calcs.initEnv (lines 1095-1108, 2281-2292) @ 60e8e7c4b

use std::mem::size_of;
use std::sync::OnceLock;

use tc_build::Build;
use tc_core::{ModSource, RequestBudget};
use tc_data::GameData;

use super::resolve::{Setup, resolve_with};
use crate::CalcError;

/// Which resolved setup an env uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SetupKey {
    /// The build's own, with no override.
    Main,
    /// The main setup's socket group at this index, from 0, as the main group in its weapon set.
    Group(u16),
}

/// The resolved setups of one calculation: the main one, and one per socket group of the main
/// one, each resolved when first filled.
#[derive(Debug)]
pub struct Setups<'d> {
    main: Setup<'d>,
    groups: Box<[OnceLock<Setup<'d>>]>,
}

impl<'d> Setups<'d> {
    /// The setups of a calculation whose main setup is `main`, none of its groups' filled.
    ///
    /// # Errors
    ///
    /// [`CalcError::BudgetExceeded`].
    pub fn new(main: Setup<'d>, budget: &mut RequestBudget) -> Result<Self, CalcError> {
        let count = main.skills().groups().len();
        budget.reserve_bytes(count.saturating_mul(size_of::<OnceLock<Setup<'d>>>()))?;
        let groups = (0..count).map(|_| OnceLock::new()).collect();
        Ok(Self { main, groups })
    }

    /// The setup of `key`.
    ///
    /// # Errors
    ///
    /// [`CalcError::NoSetup`] when `key` names no group of the main setup or is not filled.
    pub fn get(&self, key: SetupKey) -> Result<&Setup<'d>, CalcError> {
        match key {
            SetupKey::Main => Ok(&self.main),
            SetupKey::Group(_) => self.cell(key)?.get().ok_or(CalcError::NoSetup { key }),
        }
    }

    /// The setup of `key`, resolved from `build` with [`resolve_with`] if it is not filled yet.
    ///
    /// # Errors
    ///
    /// [`CalcError::NoSetup`] when `key` names no group of the main setup; those of
    /// [`resolve_with`].
    pub fn fill(
        &self,
        key: SetupKey,
        build: &Build,
        data: &'d GameData,
        source: &dyn ModSource,
        budget: &mut RequestBudget,
    ) -> Result<&Setup<'d>, CalcError> {
        let SetupKey::Group(index) = key else {
            return Ok(&self.main);
        };
        let cell = self.cell(key)?;
        if let Some(setup) = cell.get() {
            return Ok(setup);
        }
        let setup_override = self
            .main
            .skills()
            .group_override(usize::from(index))
            .ok_or(CalcError::NoSetup { key })?;
        let setup = resolve_with(&self.main, build, data, source, &setup_override, budget)?;
        Ok(cell.get_or_init(|| setup))
    }

    fn cell(&self, key: SetupKey) -> Result<&OnceLock<Setup<'d>>, CalcError> {
        let SetupKey::Group(index) = key else {
            return Err(CalcError::NoSetup { key });
        };
        self.groups
            .get(usize::from(index))
            .ok_or(CalcError::NoSetup { key })
    }
}
