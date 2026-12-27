//! Build XML, read with PoB2's XML grammar into a bounded element tree.
//!
//! The reader accepts and keeps exactly what PoB2's reader does:
//! - comments are removed first, wherever they appear;
//! - text between tags is trimmed, entity-decoded, and dropped when blank; CDATA is kept verbatim;
//! - attribute values keep tabs and line breaks; a repeated attribute keeps its last value;
//! - only `&lt;`, `&gt;`, `&amp;`, `&apos;` and `&quot;` are decoded; any other `&…;`, character
//!   references included, is removed;
//! - markup it cannot read as a tag ends the document; DTDs are therefore never interpreted;
//! - the document's first top-level node must be an element, which is the root; later top-level
//!   nodes are read and discarded.
//!
//! The input is read as bytes, as PoB2 reads it, so invalid UTF-8 in parts PoB2 discards
//! (comments, anything outside the root, unread trailing input) is accepted. Invalid UTF-8 in an
//! attribute value or text node is rejected: a known divergence, harmless because PoB2 always
//! writes UTF-8.
//!
//! Memory: every name, attribute, text node and child slot is charged to
//! [`Limits::max_tree_bytes`] before it is allocated. Parsing therefore holds at most that much
//! tree, plus a comment-free copy of the input (at most [`Limits::max_xml_bytes`]) when the input
//! has comments, plus a fixed amount.
//!
//! The request budget is charged too, as stage `import.xml`: one [`Counter::XmlNodes`] before
//! each tag or CDATA section is read, and memory before the comment-free copy, each tree
//! allocation and each growth of a child or attribute list (its whole new buffer).

use std::borrow::Cow;
use std::mem::size_of;
use std::ops::Range;

use tc_core::RequestBudget;
use tc_core::budget::{BudgetExceeded, Counter, reserve_vec};

use crate::{BuildError, Limits, XmlFault};

/// The stage [`parse`] names when it exhausts the request budget.
const STAGE: &str = "import.xml";

/// An XML element: its name, attributes in document order, and children.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Element {
    /// The element name.
    pub name: String,
    /// `(name, value)` pairs in order of first appearance, with entities decoded.
    pub attributes: Vec<(String, String)>,
    /// Child elements and text, in document order.
    pub children: Vec<Node>,
}

/// A child of an [`Element`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Node {
    /// A child element.
    Element(Element),
    /// A text run between two tags (trimmed and entity-decoded) or a CDATA section (verbatim).
    Text(String),
}

/// Parses build XML into its root element, enforcing `limits` and charging `budget` as stage
/// `import.xml`.
///
/// # Errors
///
/// A [`BuildError`] for oversized or malformed input, or an exhausted budget; see its variants.
///
/// ```
/// use tc_core::RequestBudget;
///
/// let xml = b"<Build level=\"90\">\n x &amp; y \n</Build>";
/// let root = tc_build::parse(xml, &Default::default(), &mut RequestBudget::default())?;
/// assert_eq!(root.attributes, [("level".to_owned(), "90".to_owned())]);
/// assert_eq!(root.children, [tc_build::Node::Text("x & y".to_owned())]);
/// # Ok::<(), tc_build::BuildError>(())
/// ```
// Behaviour reference: runtime/lua/xml.lua ParseXML @ 0ed218c5
// Behaviour reference: src/Modules/Build.lua LoadDB § root element @ 0ed218c5
pub fn parse(
    xml: &[u8],
    limits: &Limits,
    budget: &mut RequestBudget,
) -> Result<Element, BuildError> {
    if xml.len() > limits.max_xml_bytes {
        return Err(BuildError::XmlTooLarge {
            max: limits.max_xml_bytes,
        });
    }
    let outer = budget.enter_stage(STAGE);
    let parsed = read_tree(xml, limits, budget);
    budget.enter_stage(outer);
    parsed
}

fn read_tree(
    xml: &[u8],
    limits: &Limits,
    budget: &mut RequestBudget,
) -> Result<Element, BuildError> {
    let text = strip_comments(xml, budget)?;
    let mut tree = TreeBuilder::new(limits, budget);
    let mut rest: &[u8] = &text;
    while let Some((content, markup)) = split_once(rest, b"<") {
        tree.budget.request.charge_iter(Counter::XmlNodes, 1)?;
        let content = trim(content);
        if let Some((cdata, tail)) = cdata_section(markup) {
            tree.text(content)?;
            tree.cdata(cdata)?;
            rest = tail;
            continue;
        }
        let Some(tag) = Tag::read(markup) else { break };
        tree.text(content)?;
        tree.tag(&tag)?;
        rest = tag.tail;
    }
    // PoB2 keeps the unread rest as top-level text, which can never be the root.
    tree.finish()
}

/// Lua's `%s`: space, tab, line feed, vertical tab, form feed and carriage return.
fn is_space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\x0b' | b'\x0c' | b'\r')
}

/// `bytes` without leading and trailing Lua whitespace.
fn trim(bytes: &[u8]) -> &[u8] {
    let start = bytes
        .iter()
        .position(|&b| !is_space(b))
        .unwrap_or(bytes.len());
    let end = bytes
        .iter()
        .rposition(|&b| !is_space(b))
        .map_or(start, |i| i + 1);
    bytes.get(start..end).unwrap_or_default()
}

/// Splits `hay` around the first `needle`.
fn split_once<'a>(hay: &'a [u8], needle: &[u8]) -> Option<(&'a [u8], &'a [u8])> {
    let at = hay.windows(needle.len()).position(|w| w == needle)?;
    Some((hay.get(..at)?, hay.get(at + needle.len()..)?))
}

/// A kept name, value or text as a string.
fn utf8(bytes: Vec<u8>) -> Result<String, BuildError> {
    String::from_utf8(bytes).map_err(|_| BuildError::InvalidUtf8)
}

/// Removes every `<!--…-->`; an unterminated comment and what follows it are kept. A copy is
/// reserved from `budget` before it is made.
// Behaviour reference: runtime/lua/xml.lua ParseXML § strip comments @ 0ed218c5
fn strip_comments<'x>(
    text: &'x [u8],
    budget: &mut RequestBudget,
) -> Result<Cow<'x, [u8]>, BuildError> {
    if split_once(text, b"<!--").is_none() {
        return Ok(Cow::Borrowed(text));
    }
    budget.reserve_bytes(text.len())?;
    let mut out = Vec::new();
    out.try_reserve_exact(text.len())
        .map_err(|_| BuildError::OutOfMemory)?;
    let mut rest = text;
    while let Some((before, after)) = split_once(rest, b"<!--") {
        let Some((_, tail)) = split_once(after, b"-->") else {
            break;
        };
        out.extend_from_slice(before);
        rest = tail;
    }
    out.extend_from_slice(rest);
    Ok(Cow::Owned(out))
}

/// Reads `![CDATA[…]]>` after a `<`, returning the content and what follows.
fn cdata_section(markup: &[u8]) -> Option<(&[u8], &[u8])> {
    split_once(markup.strip_prefix(b"![CDATA[")?, b"]]>")
}

/// Decodes the five predefined entities and removes any other `&…;` reference.
// Behaviour reference: runtime/lua/xml.lua decodeContent @ 0ed218c5
fn decode_entities(raw: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(raw.len());
    let mut rest = raw;
    while let Some((before, after)) = split_once(rest, b"&") {
        let Some((name, tail)) = split_once(after, b";") else {
            break;
        };
        out.extend_from_slice(before);
        out.extend_from_slice(match name {
            b"lt" => b"<",
            b"gt" => b">",
            b"amp" => b"&",
            b"apos" => b"'",
            b"quot" => b"\"",
            _ => b"",
        });
        rest = tail;
    }
    out.extend_from_slice(rest);
    out
}

/// What a tag marks: PoB2 tells them apart by a leading `/` or `?` and a trailing `/` or `?`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum TagKind {
    Start,
    End,
    Empty,
    Instruction,
}

/// A tag read after its `<`.
struct Tag<'a> {
    kind: TagKind,
    name: &'a [u8],
    /// The raw text between the name and the closing `>` (or `/>`, `?>`).
    attributes: &'a [u8],
    /// The input after the closing `>`.
    tail: &'a [u8],
}

impl<'a> Tag<'a> {
    /// Reads a tag after its `<`, or `None` when the markup is not a tag in PoB2's grammar.
    fn read(markup: &'a [u8]) -> Option<Self> {
        let lead = markup.first().copied().filter(|b| matches!(b, b'/' | b'?'));
        let body = markup.get(usize::from(lead.is_some())..)?;
        let name_len = body
            .iter()
            .take_while(|b| b.is_ascii_alphanumeric() || **b == b':')
            .count();
        let (name, after) = body.split_at_checked(name_len)?;
        let (inner, tail) = split_once(after, b">")?;
        if name.is_empty() {
            return None;
        }
        let trail = inner.last().copied().filter(|b| matches!(b, b'/' | b'?'));
        let attributes = inner.get(..inner.len() - usize::from(trail.is_some()))?;
        let kind = match (lead, trail) {
            (Some(b'?'), _) | (_, Some(b'?')) => TagKind::Instruction,
            (_, Some(b'/')) => TagKind::Empty,
            (None, _) => TagKind::Start,
            _ => TagKind::End,
        };
        Some(Self {
            kind,
            name,
            attributes,
            tail,
        })
    }
}

/// `key="value"` or `key='value'` pairs in a tag, with alphanumeric keys; other text is skipped.
// Behaviour reference: runtime/lua/xml.lua parseAttribs @ 0ed218c5
pub(crate) struct RawAttributes<'a> {
    span: &'a [u8],
    pos: usize,
    /// Whether no closing `"` (index 0) or `'` (index 1) remains after `pos`.
    exhausted: [bool; 2],
}

impl<'a> RawAttributes<'a> {
    pub(crate) fn new(span: &'a [u8]) -> Self {
        Self {
            span,
            pos: 0,
            exhausted: [false; 2],
        }
    }

    /// The next pair as the ranges of its key and its value in the span.
    pub(crate) fn next_range(&mut self) -> Option<(Range<usize>, Range<usize>)> {
        let bytes = self.span;
        while self.pos < bytes.len() {
            let start = self.pos;
            let key_len = bytes
                .get(start..)?
                .iter()
                .take_while(|b| b.is_ascii_alphanumeric())
                .count();
            self.pos = start + key_len.max(1);
            let (Some(b'='), Some(&quote)) =
                (bytes.get(start + key_len), bytes.get(start + key_len + 1))
            else {
                continue;
            };
            let slot = match quote {
                b'"' => 0,
                b'\'' => 1,
                _ => continue,
            };
            let value_start = start + key_len + 2;
            if key_len == 0 || self.exhausted.get(slot) != Some(&false) {
                continue;
            }
            match bytes.get(value_start..)?.iter().position(|&b| b == quote) {
                Some(len) => {
                    self.pos = value_start + len + 1;
                    return Some((start..start + key_len, value_start..value_start + len));
                }
                None => {
                    if let Some(flag) = self.exhausted.get_mut(slot) {
                        *flag = true;
                    }
                }
            }
        }
        None
    }
}

impl<'a> Iterator for RawAttributes<'a> {
    type Item = (&'a [u8], &'a [u8]);

    fn next(&mut self) -> Option<Self::Item> {
        let (key, value) = self.next_range()?;
        Some((self.span.get(key)?, self.span.get(value)?))
    }
}

/// Where an element of the root sits in the input, as byte ranges, so it can be rewritten in
/// place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ElementSpan {
    /// The element name.
    pub(crate) name: Range<usize>,
    /// The index of the enclosing element's span; `None` for the root.
    pub(crate) parent: Option<usize>,
    /// The start or empty tag, from its `<` to past its `>`.
    pub(crate) open: Range<usize>,
    /// The raw attribute text of the start or empty tag.
    pub(crate) attributes: Range<usize>,
    /// Where the end tag starts; the end of `open` for an empty tag.
    pub(crate) close: usize,
    /// Past the end tag; the end of `open` for an empty tag.
    pub(crate) end: usize,
    /// Whether the element is an empty tag.
    pub(crate) empty: bool,
}

/// The spans of the root and the elements in it, in document order, read with the tag grammar
/// of [`parse`]; comments and CDATA sections are skipped where they stand. `Ok(None)` for input
/// that grammar would not read to the end of the root: markup that is not a tag, an
/// unterminated comment, or unbalanced tags. Charges `budget` one [`Counter::XmlNodes`] per
/// markup item and the memory of each list's growth before it grows.
pub(crate) fn element_spans(
    xml: &[u8],
    budget: &mut RequestBudget,
) -> Result<Option<Vec<ElementSpan>>, BudgetExceeded> {
    let mut spans: Vec<ElementSpan> = Vec::new();
    let mut open: Vec<usize> = Vec::new();
    let mut pos = 0;
    while let Some(found) = xml
        .get(pos..)
        .and_then(|rest| rest.iter().position(|&b| b == b'<'))
    {
        budget.charge_iter(Counter::XmlNodes, 1)?;
        let at = pos + found;
        let Some(markup) = xml.get(at + 1..) else {
            return Ok(None);
        };
        if let Some(comment) = markup.strip_prefix(b"!--") {
            let Some((_, tail)) = split_once(comment, b"-->") else {
                return Ok(None);
            };
            pos = xml.len() - tail.len();
            continue;
        }
        if let Some((_, tail)) = cdata_section(markup) {
            pos = xml.len() - tail.len();
            continue;
        }
        let Some(tag) = Tag::read(markup) else {
            return Ok(None);
        };
        let tail = xml.len() - tag.tail.len();
        let name_start = at + 1 + usize::from(matches!(markup.first(), Some(b'/' | b'?')));
        let name = name_start..name_start + tag.name.len();
        let attributes = name.end..name.end + tag.attributes.len();
        match tag.kind {
            TagKind::Instruction => {}
            TagKind::Start | TagKind::Empty => {
                let empty = tag.kind == TagKind::Empty;
                reserve_vec(&mut spans, 1, budget)?;
                spans.push(ElementSpan {
                    name,
                    parent: open.last().copied(),
                    open: at..tail,
                    attributes,
                    close: tail,
                    end: tail,
                    empty,
                });
                if !empty {
                    reserve_vec(&mut open, 1, budget)?;
                    open.push(spans.len() - 1);
                } else if open.is_empty() {
                    return Ok(Some(spans));
                }
            }
            TagKind::End => {
                let Some(span) = open.pop().and_then(|index| spans.get_mut(index)) else {
                    return Ok(None);
                };
                if xml.get(span.name.clone()) != Some(tag.name) {
                    return Ok(None);
                }
                span.close = at;
                span.end = tail;
                if open.is_empty() {
                    return Ok(Some(spans));
                }
            }
        }
        pos = tail;
    }
    Ok(None)
}

/// The value of attribute `key` in raw attribute text, as [`parse`] keeps it: the last
/// occurrence, entity-decoded.
pub(crate) fn raw_attribute(attributes: &[u8], key: &str) -> Option<String> {
    RawAttributes::new(attributes)
        .filter(|(k, _)| *k == key.as_bytes())
        .last()
        .and_then(|(_, value)| String::from_utf8(decode_entities(value)).ok())
}

/// The document's first top-level node, which must be an element.
enum Root {
    Pending,
    Text,
    Element(Element),
}

/// Tree memory charged so far, against [`Limits::max_tree_bytes`], and the request's budget,
/// which reserves the same memory.
struct TreeBudget<'b> {
    used: usize,
    max: usize,
    request: &'b mut RequestBudget,
}

impl TreeBudget<'_> {
    /// Charges `bytes`, failing if the total would pass the cap or the request's memory.
    fn charge(&mut self, bytes: usize) -> Result<(), BuildError> {
        match self.used.checked_add(bytes) {
            Some(total) if total <= self.max => {
                self.request.reserve_bytes(bytes)?;
                self.used = total;
                Ok(())
            }
            _ => Err(BuildError::TreeTooLarge { max: self.max }),
        }
    }

    /// Makes room for one more item in `vec`, charging the growth to the cap, and the whole new
    /// buffer to the request, before allocating it.
    fn reserve_one<T>(&mut self, vec: &mut Vec<T>) -> Result<(), BuildError> {
        if vec.len() == vec.capacity() {
            let extra = vec.capacity().max(4);
            self.charge(extra.saturating_mul(size_of::<T>()))?;
            let old = vec.capacity().saturating_mul(size_of::<T>());
            self.request.reserve_bytes(old)?;
            vec.try_reserve_exact(extra)
                .map_err(|_| BuildError::OutOfMemory)?;
        }
        Ok(())
    }
}

/// Builds the tree while counting against the limits; `'x` is the input's lifetime.
struct TreeBuilder<'l, 'x, 'b> {
    limits: &'l Limits,
    budget: TreeBudget<'b>,
    /// Open elements of the root, outermost first; never longer than `limits.max_depth`.
    open: Vec<Element>,
    /// Names of the open elements of a later top-level element, which PoB2 discards. They are
    /// borrowed from the input, so a discarded element allocates nothing.
    skipped: Vec<&'x [u8]>,
    root: Root,
    /// Whether the elements being read belong to the root, rather than to a later top-level
    /// element.
    keep: bool,
    elements: usize,
    /// One element's attributes as raw key and value, reused from tag to tag; never longer than
    /// `limits.max_attributes`.
    raw_attributes: Vec<(&'x [u8], &'x [u8])>,
}

impl<'l, 'x, 'b> TreeBuilder<'l, 'x, 'b> {
    fn new(limits: &'l Limits, request: &'b mut RequestBudget) -> Self {
        Self {
            limits,
            budget: TreeBudget {
                used: 0,
                max: limits.max_tree_bytes,
                request,
            },
            open: Vec::new(),
            skipped: Vec::new(),
            root: Root::Pending,
            keep: true,
            elements: 0,
            raw_attributes: Vec::new(),
        }
    }

    /// How many elements are open, kept or discarded (only one kind is open at a time).
    fn depth(&self) -> usize {
        self.open.len() + self.skipped.len()
    }

    /// Charges a name or attribute key or value of at most `max_field_bytes`.
    fn field(&mut self, raw: &[u8]) -> Result<(), BuildError> {
        let max = self.limits.max_field_bytes;
        if raw.len() > max {
            return Err(BuildError::FieldTooLarge { max });
        }
        self.budget.charge(raw.len())
    }

    /// Adds a trimmed text run; blank runs are dropped.
    fn text(&mut self, content: &[u8]) -> Result<(), BuildError> {
        if content.is_empty() {
            return Ok(());
        }
        self.text_node(content, decode_entities)
    }

    /// Adds a CDATA section verbatim; blank sections are dropped.
    fn cdata(&mut self, content: &[u8]) -> Result<(), BuildError> {
        if trim(content).is_empty() {
            return Ok(());
        }
        self.text_node(content, <[u8]>::to_vec)
    }

    fn text_node(&mut self, raw: &[u8], decode: fn(&[u8]) -> Vec<u8>) -> Result<(), BuildError> {
        if self.depth() == 0 {
            // Top-level text is never kept; it only decides whether a root comes first.
            if matches!(self.root, Root::Pending) {
                self.root = Root::Text;
            }
            return Ok(());
        }
        if !self.keep {
            return Ok(());
        }
        let max = self.limits.max_text_bytes;
        if raw.len() > max {
            return Err(BuildError::TextTooLarge { max });
        }
        self.budget.charge(raw.len())?;
        self.attach(Node::Text(utf8(decode(raw))?))
    }

    /// Appends `node` to the innermost open element.
    fn attach(&mut self, node: Node) -> Result<(), BuildError> {
        if let Some(parent) = self.open.last_mut() {
            self.budget.reserve_one(&mut parent.children)?;
            parent.children.push(node);
        }
        Ok(())
    }

    fn tag(&mut self, tag: &Tag<'x>) -> Result<(), BuildError> {
        match tag.kind {
            TagKind::Instruction => Ok(()),
            TagKind::Start => {
                match self.element(tag)? {
                    Some(element) => self.open.push(element),
                    None => self.skipped.push(tag.name),
                }
                Ok(())
            }
            TagKind::Empty => match self.element(tag)? {
                Some(element) => self.close_element(element),
                None => Ok(()),
            },
            TagKind::End => {
                if let Some(name) = self.skipped.pop() {
                    return if name == tag.name {
                        Ok(())
                    } else {
                        Err(BuildError::Xml(XmlFault::MismatchedClose))
                    };
                }
                let element = self
                    .open
                    .pop()
                    .ok_or(BuildError::Xml(XmlFault::CloseWithoutOpen))?;
                if element.name.as_bytes() != tag.name {
                    return Err(BuildError::Xml(XmlFault::MismatchedClose));
                }
                self.close_element(element)
            }
        }
    }

    /// Builds an element for a start or empty tag, checking depth, count and fields; `None` for
    /// an element PoB2 discards.
    fn element(&mut self, tag: &Tag<'x>) -> Result<Option<Element>, BuildError> {
        if self.depth() >= self.limits.max_depth {
            return Err(BuildError::TooDeep {
                max: self.limits.max_depth,
            });
        }
        if self.elements >= self.limits.max_elements {
            return Err(BuildError::TooManyElements {
                max: self.limits.max_elements,
            });
        }
        self.elements += 1;
        if self.depth() == 0 {
            self.keep = matches!(self.root, Root::Pending);
        }
        if !self.keep {
            return Ok(None);
        }
        self.field(tag.name)?;
        let mut element = Element {
            name: utf8(tag.name.to_vec())?,
            ..Element::default()
        };
        self.read_attributes(tag.attributes)?;
        // Taken while `self` charges the budget; put back below for the next tag.
        let raw_attributes = std::mem::take(&mut self.raw_attributes);
        for &(key, raw) in &raw_attributes {
            self.field(key)?;
            self.field(raw)?;
            self.budget.reserve_one(&mut element.attributes)?;
            element
                .attributes
                .push((utf8(key.to_vec())?, utf8(decode_entities(raw))?));
        }
        self.raw_attributes = raw_attributes;
        Ok(Some(element))
    }

    /// Reads `span` into `raw_attributes`; a repeated key keeps its first position and its last
    /// value, and only kept values are checked for UTF-8.
    fn read_attributes(&mut self, span: &'x [u8]) -> Result<(), BuildError> {
        self.raw_attributes.clear();
        let raw = RawAttributes::new(span);
        for (key, value) in raw {
            if let Some(slot) = self.raw_attributes.iter_mut().find(|(k, _)| *k == key) {
                slot.1 = value;
                continue;
            }
            if self.raw_attributes.len() >= self.limits.max_attributes {
                return Err(BuildError::TooManyAttributes {
                    max: self.limits.max_attributes,
                });
            }
            self.raw_attributes
                .try_reserve(1)
                .map_err(|_| BuildError::OutOfMemory)?;
            self.raw_attributes.push((key, value));
        }
        Ok(())
    }

    /// Attaches a finished element to its parent, or makes it the root.
    fn close_element(&mut self, element: Element) -> Result<(), BuildError> {
        if !self.open.is_empty() {
            return self.attach(Node::Element(element));
        }
        if matches!(self.root, Root::Pending) {
            self.root = Root::Element(element);
        }
        Ok(())
    }

    /// Ends the document, returning the root.
    fn finish(self) -> Result<Element, BuildError> {
        if self.depth() != 0 {
            return Err(BuildError::Xml(XmlFault::Unclosed));
        }
        match self.root {
            Root::Element(root) => Ok(root),
            Root::Pending | Root::Text => Err(BuildError::Xml(XmlFault::MissingRoot)),
        }
    }
}
