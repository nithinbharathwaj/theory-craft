//! Reads the data-only Lua files Path of Building generates for its images (`TreeData/<v>/tree.lua`
//! and `Data/Skills/SkillAssets.lua`): `return` and one table constructor of string, number,
//! boolean and table values. Nothing is evaluated; any other construct is an error.
//!
//! A table whose keys are exactly `1..=n` (n ≥ 1) becomes a JSON array, any other table, the empty
//! one included, an object whose integer keys are written as decimal strings.

use serde_json::{Map, Number, Value};

use crate::Error;

/// How deep tables may nest.
const MAX_DEPTH: usize = 64;

/// Reads `source`, a generated `return { … }` file.
///
/// # Errors
///
/// [`Error::Lua`] with the one-based line of the first construct that is not a literal.
pub fn read_literal(source: &str) -> Result<Value, Error> {
    let mut reader = Reader {
        bytes: source.as_bytes(),
        at: 0,
    };
    reader.skip_space()?;
    reader.keyword("return")?;
    let value = reader.value(0)?;
    reader.skip_space()?;
    if reader.at != reader.bytes.len() {
        return Err(reader.error("text after the returned table"));
    }
    Ok(value)
}

/// A table key.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Key {
    Index(i64),
    Name(String),
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn error(&self, problem: &'static str) -> Error {
        let before = self.bytes.get(..self.at).unwrap_or(self.bytes);
        let line = 1 + before.iter().filter(|&&b| b == b'\n').count();
        Error::Lua { line, problem }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.at).copied()
    }

    fn skip_space(&mut self) -> Result<(), Error> {
        loop {
            match self.peek() {
                Some(b' ' | b'\t' | b'\r' | b'\n') => self.at += 1,
                Some(b'-') if self.bytes.get(self.at + 1) == Some(&b'-') => {
                    if self.bytes.get(self.at + 2) == Some(&b'[') {
                        return Err(self.error("block comment"));
                    }
                    while self.peek().is_some_and(|b| b != b'\n') {
                        self.at += 1;
                    }
                }
                _ => return Ok(()),
            }
        }
    }

    fn eat(&mut self, byte: u8) -> Result<bool, Error> {
        self.skip_space()?;
        let found = self.peek() == Some(byte);
        if found {
            self.at += 1;
        }
        Ok(found)
    }

    fn name(&mut self) -> &str {
        let start = self.at;
        while self
            .peek()
            .is_some_and(|b| b.is_ascii_alphanumeric() || b == b'_')
        {
            self.at += 1;
        }
        // Identifier bytes are ASCII, so the slice is valid UTF-8.
        std::str::from_utf8(self.bytes.get(start..self.at).unwrap_or_default()).unwrap_or_default()
    }

    fn keyword(&mut self, word: &'static str) -> Result<(), Error> {
        if self.name() == word {
            Ok(())
        } else {
            Err(self.error("expected `return`"))
        }
    }

    fn value(&mut self, depth: usize) -> Result<Value, Error> {
        self.skip_space()?;
        match self.peek() {
            Some(b'{') => self.table(depth + 1),
            Some(b'"' | b'\'') => self.string().map(Value::String),
            Some(b'-' | b'0'..=b'9' | b'.') => self.number(),
            Some(b) if b.is_ascii_alphabetic() => match self.name() {
                "true" => Ok(Value::Bool(true)),
                "false" => Ok(Value::Bool(false)),
                _ => Err(self.error("a name where a value belongs")),
            },
            _ => Err(self.error("expected a value")),
        }
    }

    fn table(&mut self, depth: usize) -> Result<Value, Error> {
        if depth > MAX_DEPTH {
            return Err(self.error("tables nest too deeply"));
        }
        self.at += 1;
        let mut fields = std::collections::BTreeMap::new();
        let mut next_index = 1;
        while !self.eat(b'}')? {
            let key = self.key(&mut next_index)?;
            let value = self.value(depth)?;
            if fields.insert(key, value).is_some() {
                return Err(self.error("a key repeats"));
            }
            if !(self.eat(b',')? || self.eat(b';')?) {
                if self.eat(b'}')? {
                    break;
                }
                return Err(self.error("expected `,` or `}`"));
            }
        }
        Ok(table_value(fields))
    }

    /// The key of the next field; a positional field takes `next_index`.
    fn key(&mut self, next_index: &mut i64) -> Result<Key, Error> {
        self.skip_space()?;
        let start = self.at;
        let key = match self.peek() {
            Some(b'[') => {
                self.at += 1;
                let key = match self.value(MAX_DEPTH)? {
                    Value::String(name) => Key::Name(name),
                    Value::Number(n) => {
                        Key::Index(n.as_i64().ok_or_else(|| self.error("a float key"))?)
                    }
                    _ => return Err(self.error("a key that is no string or integer")),
                };
                if !self.eat(b']')? {
                    return Err(self.error("expected `]`"));
                }
                key
            }
            Some(b) if b.is_ascii_alphabetic() || b == b'_' => {
                let name = self.name().to_owned();
                if matches!(name.as_str(), "true" | "false") {
                    self.at = start;
                    return Ok(positional(next_index));
                }
                Key::Name(name)
            }
            _ => return Ok(positional(next_index)),
        };
        if !self.eat(b'=')? {
            return Err(self.error("expected `=`"));
        }
        Ok(key)
    }

    fn string(&mut self) -> Result<String, Error> {
        let quote = self.peek();
        self.at += 1;
        let mut out = Vec::new();
        loop {
            let byte = self
                .peek()
                .ok_or_else(|| self.error("unterminated string"))?;
            self.at += 1;
            match byte {
                b'\n' => return Err(self.error("unterminated string")),
                b'\\' => out.push(self.escape()?),
                b if Some(b) == quote => break,
                b => out.push(b),
            }
        }
        String::from_utf8(out).map_err(|_| self.error("a string that is not UTF-8"))
    }

    fn escape(&mut self) -> Result<u8, Error> {
        let byte = self
            .peek()
            .ok_or_else(|| self.error("unterminated string"))?;
        self.at += 1;
        Ok(match byte {
            b'n' => b'\n',
            b't' => b'\t',
            b'r' => b'\r',
            b'\\' | b'"' | b'\'' => byte,
            b'0'..=b'9' => {
                let mut code = u32::from(byte - b'0');
                for _ in 0..2 {
                    match self.peek() {
                        Some(d @ b'0'..=b'9') => {
                            code = code * 10 + u32::from(d - b'0');
                            self.at += 1;
                        }
                        _ => break,
                    }
                }
                u8::try_from(code).map_err(|_| self.error("a decimal escape above 255"))?
            }
            _ => return Err(self.error("an unknown escape")),
        })
    }

    fn number(&mut self) -> Result<Value, Error> {
        let start = self.at;
        if self.peek() == Some(b'-') {
            self.at += 1;
        }
        while self
            .peek()
            .is_some_and(|b| b.is_ascii_digit() || matches!(b, b'.' | b'e' | b'E' | b'+' | b'-'))
        {
            self.at += 1;
        }
        let text = std::str::from_utf8(self.bytes.get(start..self.at).unwrap_or_default())
            .unwrap_or_default();
        if let Ok(int) = text.parse::<i64>() {
            return Ok(Value::Number(int.into()));
        }
        text.parse::<f64>()
            .ok()
            .and_then(Number::from_f64)
            .map(Value::Number)
            .ok_or_else(|| self.error("a malformed number"))
    }
}

fn positional(next_index: &mut i64) -> Key {
    let key = Key::Index(*next_index);
    *next_index += 1;
    key
}

/// An array when the keys are exactly `1..=n` with `n` at least 1, else an object.
fn table_value(fields: std::collections::BTreeMap<Key, Value>) -> Value {
    let is_array = !fields.is_empty()
        && fields
            .keys()
            .zip(1..)
            .all(|(key, want)| *key == Key::Index(want));
    if is_array {
        return Value::Array(fields.into_values().collect());
    }
    let object: Map<String, Value> = fields
        .into_iter()
        .map(|(key, value)| match key {
            Key::Index(index) => (index.to_string(), value),
            Key::Name(name) => (name, value),
        })
        .collect();
    Value::Object(object)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn read_literal_reads_generated_tables() {
        let source = "-- generated\nreturn {\n\tassets={\n\t\tA={\n\t\t\t[1]=\"a.png\"\n\t\t}\n\t},\n\
                      \t[\"x.webp\"]={ k={h=2,w=-1.5,x=1e2}, },\n\t[3]=true; list={1,2,'q\\\"\\65'},\n}\n";
        let got = read_literal(source).unwrap();
        let want = json!({
            "assets": {"A": ["a.png"]},
            "x.webp": {"k": {"h": 2, "w": -1.5, "x": 100.0}},
            "3": true,
            "list": [1, 2, "q\"A"],
        });
        assert_eq!(got, want);
        assert_eq!(read_literal("return {}").unwrap(), json!({}));
        assert_eq!(read_literal("return {[2]=1}").unwrap(), json!({"2": 1}));
    }

    #[test]
    fn read_literal_rejects_anything_but_literals_with_its_line() {
        let cases = [
            ("local t = {}", 1, "expected `return`"),
            ("return {\n a = b }", 2, "a name where a value belongs"),
            ("return {\n a = f() }", 2, "a name where a value belongs"),
            ("return { a = 1, a = 2 }", 1, "a key repeats"),
            ("return { a = 1 b = 2 }", 1, "expected `,` or `}`"),
            ("return { [1.5] = 1 }", 1, "a float key"),
            ("return { a = \"x\n\" }", 2, "unterminated string"),
            ("return { a = '\\q' }", 1, "an unknown escape"),
            ("return {} x", 1, "text after the returned table"),
            ("--[[ c ]] return {}", 1, "block comment"),
            ("return { a = 1-- }", 1, "a malformed number"),
        ];
        for (source, line, problem) in cases {
            let err = read_literal(source).unwrap_err();
            assert!(
                matches!(err, Error::Lua { line: l, problem: p } if l == line && p == problem),
                "{source:?}: {err:?}"
            );
        }
        let deep = format!("return {}{}", "{".repeat(70), "}".repeat(70));
        assert!(matches!(
            read_literal(&deep),
            Err(Error::Lua {
                problem: "tables nest too deeply",
                ..
            })
        ));
    }
}
