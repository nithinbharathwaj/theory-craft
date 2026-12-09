//! The canonical nested encoder (crosscheck §3.1 to §3.3).

use std::collections::BTreeMap;
use std::num::FpCategory;

use crate::canon::number::push_g17;
use crate::canon::{CanonKey, CanonValue, is_sequence};

const EMPTY: &str = r#"{"$t":"empty"}"#;

/// Encodes `value` in the canonical nested form: compact JSON, with object keys encoded and
/// sorted by byte order.
#[must_use]
pub fn encode(value: &CanonValue) -> String {
    let mut out = String::new();
    push_value(value, &mut out);
    out
}

pub(super) fn push_value(value: &CanonValue, out: &mut String) {
    match value {
        CanonValue::Number(x) => push_number(*x, out),
        CanonValue::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        CanonValue::Str(s) => push_string(s, out),
        CanonValue::Array(items) if items.is_empty() => out.push_str(EMPTY),
        CanonValue::Array(items) => push_array(items, out),
        CanonValue::Object(table) if table.is_empty() => out.push_str(EMPTY),
        CanonValue::Object(table) if is_sequence(table) => push_array(table.values(), out),
        CanonValue::Object(table) => push_object(table, out),
        CanonValue::Empty => out.push_str(EMPTY),
        CanonValue::Function { site, key } => {
            out.push_str(r#"{"$fn":"#);
            push_string(site, out);
            out.push_str(r#","key":"#);
            push_string(key, out);
            out.push('}');
        }
    }
}

fn push_number(x: f64, out: &mut String) {
    match x.classify() {
        FpCategory::Zero if x.is_sign_negative() => out.push_str(r#"{"$f":"-0"}"#),
        FpCategory::Zero => out.push('0'),
        FpCategory::Nan => out.push_str(r#"{"$f":"nan"}"#),
        FpCategory::Infinite if x < 0.0 => out.push_str(r#"{"$f":"-inf"}"#),
        FpCategory::Infinite => out.push_str(r#"{"$f":"inf"}"#),
        FpCategory::Normal | FpCategory::Subnormal => push_g17(x, out),
    }
}

fn push_array<'a>(items: impl IntoIterator<Item = &'a CanonValue>, out: &mut String) {
    out.push('[');
    for (at, item) in items.into_iter().enumerate() {
        if at > 0 {
            out.push(',');
        }
        push_value(item, out);
    }
    out.push(']');
}

fn push_object(table: &BTreeMap<CanonKey, CanonValue>, out: &mut String) {
    let mut entries: Vec<(String, &CanonValue)> = table
        .iter()
        .map(|(key, value)| {
            let mut encoded = String::new();
            key.encode_into(&mut encoded);
            (encoded, value)
        })
        .collect();
    entries.sort_unstable_by(|(a, _), (b, _)| a.cmp(b));
    out.push('{');
    for (at, (key, value)) in entries.iter().enumerate() {
        if at > 0 {
            out.push(',');
        }
        push_string(key, out);
        out.push(':');
        push_value(value, out);
    }
    out.push('}');
}

/// A JSON string with the escapes of RFC 8785 §3.2.2.2: `\"`, `\\`, the five short control
/// escapes, and lowercase `\u00xx` for the other controls. Every other character is written raw.
pub(super) fn push_string(text: &str, out: &mut String) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str(r#"\""#),
            '\\' => out.push_str(r"\\"),
            '\u{8}' => out.push_str(r"\b"),
            '\t' => out.push_str(r"\t"),
            '\n' => out.push_str(r"\n"),
            '\u{c}' => out.push_str(r"\f"),
            '\r' => out.push_str(r"\r"),
            '\0'..='\u{1f}' => out.push_str(&format!("\\u{:04x}", u32::from(c))),
            c => out.push(c),
        }
    }
    out.push('"');
}
