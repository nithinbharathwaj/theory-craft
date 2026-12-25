//! Publication of approved builds through the versioned allowlist.

use std::collections::BTreeMap;

use serde::Deserialize;
use tc_core::RequestBudget;

use crate::{BuildError, Element, Limits, Node, parse};

const PINNED: &str = include_str!("publish_allowlist.toml");
const SCHEMA: &str = "publish-allowlist.v1";
const XML_DECLARATION: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n";
const MAX_EXCERPT_CHARS: usize = 200;

/// The elements, attributes and text a published build may hold.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Allowlist {
    version: u32,
    rules: BTreeMap<String, Rule>,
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
    /// The composed XML does not read back as the sanitised tree.
    #[error("the sanitised XML does not read back as the sanitised build")]
    Unstable,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Rule {
    Drop,
    Keep {
        attributes: BTreeMap<String, Disposition>,
        text: Option<Disposition>,
    },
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
    text: Option<Disposition>,
}

impl ElementSpec {
    fn into_rule(self, path: &str) -> Result<Rule, BuildError> {
        if self.drop {
            if !self.keep.is_empty() || !self.strip.is_empty() || self.text.is_some() {
                return Err(invalid(format!("{path} is dropped but lists content")));
            }
            return Ok(Rule::Drop);
        }
        let mut attributes = BTreeMap::new();
        let keep = self.keep.into_iter().map(|name| (name, Disposition::Keep));
        let strip = self
            .strip
            .into_iter()
            .map(|name| (name, Disposition::Strip));
        for (name, disposition) in keep.chain(strip) {
            if attributes.insert(name, disposition).is_some() {
                return Err(invalid(format!("{path} lists an attribute twice")));
            }
        }
        Ok(Rule::Keep {
            attributes,
            text: self.text,
        })
    }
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
        Ok(Self {
            version: file.version,
            rules,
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
                (Node::Text(text), Some(Disposition::Keep)) => {
                    children.push(Node::Text(text.clone()));
                }
                (Node::Text(_), Some(Disposition::Strip)) => {}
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
        assert_eq!(Allowlist::pinned().unwrap().version(), 1);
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
