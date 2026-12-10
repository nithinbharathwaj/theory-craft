//! The names that scope an invocation, and the invocation id they form (crosscheck §7.1).

use std::fmt;
use std::num::NonZeroU32;
use std::sync::Arc;

use crate::CalcError;

/// The name of a stage, such as `setup.tree`, as `checkpoint_map.toml` lists it.
///
/// A stage id is written in code: `[A-Za-z0-9][A-Za-z0-9._-]*`, at most 128 characters, and
/// unique among stages.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StageId(&'static str);

impl StageId {
    /// The stage named `name`.
    #[must_use]
    pub const fn new(name: &'static str) -> Self {
        Self(name)
    }

    /// The stage's name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        self.0
    }
}

impl fmt::Display for StageId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

/// An actor of a calculation. Two links that reach the same actor give equal refs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum ActorRef {
    /// The player.
    Player,
    /// The enemy.
    Enemy,
    /// The main skill's minion.
    Minion,
}

impl ActorRef {
    /// The actor's name in a trace instance key.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Player => "player",
            Self::Enemy => "enemy",
            Self::Minion => "minion",
        }
    }
}

/// The id of a skill as PoB's trace records it: the granted effect id, such as
/// `MeleeUnarmedPlayer`.
///
/// It is one field of an instance key, so it is not empty, not `-` (no skill), and holds no `|`
/// or control character.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SkillId(Arc<str>);

impl SkillId {
    /// The skill whose granted effect id is `id`.
    ///
    /// # Errors
    ///
    /// [`CalcError::InvalidSkillId`] when `id` is empty or `-`, or holds a `|` or a control
    /// character.
    pub fn new(id: &str) -> Result<Self, CalcError> {
        let field = !id.is_empty() && id != "-";
        if !field || id.chars().any(|c| c == '|' || c.is_control()) {
            return Err(CalcError::InvalidSkillId);
        }
        Ok(Self(id.into()))
    }

    /// The granted effect id.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A weapon hand.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Hand {
    /// The main hand.
    MainHand,
    /// The off hand.
    OffHand,
}

impl Hand {
    /// The hand's name in a trace instance key.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::MainHand => "MainHand",
            Self::OffHand => "OffHand",
        }
    }
}

/// The kind of a pass: which of PoB's calculation drivers it reproduces.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PassKind {
    /// The main calculation (`calcs.buildOutput`).
    Main,
    /// The per-skill full DPS calculation (`calcs.calcFullDPS`).
    FullDps,
    /// The per-skill cost cache (`calcs.buildActiveSkill`).
    Skill,
}

impl PassKind {
    /// The pass's name in a trace instance key.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Main => "main",
            Self::FullDps => "fulldps",
            Self::Skill => "skill",
        }
    }
}

/// A skill of the state, with the id that names it in instance keys.
///
/// Made by [`State::add_skill`](crate::State::add_skill). Refs to two skills with the same id are
/// different refs, but name the same instance key.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SkillRef {
    pub(crate) index: usize,
    pub(crate) id: SkillId,
}

impl SkillRef {
    /// The skill's id.
    #[must_use]
    pub fn id(&self) -> &SkillId {
        &self.id
    }
}

/// The scoped id of one stage invocation: `(stage, actor, skill, hand, pass, occurrence)`.
///
/// Displays as a trace instance key, with `-` for no skill or hand:
/// `attributes|player|-|-|main|2`. `occurrence` counts, from 1, the invocations of a schedule
/// whose other five fields name the same key.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct InvocationId {
    /// The stage invoked.
    pub stage: StageId,
    /// The actor it runs for.
    pub actor: ActorRef,
    /// The skill it runs for, if any.
    pub skill: Option<SkillRef>,
    /// The hand it runs for, if any.
    pub hand: Option<Hand>,
    /// The pass it runs in.
    pub pass: PassKind,
    /// Which repeat of the key this is, from 1.
    pub occurrence: NonZeroU32,
}

impl fmt::Display for InvocationId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}|{}|{}|{}|{}|{}",
            self.stage,
            self.actor.name(),
            self.skill.as_ref().map_or("-", |skill| skill.id.as_str()),
            self.hand.map_or("-", Hand::name),
            self.pass.name(),
            self.occurrence
        )
    }
}
