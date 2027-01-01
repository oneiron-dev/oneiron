//! Answers to individual and batched calls, and the caller's challenge exchanges.

pub mod restart;

use crate::connection::{SIGN_THIS_FIRST, SILENT_AFTER, ask, ask_line, ask_raw, fresh_name};
use crate::keys::OwnKey;
use core_vault::ActBody;
use serde::Deserialize;
use serde_json::value::RawValue;
use serde_json::{Value, json};
use std::io::{self, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::Instant;

/// The outcome of a single attempt at a named call.
#[derive(Debug)]
pub enum RawAnswer {
    /// The whole answer, including its LF. Only a done answer has output, possibly empty.
    Reached {
        line: Vec<u8>,
        output: Option<Vec<u8>>,
    },
    /// No complete answer arrived. The act may already have committed.
    NotReached { call: String },
}

/// Tell `params` once, without a beat, signing or retry. Supply a nonempty `call` name.
/// After [`RawAnswer::NotReached`], retry only the same request as the same actor under
/// that name, renewing a spent challenge separately. A malformed complete reply is an error.
pub fn raw_call(door: &Path, params: &str) -> io::Result<RawAnswer> {
    // Deserialize the field directly: a Value would hide a second spelling of the same key.
    #[derive(Deserialize)]
    struct Named {
        call: String,
    }
    let Named { call } = object(params, io::ErrorKind::InvalidInput)?;
    if call.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "empty call name",
        ));
    }
    let params = params.replace(['\r', '\n'], " ");
    let request =
        format!("{{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"call\",\"params\":{params}}}\n");
    let Some(line) = raw_line(door, request.as_bytes()) else {
        return Ok(RawAnswer::NotReached { call });
    };
    let output = raw_output(&line, Some(1))?;
    Ok(RawAnswer::Reached { line, output })
}

// Bound the whole exchange, even if the accept queue is full or bytes arrive one at a time.
fn raw_line(door: &Path, mut request: &[u8]) -> Option<Vec<u8>> {
    let deadline = Instant::now() + SILENT_AFTER;
    let left = || deadline.checked_duration_since(Instant::now());
    // UnixStream has no connect_timeout. Only this thread can send the request: a late
    // connection is dropped without writing anything.
    let (send, recv) = std::sync::mpsc::channel();
    let door = door.to_owned();
    std::thread::Builder::new()
        .spawn(move || send.send(UnixStream::connect(door)).ok())
        .ok()?;
    let mut stream = recv.recv_timeout(left()?).ok()?.ok()?;
    while !request.is_empty() {
        stream.set_write_timeout(Some(left()?)).ok()?;
        let n = stream.write(request).ok()?;
        if n == 0 {
            return None;
        }
        request = &request[n..];
    }
    let mut line = Vec::new();
    let mut buf = [0; 8192];
    loop {
        stream.set_read_timeout(Some(left()?)).ok()?;
        let n = stream.read(&mut buf).ok()?;
        if n == 0 {
            return None;
        }
        if let Some(end) = buf[..n].iter().position(|&b| b == b'\n') {
            line.extend_from_slice(&buf[..=end]);
            return Some(line);
        }
        line.extend_from_slice(&buf[..n]);
    }
}

// Serde also reads a struct from a positional array. The door speaks objects only.
fn object<T: serde::de::DeserializeOwned>(text: &str, kind: io::ErrorKind) -> io::Result<T> {
    if !text.trim_start().starts_with('{') {
        return Err(io::Error::new(kind, "expected a JSON object"));
    }
    serde_json::from_str(text).map_err(|e| io::Error::new(kind, e))
}

#[derive(Deserialize)]
struct CallReply {
    jsonrpc: String,
    id: u64,
    #[serde(default, deserialize_with = "reply_body")]
    result: Option<CallResult>,
    #[serde(default, deserialize_with = "reply_body")]
    error: Option<CallError>,
}

// Only an absent member is None: an explicit null is not a result or error object.
fn reply_body<'de, D, T>(d: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::de::DeserializeOwned,
{
    let raw = <&RawValue>::deserialize(d)?;
    object(raw.get(), io::ErrorKind::InvalidData)
        .map(Some)
        .map_err(serde::de::Error::custom)
}

#[derive(Deserialize)]
struct CallResult {
    answer: String,
    receipt: Value,
    held: Option<Value>,
    output_raw: Option<String>,
}

#[derive(Deserialize)]
struct CallError {
    #[serde(rename = "code")]
    _code: i64,
    #[serde(rename = "message")]
    _message: String,
}

/// The output of the whole reply `line` to a call. `id`: the request id the reply must carry, unless
/// a held connection matched the reply to its request by its id already.
fn raw_output(line: &[u8], id: Option<u64>) -> io::Result<Option<Vec<u8>>> {
    let invalid = io::ErrorKind::InvalidData;
    let text = std::str::from_utf8(line).map_err(|e| io::Error::new(invalid, e))?;
    let reply: CallReply = object(text, invalid)?;
    let ours = id.is_none_or(|id| id == reply.id);
    let result = match (reply.jsonrpc.as_str(), ours, reply.result, reply.error) {
        ("2.0", true, None, Some(_)) => return Ok(None),
        ("2.0", true, Some(result), None) if !result.receipt.is_null() => result,
        _ => return Err(io::Error::new(invalid, "invalid call reply")),
    };
    match result.answer.as_str() {
        "done" => result
            .output_raw
            .as_deref()
            .and_then(core_base::hex::decode_vec_any_case)
            .map(Some)
            .ok_or_else(|| io::Error::new(invalid, "missing or invalid output_raw")),
        "held" if result.held.is_some() => Ok(None),
        _ => Err(io::Error::new(invalid, "invalid call result")),
    }
}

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

/// The optional observer list on a challenge, calls or status reply. Older doors omit it.
pub fn host_moments(asked: &Value) -> Vec<String> {
    asked["result"]["host_moments"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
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
pub const ROUNDS: usize = 8;

fn invalid(e: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, e)
}

/// One call through the door at `door`, proved by the caller's own `key`. `params` are the call's
/// params as JSON text (`verb`, `args`, `place`, ...; `call`, its name, is drawn when absent). The
/// challenge for the call is asked and signed, and the call told; while the Gate answers
/// `gate.sign_this_first`, each act it asks of this key is signed as it stands, handed in, and the
/// SAME call told again. Signs nothing the Gate did not ask of this key. Gives the last answer as
/// it came, and the number of acts signed.
pub fn call_as(door: &Path, key: &OwnKey, params: &str) -> io::Result<(Value, usize)> {
    let read: Value = serde_json::from_str(params)
        .map_err(|e| invalid(format!("the params are no JSON: {e}")))?;
    let (name, rest, is_fresh) = match read.get("call").and_then(Value::as_str) {
        Some(name) => (name.to_string(), params.to_string(), false),
        None => {
            let name = fresh_name();
            (
                name.clone(),
                with_first(&json!({"call": name}), params),
                true,
            )
        }
    };
    let mut signed = 0;
    for _round in 0..=ROUNDS {
        let asked = ask_line(
            door,
            "challenge",
            &json!({"call": name}).to_string(),
            is_fresh,
        )?;
        let proof = key.prove(&asked["result"]["challenge"]).map_err(invalid)?;
        let answer = ask_raw(door, "call", &with_first(&json!({"as": proof}), &rest))?;
        if answer.pointer("/error/data/word").and_then(Value::as_str) != Some(SIGN_THIS_FIRST) {
            return Ok((answer, signed));
        }
        match sign_asked(door, key, &name)? {
            0 => return Ok((answer, signed)),
            more => signed += more,
        }
    }
    Err(io::Error::other(format!(
        "the Gate asked this key to sign more than {ROUNDS} acts for one call"
    )))
}

/// Signs what the Gate asks of this key before the call `name` (it answered `gate.sign_this_first`),
/// each act as it stands, and hands them in: how many. None are signed or handed in when it asks
/// this key for none; the call is told again only after some were.
pub fn sign_asked(door: &Path, key: &OwnKey, name: &str) -> io::Result<usize> {
    // The frames are read as this key's own: proved over a fresh challenge of the same call.
    let asked = ask(door, "challenge", &json!({"call": name}))?;
    let proof = key.prove(&asked["result"]["challenge"]).map_err(invalid)?;
    let asked = ask(door, "acts_to_sign", &json!({"call": name, "as": proof}))?;
    let frames: Vec<String> = asked
        .pointer("/result/acts_raw")
        .and_then(|raw| serde_json::from_value(raw.clone()).ok())
        .unwrap_or_default();
    let mut acts = Vec::new();
    for frame in frames {
        let body: ActBody = core_base::hex::decode_vec_any_case(&frame)
            .and_then(|bytes| postcard::from_bytes(&bytes).ok())
            .ok_or_else(|| invalid(format!("an act to sign does not read: {frame}")))?;
        let Some(act) = key.sign_act(body).map_err(invalid)? else {
            return Ok(0);
        };
        acts.push(core_base::hex::encode(
            &postcard::to_allocvec(&act).expect("a signed act encodes"),
        ));
    }
    if !acts.is_empty() {
        ask(
            door,
            "hand_signed_acts",
            &json!({"call": name, "acts_raw": acts}),
        )?;
    }
    Ok(acts.len())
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
    fresh_proofs_as_with_moments(door, key, n).map(|(proofs, _)| proofs)
}

/// As [`fresh_proofs_as`], also returning the host moments advertised with the challenges.
pub fn fresh_proofs_as_with_moments(
    door: &Path,
    key: &OwnKey,
    n: usize,
) -> io::Result<(Vec<(String, Value)>, Vec<String>)> {
    let names: Vec<String> = (0..n).map(|_| fresh_name()).collect();
    let asked = ask_line(
        door,
        "challenge",
        &json!({"calls": names}).to_string(),
        true,
    )?;
    let proofs = names
        .into_iter()
        .zip(challenges(&asked, n)?)
        .map(|(name, c)| {
            key.prove(&c["challenge"])
                .map(|proof| (name, proof))
                .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))
        })
        .collect::<io::Result<_>>()?;
    Ok((proofs, host_moments(&asked)))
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::BufRead;
    use std::os::unix::net::UnixListener;

    // A done reply with no receipt must not be acted on as a committed call.
    #[test]
    fn a_done_reply_with_a_null_receipt_is_not_reached() {
        let dir = tempfile::tempdir().unwrap();
        let door = dir.path().join("door.sock");
        let listener = UnixListener::bind(&door).unwrap();
        let server = std::thread::spawn(move || {
            for receipt in ["null", "{\"row\":1}"] {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = String::new();
                std::io::BufReader::new(&stream)
                    .read_line(&mut request)
                    .unwrap();
                writeln!(
                    stream,
                    "{{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{{\"answer\":\"done\",\"receipt\":{receipt},\"held\":null,\"output_raw\":\"6869\"}}}}"
                )
                .unwrap();
            }
        });
        let refused = raw_call(&door, "{\"call\":\"one-call\"}");
        assert!(
            matches!(&refused, Err(e) if e.kind() == io::ErrorKind::InvalidData),
            "a done reply with a null receipt was taken as reached: {refused:?}"
        );
        match raw_call(&door, "{\"call\":\"one-call\"}") {
            Ok(RawAnswer::Reached { output, .. }) => {
                assert_eq!(output, Some(b"hi".to_vec()), "the receipted output differs")
            }
            other => panic!("a done reply with a receipt was not reached: {other:?}"),
        }
        server.join().unwrap();
    }
}
