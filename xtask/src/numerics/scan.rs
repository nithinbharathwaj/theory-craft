//! Finds the numeric functions a Lua chunk uses: calls and references into `math` and `bit`,
//! `string.format` (with the numeric conversions of its literal format strings), the globals
//! `tonumber` and `tostring`, PoB's 53-bit flag family, PoB's rounding helpers and `pairs`, whose
//! order over integer keys PoB's results follow (design note 0003 §3.3), through local aliases. Locals are tracked per block, so a shadowing local hides an alias.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use anyhow::{Context, Result, bail, ensure};

use super::lexer::{Kind, Token};

/// Library tables whose members can be primitives.
const NAMESPACES: &[&str] = &["math", "bit", "string"];
/// The members of `string` that are primitives; every member of `math` and `bit` is.
const STRING_PRIMITIVES: &[&str] = &["string.format"];
/// Global functions that are primitives.
const GLOBALS: &[&str] = &[
    "tonumber", "tostring", "AND64", "OR64", "XOR64", "NOT64", "pairs",
];
/// PoB's numeric helpers in `Modules/Common.lua` (rounding, `ceil_b`/`floor_b`, `triangular`).
/// A call to one is recorded like a primitive's and a global definition marks it `defined`, so
/// the inventory lists their call counts and arities under `defined`; the scan fails if one is not
/// defined. Their corpus belongs to the L0 helpers (PLAN M1-04).
pub(crate) const HELPERS: &[&str] = &[
    "round",
    "floor",
    "roundSymmetric",
    "alwaysPositiveRound",
    "floorSymmetric",
    "ceilSymmetric",
    "triangular",
    "ceil_b",
    "floor_b",
];
/// The `string.format` conversions that format a number.
const NUMERIC_CONVERSIONS: &[u8] = b"diouxXeEfgGaAc";
/// Library members that are values, not functions.
const CONSTANTS: &[&str] = &["math.huge", "math.pi"];

/// How a primitive function is used.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Uses {
    /// Every reference: calls, aliases and other values.
    pub(crate) references: u64,
    /// The argument counts of calls whose arguments are all single values.
    pub(crate) arities: BTreeSet<usize>,
    /// The smallest count of a call whose last argument may expand (a call or `...`).
    pub(crate) open_arity: Option<usize>,
}

/// What the scanned chunks use.
#[derive(Debug, Default)]
pub(crate) struct Findings {
    /// Primitive functions by name (`math.floor`, `tonumber`).
    pub(crate) functions: BTreeMap<String, Uses>,
    /// Namespace members and [`HELPERS`] the chunks define themselves: PoB helpers, not
    /// primitives.
    pub(crate) defined: BTreeSet<String>,
    /// The numeric conversions of literal `string.format` formats, as written (`%.2f`), with
    /// their occurrences.
    pub(crate) formats: BTreeMap<String, u64>,
    /// `string.format` calls whose format is not a literal.
    pub(crate) dynamic_formats: u64,
}

/// Scans the tokens of one chunk into `findings`.
pub(crate) fn scan_chunk(tokens: &[Token<'_>], findings: &mut Findings) -> Result<()> {
    let mut scanner = Scanner {
        tokens,
        at: 0,
        scopes: vec![HashMap::new()],
        brackets: Vec::new(),
        pending: Vec::new(),
        findings,
    };
    while scanner.at < tokens.len() {
        scanner.step()?;
    }
    ensure!(
        scanner.scopes.len() == 1,
        "{} block(s) left open at the end",
        scanner.scopes.len() - 1
    );
    Ok(())
}

/// What a local name stands for.
#[derive(Debug, Clone)]
enum Binding {
    /// An alias of a namespace (`math`) or a primitive (`math.floor`).
    Alias(String),
    /// Anything else; it hides an outer alias or global of the same name.
    Other,
}

struct Scanner<'t, 'a> {
    tokens: &'t [Token<'a>],
    at: usize,
    scopes: Vec<HashMap<&'a str, Binding>>,
    /// Open `(`, `[` and `{`.
    brackets: Vec<&'a str>,
    /// `for` variables, bound when the loop's `do` opens its block.
    pending: Vec<&'a str>,
    findings: &'t mut Findings,
}

impl<'a> Scanner<'_, 'a> {
    fn kind(&self, at: usize) -> Option<Kind<'a>> {
        self.tokens.get(at).map(|t| t.kind)
    }

    fn is(&self, at: usize, symbol: &str) -> bool {
        matches!(self.kind(at), Some(Kind::Symbol(s) | Kind::Name(s)) if s == symbol)
    }

    fn name_at(&self, at: usize) -> Option<&'a str> {
        match self.kind(at) {
            Some(Kind::Name(name)) => Some(name),
            _ => None,
        }
    }

    fn line(&self) -> usize {
        self.tokens.get(self.at).map_or(0, |t| t.line)
    }

    fn step(&mut self) -> Result<()> {
        let line = self.line();
        let result = match self.kind(self.at) {
            Some(Kind::Name("local")) => self.local(),
            Some(Kind::Name("function")) => self.function(),
            Some(Kind::Name("for")) => {
                self.for_names();
                Ok(())
            }
            Some(Kind::Name(
                keyword @ ("do" | "then" | "repeat" | "else" | "elseif" | "end" | "until"),
            )) => self.block(keyword),
            Some(Kind::Name(name)) => self.name(name),
            Some(Kind::Symbol(symbol)) => self.symbol(symbol),
            _ => {
                self.at += 1;
                Ok(())
            }
        };
        result.with_context(|| format!("line {line}"))
    }

    fn block(&mut self, keyword: &str) -> Result<()> {
        if matches!(keyword, "else" | "elseif" | "end" | "until") {
            ensure!(self.scopes.len() > 1, "`{keyword}` closes no block");
            self.scopes.pop();
        }
        if matches!(keyword, "do" | "then" | "repeat" | "else") {
            let mut scope = HashMap::new();
            if keyword == "do" {
                for name in self.pending.drain(..) {
                    scope.insert(name, Binding::Other);
                }
            }
            self.scopes.push(scope);
        }
        self.at += 1;
        Ok(())
    }

    fn bind(&mut self, name: &'a str, binding: Binding) {
        if let Some(scope) = self.scopes.last_mut() {
            scope.insert(name, binding);
        }
    }

    /// The namespace or primitive a name stands for here, if any.
    fn resolve(&self, name: &str) -> Option<String> {
        for scope in self.scopes.iter().rev() {
            if let Some(binding) = scope.get(name) {
                return match binding {
                    Binding::Alias(path) => Some(path.clone()),
                    Binding::Other => None,
                };
            }
        }
        [NAMESPACES, GLOBALS, HELPERS]
            .iter()
            .any(|roots| roots.contains(&name))
            .then(|| name.to_owned())
    }

    /// Resolves the reference `name(.member)*` at `at`: the path it names (if any) and the index
    /// after it. A member of a namespace is `<namespace>.<member>`.
    fn reference(&self, at: usize) -> (Option<String>, usize) {
        let Some(name) = self.name_at(at) else {
            return (None, at);
        };
        let mut path = self.resolve(name);
        let mut next = at + 1;
        while self.is(next, ".")
            && let Some(member) = self.name_at(next + 1)
        {
            path = path
                .filter(|p| NAMESPACES.contains(&p.as_str()))
                .map(|p| format!("{p}.{member}"));
            next += 2;
        }
        (path, next)
    }

    fn record(&mut self, path: &str, call: Option<(usize, bool)>) {
        let primitive = path.starts_with("math.")
            || path.starts_with("bit.")
            || [STRING_PRIMITIVES, GLOBALS, HELPERS]
                .iter()
                .any(|names| names.contains(&path));
        if !primitive || CONSTANTS.contains(&path) {
            return;
        }
        let uses = self.findings.functions.entry(path.to_owned()).or_default();
        uses.references += 1;
        match call {
            Some((arity, false)) => {
                uses.arities.insert(arity);
            }
            Some((arity, true)) => {
                uses.open_arity = Some(uses.open_arity.map_or(arity, |n| n.min(arity)));
            }
            None => {}
        }
    }

    /// `local function f`, or `local a, b [= exprs]`.
    fn local(&mut self) -> Result<()> {
        self.at += 1;
        if self.is(self.at, "function") {
            let name = self
                .name_at(self.at + 1)
                .context("`local function` needs a name")?;
            self.bind(name, Binding::Other);
            return Ok(());
        }
        let mut names = Vec::new();
        while let Some(name) = self.name_at(self.at) {
            names.push(name);
            self.at += 1;
            if !self.is(self.at, ",") {
                break;
            }
            self.at += 1;
        }
        ensure!(!names.is_empty(), "`local` needs a name");
        if !self.is(self.at, "=") {
            names
                .into_iter()
                .for_each(|name| self.bind(name, Binding::Other));
            return Ok(());
        }
        self.at += 1;
        if let Some((paths, end)) = self.aliases(self.at) {
            for path in paths.iter().flatten() {
                if !NAMESPACES.contains(&path.as_str()) {
                    self.record(path, None);
                }
            }
            for (i, name) in names.into_iter().enumerate() {
                let path = paths.get(i).cloned().flatten();
                self.bind(name, path.map_or(Binding::Other, Binding::Alias));
            }
            self.at = end;
            return Ok(());
        }
        // The right-hand side is scanned as it comes, after these names are bound, so it must not
        // refer to an outer binding of one of them.
        for name in names {
            ensure!(
                self.resolve(name).is_none(),
                "`local {name}` shadows a numeric name with a computed value"
            );
            self.bind(name, Binding::Other);
        }
        Ok(())
    }

    /// The paths of a right-hand side that is only references (`math.floor, bit.band, x`), and the
    /// index after it; `None` if it is anything else.
    fn aliases(&self, mut at: usize) -> Option<(Vec<Option<String>>, usize)> {
        let mut paths = Vec::new();
        loop {
            let (path, next) = self.reference(at);
            if next == at {
                return None;
            }
            paths.push(path);
            if !self.is(next, ",") {
                at = next;
                break;
            }
            at = next + 1;
        }
        let continues = match self.kind(at) {
            Some(Kind::Str(_)) => true,
            Some(Kind::Symbol(s)) => !matches!(s, ")" | "]" | "}" | ";" | "="),
            Some(Kind::Name(s)) => matches!(s, "and" | "or"),
            _ => false,
        };
        (!continues).then_some((paths, at))
    }

    /// `function name.member:method(params)` or `function(params)`: records a namespace member
    /// the chunk defines, opens the body's block and binds the parameters.
    fn function(&mut self) -> Result<()> {
        self.at += 1;
        if self.name_at(self.at).is_some() {
            let (path, _) = self.reference(self.at);
            if let Some(path) = path.filter(|p| p.contains('.') || HELPERS.contains(&p.as_str())) {
                self.findings.defined.insert(path);
            }
            while self.name_at(self.at).is_some() || self.is(self.at, ".") || self.is(self.at, ":")
            {
                self.at += 1;
            }
        }
        ensure!(self.is(self.at, "("), "`function` needs a parameter list");
        self.scopes.push(HashMap::new());
        self.at += 1;
        while !self.is(self.at, ")") {
            match self.kind(self.at) {
                Some(Kind::Name(name)) => self.bind(name, Binding::Other),
                Some(Kind::Symbol("," | "...")) => {}
                _ => bail!("malformed parameter list"),
            }
            self.at += 1;
        }
        self.at += 1;
        Ok(())
    }

    /// `for a, b in` or `for i =`: the names wait for the loop's `do`.
    fn for_names(&mut self) {
        self.at += 1;
        while let Some(name) = self.name_at(self.at).filter(|n| *n != "in") {
            self.pending.push(name);
            self.at += 1;
            if self.is(self.at, ",") {
                self.at += 1;
            }
        }
    }

    fn name(&mut self, name: &'a str) -> Result<()> {
        let prev = self.at.checked_sub(1).and_then(|i| self.kind(i));
        let is_field = matches!(
            prev,
            Some(Kind::Symbol("." | ":" | "::") | Kind::Name("goto"))
        );
        let is_key = self.brackets.last() == Some(&"{")
            && matches!(prev, Some(Kind::Symbol("{" | "," | ";")))
            && self.is(self.at + 1, "=");
        if is_field || is_key {
            self.at += 1;
            return Ok(());
        }
        let (path, next) = self.reference(self.at);
        let assigned = self.is(next, "=");
        let Some(path) = path else {
            let aliased = assigned
                && next == self.at + 1
                && self.aliases(next + 1).is_some_and(|(paths, _)| {
                    paths
                        .iter()
                        .flatten()
                        .any(|p| !CONSTANTS.contains(&p.as_str()))
                });
            ensure!(
                !aliased,
                "`{name}` is assigned a numeric alias outside `local`"
            );
            self.at = next;
            return Ok(());
        };
        if NAMESPACES.contains(&path.as_str()) {
            bail!("`{name}` is used as a whole table; its members cannot be resolved");
        }
        if assigned && next > self.at + 1 {
            self.findings.defined.insert(path);
        } else if assigned {
            ensure!(
                CONSTANTS.contains(&path.as_str()),
                "`{name}`, which names {path}, is reassigned"
            );
        } else {
            let call = self.call_arity(next)?;
            if path == "string.format" && call.is_some() {
                self.format(next);
            }
            self.record(&path, call);
        }
        self.at = next;
        Ok(())
    }

    /// Records the numeric conversions of the `string.format` call starting at `at` if its format
    /// is literal, and counts it as dynamic otherwise.
    fn format(&mut self, at: usize) {
        let pieces = match self.kind(at) {
            Some(Kind::Str(raw)) => Some(vec![raw]),
            Some(Kind::Symbol("(")) => self.literal_pieces(at + 1),
            _ => None,
        };
        let Some(pieces) = pieces else {
            self.findings.dynamic_formats += 1;
            return;
        };
        for spec in pieces.into_iter().flat_map(numeric_specifiers) {
            *self.findings.formats.entry(spec.to_owned()).or_default() += 1;
        }
    }

    /// The string literals of an argument starting at `at` that joins string literals and
    /// `colorCodes.<name>` (PoB's colour prefixes, which hold no `%`) with `..`, in order; `None`
    /// for any other argument, which leaves the format dynamic. The literals are returned as
    /// written, quotes included; a conversion split across two literals is not found.
    fn literal_pieces(&self, mut at: usize) -> Option<Vec<&'a str>> {
        let mut pieces = Vec::new();
        loop {
            match self.kind(at)? {
                Kind::Str(raw) => {
                    pieces.push(raw);
                    at += 1;
                }
                Kind::Name("colorCodes")
                    if self.is(at + 1, ".") && self.name_at(at + 2).is_some() =>
                {
                    at += 3;
                }
                _ => return None,
            }
            match self.kind(at)? {
                Kind::Symbol("..") => at += 1,
                Kind::Symbol("," | ")") => break,
                _ => return None,
            }
        }
        (!pieces.is_empty()).then_some(pieces)
    }

    /// The argument count of a call starting at `at` and whether its last argument may expand,
    /// or `None` if no call starts there.
    fn call_arity(&self, at: usize) -> Result<Option<(usize, bool)>> {
        match self.kind(at) {
            Some(Kind::Str(_) | Kind::Symbol("{")) => Ok(Some((1, false))),
            Some(Kind::Symbol("(")) => {
                let close = self.matching(at)?;
                if close == at + 1 {
                    return Ok(Some((0, false)));
                }
                let mut commas = Vec::new();
                let mut i = at + 1;
                while i < close {
                    if self.is(i, ",") {
                        commas.push(i);
                    }
                    i = if self.opens(i) {
                        self.matching(i)? + 1
                    } else {
                        i + 1
                    };
                }
                let last = commas.last().map_or(at + 1, |c| c + 1);
                Ok(Some((commas.len() + 1, self.expands(last, close)?)))
            }
            _ => Ok(None),
        }
    }

    /// Whether the argument in `start..end` may produce several values: `...` or a call. A call
    /// is a `(…)`, `{…}` or string that follows a name or a closing bracket inside the argument,
    /// so a whole parenthesised argument is one value.
    fn expands(&self, start: usize, end: usize) -> Result<bool> {
        let last = end - 1;
        if self.is(last, "...") {
            return Ok(true);
        }
        let opener = match self.kind(last) {
            Some(Kind::Symbol(")" | "}")) => self.opening(last, start)?,
            Some(Kind::Str(_)) => last,
            _ => return Ok(false),
        };
        Ok(opener > start
            && matches!(
                self.kind(opener - 1),
                Some(Kind::Name(_) | Kind::Symbol(")" | "]"))
            ))
    }

    fn opens(&self, at: usize) -> bool {
        matches!(self.kind(at), Some(Kind::Symbol("(" | "[" | "{")))
    }

    /// The index of the bracket closing the one at `at`.
    fn matching(&self, at: usize) -> Result<usize> {
        let mut depth = 0_usize;
        for i in at..self.tokens.len() {
            match self.kind(i) {
                Some(Kind::Symbol("(" | "[" | "{")) => depth += 1,
                Some(Kind::Symbol(")" | "]" | "}")) => {
                    depth -= 1;
                    if depth == 0 {
                        return Ok(i);
                    }
                }
                _ => {}
            }
        }
        bail!("unclosed bracket")
    }

    /// The index of the bracket, at or after `floor`, that the one at `close` closes.
    fn opening(&self, close: usize, floor: usize) -> Result<usize> {
        let mut depth = 0_usize;
        for i in (floor..=close).rev() {
            match self.kind(i) {
                Some(Kind::Symbol(")" | "]" | "}")) => depth += 1,
                Some(Kind::Symbol("(" | "[" | "{")) => {
                    depth -= 1;
                    if depth == 0 {
                        return Ok(i);
                    }
                }
                _ => {}
            }
        }
        bail!("unopened bracket")
    }

    fn symbol(&mut self, symbol: &'a str) -> Result<()> {
        match symbol {
            "(" | "[" | "{" => self.brackets.push(symbol),
            ")" | "]" | "}" => {
                let open = self.brackets.pop().context("unopened bracket")?;
                ensure!(
                    matches!((open, symbol), ("(", ")") | ("[", "]") | ("{", "}")),
                    "`{open}` closed by `{symbol}`"
                );
            }
            _ => {}
        }
        if symbol == "|" {
            return self.lambda();
        }
        self.at += 1;
        Ok(())
    }

    /// `|a, b| -> expr`. The body has no closing token, so its parameters are not bound; a
    /// parameter that would hide a numeric name is an error instead.
    fn lambda(&mut self) -> Result<()> {
        self.at += 1;
        while !self.is(self.at, "|") {
            match self.kind(self.at) {
                Some(Kind::Name(name)) => ensure!(
                    self.resolve(name).is_none(),
                    "lambda parameter `{name}` hides a numeric name"
                ),
                Some(Kind::Symbol(",")) => {}
                _ => bail!("malformed lambda parameters"),
            }
            self.at += 1;
        }
        ensure!(self.is(self.at + 1, "->"), "a lambda needs `->`");
        self.at += 2;
        Ok(())
    }
}

/// The numeric conversions in a format string, as written: `%`, flags, width, precision and a
/// conversion from [`NUMERIC_CONVERSIONS`]. `%%` and other conversions are skipped.
fn numeric_specifiers(format: &str) -> Vec<&str> {
    let bytes = format.as_bytes();
    let at = |i: usize| bytes.get(i).copied().unwrap_or(0);
    let mut specs = Vec::new();
    let mut i = 0;
    while let Some(offset) = format.get(i..).and_then(|rest| rest.find('%')) {
        let start = i + offset;
        let mut end = start + 1;
        while b"-+ #0".contains(&at(end)) {
            end += 1;
        }
        while at(end).is_ascii_digit() {
            end += 1;
        }
        if at(end) == b'.' {
            end += 1;
            while at(end).is_ascii_digit() {
                end += 1;
            }
        }
        if NUMERIC_CONVERSIONS.contains(&at(end))
            && let Some(spec) = format.get(start..=end)
        {
            specs.push(spec);
        }
        i = end + 1;
    }
    specs
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::numerics::lexer::tokenize;

    fn try_scan(src: &str) -> Result<Findings> {
        let mut findings = Findings::default();
        scan_chunk(&tokenize(src)?, &mut findings)?;
        Ok(findings)
    }

    fn scan(src: &str) -> Findings {
        try_scan(src).unwrap()
    }

    fn arities(findings: &Findings, name: &str) -> (u64, Vec<usize>, Option<usize>) {
        let uses = &findings.functions[name];
        let arities = uses.arities.iter().copied().collect();
        (uses.references, arities, uses.open_arity)
    }

    #[test]
    fn scan_chunk_local_aliases_resolve_to_their_primitives() {
        let findings = scan(
            "local m_floor, b_and = math.floor, bit.band\n\
             local floor2 = m_floor\n\
             local m = math\n\
             local band = AND64\n\
             x = m_floor(1) + floor2(2) + m.sqrt(3) + b_and(4, 5) + band(6, 7) + tonumber('8')",
        );
        let names: Vec<_> = findings.functions.keys().map(String::as_str).collect();
        assert_eq!(
            names,
            ["AND64", "bit.band", "math.floor", "math.sqrt", "tonumber"]
        );
        assert_eq!(arities(&findings, "math.floor"), (4, vec![1], None));
        assert_eq!(arities(&findings, "AND64"), (2, vec![2], None));
    }

    #[test]
    fn scan_chunk_shadowing_local_hides_the_alias_only_inside_its_block() {
        let findings = scan(
            "local m_floor = math.floor\n\
             local function f(m_floor) return m_floor(1, 2) end\n\
             for _, m_floor in ipairs(t) do m_floor(1, 2, 3) end\n\
             if a then local m_floor; m_floor(1, 2, 3, 4, 5) else m_floor(4, 5, 6, 7) end\n\
             m_floor(9)",
        );
        assert_eq!(arities(&findings, "math.floor"), (3, vec![1, 4], None));
    }

    #[test]
    fn scan_chunk_call_forms_give_exact_or_open_arities() {
        let cases: &[(&str, Vec<usize>, Option<usize>)] = &[
            ("math.max()", vec![0], None),
            ("math.max(a, b, c)", vec![3], None),
            ("math.max(a, (g(b)))", vec![2], None),
            ("math.max(a, f(b, c)[1])", vec![2], None),
            ("math.max(a, t.f{b})", vec![], Some(2)),
            ("math.max(a, g(b))", vec![], Some(2)),
            ("math.max(...)", vec![], Some(1)),
            ("math.max'1'", vec![1], None),
            ("math.max{1}", vec![1], None),
        ];
        for (src, exact, open) in cases {
            let (_, got, got_open) = arities(&scan(src), "math.max");
            assert_eq!((&got, &got_open), (exact, open), "{src}");
        }
    }

    #[test]
    fn scan_chunk_values_and_constants_are_recorded_without_calls() {
        let findings =
            scan("local m_huge = math.huge\nlocal x = m_huge\nx = m_huge\nsort(t, math.min)");
        assert_eq!(arities(&findings, "math.min"), (1, vec![], None));
        assert!(!findings.functions.contains_key("math.huge"));
    }

    #[test]
    fn scan_chunk_namespace_members_the_chunk_defines_are_listed_as_defined() {
        let findings =
            scan("function math.average(t) return 1 end\nmath.extra = 2\nfunction AND64(a, b) end");
        let defined: Vec<_> = findings.defined.iter().map(String::as_str).collect();
        assert_eq!(defined, ["math.average", "math.extra"]);
        assert!(findings.functions.is_empty());
    }

    #[test]
    fn scan_chunk_names_in_comments_strings_fields_and_keys_are_not_references() {
        let findings = scan(
            "-- math.floor(1)\nlocal s = 'math.ceil(1)'\nlocal t = { tonumber = 1, x = obj.tonumber }\n\
             obj:tonumber()\nx = obj?.tonumber .. obj?:tostring() .. obj?[1]",
        );
        assert!(findings.functions.is_empty());
    }

    #[test]
    fn scan_chunk_lambda_body_is_scanned_like_any_expression() {
        let findings = scan("local t = { __index = |_, key| -> math.floor(key) }");
        assert_eq!(arities(&findings, "math.floor"), (1, vec![1], None));
    }

    #[test]
    fn scan_chunk_literal_formats_give_their_numeric_conversions() {
        let findings = scan(
            "local s_format = string.format\n\
             x = s_format(\"%d%% of %.2f\", a, b) .. s_format('%+d %s %02X', c, d, e)\n\
             z = s_format(\"%d \"..colorCodes.GEM..\"%.1f\", a, b) .. s_format(colorCodes.X..[[%g]], c)\n\
             y = string.format(fmt, v) .. s_format(\"^7\"..s, v) .. string.upper('%d')",
        );
        let formats: Vec<_> = findings
            .formats
            .iter()
            .map(|(spec, n)| (spec.as_str(), *n))
            .collect();
        assert_eq!(
            formats,
            [
                ("%+d", 1),
                ("%.1f", 1),
                ("%.2f", 1),
                ("%02X", 1),
                ("%d", 2),
                ("%g", 1)
            ]
        );
        assert_eq!(findings.dynamic_formats, 2);
        assert_eq!(
            arities(&findings, "string.format"),
            (7, vec![2, 3, 4], None)
        );
        assert!(!findings.functions.contains_key("string.upper"));
    }

    #[test]
    fn scan_chunk_helpers_are_defined_and_their_calls_counted() {
        let findings = scan(
            "function round(val, dec) return math.floor(val) end\n\
             x = round(1.5) + round(2.5, 1) + tostring(3)",
        );
        assert!(findings.defined.contains("round"));
        assert_eq!(arities(&findings, "round"), (2, vec![1, 2], None));
        assert_eq!(arities(&findings, "tostring"), (1, vec![1], None));
    }

    #[test]
    fn scan_chunk_constructs_it_cannot_follow_are_errors() {
        let cases = [
            ("reassigned alias", "local f = math.floor\nf = g"),
            ("global alias", "m_floor = math.floor"),
            (
                "namespace as a value",
                "local t = setmetatable({}, { __index = math })",
            ),
            ("dynamic member", "local f = math[name]"),
            (
                "shadowing computed local",
                "local tonumber = tonumber(x) or 0",
            ),
            ("lambda hides an alias", "local f = |tonumber| -> tonumber"),
            ("unclosed block", "if a then x = 1"),
            ("stray end", "x = 1 end"),
            ("mismatched bracket", "x = (1]"),
        ];
        for (why, src) in cases {
            assert!(try_scan(src).is_err(), "{why}: {src}");
        }
    }
}
