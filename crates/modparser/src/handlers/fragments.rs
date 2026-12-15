//! The functions of `preFlagList` and `modTagList` (design note 0007 §7.4, M2-10).

// Behaviour reference: Modules/ModParser.lua modTagList (lines 1605-1609) @ 868135ae

use tc_core::canon::CanonValue;
use tc_data::{Fragment, TagSpec};

use super::{Arg, Args, Binding, HandlerCx, HandlerError};
use crate::tag::lua_tag;

pub(super) const BINDINGS: &[Binding] = &[
    Binding::mod_tag(
        "per (%d+) armour",
        "191fd91acb7e2037",
        &|args: &Args<'_>, _: &mut HandlerCx<'_>| per_stat("Armour", args),
    ),
    Binding::mod_tag(
        "per (%d+) maximum life",
        "ee8959ff2fa1149f",
        &|args: &Args<'_>, _: &mut HandlerCx<'_>| per_stat("Life", args),
    ),
];

/// `function(num) return { tag = { type = "PerStat", stat = <stat>, div = num } } end`.
fn per_stat(stat: &str, args: &Args<'_>) -> Result<Option<Fragment>, HandlerError> {
    let Arg::Number(div) = args.first() else {
        return Err(HandlerError::Unrepresentable);
    };
    let tag = lua_tag([
        ("type", CanonValue::Str("PerStat".into())),
        ("stat", CanonValue::Str(stat.into())),
        ("div", CanonValue::Number(div)),
    ])
    .ok_or(HandlerError::Unrepresentable)?;
    Ok(Some(Fragment {
        tags: TagSpec::One(tag),
        ..Fragment::default()
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scan::Captured;

    fn per_armour(captures: &[Captured]) -> Result<Option<Fragment>, HandlerError> {
        let args = Args::mod_tag(captures).ok_or(HandlerError::Lua)?;
        per_stat("Armour", &args)
    }

    #[test]
    fn per_stat_divides_by_the_number() {
        let got = per_armour(&[Captured::Text(b"250"[..].into())]).unwrap();
        let tag = lua_tag([
            ("type", CanonValue::Str("PerStat".into())),
            ("stat", CanonValue::Str("Armour".into())),
            ("div", CanonValue::Number(250.0)),
        ]);
        assert_eq!(got.map(|fragment| fragment.tags), tag.map(TagSpec::One));
    }

    #[test]
    fn per_stat_without_a_number_is_unrepresentable() {
        let got = per_armour(&[Captured::Text(b"armour"[..].into())]);
        assert!(matches!(got, Err(HandlerError::Unrepresentable)));
    }
}
