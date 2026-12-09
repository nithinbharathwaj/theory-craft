//! Where a mod comes from, such as `Tree:1234` or `Item:3:Name`.

// Behaviour reference: ModDB.lua ModDBClass:SumInternal (source:match("[^:]+")) @ 0ed218c5

/// A mod's source: PoB's source string, kept exactly.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Source(Box<str>);

impl Source {
    /// A source from PoB's string.
    #[must_use]
    pub fn new(source: &str) -> Self {
        Self(source.into())
    }

    /// The source string.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The category that source filters match: the first maximal run of characters other than
    /// `:`, as PoB's `[^:]+` finds it. `":x"` gives `x`; a source of only colons gives `None`.
    ///
    /// ```
    /// use tc_core::model::Source;
    ///
    /// assert_eq!(Source::new("Tree:1234").category(), Some("Tree"));
    /// assert_eq!(Source::new("").category(), None);
    /// ```
    #[must_use]
    pub fn category(&self) -> Option<&str> {
        self.0.split(':').find(|part| !part.is_empty())
    }
}
