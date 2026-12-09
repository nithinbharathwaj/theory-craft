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

use std::borrow::Cow;
use std::mem::size_of;

use crate::{BuildError, Limits, XmlFault};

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

/// Parses build XML into its root element, enforcing `limits`.
///
/// # Errors
///
/// A [`BuildError`] for oversized or malformed input; see its variants.
///
/// ```
/// let root = tc_build::parse(b"<Build level=\"90\">\n x &amp; y \n</Build>", &Default::default())?;
/// assert_eq!(root.attributes, [("level".to_owned(), "90".to_owned())]);
/// assert_eq!(root.children, [tc_build::Node::Text("x & y".to_owned())]);
/// # Ok::<(), tc_build::BuildError>(())
/// ```
// Behaviour reference: runtime/lua/xml.lua ParseXML @ 0ed218c5
// Behaviour reference: src/Modules/Build.lua LoadDB § root element @ 0ed218c5
pub fn parse(xml: &[u8], limits: &Limits) -> Result<Element, BuildError> {
    if xml.len() > limits.max_xml_bytes {
        return Err(BuildError::XmlTooLarge {
            max: limits.max_xml_bytes,
        });
    }
    let text = strip_comments(xml);
    let mut tree = TreeBuilder::new(limits);
    let mut rest: &[u8] = &text;
    while let Some((content, markup)) = split_once(rest, b"<") {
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

/// Removes every `<!--…-->`; an unterminated comment and what follows it are kept.
// Behaviour reference: runtime/lua/xml.lua ParseXML § strip comments @ 0ed218c5
fn strip_comments(text: &[u8]) -> Cow<'_, [u8]> {
    if split_once(text, b"<!--").is_none() {
        return Cow::Borrowed(text);
    }
    let mut out = Vec::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = split_once(rest, b"<!--") {
        let Some((_, tail)) = split_once(after, b"-->") else {
            break;
        };
        out.extend_from_slice(before);
        rest = tail;
    }
    out.extend_from_slice(rest);
    Cow::Owned(out)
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
struct RawAttributes<'a> {
    span: &'a [u8],
    pos: usize,
    /// Whether no closing `"` (index 0) or `'` (index 1) remains after `pos`.
    exhausted: [bool; 2],
}

impl<'a> Iterator for RawAttributes<'a> {
    type Item = (&'a [u8], &'a [u8]);

    fn next(&mut self) -> Option<Self::Item> {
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
                    let key = self.span.get(start..start + key_len)?;
                    return Some((key, self.span.get(value_start..value_start + len)?));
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

/// The document's first top-level node, which must be an element.
enum Root {
    Pending,
    Text,
    Element(Element),
}

/// Tree memory charged so far, against [`Limits::max_tree_bytes`].
struct TreeBudget {
    used: usize,
    max: usize,
}

impl TreeBudget {
    /// Charges `bytes`, failing if the total would pass the cap.
    fn charge(&mut self, bytes: usize) -> Result<(), BuildError> {
        match self.used.checked_add(bytes) {
            Some(total) if total <= self.max => {
                self.used = total;
                Ok(())
            }
            _ => Err(BuildError::TreeTooLarge { max: self.max }),
        }
    }

    /// Makes room for one more item in `vec`, charging the growth before allocating it.
    fn reserve_one<T>(&mut self, vec: &mut Vec<T>) -> Result<(), BuildError> {
        if vec.len() == vec.capacity() {
            let extra = vec.capacity().max(4);
            self.charge(extra.saturating_mul(size_of::<T>()))?;
            vec.try_reserve_exact(extra)
                .map_err(|_| BuildError::OutOfMemory)?;
        }
        Ok(())
    }
}

/// Builds the tree while counting against the limits; `'x` is the input's lifetime.
struct TreeBuilder<'l, 'x> {
    limits: &'l Limits,
    budget: TreeBudget,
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

impl<'l, 'x> TreeBuilder<'l, 'x> {
    fn new(limits: &'l Limits) -> Self {
        Self {
            limits,
            budget: TreeBudget {
                used: 0,
                max: limits.max_tree_bytes,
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
        let raw = RawAttributes {
            span,
            pos: 0,
            exhausted: [false; 2],
        };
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
