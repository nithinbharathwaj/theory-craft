//! Eval protocol v1: frames on the candidate's stdin and stdout.
//!
//! A frame is a big-endian `u32` length followed by that many bytes of JSON. The driver sends one
//! [`Request`] per item and expects exactly one [`Response`] with the same id before the next.
//! The length is checked against the cap before any allocation.

use std::io::{self, Read, Write};

use serde::{Deserialize, Serialize};

use super::excerpt;
use crate::{Error, Mismatch};

/// The protocol version, passed as `--protocol 1`.
pub const VERSION: u32 = 1;

/// A request for one item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    /// The item id the response must echo.
    pub id: String,
    /// The eval kind.
    pub kind: String,
    /// The input path, relative to `/in`.
    pub input: String,
    /// The game data directory, relative to `/in`, for a kind that reads game data.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<String>,
}

/// The candidate's answer for one item.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "lowercase", deny_unknown_fields)]
pub enum Response {
    /// The item was evaluated; `output` is scored later by the BASE comparator.
    Ok {
        /// The echoed item id.
        id: String,
        /// The candidate's output for the item.
        output: serde_json::Value,
    },
    /// The candidate could not evaluate the item.
    Error {
        /// The echoed item id.
        id: String,
        /// Why, as told by the candidate.
        message: String,
    },
}

impl Response {
    /// The echoed item id.
    #[must_use]
    pub fn id(&self) -> &str {
        match self {
            Self::Ok { id, .. } | Self::Error { id, .. } => id,
        }
    }
}

/// Writes one frame holding `payload`.
pub fn write_frame(writer: &mut impl Write, payload: &[u8]) -> io::Result<()> {
    let len = u32::try_from(payload.len())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "frame over 4 GiB"))?;
    writer.write_all(&len.to_be_bytes())?;
    writer.write_all(payload)?;
    writer.flush()
}

/// Reads one frame of at most `cap` bytes. `Ok(None)` is a clean end of stream between frames.
pub fn read_frame(reader: &mut impl Read, cap: u32) -> Result<Option<Vec<u8>>, Error> {
    let mut header = [0_u8; 4];
    let mut filled = 0;
    while filled < header.len() {
        let read = reader
            .read(header.get_mut(filled..).unwrap_or_default())
            .map_err(|e| Error::io("reading a frame header", e))?;
        if read == 0 {
            return if filled == 0 {
                Ok(None)
            } else {
                Err(Error::Truncated {
                    what: "frame header",
                })
            };
        }
        filled += read;
    }
    let len = u32::from_be_bytes(header);
    if len > cap {
        return Err(Error::TooLarge {
            what: "response frame",
            len: u64::from(len),
            cap: u64::from(cap),
        });
    }
    let mut payload = Vec::new();
    reader
        .take(u64::from(len))
        .read_to_end(&mut payload)
        .map_err(|e| Error::io("reading a frame", e))?;
    if payload.len() as u64 == u64::from(len) {
        Ok(Some(payload))
    } else {
        Err(Error::Truncated {
            what: "frame payload",
        })
    }
}

/// Decodes a response payload and checks that it answers `expected_id`.
pub fn decode_response(payload: &[u8], expected_id: &str) -> Result<Response, Error> {
    let response: Response = serde_json::from_slice(payload).map_err(|source| Error::Schema {
        what: "response",
        source: source.into(),
    })?;
    if response.id() == expected_id {
        Ok(response)
    } else {
        Err(Error::Mismatch(Mismatch::ResponseId(excerpt(
            response.id(),
        ))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn framed(payload: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        write_frame(&mut out, payload).unwrap();
        out
    }

    #[test]
    fn frames_round_trip_and_end_cleanly() {
        let mut stream = framed(b"one");
        stream.extend(framed(b""));
        let mut reader = stream.as_slice();
        assert_eq!(read_frame(&mut reader, 8).unwrap().unwrap(), b"one");
        assert_eq!(read_frame(&mut reader, 8).unwrap().unwrap(), b"");
        assert!(read_frame(&mut reader, 8).unwrap().is_none());
    }

    #[test]
    fn a_frame_of_exactly_the_cap_is_accepted() {
        let frame = read_frame(&mut framed(b"1234").as_slice(), 4).unwrap();
        assert_eq!(frame.unwrap(), b"1234");
    }

    #[test]
    fn oversized_and_truncated_frames_are_rejected() {
        let err = read_frame(&mut framed(b"12345").as_slice(), 4).unwrap_err();
        assert!(matches!(err, Error::TooLarge { len: 5, cap: 4, .. }));
        // A huge declared length is rejected before anything is allocated.
        let err = read_frame(&mut [0xff_u8; 4].as_slice(), 1 << 22).unwrap_err();
        assert!(matches!(
            err,
            Error::TooLarge {
                what: "response frame",
                ..
            }
        ));
        let err = read_frame(&mut [0_u8, 0].as_slice(), 8).unwrap_err();
        assert!(matches!(
            err,
            Error::Truncated {
                what: "frame header"
            }
        ));
        let mut cut = framed(b"abcd");
        cut.pop();
        let err = read_frame(&mut cut.as_slice(), 8).unwrap_err();
        assert!(matches!(
            err,
            Error::Truncated {
                what: "frame payload"
            }
        ));
    }

    #[test]
    fn request_data_is_left_out_when_absent_and_round_trips_when_set() {
        let mut request = Request {
            id: "a".to_owned(),
            kind: "l4-oracle".to_owned(),
            input: "x.xml".to_owned(),
            data: None,
        };
        let bytes = serde_json::to_vec(&request).unwrap();
        assert_eq!(bytes, br#"{"id":"a","kind":"l4-oracle","input":"x.xml"}"#);
        request.data = Some("data/base".to_owned());
        let bytes = serde_json::to_vec(&request).unwrap();
        assert_eq!(serde_json::from_slice::<Request>(&bytes).unwrap(), request);
    }

    #[test]
    fn responses_must_parse_and_echo_the_id() {
        let ok = decode_response(br#"{"status":"ok","id":"a","output":{"x":1}}"#, "a").unwrap();
        assert_eq!(ok.id(), "a");
        let err = br#"{"status":"error","id":"a","message":"unsupported"}"#;
        assert!(matches!(
            decode_response(err, "a").unwrap(),
            Response::Error { .. }
        ));
        let other = decode_response(br#"{"status":"ok","id":"<b>","output":1}"#, "a");
        assert!(matches!(other, Err(Error::Mismatch(Mismatch::ResponseId(id))) if id == "?b?"));
        for bad in [
            &br#"{"status":"ok","id":"a"}"#[..],
            br#"{"status":"ok","id":"a","output":1,"extra":2}"#,
            br#"{"status":"maybe","id":"a"}"#,
            b"not json",
        ] {
            let err = decode_response(bad, "a").unwrap_err();
            assert!(matches!(
                err,
                Error::Schema {
                    what: "response",
                    ..
                }
            ));
        }
    }

    #[test]
    fn floats_keep_every_bit_through_decode_results_and_verify() {
        use crate::driver::identity::tests::observed;
        use crate::driver::plan::tests::plan;
        use crate::driver::results::{ItemResult, Outcome, Results, ResultsSchema, verify};
        use crate::driver::sha256_hex;

        let texts = [
            "1.00000000000000011102230246251565404236316680908203125",
            "5.357830195732913e-76",
        ];
        for text in texts {
            let expected = text.parse::<f64>().unwrap().to_bits();
            let payload = format!(r#"{{"status":"ok","id":"a","output":{{"x":{text}}}}}"#);
            let Response::Ok { output, .. } = decode_response(payload.as_bytes(), "a").unwrap()
            else {
                panic!("not ok");
            };
            let plan_bytes = serde_json::to_vec(&plan()).unwrap();
            let item = |id: &str| ItemResult {
                id: id.into(),
                outcome: Outcome::Ok {
                    output: output.clone(),
                },
            };
            let results = Results {
                schema: ResultsSchema::V1,
                plan_sha256: sha256_hex(&plan_bytes),
                identity: plan().identity,
                candidate_sha256: "c".repeat(64),
                items: vec![item("a"), item("b")],
            };
            let results_bytes = serde_json::to_vec(&results).unwrap();
            let (_, verified) = verify(&plan_bytes, &results_bytes, &observed(|_| ())).unwrap();
            let Outcome::Ok { output } = &verified.items[0].outcome else {
                panic!("not ok")
            };
            assert_eq!(output["x"].as_f64().unwrap().to_bits(), expected, "{text}");
        }
    }
}
