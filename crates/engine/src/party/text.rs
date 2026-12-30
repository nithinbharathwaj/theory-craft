// Behaviour reference: LuaJIT lj_str/lib_string.c gmatch_aux, as PartyTab.lua and
// ModTools.lua use it @ 868135ae

/// The captures of `text:gmatch("([^<sep>]*)<sep>?")`: the pieces between separators, then
/// one empty piece when `text` is not empty and does not end with `sep`, as the last empty
/// match at the end yields.
pub(crate) fn lua_fields(text: &str, sep: char) -> impl Iterator<Item = &str> {
    let trailing = !text.is_empty() && !text.ends_with(sep);
    text.split(sep).chain(trailing.then_some(""))
}

/// The pieces of `text:gmatch("([^<sep>]*)<sep>?")` that are not empty.
pub(crate) fn pieces(text: &str, sep: char) -> impl Iterator<Item = &str> {
    text.split(sep).filter(|piece| !piece.is_empty())
}

/// Lua's `%w` in the C locale.
pub(crate) fn is_alnum(byte: u8) -> bool {
    byte.is_ascii_alphanumeric()
}

/// Whether `name` matches Lua's `^[<extra>%w]-%w$`: not empty, every byte alphanumeric or in
/// `extra`, the last one alphanumeric.
pub(crate) fn is_lua_name(name: &str, extra: &[u8]) -> bool {
    name.bytes().last().is_some_and(is_alnum)
        && name
            .bytes()
            .all(|byte| is_alnum(byte) || extra.contains(&byte))
}

/// `text:match("([<extra>%w]-%w+)<sep>(.+)")` and its like: the first start from which a name
/// as [`is_lua_name`] reads it runs up to a `sep` that `rest` accepts the remainder after.
/// Every start inside one run of name bytes meets the same separator and remainder, so a failed
/// run is skipped whole.
pub(crate) fn match_name_then<'t, T>(
    text: &'t str,
    extra: &[u8],
    sep: u8,
    rest: impl Fn(&'t str) -> Option<T>,
) -> Option<(&'t str, T)> {
    let bytes = text.as_bytes();
    let in_name = |byte: u8| is_alnum(byte) || extra.contains(&byte);
    let mut start = 0;
    while start < bytes.len() {
        let run = bytes
            .get(start..)?
            .iter()
            .position(|&byte| !in_name(byte))?;
        let end = start + run;
        if run > 0 && bytes.get(end) == Some(&sep) {
            let name = text.get(start..end)?;
            if is_lua_name(name, extra)
                && let Some(found) = text.get(end + 1..).and_then(&rest)
            {
                return Some((name, found));
            }
        }
        start = end + 1;
    }
    None
}

/// `(.+)=(.+)` matched from the start of `text`: everything before the last `=` that has a
/// byte on each side, and everything after it.
pub(crate) fn split_last_eq(text: &str) -> Option<(&str, &str)> {
    let last = text.rfind('=')?;
    let at = if last + 1 == text.len() {
        text.get(..last)?.rfind('=')?
    } else {
        last
    };
    let (before, after) = (text.get(..at)?, text.get(at + 1..)?);
    (!before.is_empty()).then_some((before, after))
}

/// `(.+)` matched from the start of `text`: all of it, when not empty.
pub(crate) fn non_empty(text: &str) -> Option<&str> {
    (!text.is_empty()).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lua_fields_add_an_empty_piece_unless_the_text_is_empty_or_ends_with_the_separator() {
        let fields = |text| lua_fields(text, '\n').collect::<Vec<_>>();
        assert_eq!(fields(""), [""]);
        assert_eq!(fields("a"), ["a", ""]);
        assert_eq!(fields("a\n"), ["a", ""]);
        assert_eq!(fields("a\nb"), ["a", "b", ""]);
        assert_eq!(fields("\n"), ["", ""]);
        assert_eq!(fields("a\n\nb\n"), ["a", "", "b", ""]);
    }

    #[test]
    fn pieces_drop_empty_ones() {
        assert_eq!(pieces(",a,,b,", ',').collect::<Vec<_>>(), ["a", "b"]);
    }

    #[test]
    fn is_lua_name_needs_an_alphanumeric_last_byte() {
        assert!(is_lua_name("Fire Resist", b" "));
        assert!(!is_lua_name("Fire ", b" "));
        assert!(!is_lua_name("", b" "));
        assert!(!is_lua_name("Fire-Resist", b" "));
    }

    #[test]
    fn match_name_then_takes_the_first_start_whose_name_reaches_the_separator() {
        let any = |rest: &str| non_empty(rest).map(str::to_owned);
        assert_eq!(
            match_name_then("-ab c=1", b" ", b'=', any),
            Some(("ab c", "1".to_owned()))
        );
        assert_eq!(match_name_then("ab =1", b" ", b'=', any), None);
        assert_eq!(match_name_then("a=", b" ", b'=', any), None);
        assert_eq!(
            match_name_then("a =x b=2", b" ", b'=', any),
            Some(("x b", "2".to_owned()))
        );
    }

    #[test]
    fn split_last_eq_keeps_a_byte_on_each_side() {
        assert_eq!(split_last_eq("a=b=c"), Some(("a=b", "c")));
        assert_eq!(split_last_eq("a=b="), Some(("a", "b=")));
        assert_eq!(split_last_eq("=b"), None);
        assert_eq!(split_last_eq("ab"), None);
        assert_eq!(split_last_eq("=="), None);
    }
}
