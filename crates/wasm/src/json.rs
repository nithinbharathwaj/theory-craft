//! The JSON that crosses the boundary: a calculation's output and diagnostics, and a typed error
//! payload per failure (design note 0005 §3).
//!
//! Every object is written field by field, in a fixed order, so the bytes do not depend on a JSON
//! library's map order. Kinds are the Rust variant names.

use std::fmt;

use tc_build::BuildError;
use tc_core::budget::BudgetExceeded;
use tc_core::canon::{self, CanonValue};
use tc_data::{GameData, NodeId};
use tc_engine::{
    CalcError, Calculation, Contribution, ContributionKind, Diagnostic, DiagnosticKind,
    InvalidBuild, LineOrigin, StageId, Term,
};
use tc_item::{Item, ItemError, ModLine, Section};

use crate::Error;

/// `calculation` as `{"output":…,"diagnostics":[…]}`: the player's output table in the nested
/// canon form (`docs/design/crosscheck.md` §3.3) and each diagnostic as a typed object, in the
/// order the stages reported them.
#[must_use]
pub fn calculation_json(calculation: &Calculation) -> String {
    let diagnostics: Vec<String> = calculation.diagnostics().iter().map(diagnostic).collect();
    Object::new()
        .raw("output", &canon::encode(calculation.output()))
        .raw("diagnostics", &format!("[{}]", diagnostics.join(",")))
        .finish()
}

/// A stat's breakdown, as [`Calculation::explain`] gives it: `null` when the stat cannot be
/// explained, otherwise `[{"term":…,"kind":…,"value":…,"source":…,"sourceName":…,"tags":[…]},…]`
/// in the engine's order. `term` is one of `Value`, `Maximum`, `Extra`, `Total` and
/// `Conversion`; `kind` one of `Base`, `Inc`, `More` and `Override`; `source` the mod's source
/// string or `null`; and `sourceName` the passive's name in `data` for a `Tree:<id>` source, else
/// `null`.
#[must_use]
pub fn explanation_json(contributions: Option<&[Contribution]>, data: &GameData) -> String {
    let Some(contributions) = contributions else {
        return "null".to_owned();
    };
    let rows: Vec<String> = contributions
        .iter()
        .map(|row| contribution(row, data))
        .collect();
    format!("[{}]", rows.join(","))
}

fn contribution(contribution: &Contribution, data: &GameData) -> String {
    let term = match contribution.term {
        Term::Value => "Value",
        Term::Maximum => "Maximum",
        Term::Extra => "Extra",
        Term::Total => "Total",
        Term::Conversion => "Conversion",
    };
    let kind = match contribution.kind {
        ContributionKind::Base => "Base",
        ContributionKind::Inc => "Inc",
        ContributionKind::More => "More",
        ContributionKind::Override => "Override",
    };
    let source = contribution.source.as_ref().map(|source| source.as_str());
    let node = source
        .and_then(|source| source.strip_prefix("Tree:"))
        .and_then(|id| id.parse().ok())
        .and_then(|id| data.node(NodeId::new(id)))
        .map(|node| &*node.name);
    let nullable = |value: Option<&str>| value.map_or_else(|| "null".to_owned(), text);
    let tags: Vec<String> = contribution.tags.iter().map(|tag| text(tag)).collect();
    Object::new()
        .text("term", term)
        .text("kind", kind)
        .raw(
            "value",
            &canon::encode(&CanonValue::Number(contribution.value)),
        )
        .raw("source", &nullable(source))
        .raw("sourceName", &nullable(node))
        .raw("tags", &format!("[{}]", tags.join(",")))
        .finish()
}

/// Each read of [`read_items`](crate::read_items), in order, as `[…]`: an item as
/// `{"kind":"Item","rarity":…,"name":…,"title":…,"baseName":…,"quality":…,"itemLevel":…,
/// "corrupted":…,"doubleCorrupted":…,"mirrored":…,"sanctified":…,"lines":[…]}`, where `rarity`
/// is `NORMAL`, `MAGIC`, `RARE`, `UNIQUE` or `RELIC`, `title`, `quality` and `itemLevel` may be
/// `null`, `base` is `{"type":…,"subType":…,"tags":[…]}` from `data`'s base of the item (its
/// type, sub-type or `null`, and the names of its set tags, ascending) or `null` when `data`
/// lacks it, and each of the item's active lines is `{"section":…,"text":…,"flags":[…],
/// "supported":…}`: `section` one of `Enchant`, `Rune`, `ClassRequirement`, `Implicit` and
/// `Explicit`, `flags` the line's markers by name and `supported` whether the line parsed
/// whole. Text that is not an item is `{"kind":"Unreadable","reason":…}`, `reason` naming the
/// [`ItemError`] variant, or `Other`.
#[must_use]
pub fn items_json(reads: &[Result<Item, ItemError>], data: &GameData) -> String {
    let reads: Vec<String> = reads
        .iter()
        .map(|read| match read {
            Ok(item) => item_object(item, data),
            Err(error) => Object::kind("Unreadable")
                .text("reason", unreadable(error))
                .finish(),
        })
        .collect();
    format!("[{}]", reads.join(","))
}

fn item_base(item: &Item, data: &GameData) -> String {
    let bases = data.item_bases();
    let Ok(at) = bases.binary_search_by(|base| (*base.id).cmp(&*item.base)) else {
        return "null".to_owned();
    };
    let Some(base) = bases.get(at) else {
        return "null".to_owned();
    };
    let tags: Vec<String> = base
        .tags
        .iter()
        .filter(|(_, set)| **set)
        .map(|(tag, _)| text(tag))
        .collect();
    Object::new()
        .text("type", &base.kind)
        .raw(
            "subType",
            &base
                .sub_type
                .as_deref()
                .map_or_else(|| "null".to_owned(), text),
        )
        .raw("tags", &format!("[{}]", tags.join(",")))
        .finish()
}

fn item_object(item: &Item, data: &GameData) -> String {
    let number = |value: Option<f64>| {
        value.map_or_else(
            || "null".to_owned(),
            |n| canon::encode(&CanonValue::Number(n)),
        )
    };
    let lines: Vec<String> = item
        .lines
        .iter()
        .filter(|line| line.active)
        .map(item_line)
        .collect();
    Object::kind("Item")
        .text("rarity", item.rarity.name())
        .text("name", &item.name)
        .raw(
            "title",
            &item
                .title
                .as_deref()
                .map_or_else(|| "null".to_owned(), text),
        )
        .text("baseName", &item.base_name)
        .raw("base", &item_base(item, data))
        .raw("quality", &number(item.quality))
        .raw("itemLevel", &number(item.item_level))
        .raw("corrupted", &item.state.corrupted.to_string())
        .raw("doubleCorrupted", &item.state.double_corrupted.to_string())
        .raw("mirrored", &item.state.mirrored.to_string())
        .raw("sanctified", &item.state.sanctified.to_string())
        .raw("lines", &format!("[{}]", lines.join(",")))
        .finish()
}

fn item_line(line: &ModLine) -> String {
    let section = match line.section {
        Section::Enchant => "Enchant",
        Section::Rune => "Rune",
        Section::ClassRequirement => "ClassRequirement",
        Section::Implicit => "Implicit",
        Section::Explicit => "Explicit",
    };
    let flags: Vec<String> = line.flags.iter().map(|flag| text(flag.name())).collect();
    Object::new()
        .text("section", section)
        .text("text", &line.text)
        .raw("flags", &format!("[{}]", flags.join(",")))
        .raw("supported", &line.extra.is_none().to_string())
        .finish()
}

fn unreadable(error: &ItemError) -> &'static str {
    match error {
        ItemError::TooLarge { .. } => "TooLarge",
        ItemError::TooManyLines { .. } => "TooManyLines",
        ItemError::NoBase => "NoBase",
        ItemError::Budget(_) | ItemError::Parse(tc_core::Error::BudgetExceeded(_)) => {
            "BudgetExceeded"
        }
        ItemError::Parse(_) => "ModSource",
        ItemError::UnevenRuneValues => "UnevenRuneValues",
        ItemError::UnscalableRuneMod => "UnscalableRuneMod",
        _ => "Other",
    }
}

impl Error {
    /// The error as `{"source":…,"error":{"kind":…,…}}`, where `source` is `data`, `build` or
    /// `calc` and `kind` names the variant of [`tc_data::Error`], [`BuildError`] or
    /// [`CalcError`], or is `NotBytes` with the file's `path`. A variant newer than this crate is `{"kind":"Other","message":…}`.
    #[must_use]
    pub fn to_json(&self) -> String {
        let (source, error) = match self {
            Self::Data(error) => ("data", data(error)),
            Self::NotBytes { path } => {
                ("data", Object::kind("NotBytes").text("path", path).finish())
            }
            Self::Build(error) => ("build", build(error)),
            Self::Calc(error) => ("calc", calc(error)),
        };
        Object::new()
            .text("source", source)
            .raw("error", &error)
            .finish()
    }
}

/// A JSON object, written in field order.
struct Object(Vec<String>);

impl Object {
    fn new() -> Self {
        Self(Vec::new())
    }

    fn kind(kind: &str) -> Self {
        Self::new().text("kind", kind)
    }

    fn raw(mut self, name: &str, json: &str) -> Self {
        self.0.push(format!("{}:{json}", text(name)));
        self
    }

    fn text(self, name: &str, value: &str) -> Self {
        self.raw(name, &text(value))
    }

    fn int(self, name: &str, value: impl fmt::Display) -> Self {
        self.raw(name, &value.to_string())
    }

    fn finish(self) -> String {
        format!("{{{}}}", self.0.join(","))
    }
}

/// `value` as a JSON string.
fn text(value: &str) -> String {
    canon::encode(&CanonValue::Str(value.to_owned()))
}

/// A variant this crate does not know yet, by its message, which carries no input text.
fn other(error: &dyn std::error::Error) -> String {
    Object::kind("Other")
        .text("message", &error.to_string())
        .finish()
}

fn data(error: &tc_data::Error) -> String {
    use tc_data::Error as E;
    let kind = match error {
        E::ManifestTooLarge => "ManifestTooLarge",
        E::ManifestSyntax { .. } => "ManifestSyntax",
        E::Manifest(_) => "Manifest",
        E::MissingFile { .. } => "MissingFile",
        E::Digest { .. } => "Digest",
        E::Records { .. } => "Records",
        E::Record { .. } => "Record",
        E::TreeVersion => "TreeVersion",
        E::Count { .. } => "Count",
        error => return other(error),
    };
    Object::kind(kind)
        .text("message", &error.to_string())
        .finish()
}

fn build(error: &BuildError) -> String {
    use BuildError as E;
    let limit = |kind, max: &usize| Object::kind(kind).int("max", max).finish();
    let field = |kind, element: &str, field: &str| {
        Object::kind(kind)
            .text("element", element)
            .text("field", field)
            .finish()
    };
    match error {
        E::CodeTooLarge { len, max } => Object::kind("CodeTooLarge")
            .int("len", len)
            .int("max", max)
            .finish(),
        E::Corrupt => Object::kind("Corrupt").finish(),
        E::Truncated => Object::kind("Truncated").finish(),
        E::XmlTooLarge { max } => limit("XmlTooLarge", max),
        E::OutOfMemory => Object::kind("OutOfMemory").finish(),
        E::InvalidUtf8 => Object::kind("InvalidUtf8").finish(),
        E::Xml(fault) => Object::kind("Xml")
            .text("fault", &format!("{fault:?}"))
            .finish(),
        E::TooDeep { max } => limit("TooDeep", max),
        E::TooManyElements { max } => limit("TooManyElements", max),
        E::TooManyAttributes { max } => limit("TooManyAttributes", max),
        E::FieldTooLarge { max } => limit("FieldTooLarge", max),
        E::TextTooLarge { max } => limit("TextTooLarge", max),
        E::TreeTooLarge { max } => limit("TreeTooLarge", max),
        E::NotABuild => Object::kind("NotABuild").finish(),
        E::MissingElement { element } => Object::kind("MissingElement")
            .text("element", element)
            .finish(),
        E::MissingField {
            element,
            field: name,
        } => field("MissingField", element, name),
        E::InvalidField {
            element,
            field: name,
        } => field("InvalidField", element, name),
        E::UnsupportedTreeVersion => Object::kind("UnsupportedTreeVersion").finish(),
        E::Unsupported { feature } => Object::kind("Unsupported")
            .text("feature", feature)
            .finish(),
        E::BudgetExceeded(exceeded) => budget_exceeded(exceeded),
        E::InvalidOp(fault) => Object::kind("InvalidOp")
            .text("fault", &format!("{fault:?}"))
            .finish(),
        error => other(error),
    }
}

fn calc(error: &CalcError) -> String {
    use CalcError as E;
    let stage = |kind, stage: &StageId| Object::kind(kind).text("stage", stage.name());
    match error {
        E::BudgetExceeded(exceeded) => return budget_exceeded(exceeded),
        E::ModDb { stage, .. } => Object::kind("ModDb").raw(
            "stage",
            &stage.map_or_else(|| "null".to_owned(), |stage| text(stage.name())),
        ),
        E::UndeclaredWrite { stage: id, family } => {
            stage("UndeclaredWrite", id).text("family", &family.to_string())
        }
        E::WrongKind {
            stage: id,
            stat,
            expected,
        } => stage("WrongKind", id)
            .text("stat", stat)
            .text("expected", &format!("{expected:?}")),
        E::NotANumber { stage: id, stat } => stage("NotANumber", id).text("stat", stat),
        E::Projection(_) => Object::kind("Projection"),
        E::UnknownActor { actor } => Object::kind("UnknownActor").text("actor", actor.name()),
        E::DuplicateActor { actor } => Object::kind("DuplicateActor").text("actor", actor.name()),
        E::UnknownSkill => Object::kind("UnknownSkill"),
        E::InvalidSkillId => Object::kind("InvalidSkillId"),
        E::InvalidBuild(invalid) => {
            Object::kind("InvalidBuild").raw("build", &invalid_build(invalid))
        }
        E::MissingData { table, key } => Object::kind("MissingData")
            .text("table", table)
            .text("key", key),
        E::ModSource { stage: id, .. } => stage("ModSource", id),
        E::LuaTable(_) => Object::kind("LuaTable"),
        E::Schedule { problem } => {
            Object::kind("Schedule").text("problem", &format!("{problem:?}"))
        }
        error => return other(error),
    }
    .finish()
}

/// `BudgetExceeded`, whether import or the calculation ran out: the stage and the counter.
fn budget_exceeded(exceeded: &BudgetExceeded) -> String {
    Object::kind("BudgetExceeded")
        .text("stage", exceeded.stage)
        .text("counter", &format!("{:?}", exceeded.counter))
        .finish()
}

fn invalid_build(invalid: &InvalidBuild) -> String {
    use InvalidBuild as E;
    match invalid {
        E::TreeUnavailable { version } => Object::kind("TreeUnavailable").text("version", version),
        E::UnknownClass { class } => Object::kind("UnknownClass").int("class", class),
        E::UnknownAscendancy => Object::kind("UnknownAscendancy"),
        E::InactiveSpecClass { index } => Object::kind("InactiveSpecClass").int("index", index),
        E::InactiveSpecTree { index } => Object::kind("InactiveSpecTree").int("index", index),
        invalid => return other(invalid),
    }
    .finish()
}

fn diagnostic(diagnostic: &Diagnostic) -> String {
    let object = match &diagnostic.kind {
        DiagnosticKind::Unsupported { mechanic } => {
            Object::kind("Unsupported").text("mechanic", mechanic)
        }
        DiagnosticKind::ModLine {
            origin,
            line,
            problem,
        } => Object::kind("ModLine")
            .raw("origin", &line_origin(*origin))
            .text("line", line)
            .text("problem", &format!("{problem:?}")),
        DiagnosticKind::PrunedNodes { nodes } => {
            let nodes: Vec<String> = nodes.iter().map(u32::to_string).collect();
            Object::kind("PrunedNodes").raw("nodes", &format!("[{}]", nodes.join(",")))
        }
        _ => Object::kind("Other"),
    };
    object
        .text("invocation", &diagnostic.invocation.to_string())
        .finish()
}

fn line_origin(origin: LineOrigin) -> String {
    match origin {
        LineOrigin::Custom { block } => Object::kind("Custom").int("block", block),
        LineOrigin::TreeNode { node } => Object::kind("TreeNode").int("node", node),
        LineOrigin::Item { slot } => Object::kind("Item").text("slot", slot),
        _ => Object::kind("Other"),
    }
    .finish()
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU32;

    use tc_build::{OpFault, XmlFault};
    use tc_core::budget::Counter;
    use tc_engine::{ActorRef, InvocationId, PassKind, ScheduleProblem};

    use super::*;

    #[test]
    fn to_json_writes_each_error_as_its_source_kind_and_fields() {
        let rows = [
            (
                Error::Build(BuildError::CodeTooLarge { len: 9, max: 8 }),
                r#"{"source":"build","error":{"kind":"CodeTooLarge","len":9,"max":8}}"#,
            ),
            (
                Error::Build(BuildError::InvalidOp(OpFault::NoPath)),
                r#"{"source":"build","error":{"kind":"InvalidOp","fault":"NoPath"}}"#,
            ),
            (
                Error::Build(BuildError::Xml(XmlFault::Unclosed)),
                r#"{"source":"build","error":{"kind":"Xml","fault":"Unclosed"}}"#,
            ),
            (
                Error::Build(BuildError::MissingField {
                    element: "Spec",
                    field: "nodes",
                }),
                r#"{"source":"build","error":{"kind":"MissingField","element":"Spec","field":"nodes"}}"#,
            ),
            (
                Error::Build(BuildError::BudgetExceeded(BudgetExceeded {
                    stage: "import.xml",
                    counter: Counter::XmlNodes,
                })),
                r#"{"source":"build","error":{"kind":"BudgetExceeded","stage":"import.xml","counter":"XmlNodes"}}"#,
            ),
            (
                Error::Calc(CalcError::BudgetExceeded(BudgetExceeded {
                    stage: "setup.tree",
                    counter: Counter::Memory,
                })),
                r#"{"source":"calc","error":{"kind":"BudgetExceeded","stage":"setup.tree","counter":"Memory"}}"#,
            ),
            (
                Error::Calc(CalcError::ModDb {
                    stage: None,
                    source: tc_moddb::Error::UnknownStore,
                }),
                r#"{"source":"calc","error":{"kind":"ModDb","stage":null}}"#,
            ),
            (
                Error::Calc(CalcError::InvalidBuild(InvalidBuild::UnknownClass {
                    class: 3,
                })),
                r#"{"source":"calc","error":{"kind":"InvalidBuild","build":{"kind":"UnknownClass","class":3}}}"#,
            ),
            (
                Error::Calc(CalcError::Schedule {
                    problem: ScheduleProblem::UnclosedPass,
                }),
                r#"{"source":"calc","error":{"kind":"Schedule","problem":"UnclosedPass"}}"#,
            ),
            (
                Error::NotBytes {
                    path: "tree.0123.json".to_owned(),
                },
                r#"{"source":"data","error":{"kind":"NotBytes","path":"tree.0123.json"}}"#,
            ),
            (
                Error::Data(tc_data::Error::TreeVersion),
                r#"{"source":"data","error":{"kind":"TreeVersion","message":"tree file is not of the manifest's tree version"}}"#,
            ),
        ];
        for (error, json) in rows {
            assert_eq!(error.to_json(), json, "{error:?}");
        }
    }

    #[test]
    fn unreadable_names_each_reason_text_is_not_an_item() {
        let rows = [
            (ItemError::TooLarge { max: 8 }, "TooLarge"),
            (ItemError::TooManyLines { max: 8 }, "TooManyLines"),
            (ItemError::NoBase, "NoBase"),
            (
                ItemError::Budget(BudgetExceeded {
                    stage: "item",
                    counter: Counter::Memory,
                }),
                "BudgetExceeded",
            ),
            (
                ItemError::Parse(tc_core::Error::BudgetExceeded(BudgetExceeded {
                    stage: "item",
                    counter: Counter::ParsedLines,
                })),
                "BudgetExceeded",
            ),
            (
                ItemError::Parse(tc_core::Error::IntKeyOutOfRange),
                "ModSource",
            ),
            (ItemError::UnevenRuneValues, "UnevenRuneValues"),
            (ItemError::UnscalableRuneMod, "UnscalableRuneMod"),
        ];
        for (error, reason) in rows {
            assert_eq!(unreadable(&error), reason);
        }
    }

    fn reported(kind: DiagnosticKind) -> String {
        diagnostic(&Diagnostic {
            invocation: InvocationId {
                stage: StageId::new("setup.tree"),
                actor: ActorRef::Player,
                skill: None,
                hand: None,
                pass: PassKind::Main,
                occurrence: NonZeroU32::MIN,
            },
            kind,
        })
    }

    #[test]
    fn diagnostic_writes_each_kind_with_its_fields_and_invocation() {
        let rows = [
            (
                DiagnosticKind::Unsupported {
                    mechanic: "tree.explode",
                },
                r#"{"kind":"Unsupported","mechanic":"tree.explode","invocation":"setup.tree|player|-|-|main|1"}"#,
            ),
            (
                DiagnosticKind::ModLine {
                    origin: LineOrigin::TreeNode { node: 7 },
                    line: "say \"hi\"".into(),
                    problem: tc_engine::LineProblem::PartlyParsed,
                },
                r#"{"kind":"ModLine","origin":{"kind":"TreeNode","node":7},"line":"say \"hi\"","problem":"PartlyParsed","invocation":"setup.tree|player|-|-|main|1"}"#,
            ),
            (
                DiagnosticKind::PrunedNodes {
                    nodes: Box::new([4, 2]),
                },
                r#"{"kind":"PrunedNodes","nodes":[4,2],"invocation":"setup.tree|player|-|-|main|1"}"#,
            ),
        ];
        for (kind, json) in rows {
            assert_eq!(reported(kind), json);
        }
    }
}
