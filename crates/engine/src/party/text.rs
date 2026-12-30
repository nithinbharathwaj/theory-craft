// Behaviour reference: LuaJIT lj_str/lib_string.c gmatch_aux, as PartyTab.lua and
// ModTools.lua use it @ 868135ae

pub(crate) fn lua_fields(text: &str, sep: char) -> impl Iterator<Item = &str> {
    let trailing = !text.is_empty() && !text.ends_with(sep);
    text.split(sep).chain(trailing.then_some(""))
}

pub(crate) fn pieces(text: &str, sep: char) -> impl Iterator<Item = &str> {
    text.split(sep).filter(|piece| !piece.is_empty())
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
}
