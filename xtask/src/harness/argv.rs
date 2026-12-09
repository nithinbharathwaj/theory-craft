//! The `docker create` and `docker start` argv vectors of docs/design/crosscheck.md §2. No shell
//! is involved: every element is one argument, and host paths are checked before they are used
//! in a `--mount` spec.

use std::time::Duration;

use anyhow::{Result, ensure};

use super::scripts::Kind;

/// What the container runs.
#[derive(Debug)]
pub(crate) enum Invocation<'a> {
    /// An allowlisted script: `luajit /harness/lua/<name>.lua <args>`; live adds `-i`.
    Script {
        kind: Kind,
        name: &'a str,
        args: &'a [String],
    },
    /// PoB's busted suite, with `spec/` and `.busted` also mounted and the PoB root as workdir.
    Selftest,
}

impl Invocation<'_> {
    /// Whether the container keeps stdin open (`-i`).
    pub(crate) fn interactive(&self) -> bool {
        matches!(
            self,
            Self::Script {
                kind: Kind::Live,
                ..
            }
        )
    }
}

/// Host directories mounted read-only into the container.
#[derive(Debug)]
pub(crate) struct Mounts {
    /// The PoB checkout (`.cache/pob/<commit>`).
    pub(crate) pob: String,
    /// The repository's `harness/lua`.
    pub(crate) harness_lua: String,
    /// The staged input directory, mounted at `/in`.
    pub(crate) staged_in: String,
}

/// The label naming the `xtask` process that created a container.
pub(crate) const OWNER_LABEL: &str = "tc-harness.owner";

const LUA_PATH: &str =
    "LUA_PATH=../runtime/lua/?.lua;../runtime/lua/?/init.lua;/harness/lua/?.lua;;";

/// The flags of the common part after the label, in the order of §2.
#[rustfmt::skip]
const HARDENING: &[&str] = &[
    "--init", "--network", "none", "--read-only", "--tmpfs", "/tmp:rw,size=512m,mode=1777",
    "--memory", "3g", "--pids-limit", "256", "--cpus", "2",
    "--security-opt", "no-new-privileges", "--cap-drop", "ALL", "--user", "65534:65534",
    "-e", "HOME=/tmp", "-e", LUA_PATH,
];

/// The read-only bind mounts of `invocation`, as `(host, container)` pairs.
pub(crate) fn volumes(mounts: &Mounts, invocation: &Invocation) -> Vec<(String, &'static str)> {
    let pob = &mounts.pob;
    let mut volumes = vec![
        (format!("{pob}/src"), "/pob/src"),
        (format!("{pob}/runtime/lua"), "/pob/runtime/lua"),
        (mounts.harness_lua.clone(), "/harness/lua"),
        (mounts.staged_in.clone(), "/in"),
    ];
    if let Invocation::Selftest = invocation {
        volumes.push((format!("{pob}/spec"), "/pob/spec"));
        volumes.push((format!("{pob}/.busted"), "/pob/.busted"));
    }
    volumes
}

/// Builds the `docker create` argv. `name` names the container so it can be removed, `owner` is
/// the pid of this process, and the container kills itself after `limit`.
pub(crate) fn create_argv(
    image: &str,
    name: &str,
    owner: u32,
    mounts: &Mounts,
    invocation: &Invocation,
    limit: Duration,
) -> Result<Vec<String>> {
    let label = format!("{OWNER_LABEL}={owner}");
    let mut argv: Vec<String> = [
        "docker", "create", "--rm", "--name", name, "--label", &label,
    ]
    .iter()
    .chain(HARDENING)
    .map(|arg| (*arg).to_owned())
    .collect();
    for (host, container) in volumes(mounts, invocation) {
        ensure!(
            !host.contains([',', '"', '\n']),
            "mount source {host:?} contains ',', '\"' or a newline"
        );
        let spec = format!("type=bind,source={host},target={container},readonly");
        argv.extend(["--mount".to_owned(), spec]);
    }
    let workdir = match invocation {
        Invocation::Script { .. } => "/pob/src",
        Invocation::Selftest => "/pob",
    };
    argv.extend(["-w", workdir].map(str::to_owned));
    if invocation.interactive() {
        argv.push("-i".to_owned());
    }
    argv.push(image.to_owned());
    argv.extend(["timeout", "-s", "KILL", &limit.as_secs().to_string()].map(str::to_owned));
    match invocation {
        Invocation::Script { name, args, .. } => {
            argv.extend(["luajit".to_owned(), format!("/harness/lua/{name}.lua")]);
            argv.extend(args.iter().cloned());
        }
        Invocation::Selftest => {
            argv.extend(["busted", "--lua=luajit", "-o", "plainTerminal"].map(str::to_owned));
        }
    }
    Ok(argv)
}

/// Builds the `docker start` argv that attaches to the created container `name`.
pub(crate) fn start_argv(name: &str, interactive: bool) -> Vec<String> {
    let mut argv = ["docker", "start", "-a"].map(str::to_owned).to_vec();
    if interactive {
        argv.push("-i".to_owned());
    }
    argv.push(name.to_owned());
    argv
}

#[cfg(test)]
mod tests {
    use super::*;

    const IMAGE: &str = "ghcr.io/x/pob-tests@sha256:171dc3da232b8c874882e4ae3b3aa4a6e130a6c9450a31904b312435a6bf5daf";

    fn mounts() -> Mounts {
        Mounts {
            pob: "/repo/.cache/pob/0ed2".into(),
            harness_lua: "/repo/harness/lua".into(),
            staged_in: "/repo/.cache/staged/in-1".into(),
        }
    }

    fn script(kind: Kind, args: &[String]) -> Vec<String> {
        let invocation = Invocation::Script {
            kind,
            name: "hello",
            args,
        };
        argv(&invocation)
    }

    fn argv(invocation: &Invocation) -> Vec<String> {
        let limit = Duration::from_secs(630);
        create_argv(IMAGE, "tc-harness-1", 42, &mounts(), invocation, limit).unwrap()
    }

    #[test]
    fn batch_snapshot() {
        #[rustfmt::skip]
        let expected = [
            "docker", "create", "--rm", "--name", "tc-harness-1",
            "--label", "tc-harness.owner=42", "--init",
            "--network", "none", "--read-only", "--tmpfs", "/tmp:rw,size=512m,mode=1777",
            "--memory", "3g", "--pids-limit", "256", "--cpus", "2",
            "--security-opt", "no-new-privileges", "--cap-drop", "ALL", "--user", "65534:65534",
            "-e", "HOME=/tmp",
            "-e", "LUA_PATH=../runtime/lua/?.lua;../runtime/lua/?/init.lua;/harness/lua/?.lua;;",
            "--mount", "type=bind,source=/repo/.cache/pob/0ed2/src,target=/pob/src,readonly",
            "--mount",
            "type=bind,source=/repo/.cache/pob/0ed2/runtime/lua,target=/pob/runtime/lua,readonly",
            "--mount", "type=bind,source=/repo/harness/lua,target=/harness/lua,readonly",
            "--mount", "type=bind,source=/repo/.cache/staged/in-1,target=/in,readonly",
            "-w", "/pob/src", IMAGE, "timeout", "-s", "KILL", "630",
            "luajit", "/harness/lua/hello.lua", "fx-1", "/in/a.toml",
        ];
        let args = ["fx-1".to_owned(), "/in/a.toml".to_owned()];
        assert_eq!(script(Kind::Batch, &args), expected);
        assert_eq!(
            start_argv("tc-harness-1", false),
            ["docker", "start", "-a", "tc-harness-1"]
        );
    }

    /// Live is batch with `-i` before the image, and `docker start` attaches stdin too.
    #[test]
    fn live_snapshot() {
        let mut expected = script(Kind::Batch, &[]);
        let image = expected.iter().position(|a| a == IMAGE).unwrap();
        expected.insert(image, "-i".to_owned());
        assert_eq!(script(Kind::Live, &[]), expected);
        let start = ["docker", "start", "-a", "-i", "tc-harness-1"];
        assert_eq!(start_argv("tc-harness-1", true), start);
    }

    /// Selftest mounts `spec/` and `.busted` too, runs from the PoB root and runs busted.
    #[test]
    fn selftest_snapshot() {
        let mut expected = script(Kind::Batch, &[]);
        let workdir = expected.iter().position(|a| a == "-w").unwrap();
        #[rustfmt::skip]
        let tail = [
            "--mount", "type=bind,source=/repo/.cache/pob/0ed2/spec,target=/pob/spec,readonly",
            "--mount",
            "type=bind,source=/repo/.cache/pob/0ed2/.busted,target=/pob/.busted,readonly",
            "-w", "/pob", IMAGE, "timeout", "-s", "KILL", "630",
            "busted", "--lua=luajit", "-o", "plainTerminal",
        ];
        expected.truncate(workdir);
        expected.extend(tail.map(str::to_owned));
        assert_eq!(argv(&Invocation::Selftest), expected);
    }

    /// The hardening properties, stated independently of the snapshots.
    #[test]
    fn hardening_holds_for_every_invocation() {
        let shapes = [
            (script(Kind::Batch, &[]), false),
            (script(Kind::Live, &[]), true),
            (argv(&Invocation::Selftest), false),
        ];
        for (argv, live) in shapes {
            let has = |flag: &str, value: &str| argv.windows(2).any(|w| w == [flag, value]);
            let values = |flag: &str| {
                let pairs = argv.windows(2).filter(|w| w[0] == flag);
                pairs.map(|w| w[1].clone()).collect::<Vec<_>>()
            };
            assert!(
                argv.contains(&IMAGE.to_owned()),
                "the image pinned by digest"
            );
            assert!(has("--network", "none") && has("--cap-drop", "ALL"));
            assert!(has("--memory", "3g") && has("--pids-limit", "256") && has("--cpus", "2"));
            assert!(
                argv.contains(&"--read-only".to_owned()) && argv.contains(&"--init".to_owned())
            );
            assert!(has("--label", "tc-harness.owner=42"));
            assert_eq!(values("-e"), ["HOME=/tmp", LUA_PATH]);
            let mounts = values("--mount");
            assert!(!mounts.is_empty());
            for mount in mounts {
                assert!(mount.starts_with("type=bind,") && mount.ends_with(",readonly"));
            }
            let forbidden = ["sh", "-c", "-v", "--volume", "-t", "--privileged"];
            assert!(!argv.iter().any(|a| forbidden.contains(&a.as_str())));
            assert_eq!(argv.contains(&"-i".to_owned()), live);
            assert!(has("-s", "KILL"), "in-container time limit");
        }
    }

    #[test]
    fn rejects_mount_sources_that_break_the_mount_spec() {
        for bad_source in ["/repo,target=/etc", "/repo\"", "/repo\n"] {
            let mut bad = mounts();
            bad.harness_lua = bad_source.into();
            let limit = Duration::from_secs(1);
            let built = create_argv(IMAGE, "n", 1, &bad, &Invocation::Selftest, limit);
            assert!(built.is_err(), "{bad_source:?}");
        }
    }
}
