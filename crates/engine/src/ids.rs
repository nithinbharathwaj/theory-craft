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

/// The name of a checkpoint, such as `AfterDefence`, as `checkpoint_map.toml` lists it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CheckpointId(&'static str);

impl CheckpointId {
    /// The checkpoint named `name`.
    #[must_use]
    pub const fn new(name: &'static str) -> Self {
        Self(name)
    }

    /// The checkpoint's name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        self.0
    }
}

impl fmt::Display for CheckpointId {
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

/// A weapon hand, both in instance keys and as a table of the output; its name in a trace
/// instance key is its [`pob_name`](Hand::pob_name).
pub use tc_core::stats::Hand;

/// The value of `hand` in a pair held main hand first.
pub(crate) fn by_hand<T>(pair: &[T; 2], hand: Hand) -> &T {
    let [main, off] = pair;
    match hand {
        Hand::MainHand => main,
        Hand::OffHand => off,
    }
}

/// The value of `hand` in a pair held main hand first, to change.
pub(crate) fn by_hand_mut<T>(pair: &mut [T; 2], hand: Hand) -> &mut T {
    let [main, off] = pair;
    match hand {
        Hand::MainHand => main,
        Hand::OffHand => off,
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

/// The env a pass runs on: one [`State`](crate::State) of the [`Envs`](crate::Envs) a schedule
/// runs with.
///
/// PoB runs some passes on fresh envs while the main env stays live; only the main env exists
/// until the pass-validation traces settle the others.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum PassEnv {
    /// The env of the main calculation.
    Main,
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
        let Self {
            stage,
            actor,
            skill,
            hand,
            pass,
            occurrence,
        } = self;
        let key = (*actor, skill.as_ref(), *hand, *pass, *occurrence);
        write_key(f, stage.name(), key)
    }
}

/// The scoped id of one checkpoint capture: `(checkpoint, actor, skill, hand, pass,
/// occurrence)`.
///
/// Displays as a trace instance key, as [`InvocationId`] does. `occurrence` counts, from 1, the
/// checkpoints of a schedule whose other five fields name the same key; stage invocations do
/// not count.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct CheckpointInstance {
    /// The checkpoint captured.
    pub checkpoint: CheckpointId,
    /// The actor it captures.
    pub actor: ActorRef,
    /// The skill it captures for, if any.
    pub skill: Option<SkillRef>,
    /// The hand it captures for, if any.
    pub hand: Option<Hand>,
    /// The pass it captures in.
    pub pass: PassKind,
    /// Which repeat of the key this is, from 1.
    pub occurrence: NonZeroU32,
}

impl fmt::Display for CheckpointInstance {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self {
            checkpoint,
            actor,
            skill,
            hand,
            pass,
            occurrence,
        } = self;
        let key = (*actor, skill.as_ref(), *hand, *pass, *occurrence);
        write_key(f, checkpoint.name(), key)
    }
}

/// The fields of an instance key after its point.
type KeyFields<'a> = (
    ActorRef,
    Option<&'a SkillRef>,
    Option<Hand>,
    PassKind,
    NonZeroU32,
);

/// Writes `point|actor|skill|hand|pass|occurrence`, with `-` for no skill or hand.
fn write_key(f: &mut fmt::Formatter<'_>, point: &str, key: KeyFields<'_>) -> fmt::Result {
    let (actor, skill, hand, pass, occurrence) = key;
    write!(
        f,
        "{point}|{}|{}|{}|{}|{occurrence}",
        actor.name(),
        skill.map_or("-", |skill| skill.id.as_str()),
        hand.map_or("-", Hand::pob_name),
        pass.name(),
    )
}
