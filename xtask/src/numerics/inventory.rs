//! `numerics_inventory.toml` (schema `numerics-inventory.v1`): what the scanned sources use, and
//! the coverage the corpus must give it.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context, Result, ensure};
use serde::Serialize;

use super::corpus::Corpus;
use super::operator::Operator;
use super::scan::{Findings, HELPERS, Uses};

/// The fewest corpus cases per function or operator.
const MIN_CASES: u64 = 10_000;
/// The fewest `string.format` cases per inventoried conversion.
const MIN_FORMAT_CASES: u64 = 1_000;

/// The inventory of one scan: the numeric primitives PoB's sources use at the pin, which the
/// corpus must cover. Serialised in field order, so the file is stable for `--check`.
#[derive(Debug, Serialize)]
pub(super) struct Inventory {
    /// Always `numerics-inventory.v1`.
    schema: &'static str,
    /// The PoB commit the sources were read at.
    pob_commit: String,
    /// The scanned sources, relative to PoB's `src/`, in scan order.
    files: Vec<String>,
    /// `string.format` calls whose format is not a literal; their conversions are unknown.
    dynamic_formats: u64,
    /// The primitive functions, by name.
    #[serde(rename = "function")]
    functions: Vec<FunctionEntry>,
    /// The arithmetic operators, by name.
    #[serde(rename = "operator")]
    operators: Vec<OperatorEntry>,
    /// The numeric conversions of literal `string.format` formats, by specifier.
    #[serde(rename = "format")]
    formats: Vec<FormatEntry>,
    /// Functions PoB defines itself: namespace members such as `math.average` and the rounding
    /// helpers of `Modules/Common.lua`, whose corpus is PLAN M1-04's.
    #[serde(rename = "defined")]
    defined: Vec<FunctionEntry>,
}

/// A function: how often the sources refer to it, the argument counts of its calls, and the
/// smallest count of a call whose last argument may expand.
#[derive(Debug, Serialize)]
pub(super) struct FunctionEntry {
    /// The Lua name, such as `math.floor` or `tonumber`.
    name: String,
    /// Calls, values and alias definitions that resolve to the function.
    references: u64,
    /// The exact argument counts of its calls, ascending.
    arities: Vec<usize>,
    /// The smallest argument count of a call whose last argument may expand (a call or `...`);
    /// absent if no call has one.
    #[serde(skip_serializing_if = "Option::is_none")]
    min_open_arity: Option<usize>,
}

/// An operator and how often the sources use it.
#[derive(Debug, Serialize)]
pub(super) struct OperatorEntry {
    /// The corpus name, such as `op.add`.
    name: &'static str,
    /// The Lua symbol, such as `+`.
    symbol: &'static str,
    /// 2, or 1 for unary minus.
    arity: usize,
    /// Its uses, compound assignments (`+=`) included.
    references: u64,
}

/// A numeric `string.format` conversion, as written in a literal format, and its occurrences.
/// The corpus covers each one with its own `string.format` cases.
#[derive(Debug, Serialize)]
pub(super) struct FormatEntry {
    /// The conversion with its flags, width and precision, such as `%.2f` or `%02X`.
    specifier: String,
    /// How many times it appears across all literal formats.
    references: u64,
}

impl FunctionEntry {
    /// The entry for the function `name`, from what the scan found.
    fn new(name: String, uses: Uses) -> Self {
        let Uses {
            references,
            arities,
            open_arity,
        } = uses;
        Self {
            name,
            references,
            arities: arities.into_iter().collect(),
            min_open_arity: open_arity,
        }
    }
}

impl Inventory {
    /// Builds the inventory from the scan of `files` at `commit`. Functions the sources define
    /// themselves go to `defined` instead of `function`, with their uses.
    ///
    /// # Errors
    ///
    /// Fails if a helper of [`HELPERS`] is not defined in the sources.
    pub(super) fn new(
        commit: &str,
        files: Vec<String>,
        findings: Findings,
        operators: BTreeMap<Operator, u64>,
    ) -> Result<Self> {
        let Findings {
            mut functions,
            defined,
            formats,
            dynamic_formats,
        } = findings;
        let missing: Vec<_> = HELPERS
            .iter()
            .filter(|helper| !defined.contains(**helper))
            .collect();
        ensure!(
            missing.is_empty(),
            "helpers not defined in the sources: {missing:?}"
        );
        let defined = defined
            .into_iter()
            .map(|name| {
                let uses = functions.remove(&name).unwrap_or_default();
                FunctionEntry::new(name, uses)
            })
            .collect();
        Ok(Self {
            schema: "numerics-inventory.v1",
            pob_commit: commit.to_owned(),
            files,
            dynamic_formats,
            functions: functions
                .into_iter()
                .map(|(name, uses)| FunctionEntry::new(name, uses))
                .collect(),
            operators: operators
                .into_iter()
                .map(|(op, references)| OperatorEntry {
                    name: op.name(),
                    symbol: op.symbol(),
                    arity: op.arity(),
                    references,
                })
                .collect(),
            formats: formats
                .into_iter()
                .map(|(specifier, references)| FormatEntry {
                    specifier,
                    references,
                })
                .collect(),
            defined,
        })
    }

    /// The file's text, with its generated-file header.
    pub(super) fn to_toml(&self) -> Result<String> {
        let body = toml::to_string(self).context("serialising the inventory")?;
        Ok(format!(
            "# Generated by `cargo xtask numerics-scan`; do not edit.\n{body}"
        ))
    }

    /// The names the corpus may hold one file each for: every function, operator and defined
    /// helper. [`Inventory::check`] says which files it must hold.
    pub(super) fn names(&self) -> BTreeSet<String> {
        let functions = self.functions.iter().chain(&self.defined);
        functions
            .map(|f| f.name.clone())
            .chain(self.operators.iter().map(|op| op.name.to_owned()))
            .collect()
    }

    /// The entry counts, for the command's output.
    pub(super) fn summary(&self) -> String {
        format!(
            "{} functions, {} operators, {} format conversions, {} defined",
            self.functions.len(),
            self.operators.len(),
            self.formats.len(),
            self.defined.len()
        )
    }

    /// Fails unless every function, and every defined helper the sources call, has at least
    /// [`MIN_CASES`] cases, a case for each of its call arities and one for its smallest open
    /// arity or more (except `string.format`, whose argument count follows its format and is
    /// covered per conversion); every operator has at least
    /// [`MIN_CASES`] cases of its arity; and every format conversion has at least
    /// [`MIN_FORMAT_CASES`] `string.format` cases.
    pub(super) fn check(&self, corpus: &Corpus) -> Result<()> {
        let mut missing = Vec::new();
        let called = self.defined.iter().filter(|f| f.references > 0);
        let functions = self.functions.iter().chain(called).map(|f| {
            if f.name == "string.format" {
                return (f.name.as_str(), Vec::new());
            }
            let open = f.min_open_arity.map(|n| (n, usize::MAX));
            let exact = f.arities.iter().map(|n| (*n, *n));
            (f.name.as_str(), exact.chain(open).collect::<Vec<_>>())
        });
        let operators = self
            .operators
            .iter()
            .map(|op| (op.name, vec![(op.arity, op.arity)]));
        for (name, ranges) in functions.chain(operators) {
            let cases = corpus.cases.get(name);
            let total: u64 = cases.map_or(0, |c| c.values().sum());
            if total < MIN_CASES {
                missing.push(format!("{name}: {total} cases, want at least {MIN_CASES}"));
            }
            for (low, high) in ranges {
                if cases.is_none_or(|c| c.range(low..=high).next().is_none()) {
                    missing.push(format!("{name}: no case with {low} argument(s)"));
                }
            }
        }
        for format in &self.formats {
            let count = corpus.formats.get(&format.specifier).copied().unwrap_or(0);
            if count < MIN_FORMAT_CASES {
                missing.push(format!(
                    "string.format {:?}: {count} cases, want at least {MIN_FORMAT_CASES}",
                    format.specifier
                ));
            }
        }
        ensure!(
            missing.is_empty(),
            "the corpus misses inventoried primitives:\n  {}",
            missing.join("\n  ")
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inventory() -> Inventory {
        Inventory {
            schema: "numerics-inventory.v1",
            pob_commit: String::new(),
            files: Vec::new(),
            dynamic_formats: 0,
            functions: vec![FunctionEntry {
                name: "math.max".to_owned(),
                references: 1,
                arities: vec![2],
                min_open_arity: Some(3),
            }],
            operators: vec![OperatorEntry {
                name: "op.unm",
                symbol: "-",
                arity: 1,
                references: 1,
            }],
            formats: vec![FormatEntry {
                specifier: "%.2f".to_owned(),
                references: 1,
            }],
            defined: vec![
                FunctionEntry {
                    name: "round".to_owned(),
                    references: 1,
                    arities: vec![1, 2],
                    min_open_arity: None,
                },
                FunctionEntry {
                    name: "triangular".to_owned(),
                    references: 0,
                    arities: Vec::new(),
                    min_open_arity: None,
                },
            ],
        }
    }

    type Rows<'a> = &'a [(&'a str, usize, u64)];

    fn corpus(rows: Rows<'_>, format_cases: u64) -> Corpus {
        let mut corpus = Corpus::default();
        for (name, arity, count) in rows {
            corpus
                .cases
                .entry((*name).to_owned())
                .or_default()
                .insert(*arity, *count);
        }
        corpus.formats.insert("%.2f".to_owned(), format_cases);
        corpus
    }

    const FULL: Rows<'static> = &[
        ("math.max", 2, 5_000),
        ("math.max", 8, 5_000),
        ("op.unm", 1, 10_000),
        ("round", 1, 5_000),
        ("round", 2, 5_000),
    ];

    #[test]
    fn names_include_every_defined_helper_called_or_not() {
        let names = inventory().names();
        let want = ["math.max", "op.unm", "round", "triangular"];
        assert_eq!(names, want.map(str::to_owned).into());
    }

    #[test]
    fn check_every_name_arity_conversion_and_case_count_covered_passes() {
        assert!(inventory().check(&corpus(FULL, 1_000)).is_ok());
    }

    #[test]
    fn check_gaps_in_the_corpus_are_each_reported() {
        let cases: [(&str, Rows<'_>, u64, &str); 7] = [
            (
                "missing operator",
                &[("math.max", 2, 5_000), ("math.max", 3, 5_000)],
                1_000,
                "op.unm: 0 cases",
            ),
            ("missing called helper", &FULL[..3], 1_000, "round: 0 cases"),
            (
                "missing arity of a called helper",
                &[
                    ("math.max", 2, 10_000),
                    ("math.max", 3, 10_000),
                    ("op.unm", 1, 10_000),
                    ("round", 1, 10_000),
                ],
                1_000,
                "round: no case with 2 argument(s)",
            ),
            (
                "too few cases",
                &[
                    ("math.max", 2, 5_000),
                    ("math.max", 3, 4_999),
                    ("op.unm", 1, 10_000),
                ],
                1_000,
                "math.max: 9999 cases",
            ),
            (
                "missing exact arity",
                &[("math.max", 3, 10_000), ("op.unm", 1, 10_000)],
                1_000,
                "math.max: no case with 2 argument(s)",
            ),
            (
                "open arity below its minimum",
                &[
                    ("math.max", 1, 5_000),
                    ("math.max", 2, 5_000),
                    ("op.unm", 1, 10_000),
                ],
                1_000,
                "math.max: no case with 3 argument(s)",
            ),
            (
                "too few cases of a conversion",
                FULL,
                999,
                "string.format \"%.2f\": 999 cases",
            ),
        ];
        for (why, rows, format_cases, want) in cases {
            let err = inventory()
                .check(&corpus(rows, format_cases))
                .unwrap_err()
                .to_string();
            assert!(err.contains(want), "{why}: {err}");
        }
    }

    #[test]
    fn check_string_format_is_covered_by_conversion_not_by_argument_count() {
        let mut inventory = inventory();
        inventory.functions.push(FunctionEntry {
            name: "string.format".to_owned(),
            references: 1,
            arities: vec![3],
            min_open_arity: Some(5),
        });
        let mut rows = FULL.to_vec();
        rows.push(("string.format", 2, 10_000));
        assert!(inventory.check(&corpus(&rows, 1_000)).is_ok());
    }

    #[test]
    fn new_helper_missing_from_the_sources_is_an_error() {
        let err = Inventory::new("", Vec::new(), Findings::default(), BTreeMap::new())
            .unwrap_err()
            .to_string();
        assert!(err.contains("round"), "{err}");
    }

    #[test]
    fn new_defined_functions_move_to_their_own_section_with_their_uses() {
        let mut findings = Findings {
            defined: HELPERS.iter().map(|h| (*h).to_owned()).collect(),
            ..Findings::default()
        };
        findings.functions.insert(
            "round".to_owned(),
            Uses {
                references: 3,
                ..Uses::default()
            },
        );
        findings
            .functions
            .insert("math.floor".to_owned(), Uses::default());
        let inventory = Inventory::new("", Vec::new(), findings, BTreeMap::new()).unwrap();
        let functions: Vec<_> = inventory
            .functions
            .iter()
            .map(|f| f.name.as_str())
            .collect();
        assert_eq!(functions, ["math.floor"]);
        let round = inventory
            .defined
            .iter()
            .find(|f| f.name == "round")
            .unwrap();
        assert_eq!(round.references, 3);
        assert_eq!(inventory.defined.len(), HELPERS.len());
    }
}
