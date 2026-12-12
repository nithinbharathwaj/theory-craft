//! The `docker run` argv for the candidate (design note §14.2), built as a vector.
//!
//! No network, a read-only root, no capabilities, resource limits, an unprivileged user, only the
//! candidate binary and the run's staged inputs mounted read-only, and no `-e` flags, so no runner
//! environment variable reaches the candidate.

use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use super::{check_hex, check_id, protocol};
use crate::Error;

/// The pinned static base image the candidate runs in: distroless `static-debian12`, its
/// `linux/amd64` manifest, so the digest names exactly one image.
pub const SANDBOX_IMAGE: &str = "gcr.io/distroless/static-debian12@sha256:\
    6d635b323e6ab633016668144d38e368e2894bd824500369151573225078ee03";

/// How to start one candidate process, and how to make sure it is gone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Launch {
    /// The argv; never passed through a shell.
    pub argv: Vec<String>,
    /// Run before killing the child, for example `docker kill <name>`.
    pub kill_argv: Option<Vec<String>>,
    /// Run after the child exited, for example `docker rm --force <name>`.
    pub remove_argv: Option<Vec<String>>,
}

/// A validated sandbox for one candidate binary and one staged input directory.
#[derive(Debug, Clone)]
pub struct Sandbox {
    image: String,
    candidate_bin: String,
    inputs: String,
    name_prefix: String,
}

impl Sandbox {
    /// `image` must be pinned by digest; the paths must be absolute and safe in a `-v` spec;
    /// `name_prefix` names the containers so a hung one can be killed.
    pub fn new(
        image: &str,
        candidate_bin: &Path,
        inputs: &Path,
        name_prefix: &str,
    ) -> Result<Self, Error> {
        let digest = image.split_once("@sha256:").map(|(_, digest)| digest);
        if !digest.is_some_and(|d| check_hex("image", d, 64).is_ok()) || image.starts_with('-') {
            return Err(Error::invalid("image", image));
        }
        check_id("container name prefix", name_prefix)?;
        Ok(Self {
            image: image.to_owned(),
            candidate_bin: mount_source(candidate_bin)?,
            inputs: mount_source(inputs)?,
            name_prefix: name_prefix.to_owned(),
        })
    }

    /// The argv of the `spawn`-th container of this run, and how to kill and remove it.
    #[must_use]
    pub fn launch(&self, spawn: u32) -> Launch {
        let name = format!("{}-{spawn}", self.name_prefix);
        let candidate_mount = format!("{}:/tc:ro", self.candidate_bin);
        let inputs_mount = format!("{}:/in:ro", self.inputs);
        #[rustfmt::skip]
        let argv = [
            "docker", "run", "--rm", "-i", "--name", &name, "--pull", "never",
            "--network", "none", "--read-only", "--tmpfs", "/tmp:rw,size=256m,mode=1777",
            "--memory", "4g", "--memory-swap", "4g", "--pids-limit", "64",
            "--ulimit", "nofile=1024", "--cpus", "2",
            "--cap-drop", "ALL", "--security-opt", "no-new-privileges", "--user", "65534:65534",
            "--log-driver", "none", "--entrypoint", "/tc",
            "-v", &candidate_mount, "-v", &inputs_mount,
            &self.image, "eval", "--protocol", &protocol::VERSION.to_string(),
        ];
        let docker = |verb: &str, flag: &str| {
            Some(["docker", verb, flag, &name].map(str::to_owned).to_vec())
        };
        Launch {
            argv: argv.map(str::to_owned).to_vec(),
            kill_argv: docker("kill", "--signal=KILL"),
            remove_argv: docker("rm", "--force"),
        }
    }
}

/// Runs a cleanup command, killing it after `timeout` so a hung daemon cannot block the driver.
/// Returns its stderr (at most 4 KiB) or a short reason on failure.
pub fn cleanup(argv: &[String], timeout: Duration) -> Result<(), Vec<u8>> {
    let (program, args) = argv.split_first().ok_or_else(|| b"empty argv".to_vec())?;
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string().into_bytes())?;
    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(10)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(b"timed out".to_vec());
            }
        }
    };
    if status.success() {
        return Ok(());
    }
    let mut stderr = Vec::new();
    if let Some(pipe) = child.stderr.take() {
        let _ = pipe.take(4096).read_to_end(&mut stderr);
    }
    Err(stderr)
}

fn mount_source(path: &Path) -> Result<String, Error> {
    let text = path.to_str().unwrap_or_default();
    let ok = path.is_absolute()
        && !text.is_empty()
        && !text.contains([':', ','])
        && !text.contains(char::is_whitespace);
    if ok {
        Ok(text.to_owned())
    } else {
        Err(Error::invalid("mount source", &path.to_string_lossy()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const IMAGE: &str = "gcr.io/distroless/static@sha256:\
        0000000000000000000000000000000000000000000000000000000000000000";

    fn sandbox() -> Sandbox {
        Sandbox::new(IMAGE, Path::new("/w/tc"), Path::new("/w/in"), "tc-cand-9-1").unwrap()
    }

    #[test]
    fn argv_snapshot() {
        let launch = sandbox().launch(3);
        let expected = format!(
            "docker run --rm -i --name tc-cand-9-1-3 --pull never --network none --read-only \
             --tmpfs /tmp:rw,size=256m,mode=1777 --memory 4g --memory-swap 4g --pids-limit 64 \
             --ulimit nofile=1024 --cpus 2 --cap-drop ALL --security-opt no-new-privileges \
             --user 65534:65534 --log-driver none --entrypoint /tc \
             -v /w/tc:/tc:ro -v /w/in:/in:ro {IMAGE} eval --protocol 1"
        );
        assert_eq!(launch.argv.join(" "), expected);
        let kill = launch.kill_argv.unwrap().join(" ");
        assert_eq!(kill, "docker kill --signal=KILL tc-cand-9-1-3");
        let remove = launch.remove_argv.unwrap().join(" ");
        assert_eq!(remove, "docker rm --force tc-cand-9-1-3");
    }

    #[test]
    fn argv_has_no_network_no_writable_mount_and_no_environment() {
        let argv = sandbox().launch(0).argv;
        let after = |flag: &str| argv.iter().skip_while(|a| *a != flag).nth(1).cloned();
        assert_eq!(after("--network").as_deref(), Some("none"));
        assert_eq!(after("--pull").as_deref(), Some("never"));
        assert!(argv.iter().any(|a| a == "--read-only"));
        let banned = [
            "-e",
            "--env",
            "--env-file",
            "--mount",
            "--privileged",
            "--cap-add",
        ];
        for (flag, value) in argv.iter().zip(argv.iter().skip(1)) {
            assert!(!banned.contains(&flag.as_str()), "{flag}");
            if flag == "-v" {
                assert!(value.ends_with(":ro"), "{value}");
            }
        }
    }

    #[test]
    fn unpinned_images_and_unsafe_paths_are_rejected() {
        let ok = Path::new("/w/x");
        let flag_image = format!("--privileged@sha256:{}", "0".repeat(64));
        for image in ["debian:latest", "img@sha256:abc", &flag_image] {
            let err = Sandbox::new(image, ok, ok, "n").unwrap_err();
            assert!(
                matches!(err, Error::Invalid { field: "image", .. }),
                "{image}"
            );
        }
        for path in ["relative", "/a:/etc", "/a,b", "/a b"] {
            let err = Sandbox::new(IMAGE, Path::new(path), ok, "n").unwrap_err();
            assert!(
                matches!(
                    err,
                    Error::Invalid {
                        field: "mount source",
                        ..
                    }
                ),
                "{path}"
            );
        }
        let err = Sandbox::new(IMAGE, ok, ok, "Bad Name").unwrap_err();
        assert!(matches!(err, Error::Invalid { .. }));
    }

    #[test]
    fn the_pinned_sandbox_image_is_accepted() {
        Sandbox::new(SANDBOX_IMAGE, Path::new("/w/tc"), Path::new("/w/in"), "n").unwrap();
    }
}
