//! Local limit and request budget tests for hostile build codes and XML, on native and on WASM
//! (Node).
//!
//! A counting global allocator measures the peak bytes held while each input is rejected. It
//! counts only the thread inside `peak`, so tests running in parallel do not disturb each other.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers, or
// `wasm_bindgen_test` functions, as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::error::Error;
use std::io::Write as _;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE;
use tc_build::{Build, BuildError, Element, Limits, Node, XmlFault, encode};
use tc_core::RequestBudget;
use tc_core::budget::{BudgetExceeded, BudgetLimits, Counter};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// Decodes `code` with a default request budget, so only `limits` can stop it.
fn decode(code: &str, limits: &Limits) -> Result<Vec<u8>, BuildError> {
    tc_build::decode(code, limits, &mut RequestBudget::default())
}

/// Parses `xml` with a default request budget, so only `limits` can stop it.
fn parse(xml: &[u8], limits: &Limits) -> Result<Element, BuildError> {
    tc_build::parse(xml, limits, &mut RequestBudget::default())
}

struct Counting;

#[derive(Clone, Copy, Default)]
struct Meter {
    current: isize,
    peak: isize,
}

thread_local! {
    static METER: Cell<Option<Meter>> = const { Cell::new(None) };
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

fn record(delta: isize) {
    let _ = METER.try_with(|meter| {
        if let Some(Meter { current, peak }) = meter.get() {
            let current = current.saturating_add(delta);
            meter.set(Some(Meter {
                current,
                peak: peak.max(current),
            }));
        }
    });
}

fn signed(bytes: usize) -> isize {
    isize::try_from(bytes).unwrap_or(isize::MAX)
}

// SAFETY: every method forwards to `System` unchanged and only updates a `const`-initialised,
// drop-free thread local through `try_with`, which neither allocates nor panics.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let ptr = unsafe { System.alloc(layout) };
        if !ptr.is_null() {
            record(signed(layout.size()));
        }
        ptr
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) };
        record(-signed(layout.size()));
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let new = unsafe { System.realloc(ptr, layout, new_size) };
        if !new.is_null() {
            record(signed(new_size) - signed(layout.size()));
        }
        new
    }
}

/// Runs `f` and returns its result with the peak bytes allocated above the starting level.
fn peak<T>(f: impl FnOnce() -> T) -> (T, usize) {
    METER.set(Some(Meter::default()));
    let out = f();
    let meter = METER.take().unwrap();
    (out, usize::try_from(meter.peak).unwrap())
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
    for gzip in [false, true] {
        let code = zero_bomb(64 * MIB, gzip);
        let (result, bytes) = peak(|| decode(&code, &Limits::default()));
        assert!(matches!(result, Err(BuildError::XmlTooLarge { max }) if max == 16 * MIB));
        assert!(bytes <= 16 * MIB + 256 * KIB, "gzip {gzip}: peak {bytes}");
    }
}

#[test]
fn output_cap_is_inclusive() {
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
    let code = "A".repeat(2 * MIB + 1);
    let (result, bytes) = peak(|| decode(&code, &Limits::default()));
    assert!(matches!(result, Err(BuildError::CodeTooLarge { len, .. }) if len == 2 * MIB + 1));
    assert_eq!(bytes, 0);
}

#[test]
fn malformed_codes_are_typed_errors() {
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
    let xml = "<a>".repeat(100_000);
    let (result, bytes) = peak(|| parse(xml.as_bytes(), &Limits::default()));
    assert!(matches!(result, Err(BuildError::TooDeep { max: 64 })));
    assert!(bytes <= 32 * KIB, "peak {bytes}");
    let at_cap = format!("{}{}", "<a>".repeat(64), "</a>".repeat(64));
    assert!(parse(at_cap.as_bytes(), &Limits::default()).is_ok());
}

#[test]
fn element_bomb_memory_is_bounded_by_the_element_cap() {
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
    let limits = Limits {
        max_xml_bytes: 1000,
        ..Limits::default()
    };
    let xml = format!("<a>{}</a>", "x".repeat(993));
    assert!(parse(xml.as_bytes(), &limits).is_ok());
    let err = parse(&[b' '; 1001], &limits).unwrap_err();
    assert!(matches!(err, BuildError::XmlTooLarge { max: 1000 }));
}

fn budget(counter: Counter, limit: u64) -> RequestBudget {
    RequestBudget::new(BudgetLimits::default().with(counter, limit))
}

fn exceeded(err: BuildError) -> BudgetExceeded {
    match err {
        BuildError::BudgetExceeded(exceeded) => exceeded,
        other => panic!("{other:?}"),
    }
}

/// A build with `n` of each part the model copies from its input: allocated nodes, attribute
/// overrides, weapon-set nodes and config inputs; and `lines` lines in a custom modifier block.
fn big_build(n: usize, lines: usize) -> String {
    let ids: Vec<String> = (1..=n).map(|id| id.to_string()).collect();
    let ids = ids.join(",");
    let inputs: String = (0..n)
        .map(|i| format!(r#"<Input name="i{i}" string="value {i}"/>"#))
        .collect();
    let lines = "+1 to Strength\n".repeat(lines);
    format!(
        concat!(
            r#"<PathOfBuilding2><Build level="50"/><Tree activeSpec="1">"#,
            r#"<Spec treeVersion="0_5" classInternalId="1" ascendancyInternalId="" nodes="{ids}">"#,
            r#"<Overrides><AttributeOverride strNodes="{ids}" dexNodes="" intNodes=""/></Overrides>"#,
            r#"<WeaponSet1 nodes="{ids}"/></Spec></Tree>"#,
            r#"<Config activeConfigSet="1"><ConfigSet id="1">{inputs}"#,
            r#"<CustomModifierBlock enabled="true" title="A">{lines}</CustomModifierBlock>"#,
            r#"</ConfigSet></Config></PathOfBuilding2>"#,
        ),
        ids = ids,
        inputs = inputs,
        lines = lines,
    )
}

/// Decodes `code` and reads the build from it within `budget`, as a request imports a code.
fn import(code: &str, budget: &mut RequestBudget) -> Result<Build, BuildError> {
    let limits = Limits::default();
    let xml = tc_build::decode(code, &limits, budget)?;
    Build::from_xml(&xml, &limits, budget)
}

#[test]
fn decode_charges_each_inflated_byte_and_stops_one_past_the_limit() {
    let code = encode(&[b'x'; 1000]);
    let budget = &mut budget(Counter::InflateBytes, 1000);
    assert_eq!(
        tc_build::decode(&code, &Limits::default(), budget)
            .unwrap()
            .len(),
        1000
    );
    assert_eq!(budget.used(Counter::InflateBytes), 1000);
    let budget = &mut self::budget(Counter::InflateBytes, 999);
    let err = tc_build::decode(&code, &Limits::default(), budget).unwrap_err();
    let want = BudgetExceeded {
        stage: "import.code",
        counter: Counter::InflateBytes,
    };
    assert_eq!(exceeded(err), want);
    assert_eq!(budget.stage(), "request");
}

#[test]
fn parse_charges_an_xml_node_per_tag_and_cdata_section() {
    let xml = b"<a><b/>t<![CDATA[x]]><?pi?></a>";
    let budget = &mut budget(Counter::XmlNodes, 5);
    assert!(tc_build::parse(xml, &Limits::default(), budget).is_ok());
    assert_eq!(budget.used(Counter::XmlNodes), 5);
    let budget = &mut self::budget(Counter::XmlNodes, 4);
    let err = tc_build::parse(xml, &Limits::default(), budget).unwrap_err();
    let want = BudgetExceeded {
        stage: "import.xml",
        counter: Counter::XmlNodes,
    };
    assert_eq!(exceeded(err), want);
}

/// One import step run within a budget, its result dropped.
type Step<'a> = &'a dyn Fn(&mut RequestBudget) -> Result<(), BuildError>;

#[test]
fn import_memory_is_charged_in_each_stage_that_allocates() {
    let xml = big_build(10, 10);
    let code = encode(xml.as_bytes());
    let limits = Limits::default();
    let decode: Step<'_> = &|budget| tc_build::decode(&code, &limits, budget).map(drop);
    let parse: Step<'_> = &|budget| tc_build::parse(xml.as_bytes(), &limits, budget).map(drop);
    let read: Step<'_> = &|budget| Build::from_xml(xml.as_bytes(), &limits, budget).map(drop);
    let used = |step: Step<'_>| {
        let budget = &mut RequestBudget::default();
        step(budget).unwrap();
        budget.used(Counter::Memory)
    };
    let (decoded, parsed, total) = (used(decode), used(parse), used(read));
    assert!(
        decoded > 0 && parsed > 0 && total > parsed,
        "{decoded} {parsed} {total}"
    );
    let rows = [
        (decode, decoded - 1, "import.code"),
        (parse, parsed - 1, "import.xml"),
        (read, parsed, "import.model"),
    ];
    for (step, limit, stage) in rows {
        let budget = &mut budget(Counter::Memory, limit);
        let want = BudgetExceeded {
            stage,
            counter: Counter::Memory,
        };
        assert_eq!(exceeded(step(budget).unwrap_err()), want);
        assert!(budget.used(Counter::Memory) <= limit);
    }
}

#[test]
fn many_valid_elements_exhaust_xml_nodes_before_the_next_is_read() {
    let xml = big_build(10_000, 10_000);
    assert!(
        tc_build::parse(
            xml.as_bytes(),
            &Limits::default(),
            &mut RequestBudget::default()
        )
        .is_ok()
    );
    let budget = &mut budget(Counter::XmlNodes, 1000);
    let (result, bytes) = peak(|| tc_build::parse(xml.as_bytes(), &Limits::default(), budget));
    assert_eq!(exceeded(result.unwrap_err()).counter, Counter::XmlNodes);
    assert_eq!(budget.used(Counter::XmlNodes), 1000);
    let reserved = usize::try_from(budget.used(Counter::Memory)).unwrap();
    assert!(
        bytes <= reserved + IMPORT_OVERHEAD,
        "peak {bytes}, reserved {reserved}"
    );
}

/// What import may allocate beyond its reservations, whatever the input: the inflater's state
/// and the parser's fixed buffers.
const IMPORT_OVERHEAD: usize = 64 * KIB;

/// Asserts that `read` within a default budget peaks below what it reserved plus
/// [`IMPORT_OVERHEAD`], and that half or all but one byte of that reservation stops it with peak
/// memory below the limit plus the overhead.
fn assert_peak_within_reservations(
    input: &str,
    read: impl Fn(&mut RequestBudget) -> Result<Build, BuildError>,
) {
    let budget = &mut RequestBudget::default();
    let (build, bytes) = peak(|| read(budget));
    assert!(build.is_ok(), "{input}");
    let reserved = usize::try_from(budget.used(Counter::Memory)).unwrap();
    assert!(
        bytes <= reserved + IMPORT_OVERHEAD,
        "{input}: peak {bytes}, reserved {reserved}"
    );
    for limit in [reserved / 2, reserved - 1] {
        let budget = &mut self::budget(Counter::Memory, u64::try_from(limit).unwrap());
        let (result, bytes) = peak(|| read(budget));
        assert_eq!(exceeded(result.unwrap_err()).counter, Counter::Memory);
        assert!(
            bytes <= limit + IMPORT_OVERHEAD,
            "{input}: peak {bytes}, limit {limit}"
        );
    }
}

#[test]
fn import_peak_stays_within_the_reserved_memory_plus_a_fixed_overhead() {
    let inputs = [
        ("many parts", big_build(8000, 8000)),
        ("few parts", big_build(1000, 1000)),
        ("long custom mods", big_build(10, 60_000)),
    ];
    for (input, xml) in &inputs {
        assert_peak_within_reservations(input, |budget| {
            Build::from_xml(xml.as_bytes(), &Limits::default(), budget)
        });
        let code = encode(xml.as_bytes());
        assert_peak_within_reservations(input, |budget| import(&code, budget));
    }
}

/// A build whose config section holds `n` empty config sets, each with its own id.
fn many_config_sets(n: usize) -> String {
    let sets: String = (1..=n)
        .map(|id| format!(r#"<ConfigSet id="{id}"/>"#))
        .collect();
    format!(
        concat!(
            r#"<PathOfBuilding2><Build level="50"/><Tree activeSpec="1">"#,
            r#"<Spec treeVersion="0_5" classInternalId="1" ascendancyInternalId="" nodes=""/>"#,
            r#"</Tree><Config activeConfigSet="{n}">{sets}</Config></PathOfBuilding2>"#,
        ),
        n = n,
        sets = sets,
    )
}

#[test]
fn many_config_sets_are_read_in_linear_charged_work_and_reserved_memory() {
    let n = 100_000;
    let xml = many_config_sets(n);
    let budget = &mut RequestBudget::default();
    let (build, bytes) = peak(|| Build::from_xml(xml.as_bytes(), &Limits::default(), budget));
    assert_eq!(build.unwrap().config.custom_mods.len(), 1);
    let iterations = usize::try_from(budget.used(Counter::Iterations)).unwrap();
    assert!((n..=2 * n).contains(&iterations), "{iterations}");
    let reserved = usize::try_from(budget.used(Counter::Memory)).unwrap();
    assert!(
        bytes <= reserved + IMPORT_OVERHEAD,
        "peak {bytes}, reserved {reserved}"
    );
    let budget = &mut self::budget(Counter::Iterations, u64::try_from(n / 2).unwrap());
    let err = Build::from_xml(xml.as_bytes(), &Limits::default(), budget).unwrap_err();
    let want = BudgetExceeded {
        stage: "import.model",
        counter: Counter::Iterations,
    };
    assert_eq!(exceeded(err), want);
}
