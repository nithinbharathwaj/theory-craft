//! Property tests: round-trips, and no panic on arbitrary input (native only).

#![cfg(not(target_arch = "wasm32"))]

use proptest::collection::vec;
use proptest::prelude::*;
use proptest::test_runner::{Config, RngSeed};
use tc_build::{BuildError, Element, Limits, Node, encode};
use tc_core::RequestBudget;

/// Decodes `code` with a default request budget, so only `limits` can stop it.
fn decode(code: &str, limits: &Limits) -> Result<Vec<u8>, BuildError> {
    tc_build::decode(code, limits, &mut RequestBudget::default())
}

/// Parses `xml` with a default request budget, so only `limits` can stop it.
fn parse(xml: &[u8], limits: &Limits) -> Result<Element, BuildError> {
    tc_build::parse(xml, limits, &mut RequestBudget::default())
}

fn config() -> Config {
    Config {
        cases: 1000,
        rng_seed: RngSeed::Fixed(0x7c_b111d),
        failure_persistence: None,
        ..Config::default()
    }
}

proptest! {
    #![proptest_config(config())]

    #[test]
    fn code_round_trips(xml in vec(any::<u8>(), 0..2048)) {
        let code = encode(&xml);
        let back = decode(&code, &Limits::default()).unwrap();
        prop_assert_eq!(&back, &xml);
        prop_assert_eq!(encode(&back), code);
    }

    #[test]
    fn decode_never_panics(code in "[A-Za-z0-9+/_=\\- \n$]{0,512}") {
        let _ = decode(&code, &Limits::default());
    }

    #[test]
    fn corrupted_codes_never_panic(xml in vec(any::<u8>(), 0..512), at in any::<usize>(), byte in any::<u8>()) {
        let mut code = encode(&xml).into_bytes();
        let len = code.len();
        code[at % len] = byte;
        let _ = decode(&String::from_utf8_lossy(&code), &Limits::default());
    }
}

/// Lua's `%s`, which PoB2 trims from text.
fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\x0b' | '\x0c' | '\r')
}

/// Elements as PoB2 reads them back: unique alphanumeric attribute names, values with any
/// characters (line breaks and tabs included), and trimmed, non-blank text between elements.
fn element() -> impl Strategy<Value = Element> {
    let attributes = vec(("[A-Za-z0-9]{1,6}", "(?s).{0,12}"), 0..4);
    let leaf = ("[A-Za-z0-9:]{1,8}", attributes).prop_map(|(name, pairs)| {
        let mut attributes: Vec<(String, String)> = Vec::new();
        for (key, value) in pairs {
            if attributes.iter().all(|(k, _)| *k != key) {
                attributes.push((key, value));
            }
        }
        Element {
            name,
            attributes,
            children: Vec::new(),
        }
    });
    leaf.prop_recursive(4, 32, 4, |inner| {
        (inner.clone(), vec((inner, "(?s).{0,8}"), 0..4)).prop_map(|(mut parent, children)| {
            for (child, text) in children {
                let text = text.trim_matches(is_space);
                if !text.is_empty() {
                    parent.children.push(Node::Text(text.to_owned()));
                }
                parent.children.push(Node::Element(child));
            }
            parent
        })
    })
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn write(element: &Element, out: &mut String) {
    out.push('<');
    out.push_str(&element.name);
    for (key, value) in &element.attributes {
        out.push_str(&format!(" {key}=\"{}\"", escape(value)));
    }
    out.push('>');
    for child in &element.children {
        match child {
            Node::Element(child) => write(child, out),
            Node::Text(text) => out.push_str(&escape(text)),
        }
    }
    out.push_str(&format!("</{}>", element.name));
}

proptest! {
    #![proptest_config(config())]

    #[test]
    fn xml_tree_round_trips(tree in element()) {
        let mut xml = String::new();
        write(&tree, &mut xml);
        let code = encode(xml.as_bytes());
        let bytes = decode(&code, &Limits::default()).unwrap();
        prop_assert_eq!(parse(&bytes, &Limits::default()).unwrap(), tree);
    }

    #[test]
    fn parse_never_panics_on_bytes(bytes in vec(any::<u8>(), 0..512)) {
        let _ = parse(&bytes, &Limits::default());
    }

    #[test]
    fn parse_never_panics_on_markup(xml in "[<>/ab =\"'&;#x0-9!\\[\\]?\\-DOCTYPE\t\n]{0,256}") {
        let _ = parse(xml.as_bytes(), &Limits::default());
    }
}

proptest! {
    #![proptest_config(config())]

    #[test]
    fn planner_read_never_panics_on_bytes(bytes in vec(any::<u8>(), 0..512)) {
        let _ = tc_build::planner::read(&bytes, &Limits::default(), &mut RequestBudget::default());
    }

    #[test]
    fn planner_read_never_panics_on_json(
        json in "\\{[\\[\\]{}:,\" 0-9a-z_.\\-eE/*\\\\u]{0,256}\\}"
    ) {
        let _ = tc_build::planner::read(
            json.as_bytes(),
            &Limits::default(),
            &mut RequestBudget::default(),
        );
    }
}
