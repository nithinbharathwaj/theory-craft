//! `crates/core/stats/outputs.toml` (schema `outputs.v1`), read strictly and resolved into the
//! names and Rust identifiers the generator writes.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context, Result, ensure};
use serde::Deserialize;

/// The file as written.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SpecFile {
    schema: String,
    #[serde(default)]
    dimensions: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    names: NamesFile,
    #[serde(rename = "family")]
    families: Vec<FamilyFile>,
    #[serde(rename = "collection", default)]
    collections: Vec<CollectionFile>,
    #[serde(rename = "table", default)]
    tables: Vec<Table>,
}

/// The declared mod stat and variable names.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct NamesFile {
    #[serde(default)]
    stats: Vec<String>,
    #[serde(default)]
    vars: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct FamilyFile {
    name: String,
    scope: Scope,
    #[serde(default)]
    numbers: Vec<String>,
    #[serde(default)]
    flags: Vec<String>,
    #[serde(default)]
    labels: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "shape", rename_all = "lowercase", deny_unknown_fields)]
enum CollectionFile {
    List {
        name: String,
        pob: String,
        order: Order,
        closed: bool,
        identity: Vec<String>,
        fields: Vec<FieldFile>,
    },
    Keyed {
        name: String,
        keys: Vec<String>,
        closed: bool,
    },
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct FieldFile {
    pob: String,
    #[serde(rename = "type")]
    ty: FieldType,
    #[serde(default)]
    optional: bool,
}

/// How a list collection orders its entries. PoB's insertion order is the only rule so far.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Order {
    Insertion,
}

/// Where a scalar stat lives in an actor's output.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Scope {
    /// The actor's output table, `/<name>`.
    Actor,
    /// Each table of the keyed collection, `/<key>/<name>`.
    Hand,
}

impl Scope {
    /// The generated enum of the scope's stats.
    pub(super) fn enum_name(self) -> &'static str {
        match self {
            Self::Actor => "OutStat",
            Self::Hand => "HandStat",
        }
    }
}

/// The Lua type of a scalar stat.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Number,
    Bool,
    /// A Lua number or string.
    Label,
}

/// The Lua type of a collection field.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum FieldType {
    Number,
    String,
}

/// A table prefix that holds no typed value.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Table {
    pub(super) pob: String,
    pub(super) closed: bool,
}

/// One scalar stat.
#[derive(Debug)]
pub(super) struct Stat {
    pub(super) pob: String,
    pub(super) ident: String,
    pub(super) family: String,
    pub(super) kind: Kind,
}

/// One field of a list collection's entries.
#[derive(Debug)]
pub(super) struct Field {
    pub(super) pob: String,
    pub(super) ident: String,
    pub(super) ty: FieldType,
    pub(super) optional: bool,
}

/// A list collection: a PoB array of entries in insertion order.
#[derive(Debug)]
pub(super) struct List {
    pub(super) ident: String,
    pub(super) pob: String,
    pub(super) closed: bool,
    pub(super) fields: Vec<Field>,
    /// Indices into `fields`, in declaration order.
    pub(super) identity: Vec<usize>,
}

/// A keyed collection: one table per key, holding the hand stats.
#[derive(Debug)]
pub(super) struct Keyed {
    pub(super) ident: String,
    /// PoB's key and its variant.
    pub(super) keys: Vec<(String, String)>,
    pub(super) closed: bool,
}

/// A declared name of an interned namespace and its constant.
#[derive(Debug)]
pub(super) struct Declared {
    pub(super) pob: String,
    /// The SCREAMING_SNAKE_CASE constant.
    pub(super) ident: String,
}

/// The resolved specification.
#[derive(Debug)]
pub(super) struct Spec {
    /// The declared names of `StatId` and of `VarId`, each in declaration order.
    pub(super) names: [(&'static str, Vec<Declared>); 2],
    /// The output families: the declared families, then one per list collection.
    pub(super) families: Vec<String>,
    /// The stats of each scope, in declaration order.
    pub(super) stats: Vec<(Scope, Vec<Stat>)>,
    pub(super) lists: Vec<List>,
    pub(super) keyed: Vec<Keyed>,
    pub(super) tables: Vec<Table>,
}

const SCHEMA: &str = "outputs.v1";
const SCOPES: [Scope; 2] = [Scope::Actor, Scope::Hand];

/// Reads and checks `text`.
pub(super) fn parse(text: &str) -> Result<Spec> {
    let file: SpecFile = toml::from_str(text).context("parsing")?;
    ensure!(
        file.schema == SCHEMA,
        "schema is {:?}, not {SCHEMA:?}",
        file.schema
    );
    for (name, values) in &file.dimensions {
        ensure!(!values.is_empty(), "dimension {name} is empty");
        unique(values.iter().map(String::as_str)).with_context(|| format!("dimension {name}"))?;
    }
    let stats = SCOPES
        .iter()
        .map(|&scope| Ok((scope, scope_stats(&file, scope)?)))
        .collect::<Result<Vec<_>>>()?;
    let lists = file
        .collections
        .iter()
        .filter_map(list)
        .collect::<Result<Vec<_>>>()?;
    let keyed = file
        .collections
        .iter()
        .filter_map(keyed)
        .collect::<Result<Vec<_>>>()?;
    let families = file
        .families
        .iter()
        .map(|family| &family.name)
        .chain(lists.iter().map(|list| &list.ident))
        .map(|name| {
            ensure!(
                upper_camel(name)? == *name,
                "{name:?} is not UpperCamelCase"
            );
            Ok(name.clone())
        })
        .collect::<Result<Vec<_>>>()?;
    unique(families.iter().map(String::as_str)).context("family and list collection names")?;
    let names = [("StatId", &file.names.stats), ("VarId", &file.names.vars)].map(|(ty, list)| {
        declared(list, &file.dimensions)
            .with_context(|| format!("names of {ty}"))
            .map(|declared| (ty, declared))
    });
    let [stat_ids, var_ids] = names;
    let spec = Spec {
        names: [stat_ids?, var_ids?],
        families,
        stats,
        lists,
        keyed,
        tables: file.tables,
    };
    check_scopes(&spec)?;
    check_prefixes(&spec)?;
    Ok(spec)
}

/// The stats of every family of `scope`, templates expanded.
fn scope_stats(file: &SpecFile, scope: Scope) -> Result<Vec<Stat>> {
    let mut stats = Vec::new();
    for family in file.families.iter().filter(|family| family.scope == scope) {
        ensure!(
            !family.numbers.is_empty() || !family.flags.is_empty() || !family.labels.is_empty(),
            "family {} declares no stat",
            family.name
        );
        ensure!(
            scope == Scope::Actor || family.labels.is_empty(),
            "family {} declares labels in a hand table, which holds only numbers",
            family.name
        );
        let kinds = [
            (Kind::Number, &family.numbers),
            (Kind::Bool, &family.flags),
            (Kind::Label, &family.labels),
        ];
        for (kind, templates) in kinds {
            for template in templates {
                for pob in expand(template, &file.dimensions)
                    .with_context(|| format!("family {}", family.name))?
                {
                    let ident = upper_camel(&pob)?;
                    let family = family.name.clone();
                    stats.push(Stat {
                        pob,
                        ident,
                        family,
                        kind,
                    });
                }
            }
        }
    }
    let enum_name = scope.enum_name();
    unique(stats.iter().map(|stat| stat.pob.as_str())).context(enum_name)?;
    unique(stats.iter().map(|stat| stat.ident.as_str())).context(enum_name)?;
    Ok(stats)
}

fn list(collection: &CollectionFile) -> Option<Result<List>> {
    let CollectionFile::List {
        name,
        pob,
        order: Order::Insertion,
        closed,
        identity,
        fields,
    } = collection
    else {
        return None;
    };
    let resolve = || {
        let fields = fields
            .iter()
            .map(|field| {
                Ok(Field {
                    pob: field.pob.clone(),
                    ident: snake(&field.pob)?,
                    ty: field.ty,
                    optional: field.optional,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        ensure!(!fields.is_empty(), "no fields");
        unique(fields.iter().map(|field| field.pob.as_str()))?;
        unique(fields.iter().map(|field| field.ident.as_str()))?;
        ensure!(!identity.is_empty(), "identity is empty");
        unique(identity.iter().map(String::as_str)).context("identity")?;
        let identity = identity
            .iter()
            .map(|name| {
                fields
                    .iter()
                    .position(|field| field.pob == *name)
                    .with_context(|| format!("identity field {name:?} is not a field"))
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(List {
            ident: upper_camel(name)?,
            pob: key(pob)?,
            closed: *closed,
            fields,
            identity: identity
                .into_iter()
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect(),
        })
    };
    Some(resolve().with_context(|| format!("collection {name}")))
}

fn keyed(collection: &CollectionFile) -> Option<Result<Keyed>> {
    let CollectionFile::Keyed { name, keys, closed } = collection else {
        return None;
    };
    let resolve = || {
        ensure!(!keys.is_empty(), "no keys");
        let keys = keys
            .iter()
            .map(|pob| Ok((key(pob)?, upper_camel(pob)?)))
            .collect::<Result<Vec<_>>>()?;
        unique(keys.iter().map(|(_, ident)| ident.as_str()))?;
        Ok(Keyed {
            ident: upper_camel(name)?,
            keys,
            closed: *closed,
        })
    };
    Some(resolve().with_context(|| format!("collection {name}")))
}

/// The hand stats live in exactly one keyed collection, which exists only for them.
fn check_scopes(spec: &Spec) -> Result<()> {
    let hand = spec.stats.iter().filter(|(scope, _)| *scope == Scope::Hand);
    let expected = usize::from(hand.flat_map(|(_, stats)| stats).next().is_some());
    let holders = spec.keyed.len();
    ensure!(
        holders == expected,
        "{holders} keyed collections hold the hand stats, not {expected}"
    );
    Ok(())
}

/// Every table prefix is declared once and is not also an actor stat.
fn check_prefixes(spec: &Spec) -> Result<()> {
    let prefixes: Vec<&str> = prefixes(spec).map(|(key, _)| key).collect();
    unique(prefixes.iter().copied()).context("table prefixes")?;
    for table in &spec.tables {
        key(&table.pob)?;
    }
    let actor = spec
        .stats
        .iter()
        .filter(|(scope, _)| *scope == Scope::Actor);
    for stat in actor.flat_map(|(_, stats)| stats) {
        ensure!(
            !prefixes.contains(&stat.pob.as_str()),
            "{} is both a stat and a table prefix",
            stat.pob
        );
    }
    Ok(())
}

/// Every table prefix with whether it is closed, in declaration order.
pub(super) fn prefixes(spec: &Spec) -> impl Iterator<Item = (&str, bool)> {
    let lists = spec
        .lists
        .iter()
        .map(|list| (list.pob.as_str(), list.closed));
    let keyed = spec.keyed.iter().flat_map(|keyed| {
        keyed
            .keys
            .iter()
            .map(|(key, _)| (key.as_str(), keyed.closed))
    });
    let tables = spec
        .tables
        .iter()
        .map(|table| (table.pob.as_str(), table.closed));
    lists.chain(keyed).chain(tables)
}

/// The names `templates` expand to, each with its constant.
fn declared(
    templates: &[String],
    dimensions: &BTreeMap<String, Vec<String>>,
) -> Result<Vec<Declared>> {
    let mut names = Vec::new();
    for template in templates {
        for pob in expand(template, dimensions)? {
            let ident = screaming(&pob)?;
            names.push(Declared { pob, ident });
        }
    }
    unique(names.iter().map(|name| name.pob.as_str()))?;
    unique(names.iter().map(|name| name.ident.as_str()))?;
    Ok(names)
}

/// The names `template` expands to: itself, or one per value of its one `{dimension}`.
fn expand(template: &str, dimensions: &BTreeMap<String, Vec<String>>) -> Result<Vec<String>> {
    let Some((head, rest)) = template.split_once('{') else {
        ensure!(!template.contains('}'), "{template:?} has an unopened `}}`");
        return Ok(vec![template.to_owned()]);
    };
    let (dimension, tail) = rest
        .split_once('}')
        .with_context(|| format!("{template:?} has an unclosed `{{`"))?;
    ensure!(
        !tail.contains(['{', '}']),
        "{template:?} has more than one placeholder"
    );
    let values = dimensions
        .get(dimension)
        .with_context(|| format!("{template:?} names an unknown dimension"))?;
    Ok(values
        .iter()
        .map(|value| format!("{head}{value}{tail}"))
        .collect())
}

/// A PoB table key the generator accepts: ASCII letters, digits, `_` and `:`, starting with a
/// letter, with single spaces between them as in PoB's slot names (`ArmourOnBody Armour`). Such
/// a key is the same string in a typed path and in Rust source.
fn key(pob: &str) -> Result<String> {
    ensure!(
        pob.starts_with(|c: char| c.is_ascii_alphabetic())
            && pob.split(' ').all(|word| {
                !word.is_empty()
                    && word
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || "_:".contains(c))
            }),
        "{pob:?} is not a letter followed by letters, digits, `_`, `:` or single inner spaces"
    );
    Ok(pob.to_owned())
}

/// The UpperCamelCase identifier of `pob`: its alphanumeric runs, each starting upper case.
fn upper_camel(pob: &str) -> Result<String> {
    key(pob)?;
    let ident: String = pob
        .split(|c: char| !c.is_ascii_alphanumeric())
        .flat_map(|run| {
            let mut chars = run.chars();
            chars
                .next()
                .map(|first| first.to_ascii_uppercase())
                .into_iter()
                .chain(chars)
        })
        .collect();
    ensure!(
        ident != "Self",
        "{pob:?} gives the reserved identifier Self"
    );
    Ok(ident)
}

/// The SCREAMING_SNAKE_CASE constant of `pob`: a word starts at each upper-case letter after a
/// lower-case letter or digit, and at the last upper-case letter of a run before a lower-case one.
fn screaming(pob: &str) -> Result<String> {
    key(pob)?;
    let chars: Vec<char> = pob.chars().collect();
    let mut ident = String::new();
    for (at, &c) in chars.iter().enumerate() {
        let prev = at.checked_sub(1).and_then(|at| chars.get(at));
        let next = chars.get(at + 1);
        let starts_word = c.is_ascii_uppercase()
            && prev.is_some_and(|p| {
                p.is_ascii_lowercase()
                    || p.is_ascii_digit()
                    || p.is_ascii_uppercase() && next.is_some_and(char::is_ascii_lowercase)
            });
        if starts_word || !c.is_ascii_alphanumeric() {
            ident.push('_');
        }
        if c.is_ascii_alphanumeric() {
            ident.push(c.to_ascii_uppercase());
        }
    }
    Ok(ident)
}

/// The snake_case identifier of the camelCase field `pob`. A keyword fails to compile.
fn snake(pob: &str) -> Result<String> {
    ensure!(
        pob.starts_with(|c: char| c.is_ascii_lowercase())
            && pob.chars().all(|c| c.is_ascii_alphanumeric()),
        "field {pob:?} is not camelCase"
    );
    let mut ident = String::new();
    for c in pob.chars() {
        if c.is_ascii_uppercase() {
            ident.push('_');
        }
        ident.push(c.to_ascii_lowercase());
    }
    Ok(ident)
}

/// Fails naming the first value of `values` that repeats.
fn unique<'a>(values: impl IntoIterator<Item = &'a str>) -> Result<()> {
    let mut seen = BTreeSet::new();
    for value in values {
        ensure!(seen.insert(value), "{value:?} is declared twice");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINIMAL: &str = r#"
schema = "outputs.v1"
[dimensions]
element = ["Fire", "Cold"]
slot = ["Body Armour"]
[names]
stats = ["{element}ResistMax", "CappingES"]
vars = ["FullLife"]
[[family]]
name = "Resists"
scope = "actor"
numbers = ["{element}Resist", "Gear:Armour", "ArmourOn{slot}"]
flags = ["LifeHasOverride"]
labels = ["ChainMaxString"]
[[family]]
name = "HandHits"
scope = "hand"
numbers = ["allMult"]
[[collection]]
name = "SkillDps"
shape = "list"
pob = "SkillDPS"
order = "insertion"
closed = true
identity = ["name"]
fields = [{ pob = "name", type = "string" }, { pob = "skillPart", type = "string", optional = true }]
[[collection]]
name = "Hand"
shape = "keyed"
keys = ["MainHand", "OffHand"]
closed = false
[[table]]
pob = "Minion"
closed = true
"#;

    fn error(text: &str) -> String {
        format!("{:#}", parse(text).unwrap_err())
    }

    #[test]
    fn parse_expands_templates_in_dimension_order_and_derives_identifiers() {
        let spec = parse(MINIMAL).unwrap();
        let (scope, actor) = &spec.stats[0];
        assert_eq!(*scope, Scope::Actor);
        let names: Vec<(&str, &str, Kind)> = actor
            .iter()
            .map(|stat| (stat.pob.as_str(), stat.ident.as_str(), stat.kind))
            .collect();
        assert_eq!(
            names,
            [
                ("FireResist", "FireResist", Kind::Number),
                ("ColdResist", "ColdResist", Kind::Number),
                ("Gear:Armour", "GearArmour", Kind::Number),
                ("ArmourOnBody Armour", "ArmourOnBodyArmour", Kind::Number),
                ("LifeHasOverride", "LifeHasOverride", Kind::Bool),
                ("ChainMaxString", "ChainMaxString", Kind::Label),
            ]
        );
        assert_eq!(spec.stats[1].1[0].ident, "AllMult");
        let [(stat_ty, stat_ids), (var_ty, var_ids)] = &spec.names;
        let consts = |names: &[Declared]| -> Vec<(String, String)> {
            names
                .iter()
                .map(|name| (name.pob.clone(), name.ident.clone()))
                .collect()
        };
        assert_eq!((*stat_ty, *var_ty), ("StatId", "VarId"));
        assert_eq!(
            consts(stat_ids),
            [
                ("FireResistMax".to_owned(), "FIRE_RESIST_MAX".to_owned()),
                ("ColdResistMax".to_owned(), "COLD_RESIST_MAX".to_owned()),
                ("CappingES".to_owned(), "CAPPING_ES".to_owned()),
            ]
        );
        assert_eq!(
            consts(var_ids),
            [("FullLife".to_owned(), "FULL_LIFE".to_owned())]
        );
        assert_eq!(spec.families, ["Resists", "HandHits", "SkillDps"]);
        assert_eq!(spec.lists[0].fields[1].ident, "skill_part");
        let prefixes: Vec<_> = prefixes(&spec).collect();
        assert_eq!(
            prefixes,
            [
                ("SkillDPS", true),
                ("MainHand", false),
                ("OffHand", false),
                ("Minion", true)
            ]
        );
    }

    /// Edits of [`MINIMAL`] (replace the first `.0` with `.1`) and the error each must give.
    #[rustfmt::skip]
    const MALFORMED: &[(&str, &str, &str)] = &[
        ("= \"outputs.v1\"", "= \"outputs.v2\"", "not \"outputs.v1\""),
        ("[\"allMult\"]", "[\"allMult\"]\nextra = 1", "unknown field"),
        ("[\"Fire\", \"Cold\"]", "[]", "dimension element is empty"),
        ("[\"FullLife\"]", "[\"FullLife\", \"FullLife\"]", "names of VarId"),
        ("[\"FullLife\"]", "[\"Full_Life\", \"FullLife\"]", "\"FULL_LIFE\" is declared twice"),
        ("\"CappingES\"", "\"{pool}Max\"", "names of StatId"),
        ("[\"Fire\", \"Cold\"]", "[\"Fire\", \"Fire\"]", "declared twice"),
        ("\"Gear:Armour\"", "\"{pool}Armour\"", "unknown dimension"),
        ("\"Gear:Armour\"", "\"Gear}Armour\"", "unopened"),
        ("\"Gear:Armour\"", "\"1Armour\"", "not a letter followed by"),
        ("\"Gear:Armour\"", "\"{element}{element}\"", "more than one placeholder"),
        ("\"Gear:Armour\"", "\"Gear{Armour\"", "unclosed"),
        ("\"Gear:Armour\"", "\"Gear/Armour\"", "not a letter followed by"),
        ("\"Gear:Armour\"", "\"Gear  Armour\"", "not a letter followed by"),
        ("\"Gear:Armour\"", "\"Gear \"", "not a letter followed by"),
        ("\"Gear:Armour\"", "\"FireResist\"", "declared twice"),
        ("\"Gear:Armour\"", "\"Gear_Armour\", \"GearArmour\"", "declared twice"),
        ("\"Gear:Armour\"", "\"Self\"", "reserved identifier"),
        ("[\"ChainMaxString\"]", "[\"FireResist\"]", "declared twice"),
        ("[\"allMult\"]", "[\"allMult\"]\nlabels = [\"ForkCountString\"]", "declares labels in a hand table"),
        ("identity = [\"name\"]", "identity = [\"dps\"]", "is not a field"),
        ("identity = [\"name\"]", "identity = []", "identity is empty"),
        ("pob = \"skillPart\"", "pob = \"skill_part\"", "not camelCase"),
        ("name = \"HandHits\"", "name = \"Resists\"", "declared twice"),
        ("name = \"HandHits\"", "name = \"handHits\"", "not UpperCamelCase"),
        ("keys = [\"MainHand\", \"OffHand\"]", "keys = []", "no keys"),
        ("pob = \"Minion\"", "pob = \"MainHand\"", "declared twice"),
        ("pob = \"Minion\"", "pob = \"FireResist\"", "both a stat and a table prefix"),
        ("order = \"insertion\"", "order = \"sorted\"", "unknown variant"),
    ];

    #[test]
    fn parse_rejects_each_malformed_declaration() {
        for (from, to, message) in MALFORMED {
            assert!(MINIMAL.contains(from), "{from}");
            let err = error(&MINIMAL.replacen(from, to, 1));
            assert!(err.contains(message), "{to}: {err}");
        }
    }

    #[test]
    fn screaming_splits_words_at_case_changes_and_acronyms() {
        let cases = [
            ("Str", "STR"),
            ("EnergyShieldRecoveryCap", "ENERGY_SHIELD_RECOVERY_CAP"),
            ("ESRecovery", "ES_RECOVERY"),
            ("Over75Cap", "OVER75_CAP"),
            ("Gear:Ward", "GEAR_WARD"),
            ("allMult", "ALL_MULT"),
        ];
        for (pob, ident) in cases {
            assert_eq!(screaming(pob).unwrap(), ident, "{pob}");
        }
    }

    #[test]
    fn parse_requires_one_keyed_collection_per_hand_scope_with_stats() {
        let without = MINIMAL
            .split("[[collection]]\nname = \"Hand\"")
            .next()
            .unwrap()
            .to_owned();
        assert!(error(&without).contains("0 keyed collections hold the hand stats, not 1"));
        let empty_family = MINIMAL.replacen("[\"allMult\"]", "[]", 1);
        assert!(error(&empty_family).contains("declares no stat"));
    }
}
