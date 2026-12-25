//! Publication of approved builds through the versioned allowlist.

use std::collections::BTreeMap;

use serde::Deserialize;
use tc_core::RequestBudget;

use crate::{BuildError, Element, Limits, Node, parse};

const PINNED: &str = include_str!("publish_allowlist.toml");
const SCHEMA: &str = "publish-allowlist.v1";
const XML_DECLARATION: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n";
const MAX_EXCERPT_CHARS: usize = 200;
const IMPLICITS: &str = "Implicits";
const REQUIRES_CLASS: &str = "Requires Class ";
const MAX_ITEM_NAME_LINES: usize = 2;
const VARIANT_HEADERS: [&str; 2] = ["Variant", "Base Variant"];
const SELECTION_PREFIXES: [&str; 4] = ["variant", "version", "group", "base"];
const TREE_URL: &str = "https://www.pathofexile.com/passive-skill-tree/";

/// The elements, attributes and text a published build may hold.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Allowlist {
    version: u32,
    rules: BTreeMap<String, Rule>,
    item_headers: BTreeMap<String, Disposition>,
}

/// Why a build cannot be published.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum PublishFault {
    /// An element whose path the allowlist does not list.
    #[error("element {path} is not in the publication allowlist")]
    UnknownElement {
        /// The element's path from the root.
        path: String,
    },
    /// An attribute the allowlist lists neither to keep nor to strip.
    #[error("attribute {attribute} of element {path} is not in the publication allowlist")]
    UnknownAttribute {
        /// The element's path from the root.
        path: String,
        /// The attribute name.
        attribute: String,
    },
    /// Text in an element the allowlist gives no text rule.
    #[error("element {path} has text, which the publication allowlist does not allow")]
    UnexpectedText {
        /// The element's path from the root.
        path: String,
    },
    /// A header line of item text the allowlist does not list, or a header line without a
    /// name after the item's name lines.
    #[error(
        "line {line} of the item text in {path} has header {header:?}, which the publication allowlist does not allow"
    )]
    UnknownItemHeader {
        /// The element's path from the root.
        path: String,
        /// The 1-based line number in the text.
        line: usize,
        /// The header name, empty for a line without one.
        header: String,
    },
    /// Passive tree URL text that is not a pathofexile.com tree URL.
    #[error("element {path} has text that is not a passive tree URL")]
    NotATreeUrl {
        /// The element's path from the root.
        path: String,
    },
    /// The composed XML does not read back as the sanitised tree.
    #[error("the sanitised XML does not read back as the sanitised build")]
    Unstable,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Rule {
    Drop,
    Keep {
        attributes: BTreeMap<String, Disposition>,
        text: Option<TextRule>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum TextRule {
    Keep,
    Strip,
    Item,
    TreeUrl,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Disposition {
    Keep,
    Strip,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AllowlistFile {
    schema: String,
    version: u32,
    element: BTreeMap<String, ElementSpec>,
    #[serde(default)]
    item_text: ItemTextSpec,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct ItemTextSpec {
    keep: Vec<String>,
    strip: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ElementSpec {
    #[serde(default)]
    drop: bool,
    #[serde(default)]
    keep: Vec<String>,
    #[serde(default)]
    strip: Vec<String>,
    text: Option<TextRule>,
}

impl ElementSpec {
    fn into_rule(self, path: &str) -> Result<Rule, BuildError> {
        if self.drop {
            if !self.keep.is_empty() || !self.strip.is_empty() || self.text.is_some() {
                return Err(invalid(format!("{path} is dropped but lists content")));
            }
            return Ok(Rule::Drop);
        }
        Ok(Rule::Keep {
            attributes: dispositions(self.keep, self.strip, path)?,
            text: self.text,
        })
    }
}

/// The names of `keep` and `strip` with their disposition; a name listed twice is an error.
fn dispositions(
    keep: Vec<String>,
    strip: Vec<String>,
    owner: &str,
) -> Result<BTreeMap<String, Disposition>, BuildError> {
    let mut names = BTreeMap::new();
    let keep = keep.into_iter().map(|name| (name, Disposition::Keep));
    let strip = strip.into_iter().map(|name| (name, Disposition::Strip));
    for (name, disposition) in keep.chain(strip) {
        if names.insert(name, disposition).is_some() {
            return Err(invalid(format!("{owner} lists a name twice")));
        }
    }
    Ok(names)
}

fn invalid(reason: String) -> BuildError {
    BuildError::InvalidAllowlist { reason }
}

impl Allowlist {
    /// The allowlist in `publish_allowlist.toml`.
    ///
    /// # Errors
    ///
    /// [`BuildError::InvalidAllowlist`] when the file is malformed.
    pub fn pinned() -> Result<Self, BuildError> {
        Self::from_toml(PINNED)
    }

    fn from_toml(text: &str) -> Result<Self, BuildError> {
        let file: AllowlistFile = toml::from_str(text).map_err(|err| invalid(err.to_string()))?;
        if file.schema != SCHEMA {
            return Err(invalid(format!("schema is not {SCHEMA}")));
        }
        let mut rules = BTreeMap::new();
        for (path, spec) in file.element {
            let rule = spec.into_rule(&path)?;
            rules.insert(path, rule);
        }
        check_tree(&rules)?;
        let item_text = file.item_text;
        Ok(Self {
            version: file.version,
            rules,
            item_headers: dispositions(item_text.keep, item_text.strip, "item_text")?,
        })
    }

    /// The allowlist's version.
    #[must_use]
    pub fn version(&self) -> u32 {
        self.version
    }

    /// Sanitises build XML and composes it as PoB2 writes XML.
    ///
    /// # Errors
    ///
    /// The [`BuildError`] of [`parse`], or [`BuildError::NotPublishable`].
    pub fn publish(&self, xml: &[u8]) -> Result<String, BuildError> {
        let limits = Limits::default();
        let root = parse(xml, &limits, &mut RequestBudget::default())?;
        let sanitised = self
            .sanitise(&root, None)?
            .ok_or(PublishFault::UnknownElement {
                path: excerpt(&root.name),
            })?;
        let mut composed = String::from(XML_DECLARATION);
        compose(&mut composed, &sanitised, 0);
        let reread = parse(composed.as_bytes(), &limits, &mut RequestBudget::default())?;
        if reread != sanitised {
            return Err(PublishFault::Unstable.into());
        }
        Ok(composed)
    }

    /// The kept part of `element` with its attributes sorted by name, `None` when it is dropped.
    fn sanitise(
        &self,
        element: &Element,
        parent: Option<&str>,
    ) -> Result<Option<Element>, PublishFault> {
        let path = match parent {
            Some(parent) => format!("{parent}/{}", element.name),
            None => element.name.clone(),
        };
        let (attribute_rules, text_rule) = match self.rules.get(&path) {
            None => {
                return Err(PublishFault::UnknownElement {
                    path: excerpt(&path),
                });
            }
            Some(Rule::Drop) => return Ok(None),
            Some(Rule::Keep { attributes, text }) => (attributes, *text),
        };
        let mut attributes = Vec::new();
        for (name, value) in &element.attributes {
            match attribute_rules.get(name) {
                Some(Disposition::Keep) => attributes.push((name.clone(), value.clone())),
                Some(Disposition::Strip) => {}
                None => {
                    return Err(PublishFault::UnknownAttribute {
                        path: excerpt(&path),
                        attribute: excerpt(name),
                    });
                }
            }
        }
        attributes.sort_by(|a, b| a.0.cmp(&b.0));
        let mut children = Vec::new();
        for child in &element.children {
            match (child, text_rule) {
                (Node::Element(child), _) => {
                    children.extend(self.sanitise(child, Some(&path))?.map(Node::Element));
                }
                (Node::Text(text), Some(TextRule::Keep)) => {
                    children.push(Node::Text(text.clone()));
                }
                (Node::Text(_), Some(TextRule::Strip)) => {}
                (Node::Text(text), Some(TextRule::Item)) => {
                    children.push(Node::Text(self.item_text(text, &path)?));
                }
                (Node::Text(text), Some(TextRule::TreeUrl)) => {
                    if !is_tree_url(text) {
                        return Err(PublishFault::NotATreeUrl {
                            path: excerpt(&path),
                        });
                    }
                    children.push(Node::Text(text.clone()));
                }
                (Node::Text(_), None) => {
                    return Err(PublishFault::UnexpectedText {
                        path: excerpt(&path),
                    });
                }
            }
        }
        Ok(Some(Element {
            name: element.name.clone(),
            attributes,
            children,
        }))
    }
}

impl Allowlist {
    /// `text` of an item, without its stripped lines. Header lines run up to the `Implicits`
    /// line; each is a listed `Name: value`, `Requires Class …`, one of the item's name lines, or
    /// a variant's base line (at most one per `Variant` or `Base Variant` line before it). The
    /// modifier lines after `Implicits` are kept as they are. A line starting with a stripped
    /// header name is dropped wherever it is.
    // Behaviour reference: src/Classes/Item.lua ItemClass:BuildRaw @ 868135ae
    fn item_text(&self, text: &str, path: &str) -> Result<String, PublishFault> {
        let mut kept = Vec::new();
        let mut in_headers = true;
        let mut name_lines = 0;
        let mut variant_lines = 0;
        let mut base_lines = 0;
        for (index, line) in text.split('\n').enumerate() {
            let trimmed = line.trim();
            if self.is_stripped_item_line(trimmed) {
                continue;
            }
            if in_headers {
                let header = trimmed.split_once(':').map(|(name, _)| name.trim());
                match (header, header.and_then(|name| self.item_headers.get(name))) {
                    (Some(_), Some(Disposition::Strip)) => continue,
                    (Some(name), Some(Disposition::Keep)) => {
                        in_headers = name != IMPLICITS;
                        variant_lines += usize::from(VARIANT_HEADERS.contains(&name));
                    }
                    _ if trimmed.starts_with(REQUIRES_CLASS) => {}
                    _ if is_variant_base_line(trimmed) && base_lines < variant_lines => {
                        base_lines += 1;
                    }
                    (None, _) if name_lines < MAX_ITEM_NAME_LINES => name_lines += 1,
                    (header, _) => {
                        return Err(PublishFault::UnknownItemHeader {
                            path: excerpt(path),
                            line: index + 1,
                            header: excerpt(header.unwrap_or_default()),
                        });
                    }
                }
            }
            kept.push(line);
        }
        Ok(kept.join("\n"))
    }

    fn is_stripped_item_line(&self, trimmed: &str) -> bool {
        self.item_headers.iter().any(|(name, disposition)| {
            *disposition == Disposition::Strip && trimmed.starts_with(name.as_str())
        })
    }
}

/// Whether `line` is one or more `{variant|version|group|base:<ids>}` prefixes and then text
/// without a `:`, as BuildRaw writes a variant's base line.
fn is_variant_base_line(line: &str) -> bool {
    let mut rest = line;
    let mut prefixes = 0;
    while let Some(after) = rest.strip_prefix('{') {
        let Some((spec, tail)) = after.split_once('}') else {
            return false;
        };
        let Some((kind, ids)) = spec.split_once(':') else {
            return false;
        };
        let ids_valid = !ids.is_empty()
            && ids
                .bytes()
                .all(|b| b.is_ascii_digit() || matches!(b, b',' | b'='));
        if !SELECTION_PREFIXES.contains(&kind) || !ids_valid {
            return false;
        }
        rest = tail;
        prefixes += 1;
    }
    prefixes > 0 && !rest.trim().is_empty() && !rest.contains(':')
}

/// Whether `text` is a pathofexile.com passive tree URL with a base64url code.
fn is_tree_url(text: &str) -> bool {
    text.strip_prefix(TREE_URL).is_some_and(|code| {
        code.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'='))
    })
}

/// Fails unless the rules form one tree: a single kept root, and a kept parent for every other
/// element.
fn check_tree(rules: &BTreeMap<String, Rule>) -> Result<(), BuildError> {
    let mut roots = 0;
    for (path, rule) in rules {
        if path.split('/').any(str::is_empty) {
            return Err(invalid(format!("{path} has an empty segment")));
        }
        match path.rsplit_once('/') {
            None if *rule == Rule::Drop => {
                return Err(invalid(format!("root {path} is dropped")));
            }
            None => roots += 1,
            Some((parent, _)) => {
                if !matches!(rules.get(parent), Some(Rule::Keep { .. })) {
                    return Err(invalid(format!("{path} has no kept parent element")));
                }
            }
        }
    }
    if roots != 1 {
        return Err(invalid(format!("{roots} root elements, not 1")));
    }
    Ok(())
}

/// At most [`MAX_EXCERPT_CHARS`] characters of `text`.
fn excerpt(text: &str) -> String {
    match text.char_indices().nth(MAX_EXCERPT_CHARS) {
        Some((end, _)) => format!("{}…", text.get(..end).unwrap_or_default()),
        None => text.to_owned(),
    }
}

/// Appends `element` at `depth` as PoB2 composes XML, whose attributes are sorted by name: tab
/// indents, each text on its own line.
// Behaviour reference: runtime/lua/xml.lua ComposeXML @ 868135ae
fn compose(out: &mut String, element: &Element, depth: usize) {
    indent(out, depth);
    out.push('<');
    out.push_str(&element.name);
    for (name, value) in &element.attributes {
        out.push(' ');
        out.push_str(name);
        out.push_str("=\"");
        encode_content(out, value);
        out.push('"');
    }
    if element.children.is_empty() {
        out.push_str("/>\n");
        return;
    }
    out.push_str(">\n");
    for child in &element.children {
        match child {
            Node::Element(child) => compose(out, child, depth + 1),
            Node::Text(text) => {
                indent(out, depth + 1);
                encode_content(out, text);
                out.push('\n');
            }
        }
    }
    indent(out, depth);
    out.push_str("</");
    out.push_str(&element.name);
    out.push_str(">\n");
}

fn indent(out: &mut String, depth: usize) {
    out.extend(std::iter::repeat_n('\t', depth));
}

// Behaviour reference: runtime/lua/xml.lua encodeContent @ 868135ae
fn encode_content(out: &mut String, text: &str) {
    for c in text.chars() {
        match c {
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '&' => out.push_str("&amp;"),
            '\'' => out.push_str("&apos;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn publish(xml: &str) -> Result<String, BuildError> {
        Allowlist::pinned().unwrap().publish(xml.as_bytes())
    }

    fn fault(xml: &str) -> PublishFault {
        match publish(xml) {
            Err(BuildError::NotPublishable(fault)) => fault,
            other => panic!("expected a publish fault, got {other:?}"),
        }
    }

    fn from_toml_reason(text: &str) -> String {
        match Allowlist::from_toml(text) {
            Err(BuildError::InvalidAllowlist { reason }) => reason,
            other => panic!("expected an invalid allowlist, got {other:?}"),
        }
    }

    #[test]
    fn pinned_allowlist_is_valid_and_versioned() {
        assert_eq!(Allowlist::pinned().unwrap().version(), 2);
    }

    #[test]
    fn publish_keeps_allowed_strips_listed_and_drops_whole_elements() {
        let xml = r#"<PathOfBuilding2>
<Build level="90" className="Warrior"><PlayerStat value="1" stat="Life"/></Build>
<Import lastAccountHash="secret" importLink="https://example.invalid/me"/>
<Notes>my name</Notes>
<Config activeConfigSet="1"><ConfigSet title="mine" id="1"><Input name="customMods" string="a &amp; &lt;b&gt;"/></ConfigSet></Config>
<Items><Item id="1">
Rarity: RARE
</Item></Items>
</PathOfBuilding2>"#;
        let want = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<PathOfBuilding2>\n\
\t<Build className=\"Warrior\" level=\"90\">\n\
\t\t<PlayerStat stat=\"Life\" value=\"1\"/>\n\
\t</Build>\n\
\t<Config activeConfigSet=\"1\">\n\
\t\t<ConfigSet id=\"1\">\n\
\t\t\t<Input name=\"customMods\" string=\"a &amp; &lt;b&gt;\"/>\n\
\t\t</ConfigSet>\n\
\t</Config>\n\
\t<Items>\n\
\t\t<Item id=\"1\">\n\
\t\t\tRarity: RARE\n\
\t\t</Item>\n\
\t</Items>\n\
</PathOfBuilding2>\n";
        assert_eq!(publish(xml).unwrap(), want);
    }

    #[test]
    fn publish_output_publishes_to_itself() {
        let xml = include_str!("../tests/data/savedb_small.xml");
        let once = publish(xml).unwrap();
        assert_eq!(publish(&once).unwrap(), once);
    }

    #[test]
    fn publish_unknown_element_returns_its_path() {
        assert_eq!(
            fault("<PathOfBuilding2><Build><Secret/></Build></PathOfBuilding2>"),
            PublishFault::UnknownElement {
                path: "PathOfBuilding2/Build/Secret".to_owned()
            }
        );
    }

    #[test]
    fn publish_unknown_root_returns_its_name() {
        assert_eq!(
            fault("<Build/>"),
            PublishFault::UnknownElement {
                path: "Build".to_owned()
            }
        );
    }

    #[test]
    fn publish_unknown_attribute_returns_its_name_and_path() {
        assert_eq!(
            fault(r#"<PathOfBuilding2><Build level="1" email="x"/></PathOfBuilding2>"#),
            PublishFault::UnknownAttribute {
                path: "PathOfBuilding2/Build".to_owned(),
                attribute: "email".to_owned(),
            }
        );
    }

    #[test]
    fn publish_text_without_a_text_rule_returns_unexpected_text() {
        assert_eq!(
            fault("<PathOfBuilding2><Build>hello</Build></PathOfBuilding2>"),
            PublishFault::UnexpectedText {
                path: "PathOfBuilding2/Build".to_owned()
            }
        );
    }

    #[test]
    fn publish_dropped_element_content_is_not_read() {
        let xml =
            r#"<PathOfBuilding2><Notes anything="x"><Unknown/>text</Notes></PathOfBuilding2>"#;
        assert_eq!(
            publish(xml).unwrap(),
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<PathOfBuilding2/>\n"
        );
    }

    #[test]
    fn publish_text_that_does_not_read_back_returns_unstable() {
        let xml = "<PathOfBuilding2><Items><Item>a<![CDATA[b]]></Item></Items></PathOfBuilding2>";
        assert_eq!(fault(xml), PublishFault::Unstable);
    }

    #[test]
    fn publish_malformed_xml_returns_the_parse_error() {
        assert!(matches!(
            publish("<PathOfBuilding2>"),
            Err(BuildError::Xml(_))
        ));
    }

    fn item(text: &str) -> String {
        format!("<PathOfBuilding2><Items><Item id=\"1\">{text}</Item></Items></PathOfBuilding2>")
    }

    fn published_item_text(text: &str) -> String {
        let root = parse(
            publish(&item(text)).unwrap().as_bytes(),
            &Limits::default(),
            &mut RequestBudget::default(),
        )
        .unwrap();
        let Some(Node::Element(items)) = root.children.first() else {
            panic!("no Items in {root:?}");
        };
        let Some(Node::Element(item)) = items.children.first() else {
            panic!("no Item in {items:?}");
        };
        match item.children.as_slice() {
            [Node::Text(text)] => text.clone(),
            other => panic!("item children {other:?}"),
        }
    }

    #[test]
    fn publish_item_text_drops_unique_id_lines_and_keeps_the_rest() {
        let text = "Rarity: RARE\nDoom Grip\nRusted Cuirass\n\
                    Unique ID: deadbeefdeadbeefdeadbeefdeadbeef\nUnique ID:cafe\n\
                    Item Level: 80\nRequires Class Warrior\nLevelReq: 60\nImplicits: 1\n\
                    {enchant}{rune}Bonded: +10 to Strength\nGrants Skill: Level 20 Foo\nCorrupted";
        assert_eq!(
            published_item_text(text),
            "Rarity: RARE\nDoom Grip\nRusted Cuirass\nItem Level: 80\n\
             Requires Class Warrior\nLevelReq: 60\nImplicits: 1\n\
             {enchant}{rune}Bonded: +10 to Strength\nGrants Skill: Level 20 Foo\nCorrupted"
        );
    }

    const VOLLS_PROTECTOR: &str = "Rarity: UNIQUE\nVoll's Protector\nPlated Vestments\n\
        Armour: 200\nEnergy Shield: 70\nUnique ID: 0123abcd\nVariant: Pre 0.1.1\n\
        Variant: Pre 0.4.0\nVariant: Current\nSelected Variant: 3\n\
        {variant:1}Ironclad Vestments\n{variant:2}Plated Vestments\nQuality: 20\nLevelReq: 50\n\
        Implicits: 0\n{variant:1}{range:0.5}(100-150)% increased Armour and Energy Shield\n\
        25% reduced maximum Mana";

    #[test]
    fn publish_item_text_keeps_variant_base_lines_of_a_multi_base_unique() {
        assert_eq!(
            published_item_text(VOLLS_PROTECTOR),
            VOLLS_PROTECTOR.replace("Unique ID: 0123abcd\n", "")
        );
    }

    #[test]
    fn publish_item_text_rejects_more_base_lines_than_variants() {
        let text = "Rarity: UNIQUE\nA\nB\nVariant: One\n{variant:1}C\n{variant:1,2}D\nImplicits: 0";
        assert_eq!(
            fault(&item(text)),
            PublishFault::UnknownItemHeader {
                path: "PathOfBuilding2/Items/Item".to_owned(),
                line: 6,
                header: "{variant".to_owned(),
            }
        );
        let early = "Rarity: UNIQUE\nA\n{variant:1}C\nVariant: One\nImplicits: 0";
        assert!(matches!(
            fault(&item(early)),
            PublishFault::UnknownItemHeader { line: 3, .. }
        ));
    }

    #[test]
    fn is_variant_base_line_accepts_only_selection_prefixes_before_plain_text() {
        for line in [
            "{variant:1}Ironclad Vestments",
            "{base:1}{version:2,3}A",
            "{group:1=2}B",
        ] {
            assert!(is_variant_base_line(line), "{line}");
        }
        for line in [
            "Ironclad Vestments",
            "{variant:}A",
            "{variant:x}A",
            "{range:0.5}A",
            "{variant:1}",
            "{variant:1}Unique ID: 1",
            "{variant:1",
        ] {
            assert!(!is_variant_base_line(line), "{line}");
        }
    }

    #[test]
    fn publish_item_text_drops_unique_id_lines_after_implicits() {
        assert_eq!(
            published_item_text(
                "Rarity: RARE\nA\nB\nImplicits: 0\n+1 to Strength\nUnique ID: 01\nUnique IDs\n+2 to Dexterity"
            ),
            "Rarity: RARE\nA\nB\nImplicits: 0\n+1 to Strength\n+2 to Dexterity"
        );
    }

    #[test]
    fn publish_item_text_without_implicits_is_all_headers() {
        assert_eq!(
            published_item_text("Rarity: UNIQUE\nUnique ID: 01"),
            "Rarity: UNIQUE"
        );
        assert!(matches!(
            fault(&item("Rarity: RARE\nA\nB\nGrants Skill: Foo")),
            PublishFault::UnknownItemHeader { line: 4, .. }
        ));
    }

    #[test]
    fn publish_item_text_unknown_header_returns_its_line_and_name() {
        assert_eq!(
            fault(&item("Rarity: RARE\nA\nB\nFoo: bar\nImplicits: 0")),
            PublishFault::UnknownItemHeader {
                path: "PathOfBuilding2/Items/Item".to_owned(),
                line: 4,
                header: "Foo".to_owned(),
            }
        );
    }

    #[test]
    fn publish_item_text_third_name_line_is_rejected() {
        assert_eq!(
            fault(&item(
                "Rarity: RARE\nA\nB\nsomeone@example.invalid\nImplicits: 0"
            )),
            PublishFault::UnknownItemHeader {
                path: "PathOfBuilding2/Items/Item".to_owned(),
                line: 4,
                header: String::new(),
            }
        );
    }

    #[test]
    fn publish_tree_url_text_must_be_a_tree_url() {
        let spec = |url: &str| {
            format!("<PathOfBuilding2><Tree><Spec><URL>{url}</URL></Spec></Tree></PathOfBuilding2>")
        };
        assert!(
            publish(&spec(
                "https://www.pathofexile.com/passive-skill-tree/AAAA-_="
            ))
            .is_ok()
        );
        for url in [
            "https://example.invalid/passive-skill-tree/AAAA",
            "https://www.pathofexile.com/passive-skill-tree/AAAA?me=1",
            "my notes",
        ] {
            assert_eq!(
                fault(&spec(url)),
                PublishFault::NotATreeUrl {
                    path: "PathOfBuilding2/Tree/Spec/URL".to_owned()
                },
                "{url}"
            );
        }
    }

    #[test]
    fn excerpt_caps_long_names() {
        let long = "a".repeat(MAX_EXCERPT_CHARS + 1);
        let cut = excerpt(&long);
        assert_eq!(cut.chars().count(), MAX_EXCERPT_CHARS + 1);
        assert!(cut.ends_with('…'));
        assert_eq!(excerpt("short"), "short");
    }

    #[test]
    fn from_toml_rejects_malformed_allowlists() {
        let head = "schema = \"publish-allowlist.v1\"\nversion = 1\n[element.R]\n";
        let cases = [
            ("schema = \"other\"\nversion = 1\n[element.R]\n", "schema"),
            (
                &format!("{head}[element.\"R/A\"]\ndrop = true\nkeep = [\"x\"]\n"),
                "dropped but lists",
            ),
            (
                &format!("{head}[element.\"R/A\"]\nkeep = [\"x\"]\nstrip = [\"x\"]\n"),
                "twice",
            ),
            (&format!("{head}[element.\"R/A/B\"]\n"), "no kept parent"),
            (
                &format!("{head}[element.\"R/A\"]\ndrop = true\n[element.\"R/A/B\"]\n"),
                "no kept parent",
            ),
            (&format!("{head}[element.S]\n"), "2 root elements"),
            (&format!("{head}[element.\"R//A\"]\n"), "empty segment"),
            (
                "schema = \"publish-allowlist.v1\"\nversion = 1\n[element.R]\ndrop = true\n",
                "is dropped",
            ),
            (
                &format!("{head}[element.\"R/A\"]\nkeeps = []\n"),
                "unknown field",
            ),
            (
                &format!("{head}[item_text]\nkeep = [\"A\"]\nstrip = [\"A\"]\n"),
                "twice",
            ),
            (
                &format!("{head}[element.\"R/A\"]\ntext = \"other\"\n"),
                "unknown variant",
            ),
        ];
        for (text, want) in cases {
            let reason = from_toml_reason(text);
            assert!(
                reason.contains(want),
                "{reason:?} lacks {want:?} for {text}"
            );
        }
    }
}
