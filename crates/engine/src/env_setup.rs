//! What one env of a calculation runs with: its mode and the setup it resolves
//! (docs/design/notes/0030-full-dps-passes.md §3).

pub use crate::setup::SetupKey;

/// The mode a pass runs in: PoB's `env.mode`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CalcMode {
    /// `MAIN`: the main pass, and the `skill` passes it asks for.
    Main,
    /// `CALCULATOR`: the Full DPS env, and the `skill` passes a Full DPS round asks for.
    Calculator,
}

/// The mode and setup of one env, fixed when its state is made.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct EnvSetup {
    /// The mode.
    pub mode: CalcMode,
    /// The setup.
    pub setup: SetupKey,
}

impl EnvSetup {
    /// The main env's: [`CalcMode::Main`] on [`SetupKey::Main`].
    pub const MAIN: Self = Self {
        mode: CalcMode::Main,
        setup: SetupKey::Main,
    };

    /// The Full DPS env's: [`CalcMode::Calculator`] on [`SetupKey::Main`].
    pub const FULL_DPS: Self = Self {
        mode: CalcMode::Calculator,
        setup: SetupKey::Main,
    };
}
