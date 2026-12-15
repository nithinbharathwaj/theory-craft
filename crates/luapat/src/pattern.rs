// Behaviour reference: Modules/ModParser.lua scan (string.find under the pinned LuaJIT) @ 868135ae

use crate::PatError;

/// A pattern in pattern mode, cut at its first NUL with its leading `^` anchor removed.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Pattern<'a> {
    body: &'a [u8],
    anchored: bool,
}

/// The pattern bytes `start..end` of one single-character item: a byte, `.`, `%x` or a set.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Class {
    start: usize,
    end: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Quantifier {
    One,
    Optional,
    Star,
    Plus,
    Lazy,
}

/// The item at a pattern offset; `next` is the offset just past it.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Item {
    End,
    EndAnchor,
    Open {
        next: usize,
    },
    Position {
        next: usize,
    },
    Close {
        next: usize,
    },
    Balanced {
        open: u8,
        close: u8,
        next: usize,
    },
    Frontier {
        set: Class,
        next: usize,
    },
    BackReference {
        digit: u8,
        next: usize,
    },
    Single {
        class: Class,
        quantifier: Quantifier,
        next: usize,
    },
}

impl<'a> Pattern<'a> {
    pub(crate) fn new(pattern: &'a [u8]) -> Self {
        let pattern = pattern.split(|&c| c == 0).next().unwrap_or_default();
        match pattern.strip_prefix(b"^") {
            Some(body) => Self {
                body,
                anchored: true,
            },
            None => Self {
                body: pattern,
                anchored: false,
            },
        }
    }

    pub(crate) fn anchored(&self) -> bool {
        self.anchored
    }

    fn at(&self, p: usize) -> u8 {
        self.body.get(p).copied().unwrap_or(0)
    }

    /// Reads the item at `p`, raising the errors Lua raises on reaching it.
    pub(crate) fn item(&self, p: usize) -> Result<Item, PatError> {
        Ok(match (self.at(p), self.at(p + 1)) {
            (0, _) => Item::End,
            (b'(', b')') => Item::Position { next: p + 2 },
            (b'(', _) => Item::Open { next: p + 1 },
            (b')', _) => Item::Close { next: p + 1 },
            (b'$', 0) => Item::EndAnchor,
            (b'%', b'b') => {
                let (open, close) = (self.at(p + 2), self.at(p + 3));
                if open == 0 || close == 0 {
                    return Err(PatError::Unbalanced);
                }
                Item::Balanced {
                    open,
                    close,
                    next: p + 4,
                }
            }
            (b'%', b'f') => {
                if self.at(p + 2) != b'[' {
                    return Err(PatError::FrontierWithoutSet);
                }
                let set = self.class(p + 2)?;
                Item::Frontier { set, next: set.end }
            }
            (b'%', digit @ b'0'..=b'9') => Item::BackReference { digit, next: p + 2 },
            _ => {
                let class = self.class(p)?;
                let quantifier = match self.at(class.end) {
                    b'?' => Quantifier::Optional,
                    b'*' => Quantifier::Star,
                    b'+' => Quantifier::Plus,
                    b'-' => Quantifier::Lazy,
                    _ => Quantifier::One,
                };
                let next = class.end + usize::from(quantifier != Quantifier::One);
                Item::Single {
                    class,
                    quantifier,
                    next,
                }
            }
        })
    }

    /// The single-character item starting at `p`.
    fn class(&self, p: usize) -> Result<Class, PatError> {
        let end = match self.at(p) {
            b'%' if self.at(p + 1) == 0 => return Err(PatError::EndsWithEscape),
            b'%' => p + 2,
            b'[' => {
                let mut q = p + 1 + usize::from(self.at(p + 1) == b'^');
                loop {
                    let c = self.at(q);
                    if c == 0 {
                        return Err(PatError::MissingBracket);
                    }
                    q += 1;
                    if c == b'%' && self.at(q) != 0 {
                        q += 1;
                    }
                    if self.at(q) == b']' {
                        break q + 1;
                    }
                }
            }
            _ => p + 1,
        };
        Ok(Class { start: p, end })
    }

    /// The one byte `class` matches, if it is a literal: a plain byte or an escaped
    /// non-alphanumeric.
    pub(crate) fn literal(&self, class: Class) -> Option<u8> {
        match (self.at(class.start), self.at(class.start + 1)) {
            (b'.' | b'[', _) => None,
            (b'%', escaped) => (!escaped.is_ascii_alphanumeric()).then_some(escaped),
            (byte, _) => Some(byte),
        }
    }

    pub(crate) fn matches(&self, c: u8, class: Class) -> bool {
        match self.at(class.start) {
            b'.' => true,
            b'%' => in_class(c, self.at(class.start + 1)),
            b'[' => self.in_set(c, class),
            literal => literal == c,
        }
    }

    /// Whether `c` is in `set`, which runs from `[` to `]`.
    pub(crate) fn in_set(&self, c: u8, set: Class) -> bool {
        let close = set.end - 1;
        let negated = self.at(set.start + 1) == b'^';
        let mut p = set.start + usize::from(negated) + 1;
        while p < close {
            let item = self.at(p);
            let found = if item == b'%' {
                p += 1;
                in_class(c, self.at(p))
            } else if self.at(p + 1) == b'-' && p + 2 < close {
                p += 2;
                (item..=self.at(p)).contains(&c)
            } else {
                item == c
            };
            if found {
                return !negated;
            }
            p += 1;
        }
        negated
    }
}

/// Whether `c` is in the class `%<class>`: LuaJIT's ASCII classes (Lua 5.1's and `%g`), upper
/// case for the complement; any other character stands for itself.
fn in_class(c: u8, class: u8) -> bool {
    let member = match class.to_ascii_lowercase() {
        b'a' => c.is_ascii_alphabetic(),
        b'c' => c.is_ascii_control(),
        b'd' => c.is_ascii_digit(),
        b'g' => c.is_ascii_graphic(),
        b'l' => c.is_ascii_lowercase(),
        b'p' => c.is_ascii_punctuation(),
        b's' => matches!(c, b'\t'..=b'\r' | b' '),
        b'u' => c.is_ascii_uppercase(),
        b'w' => c.is_ascii_alphanumeric(),
        b'x' => c.is_ascii_hexdigit(),
        b'z' => c == 0,
        _ => return class == c,
    };
    member != class.is_ascii_uppercase()
}
