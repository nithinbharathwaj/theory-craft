//! The probe candidate (docs/design/crosscheck.md §14.4): a stand-in for `tc eval --protocol 1`
//! that answers each self-test item with BASE's expected output, its first numeric key moved
//! `--skew-ulps` doubles away from zero, and each L4 item as `--l4` chooses. With a skew of 0
//! and `--l4 healthy` it is a healthy candidate.

use std::io::{self, Read, Write};
use std::path::Path;

use anyhow::{Context, Result};
use serde_json::Value;
use tc_canon as canon;
use tc_judge::driver::protocol::{self, Request, Response};

use super::super::corpus::Corpus;
use super::l4::Answers;
use crate::flags::Flags;

/// The largest request frame accepted.
const REQUEST_CAP: u32 = 64 << 10;

/// `probe_candidate --root <checkout> --skew-ulps <n> --l4 <answers> --inputs <dir>`: serves
/// protocol v1 on stdin and stdout, answering from the self-test corpus of `<checkout>`, and L4
/// items as `<answers>` chooses given the staged inputs `<dir>`, all the sandbox would mount.
pub fn run(args: &[&str]) -> Result<()> {
    let flags = Flags::parse(args, &["root", "skew-ulps", "l4", "inputs"])?;
    let corpus = Corpus::load(&flags.path("root")?)?;
    let skew = flags.parse_value("skew-ulps")?;
    let l4: (Answers, _) = (flags.get("l4")?.parse()?, flags.path("inputs")?);
    serve(
        &corpus,
        skew,
        (l4.0, &l4.1),
        &mut io::stdin().lock(),
        &mut io::stdout().lock(),
    )
}

/// Answers every request frame on `input` with one response frame on `output`, L4 requests
/// with `l4`'s answers and staged inputs.
fn serve(
    corpus: &Corpus,
    skew: u64,
    l4: (Answers, &Path),
    input: &mut impl Read,
    output: &mut impl Write,
) -> Result<()> {
    while let Some(frame) = protocol::read_frame(input, REQUEST_CAP)? {
        let request: Request = serde_json::from_slice(&frame).context("parsing a request")?;
        let answered = if request.kind == tc_judge::l4::KIND {
            l4.0.answer(&request.id, l4.1).ok()
        } else {
            answer(corpus, &request.id, skew)
        };
        let response = match answered {
            Some(output) => Response::Ok {
                id: request.id,
                output,
            },
            None => Response::Error {
                id: request.id,
                message: "unknown item".to_owned(),
            },
        };
        let payload = serde_json::to_vec(&response).context("serialising a response")?;
        protocol::write_frame(output, &payload).context("writing a response")?;
    }
    Ok(())
}

/// BASE's expected output for item `id`, its first numeric key in key order moved `skew`
/// doubles away from zero.
fn answer(corpus: &Corpus, id: &str, skew: u64) -> Option<Value> {
    let mut output: Value = serde_json::from_str(&canon::encode(corpus.expected(id)?)).ok()?;
    let number = output
        .as_object_mut()?
        .values_mut()
        .find(|v| v.is_number())?;
    let skewed = f64::from_bits(number.as_f64()?.to_bits().checked_add(skew)?);
    *number = Value::from(skewed);
    Some(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gate::corpus::Judged;
    use crate::gate::corpus::tests::workspace;

    fn served(skew: u64, ids: &[&str]) -> Vec<Response> {
        let corpus = Corpus::load(workspace()).unwrap();
        let mut input = Vec::new();
        for id in ids {
            let request = Request {
                id: (*id).to_owned(),
                kind: "selftest".to_owned(),
                input: "selftest/x.json".to_owned(),
                data: None,
            };
            protocol::write_frame(&mut input, &serde_json::to_vec(&request).unwrap()).unwrap();
        }
        let mut output = Vec::new();
        let l4 = (Answers::Healthy, Path::new("/nonexistent"));
        serve(&corpus, skew, l4, &mut input.as_slice(), &mut output).unwrap();
        let mut reader = output.as_slice();
        let mut responses = Vec::new();
        while let Some(frame) = protocol::read_frame(&mut reader, u32::MAX).unwrap() {
            responses.push(serde_json::from_slice(&frame).unwrap());
        }
        responses
    }

    fn judged(skew: u64, id: &str) -> Judged {
        let corpus = Corpus::load(workspace()).unwrap();
        let [Response::Ok { output, .. }] = &served(skew, &[id])[..] else {
            panic!("no answer for {id}");
        };
        corpus.judge(id, output)
    }

    #[test]
    fn serve_unskewed_answers_pass_the_base_comparator() {
        assert_eq!(judged(0, "selftest.thirds"), Judged::Pass);
        assert_eq!(judged(0, "selftest.cancellation"), Judged::Pass);
    }

    #[test]
    fn serve_five_ulps_skew_fails_exactly_the_first_numeric_key() {
        let fail = Judged::Fail("/count FAIL".to_owned());
        assert_eq!(judged(5, "selftest.sum-tenths"), fail);
        assert_eq!(judged(4, "selftest.sum-tenths"), Judged::Pass);
    }

    #[test]
    fn serve_unknown_item_gets_an_error_and_serving_goes_on() {
        let responses = served(0, &["selftest.other", "selftest.single"]);
        assert!(matches!(&responses[0], Response::Error { id, message }
            if id == "selftest.other" && message == "unknown item"));
        assert!(matches!(&responses[1], Response::Ok { id, .. } if id == "selftest.single"));
    }
}
