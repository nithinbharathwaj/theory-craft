//! The arithmetic operators a Lua chunk uses, counted over its tokens.

use std::collections::BTreeMap;

use super::lexer::{Kind, Token};

/// An arithmetic operator, named as the corpus names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Operator {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Pow,
    Unm,
}

impl Operator {
    /// The corpus name, `op.<Lua metamethod name>`.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Add => "op.add",
            Self::Sub => "op.sub",
            Self::Mul => "op.mul",
            Self::Div => "op.div",
            Self::Mod => "op.mod",
            Self::Pow => "op.pow",
            Self::Unm => "op.unm",
        }
    }

    /// The operator as written in Lua.
    pub(crate) fn symbol(self) -> &'static str {
        match self {
            Self::Add => "+",
            Self::Sub | Self::Unm => "-",
            Self::Mul => "*",
            Self::Div => "/",
            Self::Mod => "%",
            Self::Pow => "^",
        }
    }

    /// The number of operands.
    pub(crate) fn arity(self) -> usize {
        if self == Self::Unm { 1 } else { 2 }
    }
}

/// Adds the operators in `tokens` to `counts`. A compound assignment (`x += 1`) counts as its
/// operator; a `-` is unary unless the token before it ends an operand.
pub(crate) fn count(tokens: &[Token<'_>], counts: &mut BTreeMap<Operator, u64>) {
    let mut prev = None;
    for token in tokens {
        let operator = match token.kind {
            Kind::Symbol("+" | "+=") => Some(Operator::Add),
            Kind::Symbol("-") if prev.is_some_and(ends_operand) => Some(Operator::Sub),
            Kind::Symbol("-") => Some(Operator::Unm),
            Kind::Symbol("-=") => Some(Operator::Sub),
            Kind::Symbol("*" | "*=") => Some(Operator::Mul),
            Kind::Symbol("/" | "/=") => Some(Operator::Div),
            Kind::Symbol("%" | "%=") => Some(Operator::Mod),
            Kind::Symbol("^" | "^=") => Some(Operator::Pow),
            _ => None,
        };
        if let Some(operator) = operator {
            *counts.entry(operator).or_default() += 1;
        }
        prev = Some(token.kind);
    }
}

fn ends_operand(kind: Kind<'_>) -> bool {
    match kind {
        Kind::Number | Kind::Str(_) => true,
        Kind::Symbol(s) => matches!(s, ")" | "]" | "}" | "..."),
        Kind::Name(s) => !matches!(
            s,
            "and"
                | "or"
                | "not"
                | "return"
                | "then"
                | "do"
                | "else"
                | "elseif"
                | "if"
                | "while"
                | "until"
                | "in"
                | "local"
                | "repeat"
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::numerics::lexer::tokenize;

    #[test]
    fn count_unary_and_binary_minus_and_compound_assignments_are_told_apart() {
        let src =
            "x = -a - b * c / d % e ^ f + 1e-9\nx += 1\ny = (-1) - -2\nreturn -x, f(-y), t[-1]";
        let mut counts = BTreeMap::new();
        count(&tokenize(src).unwrap(), &mut counts);
        let got: Vec<_> = counts.iter().map(|(op, n)| (op.name(), *n)).collect();
        assert_eq!(
            got,
            [
                ("op.add", 2),
                ("op.sub", 2),
                ("op.mul", 1),
                ("op.div", 1),
                ("op.mod", 1),
                ("op.pow", 1),
                ("op.unm", 6),
            ]
        );
    }
}
