//! Answers to individual and batched calls, and the caller's challenge exchanges.

use crate::connection::{SIGN_THIS_FIRST, ask, ask_line, ask_raw, fresh_name};
use crate::keys::OwnKey;
use core_vault::ActBody;
use serde_json::{Value, json};
use std::io;
use std::path::Path;

pub(crate) fn parse_answer(line: &str) -> io::Result<Value> {
    serde_json::from_str(line).map_err(|e| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("the door's answer is no JSON: {e}"),
        )
    })
}

fn error_message(asked: &Value) -> &str {
    asked
        .pointer("/error/message")
        .and_then(Value::as_str)
        .unwrap_or("its answer names none")
}

pub(crate) fn call_answers(asked: &Value, n: usize) -> io::Result<(Vec<Value>, Option<Value>)> {
    match asked.pointer("/result/answers").and_then(Value::as_array) {
        Some(answers) if answers.len() == n => {
            Ok((answers.clone(), asked.pointer("/result/arrived").cloned()))
        }
        _ => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "the door did not answer each of {n} calls: {}",
                error_message(asked)
            ),
        )),
    }
}

fn challenges(asked: &Value, n: usize) -> io::Result<&[Value]> {
    match asked
        .pointer("/result/challenges")
        .and_then(Value::as_array)
    {
        Some(challenges) if challenges.len() == n => Ok(challenges),
        _ => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "the door gave no challenge for each of {n} calls: {}",
                error_message(asked)
            ),
        )),
    }
}

/// How many acts the Gate may ask this key to sign for one call: it asks one a round.
const ROUNDS: usize = 8;

/// One call through the door at `door`, proved by the caller's own `key`. `params` are the call's
/// params as JSON text (`verb`, `args`, `place`, ...; `call`, its name, is drawn when absent). The
/// challenge for the call is asked and signed, and the call told; while the Gate answers
/// `gate.sign_this_first`, each act it asks of this key is signed as it stands, handed in, and the
/// SAME call told again. Signs nothing the Gate did not ask of this key. Gives the last answer as
/// it came, and the number of acts signed.
pub fn call_as(door: &Path, key: &OwnKey, params: &str) -> io::Result<(Value, usize)> {
    let invalid = |e: String| io::Error::new(io::ErrorKind::InvalidInput, e);
    let read: Value = serde_json::from_str(params)
        .map_err(|e| invalid(format!("the params are no JSON: {e}")))?;
    let (name, rest) = match read.get("call").and_then(Value::as_str) {
        Some(name) => (name.to_string(), params.to_string()),
        None => {
            let name = fresh_name();
            (name.clone(), with_first(&json!({"call": name}), params))
        }
    };
    let mut signed = 0;
    for _round in 0..=ROUNDS {
        let asked = ask(door, "challenge", &json!({"call": name}))?;
        let proof = key.prove(&asked["result"]["challenge"]).map_err(invalid)?;
        let answer = ask_raw(door, "call", &with_first(&json!({"as": proof}), &rest))?;
        if answer.pointer("/error/data/word").and_then(Value::as_str) != Some(SIGN_THIS_FIRST) {
            return Ok((answer, signed));
        }
        // The frames are read as this key's own: proved over a fresh challenge of the same call.
        let asked = ask(door, "challenge", &json!({"call": name}))?;
        let proof = key.prove(&asked["result"]["challenge"]).map_err(invalid)?;
        let asked = ask(door, "acts_to_sign", &json!({"call": name, "as": proof}))?;
        let frames: Vec<String> = asked
            .pointer("/result/acts_raw")
            .and_then(|raw| serde_json::from_value(raw.clone()).ok())
            .unwrap_or_default();
        if frames.is_empty() {
            return Ok((answer, signed));
        }
        let mut acts = Vec::new();
        for frame in frames {
            let body: ActBody = core_base::hex::decode_vec_any_case(&frame)
                .and_then(|bytes| postcard::from_bytes(&bytes).ok())
                .ok_or_else(|| invalid(format!("an act to sign does not read: {frame}")))?;
            let Some(act) = key.sign_act(body).map_err(invalid)? else {
                return Ok((answer, signed));
            };
            acts.push(core_base::hex::encode(
                &postcard::to_allocvec(&act).expect("a signed act encodes"),
            ));
        }
        signed += acts.len();
        ask(
            door,
            "hand_signed_acts",
            &json!({"call": name, "acts_raw": acts}),
        )?;
    }
    Err(io::Error::other(format!(
        "the Gate asked this key to sign more than {ROUNDS} acts for one call"
    )))
}

/// The proofs of `key` for the calls of `names`, in their order: their challenges are asked in ONE
/// request at the door and each is signed. A proof is what a call's `as` takes.
pub fn proofs_as(door: &Path, key: &OwnKey, names: &[String]) -> io::Result<Vec<Value>> {
    let asked = ask(door, "challenge", &json!({"calls": names}))?;
    challenges(&asked, names.len())?
        .iter()
        .map(|c| {
            key.prove(&c["challenge"])
                .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))
        })
        .collect()
}

/// `n` calls' names, none told before, with the proofs of `key` for them: their challenges asked
/// in ONE request at the door, with no beat before it (row hole-hook-start-time-red-on-head): a
/// challenge of fresh names applies nothing and its names are never told again, so a path silent
/// under it loses nothing (its calls were not sent).
pub fn fresh_proofs_as(door: &Path, key: &OwnKey, n: usize) -> io::Result<Vec<(String, Value)>> {
    let names: Vec<String> = (0..n).map(|_| fresh_name()).collect();
    let asked = ask_line(
        door,
        "challenge",
        &json!({"calls": names}).to_string(),
        true,
    )?;
    names
        .into_iter()
        .zip(challenges(&asked, n)?)
        .map(|(name, c)| {
            key.prove(&c["challenge"])
                .map(|proof| (name, proof))
                .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))
        })
        .collect()
}

/// The JSON object `params` with the fields of `first` written before its own, in the order each
/// is written.
fn with_first(first: &Value, params: &str) -> String {
    let first = first.to_string();
    let rest = params.trim().strip_prefix('{').unwrap_or("}").trim_start();
    if rest.starts_with('}') {
        first
    } else {
        format!("{},{rest}", &first[..first.len() - 1])
    }
}
