mod enemy;
mod formatted;
mod text;

pub(crate) use enemy::EnemyList;
pub(crate) use formatted::FlagNames;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Unreadable;
