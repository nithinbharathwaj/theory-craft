//! The container's lifetime (docs/design/crosscheck.md §2): `docker create`, then `docker start
//! -a` under a host deadline and byte caps, and removal on exit, timeout, cap or signal.

use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command, ExitStatus, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail, ensure};

use super::argv::{OWNER_LABEL, start_argv};
use super::relay::{Channel, Limits, forward};
use super::{owner_is_dead, printable};

/// Host deadline for a batch run or selftest.
pub(crate) const BATCH_TIMEOUT: Duration = Duration::from_secs(600);
/// The in-container limit is the host deadline plus this, so it only fires if the host is gone.
pub(crate) const IN_CONTAINER_GRACE: Duration = Duration::from_secs(30);
/// How long a live container may take to exit after its stdin is closed.
const EXIT_TIMEOUT: Duration = Duration::from_secs(10);
/// How long removal retries while `docker container inspect` still finds the container.
const REMOVE_TIMEOUT: Duration = Duration::from_secs(5);
/// The stderr cap of every run.
pub(crate) const STDERR_CAP: u64 = 16 << 20;

/// The `docker start` client, shared so that a kill or a signal can reach it.
type Client = Arc<Mutex<Option<Child>>>;

/// What a SIGINT or SIGTERM cleans up. There is one run per process, so this is process-wide.
struct Cleanup {
    staged: Vec<PathBuf>,
    container: Option<String>,
    client: Option<Client>,
}

static CLEANUP: Mutex<Cleanup> = Mutex::new(Cleanup {
    staged: Vec::new(),
    container: None,
    client: None,
});
static HANDLER: OnceLock<Result<(), String>> = OnceLock::new();

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Installs the SIGINT/SIGTERM handler once per process. It waits out a `docker create` or a
/// client spawn in progress, then stops the client, removes the container and the staged
/// directory, and exits with 130.
pub(crate) fn install_signal_handler() -> Result<()> {
    let installed =
        HANDLER.get_or_init(|| ctrlc::set_handler(on_signal).map_err(|e| e.to_string()));
    installed
        .clone()
        .map_err(|err| anyhow!("installing the signal handler: {err}"))
}

fn on_signal() {
    let mut cleanup = lock(&CLEANUP);
    if let Some(client) = cleanup.client.take() {
        stop(&client);
    }
    if let Some(name) = cleanup.container.take() {
        remove_container(&name);
    }
    for dir in cleanup.staged.drain(..) {
        let _ = fs::remove_dir_all(dir);
    }
    std::process::exit(130);
}

/// Runs `f` on the staged directories to clean up, under the cleanup lock, so a signal sees a
/// directory either not yet created or registered.
pub(crate) fn with_staged<T>(f: impl FnOnce(&mut Vec<PathBuf>) -> T) -> T {
    f(&mut lock(&CLEANUP).staged)
}

/// Pulls `image` unless it is present, before anything needs cleaning up.
pub(crate) fn ensure_image(image: &str) -> Result<()> {
    if docker(&["image", "inspect", image]) {
        return Ok(());
    }
    let pulled = Command::new("docker")
        .args(["pull", "--quiet", image])
        .stdout(Stdio::null())
        .status()
        .context("running docker pull")?;
    ensure!(pulled.success(), "docker pull {image} failed");
    Ok(())
}

/// Removes `tc-harness` containers whose owning process is gone, e.g. killed with SIGKILL.
pub(crate) fn remove_stale() -> Result<()> {
    let filter = format!("label={OWNER_LABEL}");
    let format = format!("{{{{.Names}}}} {{{{.Label \"{OWNER_LABEL}\"}}}}");
    let output = Command::new("docker")
        .args(["ps", "-a", "--filter", &filter, "--format", &format])
        .output()
        .context("running docker ps")?;
    ensure!(
        output.status.success(),
        "docker ps failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        if let Some((name, owner)) = line.split_once(' ')
            && owner_is_dead(owner)
        {
            remove_container(name);
        }
    }
    Ok(())
}

/// A created container; dropping it removes the container.
pub(crate) struct Container {
    name: String,
    start: Vec<String>,
    client: Client,
    remove: fn(&str),
}

impl Container {
    /// Runs `docker create` with `argv` under the cleanup lock, so a signal waits for it and
    /// then removes the container.
    pub(crate) fn create(name: String, argv: &[String], interactive: bool) -> Result<Self> {
        let (program, args) = argv.split_first().context("empty argv")?;
        let mut cleanup = lock(&CLEANUP);
        let output = Command::new(program)
            .args(args)
            .stdin(Stdio::null())
            .output()
            .context("running docker create")?;
        ensure!(
            output.status.success(),
            "docker create failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let client = Client::default();
        cleanup.container = Some(name.clone());
        cleanup.client = Some(Arc::clone(&client));
        Ok(Self {
            start: start_argv(&name, interactive),
            name,
            client,
            remove: remove_container,
        })
    }

    /// Starts the client, holding its lock from spawn to store so a signal waits out the spawn.
    fn spawn(&self, stdin: Stdio) -> Result<(Option<ChildStdin>, ChildStdout, ChildStderr)> {
        let (program, args) = self.start.split_first().context("empty argv")?;
        let mut slot = lock(&self.client);
        let mut child = Command::new(program)
            .args(args)
            .stdin(stdin)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .context("starting docker")?;
        let pipes = (
            child.stdin.take(),
            child.stdout.take().context("no stdout pipe")?,
            child.stderr.take().context("no stderr pipe")?,
        );
        *slot = Some(child);
        Ok(pipes)
    }

    /// Runs `read` on `src` on its own thread; if it fails, the run is killed.
    fn reading<R: Send + 'static, T: Send + 'static>(
        &self,
        src: R,
        read: impl FnOnce(R) -> Result<T> + Send + 'static,
    ) -> JoinHandle<Result<T>> {
        let (client, name, remove) = (Arc::clone(&self.client), self.name.clone(), self.remove);
        thread::spawn(move || {
            let result = read(src);
            if result.is_err() {
                stop(&client);
                remove(&name);
            }
            result
        })
    }

    /// Copies stderr to ours without control characters; past `cap` bytes the run is killed.
    fn stderr(&self, src: ChildStderr, cap: u64) -> JoinHandle<Result<()>> {
        self.reading(src, move |src| {
            let within = copy_printable(src, &mut io::stderr(), cap);
            ensure!(!matches!(within, Ok(false)), "stderr exceeds {cap} bytes");
            Ok(())
        })
    }

    /// Batch: stdin is `/dev/null`. `read_stdout` consumes stdout on its own thread, and its
    /// failure kills the run. Returns the exit status and what `read_stdout` returned.
    pub(crate) fn run_to_end<T: Send + 'static>(
        &self,
        timeout: Duration,
        stderr_cap: u64,
        read_stdout: impl FnOnce(ChildStdout) -> Result<T> + Send + 'static,
    ) -> Result<(ExitStatus, T)> {
        let (_, stdout, stderr) = self.spawn(Stdio::null())?;
        let errors = self.stderr(stderr, stderr_cap);
        let output = self.reading(stdout, read_stdout);
        let status = self.wait_until(Instant::now() + timeout);
        let output = joined(output);
        joined(errors).context("container killed")?;
        let status = status?;
        Ok((status, output.context("container killed")?))
    }

    /// Live: starts the oracle and returns its channel (§11). Its stderr is copied to ours, and
    /// past the cap the run is killed; the returned handle reports that.
    pub(crate) fn open(&self, limits: Limits) -> Result<(Channel, JoinHandle<Result<()>>)> {
        let (input, output, stderr) = self.spawn(Stdio::piped())?;
        let errors = self.stderr(stderr, STDERR_CAP);
        let input = input.context("no stdin pipe")?;
        Ok((Channel::new(input, output, limits), errors))
    }

    /// Live: relays JSON lines between our stdin/stdout and the container (§11).
    pub(crate) fn relay(&self, limits: Limits) -> Result<()> {
        let (channel, errors) = self.open(limits)?;
        let relayed = forward(io::stdin().lock(), channel, &mut io::stdout());
        if let Err(err) = relayed {
            self.kill();
            return Err(err.context("live run failed; container killed"));
        }
        let status = self.wait_until(Instant::now() + EXIT_TIMEOUT)?;
        joined(errors).context("container killed")?;
        ensure!(status.success(), "oracle exited with {status}");
        Ok(())
    }

    /// Waits for the client to exit, killing the run at `deadline`.
    fn wait_until(&self, deadline: Instant) -> Result<ExitStatus> {
        loop {
            let exited = lock(&self.client)
                .as_mut()
                .context("the client was not started")?
                .try_wait()?;
            if let Some(status) = exited {
                return Ok(status);
            }
            if Instant::now() >= deadline {
                self.kill();
                bail!("container {} timed out and was killed", self.name);
            }
            thread::sleep(Duration::from_millis(50));
        }
    }

    /// Stops the client first, so it cannot start the container after it is removed.
    fn kill(&self) {
        stop(&self.client);
        (self.remove)(&self.name);
    }
}

#[cfg(test)]
impl Container {
    /// A container whose client is `sh -c <script>` and whose removal does nothing.
    pub(crate) fn fake(script: &str) -> Self {
        Self {
            name: "fake".into(),
            start: ["sh", "-c", script].map(str::to_owned).to_vec(),
            client: Client::default(),
            remove: |_| {},
        }
    }
}

impl Drop for Container {
    fn drop(&mut self) {
        self.kill();
        let mut cleanup = lock(&CLEANUP);
        if cleanup.container.as_deref() == Some(self.name.as_str()) {
            cleanup.container = None;
            cleanup.client = None;
        }
    }
}

/// Kills and reaps the client, if it was started.
fn stop(client: &Client) {
    if let Some(child) = lock(client).as_mut() {
        let _ = child.kill();
        let _ = child.wait();
    }
}

/// `docker rm -f` until `docker container inspect` no longer finds the container: a removal can
/// race the container's start or an `--rm` removal already in progress.
fn remove_container(name: &str) {
    let deadline = Instant::now() + REMOVE_TIMEOUT;
    loop {
        docker(&["rm", "-f", name]);
        if !docker(&["container", "inspect", name]) || Instant::now() >= deadline {
            return;
        }
        thread::sleep(Duration::from_millis(100));
    }
}

/// Runs a quiet docker command and reports whether it succeeded.
fn docker(args: &[&str]) -> bool {
    Command::new("docker")
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

/// The result of a reader thread.
fn joined<T>(handle: JoinHandle<Result<T>>) -> Result<T> {
    handle
        .join()
        .unwrap_or_else(|_| Err(anyhow!("an output reader panicked")))
}

/// Reads all of `src`, failing past `cap` bytes.
pub(crate) fn read_capped(src: impl Read, cap: u64) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    ensure!(
        copy_capped(src, &mut out, cap)?,
        "stdout exceeds {cap} bytes"
    );
    Ok(out)
}

/// Copies at most `cap` bytes through [`printable`], in pieces of at most a line or 64 KiB;
/// returns `false` if `src` had more.
fn copy_printable(src: impl Read, dst: &mut impl Write, cap: u64) -> io::Result<bool> {
    let mut src = BufReader::new(src);
    let mut left = cap;
    let mut piece = Vec::new();
    loop {
        piece.clear();
        let limit = left.saturating_add(1).min(64 << 10);
        let n = (&mut src).take(limit).read_until(b'\n', &mut piece)?;
        let Some(rest) = u64::try_from(n).ok().and_then(|n| left.checked_sub(n)) else {
            return Ok(false);
        };
        if n == 0 {
            return Ok(true);
        }
        left = rest;
        dst.write_all(printable(&piece).as_bytes())?;
    }
}

/// Copies at most `cap` bytes; returns `false` if `src` had more.
fn copy_capped(mut src: impl Read, dst: &mut impl Write, cap: u64) -> io::Result<bool> {
    io::copy(&mut (&mut src).take(cap), dst)?;
    let mut probe = [0_u8; 1];
    Ok(src.read(&mut probe)? == 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A batch run of `fake(script)` whose stdout is read with `read_capped`.
    fn run(script: &str, timeout: Duration, stdout: u64, stderr: u64) -> Result<Vec<u8>> {
        let read = move |src| read_capped(src, stdout);
        let (status, stdout) = Container::fake(script).run_to_end(timeout, stderr, read)?;
        assert!(status.success());
        Ok(stdout)
    }

    #[test]
    fn a_run_within_its_caps_returns_stdout() {
        let stdout = run("printf ok", Duration::from_secs(10), 2, 0).unwrap();
        assert_eq!(stdout, b"ok");
    }

    /// The producers never stop, so the run only ends because a cap killed it.
    #[test]
    fn exceeding_either_cap_kills_and_fails_the_run() {
        for (script, why) in [
            ("exec yes", "stdout exceeds 10 bytes"),
            ("exec yes >&2", "stderr exceeds 0 bytes"),
        ] {
            let started = Instant::now();
            let err = run(script, Duration::from_secs(30), 10, 0).unwrap_err();
            assert!(format!("{err:#}").contains(why), "{script}: {err:#}");
            assert!(started.elapsed() < Duration::from_secs(10), "{script}");
        }
    }

    #[test]
    fn a_run_past_its_deadline_is_killed() {
        let started = Instant::now();
        let err = run("exec sleep 30", Duration::from_millis(200), 10, 10).unwrap_err();
        assert!(
            err.to_string().contains("timed out and was killed"),
            "{err}"
        );
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn copy_printable_strips_escapes_and_reports_overflow() {
        let raw = b"a\x1b[31mb\x1b]52;c;ZXZpbA==\x07c\r\n\td\n";
        let mut out = Vec::new();
        assert!(copy_printable(&raw[..], &mut out, 64).unwrap());
        assert_eq!(out, b"a[31mb]52;c;ZXZpbA==c\n\td\n");
        assert!(copy_printable(&b"abc"[..], &mut Vec::new(), 3).unwrap());
        assert!(!copy_printable(&b"abcd"[..], &mut Vec::new(), 3).unwrap());
    }

    #[test]
    fn copy_capped_reports_overflow() {
        let mut out = Vec::new();
        assert!(copy_capped(&b"abc"[..], &mut out, 3).unwrap());
        assert!(!copy_capped(&b"abcd"[..], &mut Vec::new(), 3).unwrap());
        assert_eq!(out, b"abc");
    }
}
