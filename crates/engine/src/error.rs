//! The crate's error type.

use tc_core::budget::{BudgetExceeded, REQUEST_STAGE};
use tc_core::stats::ValueKind;

use crate::setup::SetupKey;
use crate::{ActorRef, Hand, OutFamily, StageId};

/// Why a calculation stopped.
///
/// No variant carries input text.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum CalcError {
    /// The request ran out of budget.
    #[error(transparent)]
    BudgetExceeded(#[from] BudgetExceeded),
    /// A mod store operation failed.
    #[error("mod store operation in {}", stage.map_or(REQUEST_STAGE, StageId::name))]
    ModDb {
        /// The stage that made it, or `None` outside every stage.
        stage: Option<StageId>,
        /// What the store reported.
        #[source]
        source: tc_moddb::Error,
    },
    /// A stage wrote a stat whose family it does not declare in [`Stage::writes`](crate::Stage::writes).
    #[error("stage {stage} wrote {family}, which it does not declare")]
    UndeclaredWrite {
        /// The stage.
        stage: StageId,
        /// The undeclared family.
        family: OutFamily,
    },
    /// A stage wrote a stat as a value of another Lua type than the stat's.
    #[error("stage {stage} wrote {stat} as another Lua type than {expected:?}")]
    WrongKind {
        /// The stage.
        stage: StageId,
        /// PoB's key of the stat.
        stat: &'static str,
        /// The stat's Lua type.
        expected: ValueKind,
    },
    /// A stage did arithmetic on a mod value that is neither a number nor a numeral string, where
    /// PoB raises a Lua error.
    #[error("stage {stage} needs {stat} to be a number")]
    NotANumber {
        /// The stage.
        stage: StageId,
        /// The mod name whose value it read.
        stat: &'static str,
    },
    /// Projecting results to PoB's output table failed, other than by running out of budget.
    #[error("output projection")]
    Projection(#[source] tc_core::Error),
    /// The actor has not been added to the state.
    #[error("actor {} is not in the state", actor.name())]
    UnknownActor {
        /// The missing actor.
        actor: ActorRef,
    },
    /// The actor was added to the state twice.
    #[error("actor {} is already in the state", actor.name())]
    DuplicateActor {
        /// The repeated actor.
        actor: ActorRef,
    },
    /// The skill ref belongs to another state.
    #[error("skill is not in the state")]
    UnknownSkill,
    /// Setup has not set the skill's calculation state.
    #[error("skill has no calculation state")]
    NoSkillCalc,
    /// The schedule reads the player's main skill before setup has chosen it.
    #[error("player has no main skill")]
    NoMainSkill,
    /// An offence stage reads the level record of the skill's active effect, and the skill has
    /// no level or the game data no record for it.
    #[error("skill has no level record")]
    NoSkillLevel,
    /// A calculation reads the skill's active stat set, and none is known.
    #[error("skill has no active stat set")]
    NoStatSet,
    /// An offence pass of a hand reads a source or a cfg the hand does not have.
    #[error("{} pass has no source", hand.pob_name())]
    NoPassSource {
        /// The hand.
        hand: Hand,
    },
    /// The `Skill` pass wrote a hand stat with no actor-level twin.
    #[error("skill pass stat {stat} has no actor twin")]
    NoSkillPassStat {
        /// PoB's key of the stat.
        stat: &'static str,
    },
    /// An offence pass read the conversion table before the offence call built one.
    #[error("offence call has no conversion table")]
    NoConversionTable,
    /// Average damage read a pass's hit averages before hit damage stored them.
    #[error("offence pass has no hit averages")]
    NoHitAverages,
    /// An offence stage ran for an invocation with no skill.
    #[error("offence invocation has no skill")]
    NoInvocationSkill,
    /// A stage set skill data to a value that is not a number, a boolean or a string.
    #[error("stage {stage} set skill data {key} to a table or function")]
    SkillDataValue {
        /// The stage.
        stage: StageId,
        /// The key it set.
        key: Box<str>,
    },
    /// The calculation holds no resolved setup for the key.
    #[error("no setup for {key:?}")]
    NoSetup {
        /// The key.
        key: SetupKey,
    },
    /// A rebuild ran on a state whose actor has no cache under its ModDb.
    #[error("actor {} has no cache to rebuild on", actor.name())]
    NoCache {
        /// The actor without one.
        actor: ActorRef,
    },
    /// The skill id cannot be an instance key field.
    #[error("skill id is not a valid instance key field")]
    InvalidSkillId,
    /// The build cannot be calculated: PoB would refuse to load it, or the data has no tree for
    /// it.
    #[error("invalid build: {0}")]
    InvalidBuild(InvalidBuild),
    /// The game data lacks a number that a stage reads by its PoB key.
    #[error("game data has no number {table}.{key}")]
    MissingData {
        /// The PoB table, such as `characterConstants`.
        table: &'static str,
        /// The key in it.
        key: &'static str,
    },
    /// A skill record of the game data does not decode.
    #[error("game data skill record")]
    SkillData(#[source] tc_data::Error),
    /// The mod source failed, other than by running out of budget.
    #[error("mod source in {stage}")]
    ModSource {
        /// The stage that asked it.
        stage: StageId,
        /// What the source reported.
        #[source]
        source: tc_core::Error,
    },
    /// The model of the passive spec's node table failed.
    #[error("passive spec table model")]
    LuaTable(#[source] tc_core::Error),
    /// The schedule's pass steps are out of order.
    #[error("schedule: {problem}")]
    Schedule {
        /// What is out of order.
        problem: ScheduleProblem,
    },
}

/// Why a build cannot be calculated (design note 0003 §4).
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum InvalidBuild {
    /// The game data has no tree of the active spec's version.
    #[error("no tree data for version {version}")]
    TreeUnavailable {
        /// The spec's tree version.
        version: &'static str,
    },
    /// The active spec's class is not a class of the tree; PoB aborts the load.
    #[error("class {class} is not in the tree")]
    UnknownClass {
        /// The class's integer id.
        class: u32,
    },
    /// The active spec's ascendancy is not one of its class's.
    #[error("ascendancy is not one of the class's")]
    UnknownAscendancy,
    /// An inactive spec selects a class the tree does not have; PoB aborts the load.
    #[error("inactive spec {index} selects a class that is not in the tree")]
    InactiveSpecClass {
        /// The spec's index among the inactive specs.
        index: usize,
    },
    /// An inactive spec is on a tree version the game data does not have, so whether PoB can
    /// load its class cannot be checked.
    #[error("inactive spec {index} is on a tree the data does not have")]
    InactiveSpecTree {
        /// The spec's index among the inactive specs.
        index: usize,
    },
}

/// Why a [`Schedule`](crate::Schedule) rejects a step.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ScheduleProblem {
    /// A stage invocation outside every pass.
    #[error("a stage runs outside a pass")]
    RunOutsidePass,
    /// A pass begins inside another pass.
    #[error("a pass begins inside another pass")]
    NestedPass,
    /// A pass ends that has not begun.
    #[error("a pass ends that has not begun")]
    EndOutsidePass,
    /// The schedule runs with a pass still open.
    #[error("a pass is still open")]
    UnclosedPass,
    /// A pass runs on an env the envs do not have.
    #[error("a pass runs on a missing env")]
    MissingEnv,
    /// A pass resumes when none is suspended.
    #[error("no pass is suspended")]
    NoSuspendedPass,
}
