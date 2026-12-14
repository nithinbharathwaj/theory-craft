//! Mod tags built from PoB's tag tables.

use tc_core::canon::{CanonKey, CanonValue};
use tc_core::model::Tag;

/// The tag of a PoB tag table, `None` when the model cannot hold it.
pub(crate) fn lua_tag<const N: usize>(fields: [(&str, CanonValue); N]) -> Option<Tag> {
    let table = fields
        .into_iter()
        .map(|(key, value)| (CanonKey::Str(key.into()), value))
        .collect();
    Tag::try_from(&CanonValue::Object(table)).ok()
}

/// [`lua_tag`] in a form, where a tag the model cannot hold is unanswered.
pub(crate) fn tag<const N: usize>(
    fields: [(&str, CanonValue); N],
) -> Result<Tag, crate::pipeline::Stop> {
    lua_tag(fields).ok_or(crate::pipeline::Stop::Unanswered)
}
