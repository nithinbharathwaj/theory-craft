use std::collections::BTreeSet;
use std::os::unix::fs::symlink;

use super::*;
use crate::gate::approval::approve;
use crate::gate::approval::tests::{serve_comment, serve_posted_statuses, serve_role};
use crate::gate::github::tests::FakeApi;
use crate::git::tests::{git, repo};

fn change(path: &str, lines: u64) -> Change {
    Change {
        path: path.to_owned(),
        lines: Lines::Text(lines),
        link: false,
    }
}

fn binary(path: &str) -> Change {
    Change {
        lines: Lines::Binary,
        ..change(path, 0)
    }
}

#[test]
fn assessment_flags_every_protected_pattern_and_nothing_beside_it() {
    let protected = [
        ".github/workflows/ci.yml",
        "xtask/src/guard/mod.rs",
        "xtask/src/gate/evaluate.rs",
        "xtask/src/main.rs",
        "xtask/src/lib.rs",
        "xtask/src/git.rs",
        "xtask/src/flags.rs",
        "xtask/src/process.rs",
        "xtask/src/coverage_check.rs",
        "xtask/src/bin/probe_candidate.rs",
        "crates/data/build.rs",
        "crates/crosscheck/src/lib.rs",
        "crates/crosscheck/src/compare.rs",
        "crates/crosscheck/src/tolerance.rs",
        "crates/crosscheck/src/baseline.rs",
        "crates/crosscheck/src/inventory.rs",
        "crates/crosscheck/src/records.rs",
        "crates/crosscheck/src/driver/kinds.toml",
        "crates/cli/src/eval.rs",
        "crates/core/src/canon/flat.rs",
        "crates/core/src/lib.rs",
        "crates/core/src/error.rs",
        "crates/core/src/budget.rs",
        "crates/core/src/budget/containers.rs",
        "crates/core/src/model/value.rs",
        "crates/core/src/stats/generated.rs",
        "crates/data/src/lib.rs",
        "crates/data/src/error.rs",
        "crates/data/src/manifest.rs",
        "crates/datagen/src/lib.rs",
        "crates/moddb/src/lib.rs",
        "crates/modparser/src/lib.rs",
        "tests/crosscheck/schema/landed.toml",
        "tests/crosscheck/meta/writers.toml",
        "tests/crosscheck/fixtures-inventory/fixtures.toml",
        "tests/crosscheck/golden/L4/a/golden.json",
        "tests/crosscheck/selftest/a.json",
        "tests/crosscheck/tolerance.toml",
        "tests/crosscheck/known-divergences.toml",
        "tests/crosscheck/numerics-exceptions.toml",
        "harness/pob.lock.toml",
        "harness/scripts.toml",
        "harness/producers.toml",
        "docs/standards/rust.md",
        "Cargo.toml",
        ".cargo/config.toml",
        "rust-toolchain.toml",
    ];
    let free = [
        "tests/crosscheck/schema.md",
        "crates/crosscheck/src/driver.rs",
        "crates/cli/src/main.rs",
        "xtask/src/crosscheck.rs",
        "crates/core/src/canonical.rs",
        "crates/core/src/calc/mod.rs",
        "Cargo.lock",
        "x/Cargo.toml.orig",
        "xtask/src/build/mod.rs",
        "crates/engine/src/lib.rs",
        "x/tests/crosscheck/tolerance.toml",
        "x/tests/crosscheck/golden/a",
        "harness/lua/boot.lua",
        "docs/standards.md",
        "github/x.yml",
    ];
    assert_eq!(protected.len(), PROTECTED.len());
    let changes: Vec<Change> = protected
        .iter()
        .chain(&free)
        .map(|p| change(p, 1))
        .collect();
    assert_eq!(Assessment::of(&changes).protected, protected);
}

#[test]
fn assessment_treats_an_ancestor_of_a_protected_path_as_protected() {
    let ancestors = [
        "harness",
        "tests",
        "tests/crosscheck",
        "tests/crosscheck/golden",
        ".github",
    ];
    let changes: Vec<Change> = ancestors.iter().map(|p| change(p, 1)).collect();
    assert_eq!(Assessment::of(&changes).protected, ancestors);
    assert!(
        Assessment::of(&[change("harnes", 1), change("tests2", 1)])
            .protected
            .is_empty()
    );
}

#[test]
fn assessment_counts_lines_outside_generated_paths_only() {
    let changes = [
        change("crates/core/src/lib.rs", 10),
        change("data/pob-1/tree.json", 5000),
        change("tests/crosscheck/golden/L0/x.jsonl", 5000),
        change("tests/crosscheck/baseline/oracle/L0.tsv", 5000),
        change("tests/crosscheck/meta/writers.toml", 5000),
        change("tests/crosscheck/meta/dispatch.toml", 5000),
        change("tests/crosscheck/meta/stages.static.toml", 5000),
        change("tests/crosscheck/meta/headline_keys.toml", 5000),
        change("tests/crosscheck/meta/parser_sections.toml", 5000),
        change("tests/crosscheck/meta/checkpoint_map.toml", 3),
        change("crates/core/src/stats/generated.rs", 5000),
        change("crates/core/src/stats/mod.rs", 4),
        change("crates/core/src/snapshots/a.snap", 5000),
        change("apps/web/__screenshots__/a.png", 5000),
        change("Cargo.lock", 5000),
        change("xtask/tests/fixtures/p/Cargo.lock", 5000),
        change("apps/web/pnpm-lock.yaml", 5000),
        change("database/x.rs", 7),
        change("crates/engine/src/data/x.rs", 2),
        change("snap.rs", 1),
        change("apps/web/__screenshots__/m.rs", 2000),
    ];
    assert_eq!(Assessment::of(&changes).lines, 2027);
}

#[test]
fn assessment_allows_binaries_only_for_screenshots_and_data() {
    let allowed = [
        binary("apps/web/__screenshots__/home.PNG"),
        binary("__screenshots__/a/b.webp"),
        binary("data/pob-1/tree.bin"),
    ];
    assert!(Assessment::of(&allowed).binaries.is_empty());
    let refused = [
        "crates/core/src/lib.rs",
        "x/data/a.bin",
        "png",
        "apps/web/public/logo.png",
        "apps/web/__screenshots__/home",
        "apps/web/__screenshots__/m.rs",
        "apps/web/__screenshots__.png/m.rs",
    ];
    let assessment = Assessment::of(&refused.map(binary));
    assert_eq!(assessment.binaries, refused);
    let findings = assessment.findings(true);
    assert_eq!(
        findings[0],
        (
            Severity::Error,
            "binary change outside screenshots and data/: crates/core/src/lib.rs".to_owned()
        )
    );
}

#[test]
fn findings_size_limits_warn_above_600_and_fail_above_1000() {
    let at = |lines| Assessment {
        lines,
        ..Assessment::default()
    };
    assert!(at(WARN_LINES).findings(false).is_empty());
    assert_eq!(at(WARN_LINES + 1).findings(false)[0].0, Severity::Warning);
    assert_eq!(at(MAX_LINES).findings(false)[0].0, Severity::Warning);
    assert_eq!(at(MAX_LINES + 1).findings(false)[0].0, Severity::Error);
}

#[test]
fn findings_protected_paths_fail_unless_approved_and_print_as_excerpts() {
    let assessment = Assessment::of(&[change("tests/crosscheck/golden/::error::<x>\n", 1)]);
    let expected = "protected path changed without an inventory approval: \
                    tests/crosscheck/golden/::error::?x??";
    assert_eq!(
        assessment.findings(false),
        [(Severity::Error, expected.to_owned())]
    );
    assert!(assessment.findings(true).is_empty());
}

#[test]
fn assessment_pin_bump_may_change_only_pin_data_and_crosscheck_tests() {
    let bump = [
        change(PIN, 2),
        change("data/pob-2/tree.json", 1),
        change("tests/crosscheck/meta/writers.toml", 1),
    ];
    assert!(Assessment::of(&bump).outside_pin_bump.is_empty());
    let mut with_engine = bump.to_vec();
    with_engine.push(change("crates/engine/src/lib.rs", 1));
    with_engine.push(change("Cargo.toml <a href=x>", 1));
    let assessment = Assessment::of(&with_engine);
    assert_eq!(
        assessment.outside_pin_bump,
        ["crates/engine/src/lib.rs", "Cargo.toml <a href=x>"]
    );
    let findings: Vec<String> = assessment
        .findings(true)
        .into_iter()
        .map(|(severity, text)| {
            assert_eq!(severity, Severity::Error);
            text
        })
        .collect();
    assert_eq!(
        findings,
        [
            "pin bump changes a path outside its scope: crates/engine/src/lib.rs",
            "pin bump changes a path outside its scope: Cargo.toml ?a href=x?",
        ]
    );
    let not_a_bump = [change("crates/engine/src/lib.rs", 1)];
    assert!(Assessment::of(&not_a_bump).outside_pin_bump.is_empty());
}

/// Runs the guard on a repository where `edit` turned `main` into the PR head, with no API
/// response but those `serve` adds for that head.
fn guard_with(
    name: &str,
    edit: impl FnOnce(&Path),
    serve: impl FnOnce(&mut FakeApi, &str),
) -> Result<()> {
    let (tmp, base) = repo(name, &[("a.txt", "a\n")]);
    let dir = tmp.path();
    edit(dir);
    git(dir, &["commit", "-q", "--allow-empty", "-m", "head"]);
    let head = git(dir, &["rev-parse", "HEAD"]);
    let mut api = FakeApi::default();
    serve(&mut api, &head);
    let flags = ["--base", &base, "--head", &head];
    check(
        &api,
        dir,
        &[&flags[..], &["--repository", REPO, "--pr", "7"]].concat(),
    )
}

/// Runs the guard on a PR whose head carries no approval status.
fn guard_after(name: &str, edit: impl FnOnce(&Path)) -> Result<()> {
    guard_with(name, edit, |api, head| {
        api.statuses(head, &serde_json::json!([]));
    })
}

const REPO: &str = "owner/theory-craft";

#[test]
fn run_protected_path_passes_only_with_an_inventory_approval_on_the_head() {
    let locked = |dir: &Path| fs_write(dir, "tests/crosscheck/tolerance.toml", b"x\n");
    let approve_head = |api: &mut FakeApi, head: &str| {
        let pull = serde_json::json!({ "head": { "sha": head }, "base": { "ref": "main" } });
        let tip = serde_json::json!({ "object": { "sha": "b".repeat(40), "type": "commit" } });
        api.responses.insert(
            format!("repos/{REPO}/pulls/7"),
            pull.to_string().into_bytes(),
        );
        api.responses.insert(
            format!("repos/{REPO}/git/ref/heads/main"),
            tip.to_string().into_bytes(),
        );
        serve_role(api, "owner", "admin");
        let body = format!("/crosscheck approve inventory {head}");
        serve_comment(api, 1, 7, "owner", &body);
        approve(&*api, REPO, 7, 1).unwrap();
        serve_posted_statuses(api);
    };
    guard_with("guard-approved", locked, approve_head).unwrap();
    let err = guard_after("guard-unapproved", locked).unwrap_err();
    assert_eq!(err.to_string(), "guard: 1 error(s)");
}

#[test]
fn run_without_protected_changes_reads_no_approval() {
    guard_with(
        "guard-no-api",
        |dir| fs_write(dir, "a.txt", b"b\n"),
        |_, _| (),
    )
    .unwrap();
    let err = guard_with(
        "guard-api-down",
        |dir| fs_write(dir, "harness/scripts.toml", b"x\n"),
        |_, _| (),
    )
    .unwrap_err();
    assert!(err.to_string().starts_with("40x repos/"), "{err}");
}

#[test]
fn run_passes_an_ordinary_pr_and_fails_on_protected_paths_links_and_binaries() {
    guard_after("guard-ok", |dir| fs_write(dir, "a.txt", b"b\n")).unwrap();
    type Edit = fn(&Path);
    let failing: [(&str, Edit); 7] = [
        ("guard-locked", |dir| {
            fs_write(dir, "tests/crosscheck/tolerance.toml", b"x\n");
        }),
        ("guard-binary", |dir| {
            fs_write(dir, "src/x.rs", b"fn x() {}\0\n")
        }),
        ("guard-binary-image", |dir| {
            fs_write(dir, "crates/x/src/code.png", b"fn x() {}\0\n")
        }),
        ("guard-binary-screenshots", |dir| {
            fs_write(dir, "crates/x/src/__screenshots__/m.rs", b"fn x() {}\0\n")
        }),
        ("guard-screenshots-size", |dir| {
            let text = "fn x() {}\n".repeat(2000);
            fs_write(dir, "crates/x/src/__screenshots__/m.rs", text.as_bytes())
        }),
        ("guard-symlink", |dir| link(dir, "x")),
        ("guard-gitlink", |dir| gitlink(dir, "vendor/x")),
    ];
    for (name, edit) in failing {
        let err = guard_after(name, edit).unwrap_err();
        assert_eq!(err.to_string(), "guard: 1 error(s)", "{name}");
    }
    let (tmp, base) = repo("guard-bad-rev", &[("a.txt", "a\n")]);
    let flags = [
        "--base",
        &base,
        "--head",
        "nope",
        "--repository",
        REPO,
        "--pr",
        "7",
    ];
    assert!(check(&FakeApi::default(), tmp.path(), &flags).is_err());
}

#[test]
fn run_fails_a_symlink_or_submodule_standing_in_for_a_protected_directory() {
    for at in ["harness", "tests/crosscheck/golden"] {
        let err = guard_after("guard-link-dir", |dir| {
            link(dir, at);
        })
        .unwrap_err();
        assert_eq!(err.to_string(), "guard: 2 error(s)", "symlink at {at}");
        let err = guard_after("guard-gitlink-dir", |dir| gitlink(dir, at)).unwrap_err();
        assert_eq!(err.to_string(), "guard: 2 error(s)", "gitlink at {at}");
    }
}

/// Writes and stages `bytes` at `path`.
fn fs_write(dir: &Path, path: &str, bytes: &[u8]) {
    let file = dir.join(path);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, bytes).unwrap();
    git(dir, &["add", "--", path]);
}

/// Creates and stages a symlink at `path` pointing outside the protected tree.
fn link(dir: &Path, path: &str) {
    let file = dir.join(path);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    symlink("tools/h", file).unwrap();
    git(dir, &["add", "--", path]);
}

/// Stages a submodule entry at `path` without a submodule repository behind it.
fn gitlink(dir: &Path, path: &str) {
    let entry = format!(
        "160000,{},{path}",
        "0123456789abcdef".repeat(2) + "01234567"
    );
    git(dir, &["update-index", "--add", "--cacheinfo", &entry]);
}

#[test]
fn codeowners_lists_exactly_the_protected_paths_for_the_maintainer() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../.github/CODEOWNERS");
    let text = std::fs::read_to_string(path).unwrap();
    let rules: Vec<Vec<&str>> = text
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| line.split_whitespace().collect())
        .collect();
    let expected: Vec<Vec<String>> = PROTECTED
        .iter()
        .map(|p| {
            let text = p.text();
            let rule = if text.starts_with("**/") {
                text
            } else {
                format!("/{text}")
            };
            vec![rule, "@nithinbharathwaj".to_owned()]
        })
        .collect();
    assert_eq!(rules, expected);
}

/// A workspace crate built into xtask, through normal or build dependencies.
#[derive(Debug)]
struct Linked {
    /// The crate's name in paths, such as `tc_core`.
    name: String,
    /// Its manifest, relative to the workspace root.
    manifest: String,
    /// Its library's source directory, relative to the workspace root.
    src: Option<String>,
    /// Its targets built for xtask, as `(kind, root file relative to the workspace root)`:
    /// the library, xtask's binaries, build scripts and proc-macros.
    targets: Vec<(String, String)>,
}

/// The workspace crates xtask is built from, read from `cargo metadata` of the checkout at
/// `root`.
fn linked_crates(root: &Path) -> Vec<Linked> {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let out = std::process::Command::new(cargo)
        .current_dir(root)
        .args(["metadata", "--format-version", "1", "--locked", "--offline"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let meta: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let base = meta["workspace_root"].as_str().unwrap().to_owned() + "/";
    let relative = |path: &serde_json::Value| {
        path.as_str()
            .unwrap()
            .strip_prefix(&base)
            .unwrap()
            .to_owned()
    };
    let members: BTreeSet<&str> = meta["workspace_members"]
        .as_array()
        .unwrap()
        .iter()
        .map(|id| id.as_str().unwrap())
        .collect();
    let packages = meta["packages"].as_array().unwrap();
    let xtask = packages.iter().find(|p| p["name"] == "xtask").unwrap()["id"]
        .as_str()
        .unwrap();
    let nodes = meta["resolve"]["nodes"].as_array().unwrap();
    let mut linked = BTreeSet::from([xtask]);
    let mut todo = vec![xtask];
    while let Some(id) = todo.pop() {
        let node = nodes.iter().find(|n| n["id"] == id).unwrap();
        for dep in node["deps"].as_array().unwrap() {
            let built = dep["dep_kinds"]
                .as_array()
                .unwrap()
                .iter()
                .any(|k| k["kind"] != "dev");
            let pkg = dep["pkg"].as_str().unwrap();
            if built && members.contains(pkg) && linked.insert(pkg) {
                todo.push(pkg);
            }
        }
    }
    packages
        .iter()
        .filter(|p| linked.contains(p["id"].as_str().unwrap()))
        .map(|p| {
            let is_xtask = p["name"] == "xtask";
            let mut src = None;
            let mut targets = Vec::new();
            for target in p["targets"].as_array().unwrap() {
                for kind in target["kind"].as_array().unwrap() {
                    let kind = kind.as_str().unwrap();
                    let path = relative(&target["src_path"]);
                    if kind == "lib" {
                        src = path.rsplit_once('/').map(|(dir, _)| dir.to_owned());
                    }
                    let built = matches!(kind, "lib" | "custom-build" | "proc-macro")
                        || (kind == "bin" && is_xtask);
                    if built {
                        targets.push((kind.to_owned(), path));
                    }
                }
            }
            Linked {
                name: p["name"].as_str().unwrap().replace('-', "_"),
                manifest: relative(&p["manifest_path"]),
                src,
                targets,
            }
        })
        .collect()
}

/// What makes a crate built into xtask unsafe to trust: an unprotected manifest, no workspace
/// lints, an unprotected target root, a library or binary root that does not forbid unsafe code,
/// or a proc-macro.
fn linked_crate_problems(root: &Path, krate: &Linked) -> Vec<String> {
    let mut problems = Vec::new();
    if !is_protected(&krate.manifest) {
        problems.push(format!("{} is not protected", krate.manifest));
    }
    let manifest: toml::Table =
        toml::from_str(&std::fs::read_to_string(root.join(&krate.manifest)).unwrap()).unwrap();
    if manifest
        .get("lints")
        .and_then(|lints| lints.get("workspace"))
        .and_then(toml::Value::as_bool)
        != Some(true)
    {
        problems.push(format!(
            "{} does not use the workspace lints",
            krate.manifest
        ));
    }
    for (kind, path) in &krate.targets {
        if !is_protected(path) {
            problems.push(format!("{kind} root {path} is not protected"));
        }
        let text = std::fs::read_to_string(root.join(path)).unwrap();
        let forbids = text.lines().any(|line| line == "#![forbid(unsafe_code)]");
        if matches!(kind.as_str(), "lib" | "bin") && !forbids {
            problems.push(format!("{kind} root {path} does not forbid unsafe code"));
        }
        if kind == "proc-macro" {
            problems.push(format!("{path} is a proc-macro"));
        }
    }
    problems
}

/// The leading path segment of every path in `text` that starts with `prefix`, or of every item
/// of a `{…}` group after it: a module, or an item the crate root re-exports.
fn named_items<'a>(text: &'a str, prefix: &str) -> Vec<&'a str> {
    let first = |item: &'a str| {
        let item = item.trim_start_matches(|c: char| c.is_whitespace() || c == '{');
        let end = item
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .unwrap_or(item.len());
        (end > 0 && item.starts_with(|c: char| c.is_ascii_alphabetic())).then(|| &item[..end])
    };
    let mut found = Vec::new();
    for (at, _) in text.match_indices(prefix) {
        let rest = &text[at + prefix.len()..];
        if let Some(group) = rest.strip_prefix('{') {
            let group = &group[..group.find('}').unwrap_or(group.len())];
            found.extend(group.split(',').filter_map(first));
        } else {
            found.extend(first(rest));
        }
    }
    found
}

/// The modules of a crate root `lib` that re-export `item` with `pub use <module>::…;`.
fn reexporting_modules<'a>(lib: &'a str, item: &str) -> Vec<&'a str> {
    lib.split(';')
        .filter_map(|statement| statement.trim_start().strip_prefix("pub use "))
        .filter(|statement| {
            statement
                .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                .any(|word| word == item)
        })
        .filter_map(|statement| statement.split_once("::").map(|(module, _)| module))
        .collect()
}

/// Every `.rs` file under `dir` in the checkout at `root`, as paths relative to `root`.
fn rust_files(root: &Path, dir: &str) -> Vec<String> {
    let mut files = Vec::new();
    for entry in std::fs::read_dir(root.join(dir)).unwrap() {
        let entry = entry.unwrap();
        let path = format!("{dir}/{}", entry.file_name().to_str().unwrap());
        if entry.file_type().unwrap().is_dir() {
            files.extend(rust_files(root, &path));
        } else if path.ends_with(".rs") {
            files.push(path);
        }
    }
    files
}

/// The source files the gate and the guard reach: their own modules, then every module named by
/// a `crate::` or `<linked crate>::` path in a reached file, file by file. `xtask::` paths are
/// not followed: they are the binary's dispatch, which reaches every command. An item named after
/// the crate (`crate::Error`) reaches the modules the crate root re-exports it from.
fn judge_closure(root: &Path, linked: &[Linked]) -> BTreeSet<String> {
    let crates: Vec<(String, &str)> = linked
        .iter()
        .filter_map(|k| Some((format!("{}::", k.name), k.src.as_deref()?)))
        .collect();
    let mut todo = vec![
        "xtask/src/main.rs".to_owned(),
        "xtask/src/lib.rs".to_owned(),
    ];
    todo.extend(rust_files(root, "xtask/src/gate"));
    todo.extend(rust_files(root, "xtask/src/guard"));
    let mut reached = BTreeSet::new();
    while let Some(file) = todo.pop() {
        if !reached.insert(file.clone()) {
            continue;
        }
        let text = std::fs::read_to_string(root.join(&file)).unwrap();
        let own = crates
            .iter()
            .filter(|(_, dir)| file.starts_with(&format!("{dir}/")))
            .map(|(_, dir)| *dir)
            .max_by_key(|dir| dir.len());
        let prefixes = crates
            .iter()
            .filter(|(prefix, _)| prefix != "xtask::")
            .map(|(prefix, dir)| (prefix.as_str(), *dir))
            .chain(own.map(|dir| ("crate::", dir)));
        for (prefix, dir) in prefixes {
            let lib = format!("{dir}/lib.rs");
            let lib_text = std::fs::read_to_string(root.join(&lib)).unwrap();
            for item in named_items(&text, prefix) {
                todo.push(lib.clone());
                let modules = if item.starts_with(|c: char| c.is_ascii_uppercase()) {
                    reexporting_modules(&lib_text, item)
                } else {
                    vec![item]
                };
                for module in modules {
                    let path = format!("{dir}/{module}");
                    if root.join(&path).is_dir() {
                        todo.extend(rust_files(root, &path));
                    }
                    if root.join(format!("{path}.rs")).is_file() {
                        todo.push(format!("{path}.rs"));
                    }
                }
            }
        }
    }
    reached
}

#[test]
fn named_items_reads_single_paths_and_groups() {
    let text = "use crate::{git, guard::x, Error};\nuse tc_core::canon::{self};\n\
                let _ = crate::Error;";
    assert_eq!(
        named_items(text, "crate::"),
        ["git", "guard", "Error", "Error"]
    );
    assert_eq!(named_items(text, "tc_core::"), ["canon"]);
}

#[test]
fn reexporting_modules_finds_the_module_behind_a_root_item() {
    let lib = "mod error;\npub use budget::RequestBudget;\npub use error::{Error, ModProblem};\n";
    assert_eq!(reexporting_modules(lib, "Error"), ["error"]);
    assert_eq!(reexporting_modules(lib, "ModProblem"), ["error"]);
    assert!(reexporting_modules(lib, "Request").is_empty());
}

#[test]
fn every_file_the_gate_or_the_guard_reaches_is_protected() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let closure = judge_closure(&root, &linked_crates(&root));
    for reached in [
        "crates/core/src/canon/flat.rs",
        "crates/core/src/error.rs",
        "xtask/src/coverage_check.rs",
    ] {
        assert!(
            closure.contains(reached),
            "{reached} not reached: {closure:?}"
        );
    }
    let unprotected: Vec<&String> = closure.iter().filter(|f| !is_protected(f)).collect();
    assert!(
        unprotected.is_empty(),
        "unprotected judge sources: {unprotected:?}"
    );
}

#[test]
fn every_crate_built_into_xtask_is_protected_and_forbids_unsafe_code() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let linked = linked_crates(&root);
    let names: Vec<&str> = linked.iter().map(|k| k.name.as_str()).collect();
    for name in [
        "xtask",
        "tc_crosscheck",
        "tc_core",
        "tc_data",
        "tc_modparser",
    ] {
        assert!(names.contains(&name), "{name} not linked: {names:?}");
    }
    assert!(!names.contains(&"tc_wasm"), "{names:?}");
    let problems: Vec<String> = linked
        .iter()
        .flat_map(|k| linked_crate_problems(&root, k))
        .collect();
    assert!(problems.is_empty(), "{problems:#?}");
}
