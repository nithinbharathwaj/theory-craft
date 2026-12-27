//! `tc calc <xml|code|fixture-id>`: calculates a build and prints the player's output, one
//! `<typed path> = <value>` line per key in path order, then the diagnostics.

use std::fmt::Write as _;
use std::path::Path;

use tc_build::{Build, Limits, decode};
use tc_core::canon::{self, CanonValue};
use tc_core::{ModSource, RequestBudget};
use tc_data::GameData;
use tc_engine::{CalcError, Calculation, calculate};

use crate::workspace::{Workspace, is_fixture_id, read_file};
use crate::{CliError, l4};

/// A build as `tc calc` reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BuildInput {
    /// Build XML.
    Xml(Vec<u8>),
    /// A build code.
    Code(String),
}

impl BuildInput {
    /// What `arg` names: the build in the file at that path, XML or a code by its first
    /// non-blank byte; else the build XML of the L4 fixture with that id, if it has the form of
    /// one; else a build code.
    ///
    /// # Errors
    ///
    /// [`CliError::Io`] or [`CliError::Corpus`] when the file cannot be read or is over
    /// [`l4::BUILD_CAP`]; [`CliError::NoFixture`] for a fixture id no fixture has.
    pub fn resolve(arg: &str, workspace: &Workspace) -> Result<Self, CliError> {
        let path = Path::new(arg);
        if path.is_file() {
            let bytes = read_file(path, l4::BUILD_CAP)?;
            return Ok(Self::from_file(bytes));
        }
        if is_fixture_id(arg) {
            let dir = workspace.fixture(arg)?;
            return Ok(Self::Xml(workspace.read(&format!("{dir}/build.xml"))?));
        }
        Ok(Self::Code(arg.to_owned()))
    }

    fn from_file(bytes: Vec<u8>) -> Self {
        match bytes.iter().find(|b| !b.is_ascii_whitespace()) {
            Some(b'<') => Self::Xml(bytes),
            _ => Self::Code(String::from_utf8_lossy(&bytes).trim().to_owned()),
        }
    }

    /// The build, read within `budget`.
    ///
    /// # Errors
    ///
    /// [`CliError::Build`] when the code or XML is rejected.
    pub fn build(&self, budget: &mut RequestBudget) -> Result<Build, CliError> {
        let limits = Limits::default();
        match self {
            Self::Xml(xml) => Build::from_xml(xml, &limits, budget),
            Self::Code(code) => {
                decode(code, &limits, budget).and_then(|xml| Build::from_xml(&xml, &limits, budget))
            }
        }
        .map_err(CliError::Build)
    }
}

/// Calculates `input` on `data` with the mod source `mods`.
///
/// # Errors
///
/// [`CliError::Build`] when the build is rejected; [`CliError::Calc`] when the calculation
/// stops.
pub fn run(
    input: &BuildInput,
    data: &GameData,
    mods: &dyn ModSource,
) -> Result<Calculation, CliError> {
    let budget = &mut RequestBudget::default();
    let build = input.build(budget)?;
    calculate(&build, data, mods, budget).map_err(CliError::Calc)
}

/// The report `tc calc` prints for `calculation`.
///
/// # Errors
///
/// [`CliError::Calc`] when the output is not a table.
pub fn render(calculation: &Calculation) -> Result<String, CliError> {
    let mut text = String::new();
    if let output @ CanonValue::Object(_) = calculation.output() {
        let flat = canon::flatten(output)
            .map_err(|err| CliError::Calc(CalcError::Projection(err.into())))?;
        for (path, value) in flat {
            let _ = writeln!(text, "{path} = {}", canon::encode(value));
        }
    }
    for diagnostic in calculation.diagnostics() {
        let _ = writeln!(
            text,
            "diagnostic: {}: {:?}",
            diagnostic.invocation, diagnostic.kind
        );
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_file_reads_xml_by_its_first_non_blank_byte_and_anything_else_as_a_code() {
        let xml = b" \n<PathOfBuilding2/>".to_vec();
        assert_eq!(BuildInput::from_file(xml.clone()), BuildInput::Xml(xml));
        assert_eq!(
            BuildInput::from_file(b"eJxz\n".to_vec()),
            BuildInput::Code("eJxz".to_owned())
        );
        assert_eq!(
            BuildInput::from_file(Vec::new()),
            BuildInput::Code(String::new())
        );
    }
}
