//! L5 fixtures: approved real builds, published through the allowlist of `tc-build`.

use std::fmt;
use std::fs;
use std::io::{Read, Write};
use std::path::Path;

use anyhow::{Context, Result, bail, ensure};
use tc_build::{Allowlist, Limits};
use tc_core::RequestBudget;

use crate::flags::Flags;
use crate::harness::scripts::is_id;

/// Where the approved L5 builds are committed.
pub const DIR: &str = "tests/crosscheck/fixtures/L5";

const CONSENT_ID_LEN: usize = 32;

/// The opaque key of a consent record kept outside the repository: 32 lowercase hex digits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConsentId(String);

impl ConsentId {
    /// Parses `text`.
    pub fn parse(text: &str) -> Result<Self> {
        ensure!(
            text.len() == CONSENT_ID_LEN
                && text
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
            "a consent id is {CONSENT_ID_LEN} lowercase hex digits"
        );
        Ok(Self(text.to_owned()))
    }
}

impl fmt::Display for ConsentId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// What a fixture's metadata records of its consent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Consent {
    /// The consent record's key.
    pub id: ConsentId,
    /// Whether repros derived from the build may be published.
    pub derived_repros: bool,
}

/// A sanitised build awaiting approval by the contributor and the maintainer.
#[derive(Debug)]
pub struct Approval {
    id: String,
    xml: String,
    sha256: String,
    allowlist_version: u32,
    consent: Consent,
}

impl Approval {
    /// Sanitises `build`, XML or a build code, as fixture `id`.
    pub fn new(id: &str, build: &[u8], consent: Consent) -> Result<Self> {
        ensure!(is_id(id), "{id:?} is not a valid fixture id");
        let allowlist = Allowlist::pinned()?;
        let xml = allowlist
            .publish(&build_xml(build)?)
            .context("sanitising the build")?;
        Ok(Self {
            id: id.to_owned(),
            sha256: crate::sha256_hex(xml.as_bytes()),
            xml,
            allowlist_version: allowlist.version(),
            consent,
        })
    }

    /// The text to approve: the exact XML, its sha256 and the inventory entry.
    pub fn render(&self) -> String {
        let Self {
            id,
            xml,
            sha256,
            allowlist_version,
            consent,
        } = self;
        format!(
            "Approve this exact text for L5 fixture {id} (publication allowlist v{allowlist_version}).\n\
             \n\
             sha256: {sha256}\n\
             ---- {DIR}/{id}.xml ----\n\
             {xml}\
             ---- end ----\n\
             \n\
             The fixtures.toml entry, once both have approved:\n\
             \n\
             [[fixture]]\n\
             id = \"{id}\"\n\
             level = \"L5\"\n\
             status = \"active\"\n\
             sha256 = \"{sha256}\"\n\
             allowlist = {allowlist_version}\n\
             \n\
             [fixture.consent]\n\
             id = \"{}\"\n\
             derived_repros = {}\n",
            consent.id, consent.derived_repros
        )
    }

    /// Writes the XML to `<id>.xml` under [`DIR`] in `root`; an existing file is an error.
    pub fn write(&self, root: &Path) -> Result<()> {
        let dir = root.join(DIR);
        fs::create_dir_all(&dir).with_context(|| format!("creating {DIR}"))?;
        let path = dir.join(format!("{}.xml", self.id));
        let mut file = fs::File::create_new(&path)
            .with_context(|| format!("creating {DIR}/{}.xml", self.id))?;
        file.write_all(self.xml.as_bytes())
            .with_context(|| format!("writing {DIR}/{}.xml", self.id))
    }
}

/// `cargo xtask fixture add-build [--write] --build <file> --id <id> --consent <consent id>
/// --derived-repros <true|false>`.
pub fn add_build(root: &Path, args: &[&str]) -> Result<()> {
    let (write, args) = match args {
        ["--write", rest @ ..] => (true, rest),
        _ => (false, args),
    };
    let flags = Flags::parse(args, &["build", "id", "consent", "derived-repros"])?;
    let consent = Consent {
        id: ConsentId::parse(flags.get("consent")?)?,
        derived_repros: flags.parse_value("derived-repros")?,
    };
    let path = flags.path("build")?;
    let build = read_capped(&path).with_context(|| format!("reading {}", path.display()))?;
    let approval = Approval::new(flags.get("id")?, &build, consent)?;
    print!("{}", approval.render());
    if write {
        approval.write(root)?;
    }
    Ok(())
}

/// `cargo xtask fixture check-l5`: every file under [`DIR`] is `<id>.xml` and publishes to itself,
/// so it holds nothing outside the allowlist.
pub fn check(root: &Path) -> Result<()> {
    let dir = root.join(DIR);
    if !dir.exists() {
        return Ok(());
    }
    let allowlist = Allowlist::pinned()?;
    for entry in fs::read_dir(&dir).with_context(|| format!("reading {DIR}"))? {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let Some(id) = name.strip_suffix(".xml").filter(|id| is_id(id)) else {
            bail!("{DIR}/{name} is not a fixture <id>.xml");
        };
        ensure!(
            entry.file_type()?.is_file(),
            "{DIR}/{name} is not a regular file"
        );
        let xml = fs::read(entry.path()).with_context(|| format!("reading {DIR}/{name}"))?;
        let published = allowlist
            .publish(&xml)
            .with_context(|| format!("{DIR}/{name}"))?;
        ensure!(
            published.as_bytes() == xml,
            "{DIR}/{name} is not the sanitised form of fixture {id}"
        );
    }
    Ok(())
}

/// The build XML of `build`: XML by its first non-blank byte, else a build code.
fn build_xml(build: &[u8]) -> Result<Vec<u8>> {
    if build.iter().find(|b| !b.is_ascii_whitespace()) == Some(&b'<') {
        return Ok(build.to_vec());
    }
    let code = std::str::from_utf8(build).context("the build code is not UTF-8")?;
    tc_build::decode(
        code.trim(),
        &Limits::default(),
        &mut RequestBudget::default(),
    )
    .context("decoding the build code")
}

fn read_capped(path: &Path) -> Result<Vec<u8>> {
    let cap = Limits::default().max_xml_bytes;
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(u64::try_from(cap)?.saturating_add(1))
        .read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= cap, "the build exceeds {cap} bytes");
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    const BUILD: &str = r#"<PathOfBuilding2>
<Build level="90" className="Warrior" ascendClassName="None"><PlayerStat stat="Life" value="1203"/></Build>
<Import lastAccountHash="0123" lastCharacterHash="4567" importLink="https://example.invalid/me"/>
<Notes>contact me at someone@example.invalid</Notes>
<Tree activeSpec="1"><Spec title="my spec" treeVersion="0_5" nodes="1,2"><URL>https://www.pathofexile.com/passive-skill-tree/AAAA</URL></Spec></Tree>
</PathOfBuilding2>"#;

    fn consent() -> Consent {
        Consent {
            id: ConsentId::parse("0123456789abcdef0123456789abcdef").unwrap(),
            derived_repros: true,
        }
    }

    #[test]
    fn approval_render_snapshot() {
        let approval = Approval::new("warrior-l90", BUILD.as_bytes(), consent()).unwrap();
        insta::assert_snapshot!(approval.render());
    }

    #[test]
    fn approval_from_a_build_code_matches_the_xml() {
        let code = tc_build::encode(BUILD.as_bytes());
        let from_code = Approval::new("warrior-l90", code.as_bytes(), consent()).unwrap();
        let from_xml = Approval::new("warrior-l90", BUILD.as_bytes(), consent()).unwrap();
        assert_eq!(from_code.render(), from_xml.render());
    }

    #[test]
    fn approval_rejects_unknown_content() {
        let build = r#"<PathOfBuilding2><Build email="x"/></PathOfBuilding2>"#;
        let err = Approval::new("a", build.as_bytes(), consent()).unwrap_err();
        assert!(matches!(
            err.root_cause().downcast_ref::<tc_build::PublishFault>(),
            Some(tc_build::PublishFault::UnknownAttribute { .. })
        ));
    }

    #[test]
    fn approval_rejects_an_invalid_fixture_id() {
        assert!(Approval::new("Not An Id", BUILD.as_bytes(), consent()).is_err());
    }

    #[test]
    fn consent_id_is_32_lowercase_hex_digits() {
        assert!(ConsentId::parse("0123456789abcdef0123456789abcdef").is_ok());
        for bad in [
            "",
            "0123456789abcdef0123456789abcde",
            "0123456789abcdef0123456789abcdef0",
            "0123456789ABCDEF0123456789abcdef",
            "someone@example.invalid0123456789",
        ] {
            assert!(ConsentId::parse(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn write_then_check_accepts_the_approved_xml_and_refuses_to_overwrite() {
        let root = tempfile::tempdir().unwrap();
        let approval = Approval::new("warrior-l90", BUILD.as_bytes(), consent()).unwrap();
        approval.write(root.path()).unwrap();
        check(root.path()).unwrap();
        assert!(approval.write(root.path()).is_err());
    }

    #[test]
    fn check_accepts_a_missing_directory() {
        check(tempfile::tempdir().unwrap().path()).unwrap();
    }

    fn check_with(name: &str, content: &str) -> Result<()> {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join(DIR);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(name), content).unwrap();
        check(root.path())
    }

    #[test]
    fn check_rejects_a_file_that_is_not_a_fixture_xml() {
        let sanitised = Approval::new("a", BUILD.as_bytes(), consent()).unwrap().xml;
        assert!(check_with("a.toml", &sanitised).is_err());
        assert!(check_with("Bad Id.xml", &sanitised).is_err());
    }

    #[test]
    fn check_rejects_an_unsanitised_build() {
        assert!(check_with("a.xml", BUILD).is_err());
    }

    #[test]
    fn check_rejects_a_directory_named_like_a_fixture() {
        let root = tempfile::tempdir().unwrap();
        fs::create_dir_all(root.path().join(DIR).join("a.xml")).unwrap();
        assert!(check(root.path()).is_err());
    }
}
