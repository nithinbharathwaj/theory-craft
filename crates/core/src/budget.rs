//! The per-request budget (ADR-0001 §6).

/// The work and memory budget of one request.
///
/// A placeholder that meters nothing yet: it fixes the signatures that take it, such as
/// [`ModSource::parse`](crate::ModSource::parse). M1-14 adds the counters and M1-28 threads it
/// through every request.
#[derive(Debug, Default)]
pub struct RequestBudget {
    _counters: (),
}
