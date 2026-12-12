//! `plan.json`: the run identity, the selected items and the staged inputs. These serde types
//! are its schema (`plan.v1`).

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use super::identity::RunIdentity;
use super::{check_hex, check_id, check_rel_path, parse_capped};
use crate::Error;

/// The largest `plan.json` accepted.
pub const PLAN_CAP: u64 = 16 << 20;

/// What `plan` decided: the identity, the items to evaluate and the files to mount at `/in`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    /// The schema version.
    pub schema: PlanSchema,
    /// The run this plan belongs to.
    pub identity: RunIdentity,
    /// The selected items, in evaluation order.
    pub items: Vec<PlanItem>,
    /// Every staged file with its sha256.
    pub files: Vec<StagedFile>,
    /// The sha256 of `proposed.json` beside `plan.json`: the PR side's expected results and
    /// scoring files, which `evaluate` reads and the candidate never sees.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proposed: Option<String>,
}

/// The `plan.json` schema versions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlanSchema {
    /// `plan.v1`.
    #[serde(rename = "plan.v1")]
    V1,
}

/// One item the candidate evaluates.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlanItem {
    /// Unique item id.
    pub id: String,
    /// The named run (design note §9.6).
    pub run: RunName,
    /// The eval kind, one of BASE's `kinds.toml`.
    pub kind: String,
    /// The input, a staged file path relative to `/in`.
    pub input: String,
    /// The game data directory the item is evaluated with, relative to `/in`: a staged
    /// directory holding `manifest.json`. Only kinds that read game data have one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<String>,
}

/// The two named runs of design note §9.6.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RunName {
    /// BASE inputs, data, goldens and inventory.
    Regression,
    /// The PR's validated inputs, data, goldens and inventory.
    Proposed,
}

/// A staged input file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StagedFile {
    /// Path relative to the staging root.
    pub path: String,
    /// Lowercase hex sha256 of its content.
    pub sha256: String,
}

impl Plan {
    /// Parses and validates `plan.json` bytes, which come from an artifact and are untrusted.
    pub fn parse(bytes: &[u8]) -> Result<Self, Error> {
        let plan: Self = parse_capped("plan.json", bytes, PLAN_CAP)?;
        plan.validate()?;
        Ok(plan)
    }

    fn validate(&self) -> Result<(), Error> {
        self.identity.validate()?;
        if let Some(proposed) = &self.proposed {
            check_hex("proposed sha256", proposed, 64)?;
        }
        let mut paths = BTreeSet::new();
        for file in &self.files {
            check_rel_path("file path", &file.path)?;
            check_hex("file sha256", &file.sha256, 64)?;
            if !paths.insert(file.path.as_str()) {
                return Err(Error::invalid("duplicate file", &file.path));
            }
        }
        let mut ids = BTreeSet::new();
        for item in &self.items {
            check_id("item id", &item.id)?;
            check_id("item kind", &item.kind)?;
            if !ids.insert(item.id.as_str()) {
                return Err(Error::invalid("duplicate item", &item.id));
            }
            if !paths.contains(item.input.as_str()) {
                return Err(Error::invalid("unstaged item input", &item.input));
            }
            if let Some(data) = &item.data {
                check_rel_path("item data", data)?;
                if !paths.contains(format!("{data}/manifest.json").as_str()) {
                    return Err(Error::invalid("unstaged item data", data));
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::driver::identity::tests::identity;
    use crate::driver::sha256_hex;

    pub(crate) fn plan() -> Plan {
        let item = |id: &str| PlanItem {
            id: id.to_owned(),
            run: RunName::Regression,
            kind: "selftest".to_owned(),
            input: "in/x.json".to_owned(),
            data: None,
        };
        Plan {
            schema: PlanSchema::V1,
            identity: identity(),
            items: vec![item("a"), item("b")],
            files: vec![StagedFile {
                path: "in/x.json".to_owned(),
                sha256: sha256_hex(b"{}"),
            }],
            proposed: None,
        }
    }

    #[test]
    fn a_valid_plan_round_trips() {
        let bytes = serde_json::to_vec(&plan()).unwrap();
        assert!(String::from_utf8_lossy(&bytes).contains(r#""schema":"plan.v1""#));
        assert!(!String::from_utf8_lossy(&bytes).contains("data"));
        assert_eq!(Plan::parse(&bytes).unwrap(), plan());
    }

    #[test]
    fn plan_parse_item_data_with_a_staged_manifest_round_trips() {
        let mut with_data = plan();
        with_data.items[0].data = Some("in/data".to_owned());
        with_data.files.push(StagedFile {
            path: "in/data/manifest.json".to_owned(),
            sha256: sha256_hex(b"{}"),
        });
        let bytes = serde_json::to_vec(&with_data).unwrap();
        assert_eq!(Plan::parse(&bytes).unwrap(), with_data);
    }

    #[test]
    fn invalid_plans_are_rejected() {
        type Edit = fn(&mut Plan);
        let cases: [(&str, Edit); 10] = [
            ("head_sha", |p| p.identity.head_sha = "HEAD".to_owned()),
            ("file path", |p| p.files[0].path = "../x.json".to_owned()),
            ("file sha256", |p| p.files[0].sha256 = "0".repeat(63)),
            ("duplicate file", |p| p.files.push(p.files[0].clone())),
            ("duplicate item", |p| p.items[1].id = "a".to_owned()),
            ("item kind", |p| p.items[0].kind = "Self Test".to_owned()),
            ("unstaged item input", |p| {
                p.items[0].input = "in/y.json".to_owned()
            }),
            ("item data", |p| p.items[0].data = Some("../in".to_owned())),
            ("proposed sha256", |p| p.proposed = Some("A".repeat(64))),
            ("unstaged item data", |p| {
                p.items[0].data = Some("in".to_owned())
            }),
        ];
        for (expected, edit) in cases {
            let mut case = plan();
            edit(&mut case);
            let err = Plan::parse(&serde_json::to_vec(&case).unwrap()).unwrap_err();
            assert!(
                matches!(err, Error::Invalid { field, .. } if field == expected),
                "{err}"
            );
        }
        let mut doc = serde_json::to_value(plan()).unwrap();
        doc["schema"] = "plan.v2".into();
        let err = Plan::parse(&serde_json::to_vec(&doc).unwrap()).unwrap_err();
        assert!(matches!(
            err,
            Error::Schema {
                what: "plan.json",
                ..
            }
        ));
        doc["schema"] = "plan.v1".into();
        doc["extra"] = 1.into();
        let err = Plan::parse(&serde_json::to_vec(&doc).unwrap()).unwrap_err();
        assert!(matches!(err, Error::Schema { .. }));
    }
}
