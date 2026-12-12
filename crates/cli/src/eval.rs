//! `tc eval --protocol 1`: the candidate side of eval protocol v1
//! (docs/design/crosscheck.md §14.2).
//!
//! Reads request frames until the end of input and answers each with one response frame. Kind
//! `selftest` is answered by [`crate::selftest`] and kind `l4-oracle` by [`crate::l4`], with the
//! game data the request names; any other kind gets an `unsupported kind` error.

use std::io::{Read, Write};
use std::path::Path;

use tc_crosscheck::Error;
use tc_crosscheck::driver::excerpt;
use tc_crosscheck::driver::protocol::{self, Request, Response};

use crate::{l4, selftest};

/// The largest request frame accepted.
pub const REQUEST_CAP: u32 = 64 << 10;

/// Where the sandbox mounts the staged inputs that request paths are relative to.
pub const INPUTS: &str = "/in";

/// Answers every request frame on `input` with one response frame on `output`, until a clean end
/// of input, reading item inputs under `inputs`. A malformed request stops serving: its id is
/// unknown, so it cannot be answered.
pub fn serve(inputs: &Path, input: &mut impl Read, output: &mut impl Write) -> Result<(), Error> {
    let mut l4 = l4::Evaluator::default();
    while let Some(frame) = protocol::read_frame(input, REQUEST_CAP)? {
        let request: Request = serde_json::from_slice(&frame).map_err(|source| Error::Schema {
            what: "request",
            source: source.into(),
        })?;
        let payload = serde_json::to_vec(&answer(inputs, &request, &mut l4)).map_err(|source| {
            Error::Schema {
                what: "response",
                source: source.into(),
            }
        })?;
        protocol::write_frame(output, &payload).map_err(|source| Error::Io {
            context: "writing a response".to_owned(),
            source,
        })?;
    }
    Ok(())
}

fn answer(inputs: &Path, request: &Request, l4: &mut l4::Evaluator) -> Response {
    let answered = match request.kind.as_str() {
        "selftest" => selftest::answer(inputs, &request.input),
        "l4-oracle" => l4.answer(inputs, &request.input, request.data.as_deref()),
        _ => Err("unsupported kind"),
    };
    match answered {
        Ok(output) => Response::Ok {
            id: request.id.clone(),
            output,
        },
        Err(message) => error(request, message),
    }
}

/// An error response; the message is reduced to an excerpt, as the driver requires.
fn error(request: &Request, message: &str) -> Response {
    Response::Error {
        id: request.id.clone(),
        message: excerpt(message),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn framed(payloads: &[&[u8]]) -> Vec<u8> {
        let mut out = Vec::new();
        for payload in payloads {
            protocol::write_frame(&mut out, payload).unwrap();
        }
        out
    }

    fn served(input: &[u8]) -> (Result<(), Error>, Vec<Response>) {
        let mut output = Vec::new();
        let inputs =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/crosscheck/selftest/inputs");
        let result = serve(&inputs, &mut &input[..], &mut output);
        let mut reader = output.as_slice();
        let mut responses = Vec::new();
        while let Some(frame) = protocol::read_frame(&mut reader, u32::MAX).unwrap() {
            responses.push(serde_json::from_slice(&frame).unwrap());
        }
        (result, responses)
    }

    fn unsupported(id: &str) -> Response {
        Response::Error {
            id: id.to_owned(),
            message: "unsupported kind".to_owned(),
        }
    }

    #[test]
    fn serve_answers_each_request_in_order_by_its_kind() {
        let input = framed(&[
            br#"{"id":"a","kind":"selftest","input":"single.json"}"#,
            br#"{"id":"<b>","kind":"l4-parser","input":"single.json"}"#,
            br#"{"id":"c","kind":"selftest","input":"missing.json"}"#,
        ]);
        let (result, responses) = served(&input);
        result.unwrap();
        let single = Response::Ok {
            id: "a".to_owned(),
            output: serde_json::json!({ "count": 1, "sum": 2.5, "product": 2.5 }),
        };
        let unreadable = Response::Error {
            id: "c".to_owned(),
            message: "input unreadable".to_owned(),
        };
        assert_eq!(responses, [single, unsupported("<b>"), unreadable]);
    }

    #[test]
    fn serve_empty_input_ends_cleanly_without_output() {
        let (result, responses) = served(b"");
        result.unwrap();
        assert!(responses.is_empty());
    }

    #[test]
    fn serve_malformed_request_stops_after_earlier_answers() {
        let input = framed(&[br#"{"id":"a","kind":"k","input":"x"}"#, br#"{"id":"b"}"#]);
        let (result, responses) = served(&input);
        assert!(matches!(
            result,
            Err(Error::Schema {
                what: "request",
                ..
            })
        ));
        assert_eq!(responses, [unsupported("a")]);
    }

    #[test]
    fn serve_oversized_or_truncated_frame_is_an_error() {
        let (result, _) = served(&(REQUEST_CAP + 1).to_be_bytes());
        assert!(matches!(result, Err(Error::TooLarge { .. })));
        let (result, _) = served(&framed(&[&[b' '; REQUEST_CAP as usize]]));
        assert!(matches!(
            result,
            Err(Error::Schema {
                what: "request",
                ..
            })
        ));
        let (result, _) = served(&[0, 0]);
        assert!(matches!(result, Err(Error::Truncated { .. })));
    }

    #[test]
    fn error_message_is_reduced_to_an_excerpt() {
        let request = Request {
            id: "a".to_owned(),
            kind: "k".to_owned(),
            input: "x".to_owned(),
            data: None,
        };
        let Response::Error { message, .. } = error(&request, "no <kind> `x`") else {
            panic!("expected an error response");
        };
        assert_eq!(message, "no ?kind? ?x?");
    }
}
