//! A small Lua 5.1 (LuaJIT) tokenizer: enough to tell names, literals and operators apart, so the
//! scan never mistakes text in a comment or string for code.

use anyhow::{Result, bail};

/// One token and the line it starts on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Token<'a> {
    pub(crate) kind: Kind<'a>,
    pub(crate) line: usize,
}

/// What a token is. Keywords are names; the scan matches them by text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind<'a> {
    /// A name or keyword.
    Name(&'a str),
    /// A numeric literal.
    Number,
    /// A quoted or long string literal, as written: quotes or brackets and escapes included.
    Str(&'a str),
    /// An operator or punctuation, longest match first.
    Symbol(&'a str),
}

/// Symbols, longest first so `...` wins over `..` and `.`. Besides Lua 5.1's, PoB's LuaJIT accepts
/// compound assignments (`+=`) and short lambdas (`|a, b| -> expr`); its safe navigation
/// (`a?.b`, `a?:m()`, `a?[k]`) lexes as a `?` symbol before the `.`, `:` or `[`.
const SYMBOLS: &[&str] = &[
    "...", "..=", "..", "==", "~=", "<=", ">=", "::", "->", "+=", "-=", "*=", "/=", "%=", "^=",
    "+", "-", "*", "/", "%", "^", "#", "<", ">", "=", "(", ")", "{", "}", "[", "]", ";", ":", ",",
    ".", "|",
];

/// Splits `src` into tokens, dropping whitespace and comments. Fails on a byte that starts no
/// token, or on an unterminated string or comment.
pub(crate) fn tokenize(src: &str) -> Result<Vec<Token<'_>>> {
    let mut lexer = Lexer {
        src,
        pos: 0,
        line: 1,
    };
    let mut tokens = Vec::new();
    while let Some(token) = lexer.next_token()? {
        tokens.push(token);
    }
    Ok(tokens)
}

struct Lexer<'a> {
    src: &'a str,
    pos: usize,
    line: usize,
}

impl<'a> Lexer<'a> {
    fn rest(&self) -> &'a str {
        self.src.get(self.pos..).unwrap_or_default()
    }

    fn peek(&self, offset: usize) -> u8 {
        self.src
            .as_bytes()
            .get(self.pos + offset)
            .copied()
            .unwrap_or(0)
    }

    /// Advances over `len` bytes, counting newlines.
    fn bump(&mut self, len: usize) {
        let end = (self.pos + len).min(self.src.len());
        let skipped = self.src.as_bytes().get(self.pos..end).unwrap_or_default();
        self.line += skipped.iter().filter(|b| **b == b'\n').count();
        self.pos = end;
    }

    fn next_token(&mut self) -> Result<Option<Token<'a>>> {
        loop {
            let c = self.peek(0);
            if c.is_ascii_whitespace() {
                self.bump(1);
            } else if self.rest().starts_with("--") {
                self.bump(2);
                self.skip_comment()?;
            } else {
                break;
            }
        }
        if self.pos >= self.src.len() {
            return Ok(None);
        }
        let line = self.line;
        let start = self.pos;
        let c = self.peek(0);
        let kind = if c.is_ascii_alphabetic() || c == b'_' {
            let len = self.span(|b| b.is_ascii_alphanumeric() || b == b'_');
            self.bump(len);
            Kind::Name(self.src.get(start..self.pos).unwrap_or_default())
        } else if c.is_ascii_digit() || (c == b'.' && self.peek(1).is_ascii_digit()) {
            self.skip_number();
            Kind::Number
        } else if c == b'"' || c == b'\'' {
            self.skip_quoted(c)?;
            Kind::Str(self.src.get(start..self.pos).unwrap_or_default())
        } else if let Some(level) = self.long_bracket() {
            self.skip_long(level, line)?;
            Kind::Str(self.src.get(start..self.pos).unwrap_or_default())
        } else if c == b'?' && matches!(self.peek(1), b'.' | b':' | b'[') {
            self.bump(1);
            Kind::Symbol("?")
        } else if let Some(symbol) = SYMBOLS.iter().find(|s| self.rest().starts_with(**s)) {
            self.bump(symbol.len());
            Kind::Symbol(symbol)
        } else {
            bail!("line {line}: unexpected byte 0x{c:02x}");
        };
        Ok(Some(Token { kind, line }))
    }

    /// The length of the run of bytes from here that satisfy `keep`.
    fn span(&self, keep: impl Fn(u8) -> bool) -> usize {
        self.rest().bytes().take_while(|b| keep(*b)).count()
    }

    /// A long comment `--[==[ … ]==]` or a line comment; `--` is already consumed.
    fn skip_comment(&mut self) -> Result<()> {
        let line = self.line;
        if let Some(level) = self.long_bracket() {
            return self.skip_long(level, line);
        }
        let len = self.span(|b| b != b'\n');
        self.bump(len);
        Ok(())
    }

    /// The level of a long bracket `[`, `=`×level, `[` starting here.
    fn long_bracket(&self) -> Option<usize> {
        let rest = self.rest().strip_prefix('[')?;
        let level = rest.bytes().take_while(|b| *b == b'=').count();
        (rest.as_bytes().get(level) == Some(&b'[')).then_some(level)
    }

    fn skip_long(&mut self, level: usize, line: usize) -> Result<()> {
        let close = format!("]{}]", "=".repeat(level));
        let Some(at) = self.rest().find(&close) else {
            bail!("line {line}: unterminated long string or comment");
        };
        self.bump(at + close.len());
        Ok(())
    }

    fn skip_quoted(&mut self, quote: u8) -> Result<()> {
        let line = self.line;
        self.bump(1);
        loop {
            match self.peek(0) {
                0 if self.pos >= self.src.len() => bail!("line {line}: unterminated string"),
                b'\n' => bail!("line {line}: unterminated string"),
                b'\\' => self.bump(2),
                b if b == quote => {
                    self.bump(1);
                    return Ok(());
                }
                _ => self.bump(1),
            }
        }
    }

    /// Decimal and hex literals, with exponents and LuaJIT's `ULL`, `LL` and `i` suffixes.
    fn skip_number(&mut self) {
        let hex = self.rest().starts_with("0x") || self.rest().starts_with("0X");
        let exponent: &[u8] = if hex { b"pP" } else { b"eE" };
        let mut prev = 0;
        let len = self
            .rest()
            .bytes()
            .take_while(|b| {
                let more = b.is_ascii_alphanumeric()
                    || *b == b'.'
                    || *b == b'_'
                    || (matches!(b, b'+' | b'-') && exponent.contains(&prev));
                prev = *b;
                more
            })
            .count();
        self.bump(len);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(src: &str) -> Vec<Kind<'_>> {
        tokenize(src).unwrap().into_iter().map(|t| t.kind).collect()
    }

    #[test]
    fn tokenize_comments_are_dropped_and_strings_stay_whole() {
        let src = "a --[==[ math.floor ]] ]==] b -- math.ceil\n'x\\'math.abs' [[m_floor]] \"q\"";
        assert_eq!(
            kinds(src),
            [
                Kind::Name("a"),
                Kind::Name("b"),
                Kind::Str("'x\\'math.abs'"),
                Kind::Str("[[m_floor]]"),
                Kind::Str("\"q\"")
            ]
        );
    }

    #[test]
    fn tokenize_numbers_keep_exponent_signs_out_of_the_operators() {
        let src = "1e-9 - 0x1p+4 + .5 * 3ULL ^ 0xE995 % 2";
        let symbols: Vec<_> = kinds(src)
            .into_iter()
            .filter_map(|k| match k {
                Kind::Symbol(s) => Some(s),
                _ => None,
            })
            .collect();
        assert_eq!(symbols, ["-", "+", "*", "^", "%"]);
    }

    #[test]
    fn tokenize_longest_symbol_wins_and_lines_are_counted() {
        let tokens = tokenize("a...\nb..c\n\n~=").unwrap();
        let got: Vec<_> = tokens.iter().map(|t| (t.kind, t.line)).collect();
        assert_eq!(
            got,
            [
                (Kind::Name("a"), 1),
                (Kind::Symbol("..."), 1),
                (Kind::Name("b"), 2),
                (Kind::Symbol(".."), 2),
                (Kind::Name("c"), 2),
                (Kind::Symbol("~="), 4),
            ]
        );
    }

    #[test]
    fn tokenize_safe_navigation_is_a_question_mark_before_the_access() {
        assert_eq!(
            kinds("a?.b?[c]"),
            [
                Kind::Name("a"),
                Kind::Symbol("?"),
                Kind::Symbol("."),
                Kind::Name("b"),
                Kind::Symbol("?"),
                Kind::Symbol("["),
                Kind::Name("c"),
                Kind::Symbol("]"),
            ]
        );
    }

    #[test]
    fn tokenize_unterminated_or_unknown_input_is_an_error() {
        for src in [
            "'abc",
            "\"a\nb\"",
            "--[[ open",
            "[==[ x ]]",
            "a $ b",
            "a ? b",
        ] {
            assert!(tokenize(src).is_err(), "{src:?}");
        }
    }
}
