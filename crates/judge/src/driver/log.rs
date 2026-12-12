//! The collect job's log of candidate stderr and cleanup failures.
//!
//! The runner reads `::command::` at the start of a line and `##[` anywhere in a line as
//! workflow commands, so candidate text is never written raw.

use std::io::{BufRead, BufReader, Read, Write};
use std::sync::Mutex;

/// A capped log; every line is escaped so the runner never reads it as a workflow command.
pub struct Log {
    sink: Box<dyn Write + Send>,
    left: usize,
}

impl Log {
    /// A log writing at most `cap` bytes to `sink`.
    pub fn new(sink: Box<dyn Write + Send>, cap: usize) -> Self {
        Self { sink, left: cap }
    }

    /// Logs `text` as one line: ASCII-escaped, `::` and `##[` broken up, behind a fixed prefix.
    pub fn line(&mut self, source: &str, text: &[u8]) {
        let text = String::from_utf8_lossy(text);
        let escaped = text
            .trim_end_matches(['\n', '\r'])
            .escape_default()
            .to_string();
        let escaped = escaped.replace("::", ":\\:").replace("##[", "#\\#[");
        let mut line = format!("{source}: {escaped}");
        // `line` is ASCII (a static prefix and `escape_default` output): any length is a boundary.
        line.truncate(self.left.saturating_sub(1));
        if !line.is_empty() {
            line.push('\n');
            self.left -= line.len();
            let _ = self.sink.write_all(line.as_bytes());
        }
    }
}

/// Logs the candidate's stderr line by line (long lines in 4 KiB pieces) until the cap, then
/// keeps reading so the candidate never blocks on a full pipe.
pub fn drain_stderr(stderr: impl Read, log: &Mutex<Log>) {
    let mut reader = BufReader::new(stderr);
    let mut line = Vec::new();
    loop {
        line.clear();
        match reader.by_ref().take(4096).read_until(b'\n', &mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {
                if let Ok(mut log) = log.lock() {
                    log.line("candidate stderr", &line);
                }
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::io;
    use std::sync::Arc;

    use super::*;

    /// A sink tests can read back.
    #[derive(Clone, Default)]
    pub(crate) struct Shared(Arc<Mutex<Vec<u8>>>);

    impl Write for Shared {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    impl Shared {
        pub(crate) fn text(&self) -> String {
            String::from_utf8(self.0.lock().unwrap().clone()).unwrap()
        }
    }

    fn drained(stderr: &[u8], cap: usize) -> String {
        let sink = Shared::default();
        drain_stderr(stderr, &Mutex::new(Log::new(Box::new(sink.clone()), cap)));
        sink.text()
    }

    #[test]
    fn workflow_commands_never_appear_verbatim() {
        let hostile = "##[set-output name=x]y\n::add-mask::z\n  ::error::w\n\u{1b}[31m\u{202e}\n";
        let text = drained(hostile.as_bytes(), 4096);
        for verbatim in [
            "##[set-output name=x]y",
            "::add-mask::z",
            "::error::w",
            "\u{1b}",
            "\u{202e}",
        ] {
            assert!(!text.contains(verbatim), "{text}");
        }
        assert_eq!(text.lines().count(), 4);
        assert!(
            text.lines()
                .all(|line| line.starts_with("candidate stderr: ")),
            "{text}"
        );
        assert!(text.is_ascii());
    }

    #[test]
    fn long_lines_are_split_and_the_cap_holds() {
        assert_eq!(drained(&[b'x'; 5000], 1 << 20).lines().count(), 2);
        let text = drained(&[b'x'; 5000], 100);
        assert_eq!(text.len(), 100);
        assert!(text.ends_with('\n'));
    }
}
