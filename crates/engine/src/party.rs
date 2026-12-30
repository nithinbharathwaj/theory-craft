//! The party tab's lists, read as PoB's party tab reads them (design note 0036 §3).

mod enemy;
mod formatted;
mod text;

pub(crate) use enemy::EnemyList;
pub(crate) use formatted::FlagNames;

/// A party list PoB fails to load: its build does not load at all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Unreadable;
