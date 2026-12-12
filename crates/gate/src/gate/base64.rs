//! Standard base64 (RFC 4648 §4), the encoding of file contents in the GitHub contents API.

use anyhow::{Result, bail};

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// `bytes` in padded base64.
#[must_use]
pub fn encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let mut group = [0_u8; 3];
        group[..chunk.len()].copy_from_slice(chunk);
        let bits = (u32::from(group[0]) << 16) | (u32::from(group[1]) << 8) | u32::from(group[2]);
        for (n, shift) in [18_u32, 12, 6, 0].into_iter().enumerate() {
            if n <= chunk.len() {
                out.push(char::from(
                    ALPHABET[usize::try_from((bits >> shift) & 63).unwrap_or(0)],
                ));
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// The bytes of padded base64 `text`, line breaks ignored.
pub fn decode(text: &str) -> Result<Vec<u8>> {
    let digits: Vec<u8> = text
        .bytes()
        .filter(|b| !matches!(b, b'\n' | b'\r'))
        .collect();
    if !digits.len().is_multiple_of(4) {
        bail!("base64 of a length that is not a multiple of 4");
    }
    let mut out = Vec::with_capacity(digits.len() / 4 * 3);
    let quads = digits.len() / 4;
    for (n, quad) in digits.chunks(4).enumerate() {
        let pad = quad.iter().rev().take_while(|b| **b == b'=').count();
        if pad > 2 || (pad > 0 && n + 1 != quads) {
            bail!("misplaced base64 padding");
        }
        let mut bits = 0_u32;
        for &digit in &quad[..4 - pad] {
            let Some(value) = ALPHABET.iter().position(|a| *a == digit) else {
                bail!("a byte that is not a base64 digit");
            };
            bits = (bits << 6) | u32::try_from(value)?;
        }
        bits <<= 6 * u32::try_from(pad)?;
        let bytes = bits.to_be_bytes();
        out.extend_from_slice(&bytes[1..4 - pad]);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encode_and_decode_round_trip_every_padding() {
        let vectors = [
            ("", ""),
            ("M", "TQ=="),
            ("Ma", "TWE="),
            ("Man", "TWFu"),
            ("Many", "TWFueQ=="),
            ("Many ", "TWFueSA="),
            ("Many h", "TWFueSBo"),
        ];
        for (plain, coded) in vectors {
            assert_eq!(encode(plain.as_bytes()), coded);
            assert_eq!(decode(coded).unwrap(), plain.as_bytes());
        }
        let all: Vec<u8> = (0..=255).collect();
        assert_eq!(decode(&encode(&all)).unwrap(), all);
        assert_eq!(decode("TWFu\nTWFu\n").unwrap(), b"ManMan");
    }

    #[test]
    fn decode_rejects_bad_lengths_digits_and_padding() {
        for bad in ["TWF", "TWF*", "TQ==TWFu", "T===", "=TWF"] {
            assert!(decode(bad).is_err(), "{bad}");
        }
    }
}
