//! Local limit tests for hostile build codes and XML, on native and on WASM (Node).
//!
//! A counting global allocator measures the peak bytes held while each input is rejected. Every
//! test holds `SERIAL` for its whole body, so no other test allocates during a measurement.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers, or
// `wasm_bindgen_test` functions, as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::error::Error;
use std::io::Write as _;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::{Mutex, MutexGuard, PoisonError};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE;
use tc_build::{BuildError, Limits, Node, XmlFault, decode, encode, parse};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

struct Counting;

static CURRENT: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
static SERIAL: Mutex<()> = Mutex::new(());

#[global_allocator]
static ALLOCATOR: Counting = Counting;

fn grew(bytes: usize) {
    let now = CURRENT.fetch_add(bytes, SeqCst) + bytes;
    PEAK.fetch_max(now, SeqCst);
}

// SAFETY: every method forwards to `System` unchanged and only updates counters.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let ptr = unsafe { System.alloc(layout) };
        if !ptr.is_null() {
            grew(layout.size());
        }
        ptr
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) };
        CURRENT.fetch_sub(layout.size(), SeqCst);
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let new = unsafe { System.realloc(ptr, layout, new_size) };
        if !new.is_null() {
            if new_size >= layout.size() {
                grew(new_size - layout.size());
            } else {
                CURRENT.fetch_sub(layout.size() - new_size, SeqCst);
            }
        }
        new
    }
}

fn serial() -> MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Runs `f` and returns its result with the peak bytes allocated above the starting level.
fn peak<T>(f: impl FnOnce() -> T) -> (T, usize) {
    let base = CURRENT.load(SeqCst);
    PEAK.store(base, SeqCst);
    let out = f();
    (out, PEAK.load(SeqCst) - base)
}

const KIB: usize = 1024;
const MIB: usize = 1024 * KIB;

/// Compresses `len` zero bytes as zlib or gzip without materialising them, and encodes the
/// result as a code.
fn zero_bomb(len: usize, gzip: bool) -> String {
    let block = vec![0u8; 64 * KIB];
    let level = flate2::Compression::best();
    let compressed = if gzip {
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), level);
        for _ in 0..len / block.len() {
            encoder.write_all(&block).unwrap();
        }
        encoder.finish().unwrap()
    } else {
        let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), level);
        for _ in 0..len / block.len() {
            encoder.write_all(&block).unwrap();
        }
        encoder.finish().unwrap()
    };
    URL_SAFE.encode(compressed)
}

/// Asserts that no rendering of `err` (Display, Debug, any source) contains `needle`.
fn assert_no_input(err: &BuildError, needle: &str) {
    let mut source: Option<&dyn Error> = Some(err);
    while let Some(current) = source {
        let shown = format!("{current} {current:?}");
        assert!(!shown.contains(needle), "{shown}");
        source = current.source();
    }
}

#[test]
fn decompression_bomb_stops_at_the_output_cap() {
    let _serial = serial();
    for gzip in [false, true] {
        let code = zero_bomb(64 * MIB, gzip);
        let (result, bytes) = peak(|| decode(&code, &Limits::default()));
        assert!(matches!(result, Err(BuildError::XmlTooLarge { max }) if max == 16 * MIB));
        assert!(bytes <= 16 * MIB + 256 * KIB, "gzip {gzip}: peak {bytes}");
    }
}

#[test]
fn output_cap_is_inclusive() {
    let _serial = serial();
    let limits = Limits {
        max_xml_bytes: 64 * KIB,
        ..Limits::default()
    };
    for gzip in [false, true] {
        assert_eq!(
            decode(&zero_bomb(64 * KIB, gzip), &limits).unwrap().len(),
            64 * KIB
        );
        let err = decode(&zero_bomb(128 * KIB, gzip), &limits).unwrap_err();
        assert!(matches!(err, BuildError::XmlTooLarge { .. }), "gzip {gzip}");
    }
    let limits = Limits {
        max_xml_bytes: 1000,
        ..Limits::default()
    };
    assert_eq!(decode(&encode(&[7; 1000]), &limits).unwrap().len(), 1000);
    let err = decode(&encode(&[7; 1001]), &limits).unwrap_err();
    assert!(matches!(err, BuildError::XmlTooLarge { max: 1000 }));
}

#[test]
fn oversized_code_is_rejected_before_decoding() {
    let _serial = serial();
    let code = "A".repeat(2 * MIB + 1);
    let (result, bytes) = peak(|| decode(&code, &Limits::default()));
    assert!(matches!(result, Err(BuildError::CodeTooLarge { len, .. }) if len == 2 * MIB + 1));
    assert_eq!(bytes, 0);
}

#[test]
fn malformed_codes_are_typed_errors() {
    let _serial = serial();
    let limits = Limits::default();
    // Base64 decoding drops what it cannot use, as PoB2 does; the stream then fails.
    for bad in ["", "abc$def", "A", "AAAA=A", "$$$", "\u{2014}"] {
        let err = decode(bad, &limits).unwrap_err();
        assert!(
            matches!(err, BuildError::Truncated | BuildError::Corrupt),
            "{bad}"
        );
    }
    let xml = b"<Build/>".repeat(50);
    let mut gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    gzip.write_all(&xml).unwrap();
    for compressed in [
        URL_SAFE.decode(encode(&xml)).unwrap(),
        gzip.finish().unwrap(),
    ] {
        for cut in 0..compressed.len() {
            let err = decode(&URL_SAFE.encode(&compressed[..cut]), &limits).unwrap_err();
            assert!(matches!(err, BuildError::Truncated), "{cut}");
        }
        let mut flipped = compressed;
        let last = flipped.len() - 1;
        flipped[last] ^= 1;
        let err = decode(&URL_SAFE.encode(&flipped), &limits).unwrap_err();
        assert!(matches!(err, BuildError::Corrupt));
    }
    let not_zlib = URL_SAFE.encode(b"<PathOfBuilding2/>");
    assert!(matches!(
        decode(&not_zlib, &limits),
        Err(BuildError::Corrupt)
    ));
}

#[test]
fn code_errors_carry_no_input_text() {
    let _serial = serial();
    for code in ["secret$", "c2VjcmV0c2VjcmV0"] {
        assert_no_input(&decode(code, &Limits::default()).unwrap_err(), "secret");
    }
}

fn parse_ok(xml: &str) -> tc_build::Element {
    parse(xml.as_bytes(), &Limits::default()).unwrap()
}

fn parse_err(xml: &str) -> BuildError {
    parse(xml.as_bytes(), &Limits::default()).unwrap_err()
}

fn text(content: &str) -> Node {
    Node::Text(content.to_owned())
}

#[test]
fn deep_nesting_bomb_is_rejected_at_the_depth_cap() {
    let _serial = serial();
    let xml = "<a>".repeat(100_000);
    let (result, bytes) = peak(|| parse(xml.as_bytes(), &Limits::default()));
    assert!(matches!(result, Err(BuildError::TooDeep { max: 64 })));
    assert!(bytes <= 32 * KIB, "peak {bytes}");
    let at_cap = format!("{}{}", "<a>".repeat(64), "</a>".repeat(64));
    assert!(parse(at_cap.as_bytes(), &Limits::default()).is_ok());
}

#[test]
fn element_bomb_memory_is_bounded_by_the_element_cap() {
    let _serial = serial();
    let xml = format!("<r>{}</r>", "<a/>".repeat(1_000_000));
    let (result, bytes) = peak(|| parse(xml.as_bytes(), &Limits::default()));
    assert!(matches!(
        result,
        Err(BuildError::TooManyElements { max: 200_000 })
    ));
    assert!(bytes <= 200_000 * 128, "peak {bytes}");
    let limits = Limits {
        max_elements: 1000,
        ..Limits::default()
    };
    let (result, bytes) = peak(|| parse(xml.as_bytes(), &limits));
    assert!(matches!(
        result,
        Err(BuildError::TooManyElements { max: 1000 })
    ));
    assert!(bytes <= 1000 * 128, "peak {bytes}");
}

#[test]
fn attribute_dense_tree_stops_at_the_tree_cap() {
    let _serial = serial();
    let keys: Vec<String> = (0..64).map(|i| format!("k{i:02}")).collect();
    let element = format!(
        "<e{}/>",
        keys.iter().map(|k| format!(" {k}=''")).collect::<String>()
    );
    let xml = format!("<r>{}</r>", element.repeat(37_000));
    assert!(xml.len() < 16 * MIB);
    let limits = Limits::default();
    let (result, bytes) = peak(|| parse(xml.as_bytes(), &limits));
    assert!(matches!(result, Err(BuildError::TreeTooLarge { max }) if max == 32 * MIB));
    let bound = limits.max_tree_bytes + limits.max_xml_bytes + MIB;
    assert!(bytes <= bound, "peak {bytes}");
    let with_comment = format!("<!-- c -->{xml}");
    let (result, bytes) = peak(|| parse(with_comment.as_bytes(), &limits));
    assert!(matches!(result, Err(BuildError::TreeTooLarge { .. })));
    assert!(bytes <= bound, "peak {bytes}");
}

#[test]
fn discarded_top_level_elements_allocate_nothing() {
    let _serial = serial();
    let big = "b".repeat(2 * MIB);
    let limits = Limits {
        max_tree_bytes: KIB,
        ..Limits::default()
    };
    for xml in [
        format!("<a/><{big}/>"),
        format!("<a/><{big}><{big} k='{big}'>{big}</{big}></{big}>"),
    ] {
        let (result, bytes) = peak(|| parse(xml.as_bytes(), &limits));
        assert_eq!(result.unwrap().name, "a");
        assert!(bytes <= 16 * KIB, "peak {bytes}");
    }
}

#[test]
fn entity_bombs_and_dtds_are_never_expanded() {
    let _serial = serial();
    let mut laughs = String::from("<?xml version=\"1.0\"?><!DOCTYPE lolz [<!ENTITY lol0 \"lol\">");
    for i in 1..10 {
        let refs = format!("&lol{};", i - 1).repeat(10);
        laughs.push_str(&format!("<!ENTITY lol{i} \"{refs}\">"));
    }
    laughs.push_str("]><lolz>&lol9;</lolz>");
    // A DTD is not a tag, so the document stops there: no root element.
    let (result, bytes) = peak(|| parse(laughs.as_bytes(), &Limits::default()));
    assert!(matches!(
        result,
        Err(BuildError::Xml(XmlFault::MissingRoot))
    ));
    assert!(bytes <= KIB, "peak {bytes}");
    let external = r#"<!DOCTYPE x [<!ENTITY e SYSTEM "file:///etc/passwd">]><x>&e;</x>"#;
    assert!(matches!(
        parse_err(external),
        BuildError::Xml(XmlFault::MissingRoot)
    ));
    // Undeclared references are removed, as PoB2 removes them.
    assert_eq!(
        parse_ok("<x a='&e;'>&lol9;</x>").attributes,
        [("a".into(), String::new())]
    );
    assert_eq!(parse_ok("<x>&lol9;</x>").children, [text("")]);
    // After the root, a DTD is ignored with everything else.
    assert_eq!(parse_ok("<x/><!DOCTYPE y [<!ENTITY e \"e\">]>").name, "x");
}

#[test]
fn oversized_fields_are_rejected_before_they_are_copied() {
    let _serial = serial();
    let max = 64 * KIB;
    let value = "v".repeat(max + 1);
    let xml = format!("<a b=\"{value}\"/>");
    let (result, bytes) = peak(|| parse(xml.as_bytes(), &Limits::default()));
    assert!(matches!(result, Err(BuildError::FieldTooLarge { .. })));
    assert!(bytes <= KIB, "peak {bytes}");
    let key = format!("<a {value}=''/>");
    assert!(matches!(parse_err(&key), BuildError::FieldTooLarge { .. }));
    let name = format!("<{value}/>");
    assert!(matches!(parse_err(&name), BuildError::FieldTooLarge { .. }));
    assert_eq!(
        parse_ok(&format!("<a b=\"{}\"/>", &value[1..]))
            .attributes
            .len(),
        1
    );

    let long = format!("<a>{}</a>", "t".repeat(MIB + 1));
    let (result, bytes) = peak(|| parse(long.as_bytes(), &Limits::default()));
    assert!(matches!(result, Err(BuildError::TextTooLarge { .. })));
    assert!(bytes <= KIB, "peak {bytes}");
    let cdata = format!("<a><![CDATA[{}]]></a>", "t".repeat(MIB + 1));
    assert!(matches!(parse_err(&cdata), BuildError::TextTooLarge { .. }));

    let attributes: String = (0..65).map(|i| format!(" a{i}=\"\"")).collect();
    let many = format!("<a{attributes}/>");
    assert!(matches!(
        parse_err(&many),
        BuildError::TooManyAttributes { max: 64 }
    ));
    // A repeated attribute counts once and keeps its last value.
    let repeated = format!("<a{}/>", " b='1'".repeat(100) + " b='2'");
    assert_eq!(parse_ok(&repeated).attributes, [("b".into(), "2".into())]);
}

#[test]
fn malformed_xml_is_a_typed_error() {
    let _serial = serial();
    // Invalid UTF-8 is rejected only where the tree would keep it.
    for kept in [
        &b"<a>\xff</a>"[..],
        b"<a k=\"\xe9\"/>",
        b"<a><![CDATA[\xe9]]></a>",
    ] {
        let err = parse(kept, &Limits::default()).unwrap_err();
        assert!(matches!(err, BuildError::InvalidUtf8));
    }
    for discarded in [
        &b"<a/><!-- x\xe9 -->"[..],
        b"<a><b/></a>\x80trailer",
        b"<a/><b k='\xe9'/>",
    ] {
        assert!(parse(discarded, &Limits::default()).is_ok());
    }
    for (xml, fault) in [
        ("", XmlFault::MissingRoot),
        ("   ", XmlFault::MissingRoot),
        ("x<a/>", XmlFault::MissingRoot),
        ("<?xml?>\u{feff}<a/>", XmlFault::MissingRoot),
        ("<a><b>", XmlFault::Unclosed),
        ("<a><b><", XmlFault::Unclosed),
        ("</a>", XmlFault::CloseWithoutOpen),
        ("<a/></a>", XmlFault::CloseWithoutOpen),
        ("<a></b>", XmlFault::MismatchedClose),
    ] {
        match parse_err(xml) {
            BuildError::Xml(found) => assert_eq!(found, fault, "{xml:?}"),
            other => panic!("{xml:?}: {other:?}"),
        }
    }
}

#[test]
fn reads_what_pob_reads() {
    let _serial = serial();
    let xml = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!-- c --><PathOfBuilding2>\n\t\
        <Build level=\"9&#x30;\" note=\"a&lt;b\r\nc\td\" x=\"y<!-- gone -->z\"/>\n\t\
        <Notes>\n x &amp; y; &\n<![CDATA[ <raw> &amp; ]]> after </Notes>\n\
        <Odd b=1 c='2' d-e=\"3\" \u{1}=\"4\"></Odd ignored>\n</PathOfBuilding2>\ntrailing <junk";
    let root = parse_ok(xml);
    assert_eq!(root.name, "PathOfBuilding2");
    let [
        Node::Element(build),
        Node::Element(notes),
        Node::Element(odd),
    ] = root.children.as_slice()
    else {
        panic!("{root:?}");
    };
    assert_eq!(
        build.attributes,
        [
            ("level".into(), "9".into()),
            ("note".into(), "a<b\r\nc\td".into()),
            ("x".into(), "yz".into()),
        ]
    );
    assert_eq!(
        notes.children,
        [text("x & y; &"), text(" <raw> &amp; "), text("after")]
    );
    assert_eq!(
        odd.attributes,
        [("c".into(), "2".into()), ("e".into(), "3".into())]
    );
    // Later top-level elements are read and discarded; control characters are kept.
    assert_eq!(parse_ok("<a>\u{1}</a><b/>").children, [text("\u{1}")]);
}

#[test]
fn xml_errors_carry_no_input_text() {
    let _serial = serial();
    for xml in [
        "<secret></nope>",
        "</secret>",
        "<secret>",
        "secret<a/>",
        "<a>\u{0}secret\u{ff}",
    ] {
        assert_no_input(&parse_err(xml), "secret");
    }
}

#[test]
fn xml_size_cap_is_inclusive() {
    let _serial = serial();
    let limits = Limits {
        max_xml_bytes: 1000,
        ..Limits::default()
    };
    let xml = format!("<a>{}</a>", "x".repeat(993));
    assert!(parse(xml.as_bytes(), &limits).is_ok());
    let err = parse(&[b' '; 1001], &limits).unwrap_err();
    assert!(matches!(err, BuildError::XmlTooLarge { max: 1000 }));
}
