//! PoB's mod kinds.

// Behaviour reference: ModTools.lua (mod types, lines 21 and 50), ModStore.lua
// ModStoreClass:Combine (lines 182-195) @ 0ed218c5

/// How a mod combines with others of the same name: PoB's mod `type`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ModKind {
    /// `BASE`: flat, added.
    Base,
    /// `INC`: increased or reduced, added.
    Inc,
    /// `MORE`: more or less, multiplied.
    More,
    /// `FLAG`: a boolean.
    Flag,
    /// `OVERRIDE`: replaces the calculated value.
    Override,
    /// `LIST`: a list of values.
    List,
    /// `MAX`: the largest value wins.
    Max,
    /// `MIN`: declared by PoB, unused at the pin.
    Min,
    /// `CHANCE`: a chance, summed.
    Chance,
    /// `DUMMY`: summed, for display only.
    Dummy,
    /// `Flag` (title case): a separate type, used only by the `CanNotUse*` item disablers.
    ItemDisableFlag,
}

impl ModKind {
    /// Every kind: PoB's complete set of mod types (`ModTools.lua:21`, `:50`).
    pub const ALL: [Self; 11] = [
        Self::Base,
        Self::Inc,
        Self::More,
        Self::Flag,
        Self::Override,
        Self::List,
        Self::Max,
        Self::Min,
        Self::Chance,
        Self::Dummy,
        Self::ItemDisableFlag,
    ];

    /// The kind for PoB's `type` string, matched exactly; `None` for any other string.
    #[must_use]
    pub fn from_pob(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.pob_name() == name)
    }

    /// PoB's `type` string.
    #[must_use]
    pub fn pob_name(self) -> &'static str {
        match self {
            Self::Base => "BASE",
            Self::Inc => "INC",
            Self::More => "MORE",
            Self::Flag => "FLAG",
            Self::Override => "OVERRIDE",
            Self::List => "LIST",
            Self::Max => "MAX",
            Self::Min => "MIN",
            Self::Chance => "CHANCE",
            Self::Dummy => "DUMMY",
            Self::ItemDisableFlag => "Flag",
        }
    }
}
