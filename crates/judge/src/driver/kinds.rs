//! The eval kinds this build of the driver supports, from the protected `kinds.toml`.
//!
//! The file is compiled in, so the kinds a gate run accepts are always BASE's.

use serde::Deserialize;

use super::check_id;
use crate::Error;

const KINDS_TOML: &str = include_str!("kinds.toml");

/// The set of supported eval kinds.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Kinds {
    #[serde(rename = "schema")]
    _schema: KindsSchema,
    kinds: Vec<String>,
}

#[derive(Debug, Deserialize)]
enum KindsSchema {
    #[serde(rename = "kinds.v1")]
    V1,
}

impl Kinds {
    /// The kinds compiled into this driver.
    pub fn builtin() -> Result<Self, Error> {
        Self::parse(KINDS_TOML)
    }

    fn parse(text: &str) -> Result<Self, Error> {
        let kinds: Self = toml::from_str(text).map_err(|source| Error::Schema {
            what: "kinds.toml",
            source: source.into(),
        })?;
        for kind in &kinds.kinds {
            check_id("kind", kind)?;
        }
        Ok(kinds)
    }

    /// Whether items of `kind` may be selected.
    #[must_use]
    pub fn supports(&self, kind: &str) -> bool {
        self.kinds.iter().any(|known| known == kind)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_kinds_support_selftest_l0_l4_oracle_and_injected_only() {
        let kinds = Kinds::builtin().unwrap();
        assert!(kinds.supports("selftest"));
        assert!(kinds.supports("l0-numerics"));
        assert!(kinds.supports("l0-helpers"));
        assert!(kinds.supports("l0-moddb"));
        assert!(kinds.supports("l4-oracle"));
        assert!(kinds.supports("injected"));
        assert!(!kinds.supports("l4-parser"));
    }

    #[test]
    fn listed_kinds_are_supported_and_bad_files_rejected() {
        let kinds = Kinds::parse("schema = \"kinds.v1\"\nkinds = [\"selftest\"]").unwrap();
        assert!(kinds.supports("selftest"));
        assert!(!kinds.supports("l4-oracle"));
        for bad in [
            "schema = \"kinds.v2\"\nkinds = []",
            "schema = \"kinds.v1\"\nkinds = []\nextra = 1",
        ] {
            let err = Kinds::parse(bad).unwrap_err();
            assert!(
                matches!(
                    err,
                    Error::Schema {
                        what: "kinds.toml",
                        ..
                    }
                ),
                "{bad}"
            );
        }
        let err = Kinds::parse("schema = \"kinds.v1\"\nkinds = [\"Bad Kind\"]").unwrap_err();
        assert!(matches!(err, Error::Invalid { field: "kind", .. }));
    }
}
