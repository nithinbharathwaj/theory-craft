//! Parity of `tc_build::parse` with PoB2's XML reader, case by case.
//!
//! Every expected result in `POB_CASES` was confirmed against PoB2's `ParseXML` (with `LoadDB`'s
//! root rule) @ 0ed218c5, by running both readers on the same bytes.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers, or
// `wasm_bindgen_test` functions, as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::fmt::Write as _;
use std::mem::size_of;

use tc_build::{BuildError, Element, Limits, Node};
use tc_core::RequestBudget;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// Parses `xml` with a default request budget, so only `limits` can stop it.
fn parse(xml: &[u8], limits: &Limits) -> Result<Element, BuildError> {
    tc_build::parse(xml, limits, &mut RequestBudget::default())
}

/// Shows a parse result compactly: `name[key="value" …](child, …)`, text as a quoted string,
/// an error as its `Debug` form.
fn show(result: &Result<Element, BuildError>) -> String {
    fn element(e: &Element, out: &mut String) {
        out.push_str(&e.name);
        out.push('[');
        for (i, (key, value)) in e.attributes.iter().enumerate() {
            let sep = if i == 0 { "" } else { " " };
            write!(out, "{sep}{key}={value:?}").unwrap();
        }
        out.push_str("](");
        for (i, child) in e.children.iter().enumerate() {
            if i > 0 {
                out.push_str(", ");
            }
            match child {
                Node::Element(child) => element(child, out),
                Node::Text(text) => write!(out, "{text:?}").unwrap(),
            }
        }
        out.push(')');
    }
    match result {
        Ok(root) => {
            let mut out = String::new();
            element(root, &mut out);
            out
        }
        Err(err) => format!("{err:?}"),
    }
}

/// Input and the result PoB2 gives for it (confirmed with PoB2 `ParseXML` @ 0ed218c5).
const POB_CASES: &[(&[u8], &str)] = &[
    // Lua %s trims \v and \f.
    (b"<a>\x0b x \x0c</a>", r#"a[]("x")"#),
    // Unicode spaces are not Lua %s.
    (b"<a>\xc2\xa0x\xc2\xa0</a>", r#"a[]("\u{a0}x\u{a0}")"#),
    // Blank CDATA is dropped.
    (b"<a><![CDATA[ \t\x0b ]]></a>", r#"a[]()"#),
    // Non-blank CDATA is kept verbatim, between trimmed text.
    (
        b"<a> t <![CDATA[ <b/> &amp; ]]> u </a>",
        r#"a[]("t", " <b/> &amp; ", "u")"#,
    ),
    // An unterminated comment is not removed.
    (b"<a k=\"<!--\"/>", r#"a[k="<!--"]()"#),
    // After an unterminated comment the rest is unread.
    (b"<a/><!-- <b/>", r#"a[]()"#),
    // An unterminated comment inside an element leaves it open.
    (b"<a><!-- x</a>", r#"Xml(Unclosed)"#),
    // Comments are removed everywhere, values included.
    (
        b"<a k=\"x<!-- y -->z\"><!-- <b/> -->t</a>",
        r#"a[k="xz"]("t")"#,
    ),
    // </a/> is an empty element.
    (b"<r></a/></r>", r#"r[](a[]())"#),
    // <a?> is a processing instruction.
    (b"<r><a?><?pi x?></r>", r#"r[]()"#),
    // Names are [A-Za-z0-9:]+, so <a_b/> is <a>.
    (b"<r><a_b/><x:y/></r>", r#"r[](a[](), x:y[]())"#),
    // Keys are alphanumeric: x:y="1" is y, d-e='2' is e.
    (b"<r x:y=\"1\" d-e='2'/>", r#"r[y="1" e="2"]()"#),
    // Unquoted and keyless values are skipped.
    (b"<r k=1 =\"2\" j=\"3\"/>", r#"r[j="3"]()"#),
    // The scan continues after an unclosed quote.
    (b"<a k=\"x j='y'/>", r#"a[j="y"]()"#),
    // A repeated key keeps its first place and last value.
    (b"<a k='1' j=\"2\" k='3'/>", r#"a[k="3" j="2"]()"#),
    // Invalid UTF-8 in an overwritten value is discarded.
    (b"<a k='1' k=\"2\xe9\" k='3'/>", r#"a[k="3"]()"#),
    // A stray byte before a key is skipped; the overwritten invalid value is discarded.
    (b"<a \x80k=\"1\xe9\" k=\"2\"/>", r#"a[k="2"]()"#),
    // Values keep tabs and line breaks.
    (b"<a k=\"a\tb\r\nc\"/>", r#"a[k="a\tb\r\nc"]()"#),
    // Five entities decode; others and char refs are removed.
    (
        b"<a>&lt;&gt;&amp;&apos;&quot;&foo;&#65;</a>",
        r#"a[]("<>&'\"")"#,
    ),
    // & to the next ; is a reference; a lone & is kept.
    (b"<a>x&y; z &w</a>", r#"a[]("x z &w")"#),
    // Entities in values.
    (b"<a k=\"&apos;&#x41;&amp;amp;&\"/>", r#"a[k="'&amp;&"]()"#),
    // CDATA is not decoded.
    (b"<a><![CDATA[&amp;]]></a>", r#"a[]("&amp;")"#),
    // Mismatched end tag.
    (b"<a></b>", r#"Xml(MismatchedClose)"#),
    // A later top-level element is discarded, but its end tags must still match.
    (b"<a/><b></c>", r#"Xml(MismatchedClose)"#),
    // End tag with nothing open.
    (b"<a/></a>", r#"Xml(CloseWithoutOpen)"#),
    // Unclosed element.
    (b"<a><b>", r#"Xml(Unclosed)"#),
    // Text before the root.
    (b"x<a/>", r#"Xml(MissingRoot)"#),
    // A DTD is not a tag, so there is no root.
    (
        b"<!DOCTYPE a [<!ENTITY e \"e\">]><a>&e;</a>",
        r#"Xml(MissingRoot)"#,
    ),
    // Declaration, later top-level nodes and trailing text are ignored.
    (b"<?xml version=\"1.0\"?>\n<a/>\n<b/>trailer <c", r#"a[]()"#),
    // An end tag's attributes are ignored.
    (b"<a>t</a junk>", r#"a[]("t")"#),
    // Invalid UTF-8 in a comment is discarded.
    (b"<a/><!-- x\xe9 -->", r#"a[]()"#),
    // Invalid UTF-8 after the root is discarded.
    (b"<a><b/></a>\x80trailer", r#"a[](b[]())"#),
    // Invalid UTF-8 in a later top-level element is discarded.
    (b"<a/><b k='\xe9'>\xe9</b>", r#"a[]()"#),
    // A real SaveDB build, made small.
    (
        include_bytes!("data/savedb_small.xml"),
        include_str!("data/savedb_small.expected"),
    ),
];

#[test]
fn parse_matches_pob() {
    for (input, expected) in POB_CASES {
        let found = show(&parse(input, &Limits::default()));
        assert_eq!(found, *expected, "{:?}", String::from_utf8_lossy(input));
    }
}

/// PoB2 keeps invalid UTF-8 in a value; the tree holds strings, so it is rejected. PoB2 always
/// writes UTF-8, so real builds never hit this.
#[test]
fn invalid_utf8_in_kept_data_is_a_known_divergence() {
    for input in [
        &b"<a k=\"\xe9\"/>"[..],
        b"<a>\xe9</a>",
        b"<a><![CDATA[\xe9]]></a>",
    ] {
        assert_eq!(show(&parse(input, &Limits::default())), "InvalidUtf8");
    }
}

// PoB2 has no limits; the cases below check ours at their exact boundaries.

#[test]
fn depth_cap_is_inclusive() {
    let nested = |depth: usize| format!("{}{}", "<a>".repeat(depth), "</a>".repeat(depth));
    assert!(parse(nested(64).as_bytes(), &Limits::default()).is_ok());
    let err = parse(nested(65).as_bytes(), &Limits::default()).unwrap_err();
    assert_eq!(show(&Err(err)), "TooDeep { max: 64 }");
}

#[test]
fn tree_cap_counts_text_and_child_slots() {
    let slots = 4 * size_of::<Node>();
    // `r` (1) + four child slots + ten bytes of text.
    let text_limits = Limits {
        max_tree_bytes: 1 + slots + 10,
        ..Limits::default()
    };
    assert!(parse(b"<r>0123456789</r>", &text_limits).is_ok());
    let err = parse(b"<r>0123456789X</r>", &text_limits).unwrap_err();
    assert!(matches!(err, BuildError::TreeTooLarge { .. }));
    // `r`, four slots and four `a`, then the fifth `a` and four more slots.
    let fifth_child = 1 + slots + 4 + 1 + slots;
    let children = b"<r><a/><a/><a/><a/><a/></r>";
    let fits = Limits {
        max_tree_bytes: fifth_child,
        ..Limits::default()
    };
    assert!(parse(children, &fits).is_ok());
    let over = Limits {
        max_tree_bytes: fifth_child - 1,
        ..Limits::default()
    };
    assert!(matches!(
        parse(children, &over),
        Err(BuildError::TreeTooLarge { .. })
    ));
}
