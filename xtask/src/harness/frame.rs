//! The framed output stream of docs/design/crosscheck.md §2. A batch script's stdout is a sequence
//! of file records and one end record. It is read here under byte caps, and every path, length
//! and sha256 is checked while the content is staged, before anything is written to its place.

use std::collections::BTreeSet;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::ops::Bound;

use anyhow::{Context, Result, bail, ensure};
use sha2::{Digest, Sha256};

use super::output::Outputs;

/// Byte caps on one framed stream.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Caps {
    /// One file's content.
    pub(crate) file: u64,
    /// The whole stream, record headers included.
    pub(crate) run: u64,
    /// The number of files.
    pub(crate) files: usize,
}

/// The caps of every batch run: 64 MiB per file, 2 GiB and 10,000 files per run.
pub(crate) const OUTPUT_CAPS: Caps = Caps {
    file: 64 << 20,
    run: 2 << 30,
    files: 10_000,
};

/// The longest record header, newline included.
const MAX_HEADER: u64 = 1024;
/// The longest output path, in bytes.
const MAX_PATH: usize = 512;
/// The longest path component, in bytes.
const MAX_COMPONENT: usize = 255;
/// The most components in a path.
const MAX_DEPTH: usize = 16;
/// The extensions an output file may have, so no output can be a file git reads (`HEAD`,
/// `config`, `objects/…`).
const EXTENSIONS: &[&str] = &["json", "txt", "bin", "toml", "csv", "jsonl"];

/// One record header.
#[derive(Debug)]
enum Header<'a> {
    /// `file <len> <sha256> <path>`, followed by exactly `len` bytes of content.
    File {
        len: u64,
        sha256: &'a str,
        path: &'a str,
    },
    /// `end <count>`, the last record.
    End { count: u64 },
}

/// Reads a whole stream from `src` into `outputs`. Every path must lie under one of `prefixes`;
/// the stream must end with an end record whose count matches, followed by EOF.
pub(crate) fn read(
    src: impl Read,
    prefixes: &[String],
    caps: Caps,
    outputs: &mut Outputs,
) -> Result<()> {
    let mut src = BufReader::new(src).take(caps.run);
    let mut claimed = BTreeSet::new();
    loop {
        let line = next_header(&mut src, caps.run)?;
        match parse_header(&line)? {
            Header::End { count } => {
                ensure!(
                    usize::try_from(count) == Ok(claimed.len()),
                    "end record counts {count} files, the stream has {}",
                    claimed.len()
                );
                let mut probe = [0_u8; 1];
                ensure!(
                    src.get_mut().read(&mut probe)? == 0,
                    "bytes follow the end record"
                );
                return Ok(());
            }
            Header::File { len, sha256, path } => {
                check_output_path(path)?;
                ensure!(
                    prefixes.iter().any(|prefix| is_under(path, prefix)),
                    "{path} is outside the script's declared outputs"
                );
                ensure!(len <= caps.file, "{path} exceeds {} bytes", caps.file);
                ensure!(len <= src.limit(), "the run exceeds {} bytes", caps.run);
                ensure!(
                    claimed.len() < caps.files,
                    "the run has more than {} files",
                    caps.files
                );
                claim(&mut claimed, path)?;
                let file = outputs.file(path)?;
                receive(&mut src, len, sha256, path, file)?;
            }
        }
    }
}

/// Reads one header line of at most [`MAX_HEADER`] bytes.
fn next_header(src: &mut io::Take<impl BufRead>, run: u64) -> Result<Vec<u8>> {
    let mut line = Vec::new();
    src.take(MAX_HEADER)
        .read_until(b'\n', &mut line)
        .context("reading a record header")?;
    if line.ends_with(b"\n") {
        line.pop();
        return Ok(line);
    }
    ensure!(src.limit() > 0, "the run exceeds {run} bytes");
    ensure!(!line.is_empty(), "the stream ends without an end record");
    ensure!(
        u64::try_from(line.len()).is_ok_and(|len| len < MAX_HEADER),
        "a record header exceeds {MAX_HEADER} bytes"
    );
    bail!("the stream is truncated inside a record header")
}

fn parse_header(line: &[u8]) -> Result<Header<'_>> {
    let text = std::str::from_utf8(line).context("a record header is not UTF-8")?;
    let fields: Vec<&str> = text.split(' ').collect();
    let header = match fields.as_slice() {
        ["file", len, sha256, path] => decimal(len)
            .filter(|_| is_sha256(sha256))
            .map(|len| Header::File { len, sha256, path }),
        ["end", count] => decimal(count).map(|count| Header::End { count }),
        _ => None,
    };
    header.with_context(|| format!("malformed record header {text:?}"))
}

/// Copies exactly `len` bytes into `file` and checks their sha256 against `sha256`.
fn receive(
    src: &mut impl Read,
    len: u64,
    sha256: &str,
    path: &str,
    file: impl Write,
) -> Result<()> {
    let mut sink = Hashing {
        inner: file,
        hasher: Sha256::new(),
    };
    let copied =
        io::copy(&mut src.take(len), &mut sink).with_context(|| format!("staging {path}"))?;
    ensure!(copied == len, "the stream is truncated inside {path}");
    let got: String = sink
        .hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    ensure!(
        got == sha256,
        "{path}: sha256 is {got}, the header says {sha256}"
    );
    Ok(())
}

/// A writer that hashes what it writes.
struct Hashing<W> {
    inner: W,
    hasher: Sha256,
}

impl<W: Write> Write for Hashing<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let n = self.inner.write(buf)?;
        self.hasher.update(buf.get(..n).unwrap_or_default());
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

/// Adds `path` to the paths so far. A path may appear once and may be neither a directory of
/// another path nor lie under one.
fn claim(claimed: &mut BTreeSet<String>, path: &str) -> Result<()> {
    let below = format!("{path}/");
    let under = claimed
        .range::<str, _>((Bound::Included(below.as_str()), Bound::Unbounded))
        .next();
    ensure!(
        !under.is_some_and(|other| other.starts_with(&below)),
        "{path} is also a directory of another output"
    );
    for (at, _) in path.match_indices('/') {
        let parent = &path[..at];
        ensure!(
            !claimed.contains(parent),
            "{path} lies under the output file {parent}"
        );
    }
    ensure!(claimed.insert(path.to_owned()), "{path} appears twice");
    Ok(())
}

/// An output prefix in `harness/scripts.toml`, and every output path, is relative, at most
/// [`MAX_PATH`] bytes and [`MAX_DEPTH`] components, and made of `/`-separated components of at
/// most [`MAX_COMPONENT`] bytes over `[A-Za-z0-9._-]` that are not `.`, `..` or `.git` in any
/// case.
pub(crate) fn check_path(path: &str) -> Result<()> {
    ensure!(!path.starts_with('/'), "{path:?} is an absolute path");
    ensure!(path.len() <= MAX_PATH, "a path exceeds {MAX_PATH} bytes");
    ensure!(
        path.split('/').count() <= MAX_DEPTH,
        "{path:?} has more than {MAX_DEPTH} components"
    );
    for part in path.split('/') {
        ensure!(
            !matches!(part, "" | "." | "..") && !part.eq_ignore_ascii_case(".git"),
            "{path:?} has an empty, `.`, `..` or `.git` component"
        );
        ensure!(
            part.len() <= MAX_COMPONENT,
            "{path:?} has a component over {MAX_COMPONENT} bytes"
        );
        ensure!(
            part.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b)),
            "{path:?} has a character outside [A-Za-z0-9._-]"
        );
    }
    Ok(())
}

/// An output path also names a file `<stem>.<extension>` with an extension from [`EXTENSIONS`].
fn check_output_path(path: &str) -> Result<()> {
    check_path(path)?;
    let name = path.rsplit('/').next().unwrap_or(path);
    let typed = name
        .rsplit_once('.')
        .is_some_and(|(stem, ext)| !stem.is_empty() && EXTENSIONS.contains(&ext));
    ensure!(
        typed,
        "{path:?} does not end in .{}",
        EXTENSIONS.join(", .")
    );
    ensure!(!name.starts_with('.'), "{path:?} names a hidden file");
    Ok(())
}

fn is_under(path: &str, prefix: &str) -> bool {
    path.strip_prefix(prefix)
        .is_some_and(|rest| rest.starts_with('/'))
}

/// A decimal without sign or leading zeros.
fn decimal(text: &str) -> Option<u64> {
    let canonical = !text.is_empty()
        && text.bytes().all(|b| b.is_ascii_digit())
        && (text == "0" || !text.starts_with('0'));
    if !canonical {
        return None;
    }
    text.parse().ok()
}

fn is_sha256(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use tempfile::TempDir;

    use super::*;

    const CAPS: Caps = Caps {
        file: 8,
        run: 320,
        files: 10,
    };
    /// Room for long paths and headers.
    const WIDE: Caps = Caps { run: 4096, ..CAPS };

    fn sha(bytes: &[u8]) -> String {
        Sha256::digest(bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }

    /// A file record with a correct header.
    fn file(path: &str, bytes: &[u8]) -> Vec<u8> {
        let mut record = format!("file {} {} {path}\n", bytes.len(), sha(bytes)).into_bytes();
        record.extend_from_slice(bytes);
        record
    }

    fn end(count: u64) -> Vec<u8> {
        format!("end {count}\n").into_bytes()
    }

    /// Reads `stream` with the prefix `out` under a fresh root, then commits.
    fn run(stream: &[u8], caps: Caps) -> (TempDir, Result<Vec<String>>) {
        let root = TempDir::new().unwrap();
        let result = Outputs::create(root.path(), &["out".to_owned()]).and_then(|mut outputs| {
            read(stream, &["out".to_owned()], caps, &mut outputs)?;
            outputs.commit()
        });
        (root, result)
    }

    /// Every file under `dir`, relative to it; the empty staging parent is the only directory
    /// that may remain.
    fn files(dir: &Path) -> Vec<String> {
        let mut found = Vec::new();
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                let below = files(&path);
                let name = path.file_name().unwrap().to_str().unwrap().to_owned();
                found.extend(below.into_iter().map(|rel| format!("{name}/{rel}")));
            } else {
                found.push(path.file_name().unwrap().to_str().unwrap().to_owned());
            }
        }
        found.sort();
        found
    }

    #[test]
    fn read_valid_stream_reproduces_every_file_exactly() {
        let binary: Vec<u8> = (0..=255).collect();
        let stream = [
            file("out/a.txt", b"hello\n"),
            file("out/bin/all.bin", &binary),
            file("out/empty.json", b""),
            end(3),
        ]
        .concat();
        let caps = Caps {
            file: 256,
            run: 1024,
            files: 3,
        };
        let (root, result) = run(&stream, caps);
        let paths = ["out/a.txt", "out/bin/all.bin", "out/empty.json"];
        assert_eq!(result.unwrap(), paths);
        assert_eq!(fs::read(root.path().join(paths[0])).unwrap(), b"hello\n");
        assert_eq!(fs::read(root.path().join(paths[1])).unwrap(), binary);
        assert_eq!(fs::read(root.path().join(paths[2])).unwrap(), b"");
        assert_eq!(files(root.path()), paths);
    }

    #[test]
    fn read_empty_stream_with_end_record_writes_nothing() {
        let (root, result) = run(&end(0), CAPS);
        assert!(result.unwrap().is_empty());
        assert!(files(root.path()).is_empty());
    }

    #[test]
    fn read_file_and_run_exactly_at_their_caps_are_accepted() {
        let stream = [file("out/a.txt", b"12345678"), end(1)].concat();
        let exact = Caps {
            file: 8,
            run: u64::try_from(stream.len()).unwrap(),
            files: 1,
        };
        assert!(run(&stream, exact).1.is_ok());
    }

    /// 4 + 255 + 1 + 252 bytes: the longest path, with a component of the longest length.
    #[test]
    fn read_path_and_component_at_their_limits_are_accepted() {
        let path = format!("out/{}/{}.txt", "a".repeat(255), "b".repeat(248));
        assert_eq!(path.len(), 512);
        let deep = format!("out/{}x.txt", "d/".repeat(14));
        let stream = [file(&path, b"x"), file(&deep, b"x"), end(2)].concat();
        assert_eq!(run(&stream, WIDE).1.unwrap(), [path, deep]);
    }

    /// Reads a valid file followed by `bad`, so the rejection must also discard what came
    /// before it, and checks the error and that nothing remains.
    fn assert_rejected(bad: &[u8], caps: Caps, expected: &str) {
        let stream = [file("out/ok.txt", b"ok"), bad.to_vec()].concat();
        let (root, result) = run(&stream, caps);
        let err = format!("{:#}", result.unwrap_err());
        assert!(err.contains(expected), "{expected}: {err}");
        assert_eq!(files(root.path()), Vec::<String>::new(), "{expected}");
    }

    #[test]
    fn read_stream_over_a_cap_is_rejected_and_leaves_nothing() {
        let sha = sha(b"x");
        let four: Vec<u8> = (0..4)
            .flat_map(|n| file(&format!("out/{n}.bin"), b"12345678"))
            .collect();
        assert_rejected(&file("out/big.bin", b"123456789"), CAPS, "exceeds 8 bytes");
        assert_rejected(&four, CAPS, "the run exceeds 320 bytes");
        let long_header = format!("file 1 {sha} out/{}", "x".repeat(400));
        assert_rejected(long_header.as_bytes(), CAPS, "the run exceeds 320 bytes");
        let long_count = format!("end {}\n", "1".repeat(2000));
        assert_rejected(long_count.as_bytes(), WIDE, "header exceeds 1024 bytes");
        let one = Caps { files: 1, ..CAPS };
        assert_rejected(&file("out/b.txt", b"x"), one, "more than 1 files");
    }

    #[test]
    fn read_path_outside_the_declared_outputs_is_rejected_and_leaves_nothing() {
        let rows = [
            ("out/../x.txt", "`..`"),
            ("out/./x.txt", "`..`"),
            ("/out/x.txt", "absolute"),
            ("other/x.txt", "outside the script's declared outputs"),
            ("outx/y.txt", "outside the script's declared outputs"),
            ("out/a\\b.txt", "outside [A-Za-z0-9._-]"),
            ("out/.git/x.txt", "`.git`"),
            ("out/.GIT/x.txt", "`.git`"),
            ("out//x.txt", "empty"),
        ];
        for (path, expected) in rows {
            assert_rejected(&file(path, b"x"), CAPS, expected);
        }
    }

    #[test]
    fn read_path_over_a_size_limit_is_rejected_and_leaves_nothing() {
        let long = format!("out/{}/{}.txt", "a".repeat(255), "b".repeat(249));
        assert_eq!(long.len(), 513);
        assert_rejected(&file(&long, b"x"), WIDE, "exceeds 512 bytes");
        let component = format!("out/{}.txt", "a".repeat(252));
        assert_rejected(&file(&component, b"x"), WIDE, "component over 255 bytes");
        let deep = format!("out/{}x.txt", "d/".repeat(15));
        assert_rejected(&file(&deep, b"x"), WIDE, "more than 16 components");
    }

    /// No output may be a file git reads, as in a bare repository: `HEAD`, `config`, objects.
    #[test]
    fn read_path_without_an_allowed_extension_is_rejected_and_leaves_nothing() {
        for path in [
            "out/evil/HEAD",
            "out/evil/config",
            "out/noext",
            "out/.json",
            "out/x.sh",
            "out/x.lua",
        ] {
            assert_rejected(&file(path, b"x"), CAPS, "does not end in .json");
        }
    }

    /// Hidden names are the commit's own temporaries (`.tc-…`), which stale-output removal skips.
    #[test]
    fn read_hidden_output_name_is_rejected_and_leaves_nothing() {
        for path in ["out/.x.json", "out/.tc-1-0.txt"] {
            assert_rejected(&file(path, b"x"), CAPS, "names a hidden file");
        }
    }

    #[test]
    fn read_duplicate_or_overlapping_paths_are_rejected_and_leave_nothing() {
        assert_rejected(&file("out/ok.txt", b"ok"), CAPS, "out/ok.txt appears twice");
        let under = file("out/ok.txt/x.txt", b"x");
        assert_rejected(&under, CAPS, "lies under the output file out/ok.txt");
        let dir_then_file = [file("out/d.txt/x.txt", b"x"), file("out/d.txt", b"x")].concat();
        assert_rejected(&dir_then_file, CAPS, "out/d.txt is also a directory");
    }

    #[test]
    fn read_corrupt_or_incomplete_stream_is_rejected_and_leaves_nothing() {
        let sha = sha(b"x");
        let rows: [(Vec<u8>, &str); 6] = [
            (
                format!("file 1 {sha} out/x.txt\ny").into_bytes(),
                "out/x.txt: sha256 is",
            ),
            (
                format!("file 2 {sha} out/x.txt\nx").into_bytes(),
                "truncated inside out/x.txt",
            ),
            (Vec::new(), "ends without an end record"),
            (b"end 1".to_vec(), "truncated inside a record header"),
            (end(2), "end record counts 2 files, the stream has 1"),
            (
                [end(1), b"x".to_vec()].concat(),
                "bytes follow the end record",
            ),
        ];
        for (bad, expected) in rows {
            assert_rejected(&bad, CAPS, expected);
        }
    }

    #[test]
    fn read_malformed_header_is_rejected_and_leaves_nothing() {
        let upper = format!("file 1 {} out/x.txt\nx", sha(b"x").to_uppercase());
        let rows: [&[u8]; 6] = [
            b"end 01\n",
            b"end -1\n",
            b"end  1\n",
            b"dir out\n",
            b"file 1 abc out/x.txt\nx",
            upper.as_bytes(),
        ];
        for bad in rows {
            assert_rejected(bad, CAPS, "malformed record header");
        }
        assert_rejected(b"end \xff\n", CAPS, "not UTF-8");
    }
}
