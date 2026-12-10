//! Build codes: build XML compressed with zlib (or gzip), then base64-encoded.
//!
//! Decoding accepts every code PoB2 accepts: both base64 alphabets, mixed too, with every other
//! character (padding included) dropped wherever it appears, and zlib or gzip framing.

use std::io::{ErrorKind, Read, Write as _};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE;
use flate2::Compression;
use flate2::read::{GzDecoder, ZlibDecoder};
use tc_core::RequestBudget;
use tc_core::budget::Counter;

use crate::{BuildError, Limits};

/// Bytes inflated per step before they are appended to the output.
const INFLATE_CHUNK: usize = 32 * 1024;

/// The first two bytes of a gzip member.
const GZIP_MAGIC: [u8; 2] = [0x1f, 0x8b];

/// The stage [`decode`] names when it exhausts the request budget.
const STAGE: &str = "import.code";

/// Decodes a build code into build XML bytes, enforcing `limits` while inflating and charging
/// `budget` as stage `import.code`.
///
/// The decoded bytes and every growth of the output are reserved as memory before they are
/// allocated, and each inflated chunk is charged to [`Counter::InflateBytes`] before it is kept.
///
/// # Errors
///
/// [`BuildError::CodeTooLarge`], [`BuildError::Corrupt`], [`BuildError::Truncated`],
/// [`BuildError::XmlTooLarge`], [`BuildError::OutOfMemory`] or [`BuildError::BudgetExceeded`].
///
/// ```
/// use tc_core::RequestBudget;
///
/// let code = tc_build::encode(b"<PathOfBuilding2/>");
/// let xml = tc_build::decode(&code, &tc_build::Limits::default(), &mut RequestBudget::default())?;
/// assert_eq!(xml, b"<PathOfBuilding2/>");
/// # Ok::<(), tc_build::BuildError>(())
/// ```
// Behaviour reference: src/Classes/ImportTab.lua importCodeHandle § base64 and Inflate @ 0ed218c5
pub fn decode(
    code: &str,
    limits: &Limits,
    budget: &mut RequestBudget,
) -> Result<Vec<u8>, BuildError> {
    if code.len() > limits.max_code_bytes {
        return Err(BuildError::CodeTooLarge {
            len: code.len(),
            max: limits.max_code_bytes,
        });
    }
    let outer = budget.enter_stage(STAGE);
    let decoded =
        decode_base64(code, budget).and_then(|bytes| inflate(&bytes, limits.max_xml_bytes, budget));
    budget.enter_stage(outer);
    decoded
}

/// Encodes build XML as a build code, in the form PoB2 writes: zlib, then padded URL-safe base64.
#[must_use]
pub fn encode(xml: &[u8]) -> String {
    let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), Compression::default());
    // INVARIANT: the encoder writes into a `Vec<u8>`, whose `Write` impl never fails.
    #[allow(clippy::expect_used)]
    let compressed = encoder
        .write_all(xml)
        .and_then(|()| encoder.finish())
        .expect("writing to a Vec cannot fail");
    URL_SAFE.encode(compressed)
}

/// Decodes base64 leniently: characters outside both alphabets are skipped, and bits left over
/// after the last whole byte are dropped. Fails only when the output cannot be reserved.
// Behaviour reference: runtime/lua/base64.lua decode @ 0ed218c5
fn decode_base64(code: &str, budget: &mut RequestBudget) -> Result<Vec<u8>, BuildError> {
    let capacity = code.len() / 4 * 3 + 2;
    budget.reserve_bytes(capacity)?;
    let mut out = Vec::new();
    out.try_reserve_exact(capacity)
        .map_err(|_| BuildError::OutOfMemory)?;
    let (mut bits, mut pending) = (0u32, 0u32);
    for sextet in code.bytes().filter_map(sextet) {
        bits = (bits << 6) | u32::from(sextet);
        pending += 6;
        if pending >= 8 {
            pending -= 8;
            out.push(u8::try_from((bits >> pending) & 0xff).unwrap_or_default());
            bits &= (1 << pending) - 1;
        }
    }
    Ok(out)
}

/// The 6-bit value of a base64 character in either alphabet.
fn sextet(c: u8) -> Option<u8> {
    match c {
        b'A'..=b'Z' => Some(c - b'A'),
        b'a'..=b'z' => Some(c - b'a' + 26),
        b'0'..=b'9' => Some(c - b'0' + 52),
        b'+' | b'-' => Some(62),
        b'/' | b'_' => Some(63),
        _ => None,
    }
}

/// Inflates a zlib or gzip stream, chosen by its header as PoB2 does, failing as soon as the
/// output would exceed `max_out` bytes or `budget`.
// Behaviour reference: src/_SimpleGraphic.def.lua Inflate @ 0ed218c5
fn inflate(
    input: &[u8],
    max_out: usize,
    budget: &mut RequestBudget,
) -> Result<Vec<u8>, BuildError> {
    if input.starts_with(&GZIP_MAGIC) {
        drain_bounded(GzDecoder::new(input), max_out, budget)
    } else {
        drain_bounded(ZlibDecoder::new(input), max_out, budget)
    }
}

/// Reads `decoder` to its end in fixed chunks, never holding more than `max_out` bytes.
fn drain_bounded(
    mut decoder: impl Read,
    max_out: usize,
    budget: &mut RequestBudget,
) -> Result<Vec<u8>, BuildError> {
    let mut out = Vec::new();
    let mut chunk = [0u8; INFLATE_CHUNK];
    loop {
        match decoder.read(&mut chunk) {
            Ok(0) => return Ok(out),
            Ok(n) => append_bounded(
                &mut out,
                chunk.get(..n).unwrap_or_default(),
                max_out,
                budget,
            )?,
            Err(e) if e.kind() == ErrorKind::UnexpectedEof => return Err(BuildError::Truncated),
            Err(_) => return Err(BuildError::Corrupt),
        }
    }
}

/// Appends `data` to `out`, growing it at most to `max_out` bytes of capacity. Within that cap,
/// `data` is charged to [`Counter::InflateBytes`], and the whole new buffer is reserved from
/// `budget` first, since the old one lives until it is copied.
fn append_bounded(
    out: &mut Vec<u8>,
    data: &[u8],
    max_out: usize,
    budget: &mut RequestBudget,
) -> Result<(), BuildError> {
    let needed = out.len() + data.len();
    if needed > max_out {
        return Err(BuildError::XmlTooLarge { max: max_out });
    }
    budget.charge_iter(Counter::InflateBytes, data.len())?;
    if needed > out.capacity() {
        let target = out.capacity().saturating_mul(2).clamp(needed, max_out);
        budget.reserve_bytes(target)?;
        out.try_reserve_exact(target - out.len())
            .map_err(|_| BuildError::OutOfMemory)?;
    }
    out.extend_from_slice(data);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    use tc_core::budget::BudgetLimits;

    fn decode(code: &str, limits: &Limits) -> Result<Vec<u8>, BuildError> {
        super::decode(code, limits, &mut RequestBudget::default())
    }

    fn decode_base64(code: &str) -> Vec<u8> {
        super::decode_base64(code, &mut RequestBudget::default()).unwrap()
    }

    #[test]
    fn output_capacity_never_exceeds_the_cap() {
        let mut out = Vec::new();
        let budget = &mut RequestBudget::default();
        for _ in 0..10 {
            append_bounded(&mut out, &[0; 7], 70, budget).unwrap();
            assert!(out.capacity() <= 70);
        }
        assert!(matches!(
            append_bounded(&mut out, &[0], 70, budget),
            Err(BuildError::XmlTooLarge { max: 70 })
        ));
    }

    #[test]
    fn append_bounded_reserves_each_new_buffer_before_growing() {
        let mut out = Vec::new();
        let budget = &mut RequestBudget::new(BudgetLimits::default().with(Counter::Memory, 24));
        append_bounded(&mut out, &[0; 8], 1000, budget).unwrap();
        append_bounded(&mut out, &[0; 8], 1000, budget).unwrap();
        assert_eq!(budget.used(Counter::Memory), 8 + 16);
        let err = append_bounded(&mut out, &[0; 8], 1000, budget).unwrap_err();
        let BuildError::BudgetExceeded(exceeded) = err else {
            panic!("{err:?}");
        };
        assert_eq!(exceeded.counter, Counter::Memory);
        assert_eq!((out.len(), out.capacity()), (16, 16));
    }

    #[test]
    fn base64_matches_the_reference_decoder() {
        let samples: [&[u8]; 4] = [b"", b"a", b"ab", b"\xff\xfe\x00 build"];
        for bytes in samples {
            for engine in [&base64::engine::general_purpose::STANDARD, &URL_SAFE] {
                assert_eq!(decode_base64(&engine.encode(bytes)), bytes);
            }
        }
        // A lone trailing character carries 6 bits, less than a byte.
        assert_eq!(decode_base64("Zm9vA"), b"foo");
    }

    #[test]
    fn accepts_standard_alphabet_unpadded_and_whitespace() {
        let xml = b"<a b=\"\xff\xfe?>\"/>".repeat(40);
        let code = encode(&xml);
        let variant: String = code
            .trim_end_matches('=')
            .replace('-', "+")
            .replace('_', "/")
            .chars()
            .flat_map(|c| [c, '\n'])
            .collect();
        assert_eq!(decode(&variant, &Limits::default()).unwrap(), xml);
    }

    #[test]
    fn stray_characters_are_dropped_as_pob_does() {
        let xml = b"<PathOfBuilding2><Build/></PathOfBuilding2>".repeat(20);
        let code = encode(&xml);
        let strays = ["$", "=", "é", "\t", "!", "%", "\u{2014}"];
        let noisy: String = code
            .chars()
            .enumerate()
            .flat_map(|(i, c)| [strays[i % strays.len()].to_owned(), c.to_string()])
            .collect();
        assert_eq!(decode(&noisy, &Limits::default()).unwrap(), xml);
    }

    #[test]
    fn gzip_framing_is_accepted() {
        let code = "H4sIAAAAAAAA_7MJSCzJ8E9zKs3MScnMSzfStwMAZVmsdhIAAAA";
        let xml = decode(code, &Limits::default()).unwrap();
        assert_eq!(xml, b"<PathOfBuilding2/>");
    }
}
