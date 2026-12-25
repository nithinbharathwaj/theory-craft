//! The asset package's archive: a ustar tar of one directory, compressed with zstd. Every header
//! field that could vary between builds is fixed, so the same files give the same bytes.

use std::collections::BTreeMap;

use ruzstd::encoding::{CompressionLevel, compress_to_vec};

use crate::Error;

const BLOCK: usize = 512;

/// Archives `files` under the directory `dir`, in name order, as `.tar.zst`.
///
/// # Errors
///
/// [`Error::ArchiveName`] when a path in the archive is longer than a ustar name holds or is not
/// a plain file name.
pub fn archive(dir: &str, files: &BTreeMap<String, Vec<u8>>) -> Result<Vec<u8>, Error> {
    let mut tar = Vec::new();
    push_header(&mut tar, &format!("{dir}/"), 0, b'5')?;
    for (name, bytes) in files {
        if name.contains('/') || name.starts_with('.') {
            return Err(Error::ArchiveName { name: name.clone() });
        }
        push_header(&mut tar, &format!("{dir}/{name}"), bytes.len(), b'0')?;
        tar.extend_from_slice(bytes);
        tar.resize(tar.len().next_multiple_of(BLOCK), 0);
    }
    tar.resize(tar.len() + 2 * BLOCK, 0);
    Ok(compress_to_vec(tar.as_slice(), CompressionLevel::Fastest))
}

/// Appends the header of an entry `path` of `size` bytes and `kind` (`0` file, `5` directory).
fn push_header(tar: &mut Vec<u8>, path: &str, size: usize, kind: u8) -> Result<(), Error> {
    if path.len() > 100 || !path.is_ascii() {
        return Err(Error::ArchiveName {
            name: path.to_owned(),
        });
    }
    let mut header = [0u8; BLOCK];
    let put = |header: &mut [u8; BLOCK], offset: usize, field: &[u8]| {
        if let Some(slot) = header.get_mut(offset..offset + field.len()) {
            slot.copy_from_slice(field);
        }
    };
    let mode: &[u8] = if kind == b'5' {
        b"0000755\0"
    } else {
        b"0000644\0"
    };
    put(&mut header, 0, path.as_bytes());
    put(&mut header, 100, mode);
    put(&mut header, 108, b"0000000\0");
    put(&mut header, 116, b"0000000\0");
    put(&mut header, 124, format!("{size:011o}\0").as_bytes());
    put(&mut header, 136, b"00000000000\0");
    put(&mut header, 148, b"        ");
    put(&mut header, 156, &[kind]);
    put(&mut header, 257, b"ustar\0");
    put(&mut header, 263, b"00");
    let sum: u32 = header.iter().map(|&b| u32::from(b)).sum();
    put(&mut header, 148, format!("{sum:06o}\0 ").as_bytes());
    tar.extend_from_slice(&header);
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use super::*;

    fn unzstd(bytes: &[u8]) -> Vec<u8> {
        let mut source = bytes;
        let mut out = Vec::new();
        ruzstd::decoding::StreamingDecoder::new(&mut source)
            .unwrap()
            .read_to_end(&mut out)
            .unwrap();
        out
    }

    #[test]
    fn archive_is_a_stable_ustar_of_the_files_in_name_order() {
        let files = BTreeMap::from([
            ("b.webp".to_owned(), vec![7; 600]),
            ("a.json".to_owned(), b"{}".to_vec()),
        ]);
        let packed = archive("pob-12345678", &files).unwrap();
        assert_eq!(packed, archive("pob-12345678", &files).unwrap());
        let tar = unzstd(&packed);
        assert_eq!(tar.len(), 512 * (1 + 2 + 3 + 2));
        let name = |at: usize| {
            String::from_utf8_lossy(&tar[at..at + 100])
                .trim_end_matches('\0')
                .to_owned()
        };
        assert_eq!(name(0), "pob-12345678/");
        assert_eq!(tar[156], b'5');
        assert_eq!(name(512), "pob-12345678/a.json");
        assert_eq!(&tar[1024..1026], b"{}");
        assert_eq!(name(1536), "pob-12345678/b.webp");
        assert_eq!(&tar[1536 + 124..1536 + 136], b"00000001130\0");
        assert_eq!(&tar[1536 + 257..1536 + 263], b"ustar\0");
        let header = &tar[1536..2048];
        let stored =
            u32::from_str_radix(std::str::from_utf8(&header[148..154]).unwrap(), 8).unwrap();
        let sum: u32 = header
            .iter()
            .enumerate()
            .map(|(i, &b)| {
                if (148..156).contains(&i) {
                    32
                } else {
                    u32::from(b)
                }
            })
            .sum();
        assert_eq!(stored, sum);
        assert!(tar[2048..].iter().take(600).all(|&b| b == 7));
    }

    #[test]
    fn archive_rejects_names_a_ustar_name_cannot_hold() {
        for name in ["../x", "a/b", ".hidden", &"n".repeat(100)] {
            let files = BTreeMap::from([(name.to_owned(), Vec::new())]);
            assert!(
                matches!(archive("pob-1", &files), Err(Error::ArchiveName { .. })),
                "{name}"
            );
        }
    }
}
