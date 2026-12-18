//! Room arrivals after a commit cursor, alone or on the same line as a batch of calls, and one
//! caller's watch of a room from the last commit it delivered.

use crate::answers::fresh_proofs_as;
use crate::connection::{ask, ask_calls_with};
use crate::keys::OwnKey;
use core_secret::PublicKey;
use serde_json::{Value, json};
use std::collections::HashSet;
use std::io;
use std::path::Path;

/// Ask for the turns received after `after`. The params carry `room`, `after`, `place` and
/// the caller's proofs in `calls`. The result's `commit` is the next cursor.
pub fn arrived(door: &Path, params: &Value) -> io::Result<Value> {
    ask(door, "arrived", params)
}

/// Ask for arrivals after the calls. Older doors may omit the arrivals answer.
pub fn calls_with_arrivals(
    door: &Path,
    calls: &[String],
    params: &Value,
) -> io::Result<(Vec<Value>, Option<Value>)> {
    ask_calls_with(door, calls, Some(params))
}

/// The proofs one poll hands to `arrived`: the door reads the room as the caller with the first,
/// and each turn that came in with one of the rest (`hosts/node/src/door.rs`, `door_arrived`).
const PROOFS: usize = 32;

/// One caller's watch of one room at one place: the turns carried in from another machine, by
/// polling the door's `arrived` from the last commit the watch delivered (the door pushes
/// nothing). The cursor moves only when a page of turns is handed out.
pub struct ArrivalWatch {
    room: String,
    place: Value,
    cursor: u64,
    /// The caller whose watch this is: the key of its first poll.
    caller: Option<PublicKey>,
}

/// What one poll of an [`ArrivalWatch`] gives.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ArrivalPage {
    /// The ids of the turns that came in after the cursor and that the caller reads, in the order
    /// the door gave them, and the commit the cursor moved to. An empty list says no more than
    /// that: none came in, or the caller does not read the room.
    Turns { commit: u64, turns: Vec<String> },
    /// The door names no turn after the cursor: it does not hold every one that came in, or the
    /// caller's proofs did not reach. The cursor stays: read the room back as the caller, then
    /// watch anew from `commit`. No promise is made of the turns before it.
    Reread { commit: u64 },
    /// The door refused `arrived`: its whole answer. The cursor stays.
    Refused { answer: Value },
}

impl ArrivalWatch {
    /// A watch of the room `room` (its id in hex) at `place`, from the commit `after`.
    pub fn new(room: &str, place: Value, after: u64) -> Self {
        ArrivalWatch {
            room: room.to_string(),
            place,
            cursor: after,
            caller: None,
        }
    }

    /// The commit the watch delivered last; before any, the `after` it began at.
    pub fn cursor(&self) -> u64 {
        self.cursor
    }

    /// One poll of the door at `door` as `key`: 32 fresh names, their challenges asked in ONE
    /// request at that door and signed by `key`, then ONE `arrived` there from the cursor, each
    /// name with its proof in the order challenged. The whole answer is read before any of it is
    /// handed out. A refusal of `arrived` is [`ArrivalPage::Refused`]; a failed challenge, a lost
    /// answer or an I/O error is `Err`, an answer that does not read is `InvalidData`, and a key
    /// other than the first poll's is `InvalidInput` (nothing asked). None of those moves the
    /// cursor: the next poll asks from it again, with names never told before.
    pub fn poll(&mut self, door: &Path, key: &OwnKey) -> io::Result<ArrivalPage> {
        if *self.caller.get_or_insert(key.public()) != key.public() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "arrived: this watch is another caller's",
            ));
        }
        let calls: Vec<Value> = fresh_proofs_as(door, key, PROOFS)?
            .into_iter()
            .map(|(name, proof)| json!({"call": name, "as": proof}))
            .collect();
        let params = json!({
            "room": self.room,
            "place": self.place,
            "after": self.cursor,
            "calls": calls,
        });
        let page = page_of(arrived(door, &params)?, self.cursor)?;
        if let ArrivalPage::Turns { commit, .. } = page {
            self.cursor = commit;
        }
        Ok(page)
    }
}

fn invalid(why: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, format!("arrived: {why}"))
}

/// The page of the door's answer to `arrived` from `cursor`: JSON-RPC 2.0 for the request's id 1,
/// with a result or an error, not both.
fn page_of(answer: Value, cursor: u64) -> io::Result<ArrivalPage> {
    if answer.get("jsonrpc").and_then(Value::as_str) != Some("2.0")
        || answer.get("id").and_then(Value::as_u64) != Some(1)
    {
        return Err(invalid(
            "the answer is no JSON-RPC 2.0 answer to the request of id 1",
        ));
    }
    match (answer.get("result"), answer.get("error")) {
        (Some(result), None) => turns_page(result, cursor),
        (None, Some(error)) if is_error(error) => Ok(ArrivalPage::Refused { answer }),
        (None, Some(_)) => Err(invalid("the error names no code and message")),
        _ => Err(invalid(
            "the answer holds neither or both of a result and an error",
        )),
    }
}

/// A JSON-RPC error: an object with a whole number `code` and a text `message`.
fn is_error(error: &Value) -> bool {
    error.get("code").is_some_and(Value::is_i64)
        && error.get("message").is_some_and(Value::is_string)
}

/// The page of a result read after `cursor`: `commit` a whole number not below it, `kept` true or
/// false, and `turns` the turns' ids; turns only with `kept` true and a commit past the cursor.
fn turns_page(result: &Value, cursor: u64) -> io::Result<ArrivalPage> {
    let commit = result
        .get("commit")
        .and_then(Value::as_u64)
        .ok_or_else(|| invalid("`commit` is no whole number"))?;
    let kept = result
        .get("kept")
        .and_then(Value::as_bool)
        .ok_or_else(|| invalid("`kept` is neither true nor false"))?;
    let turns = turn_ids(result.get("turns"))?;
    if commit < cursor {
        return Err(invalid("`commit` is before the cursor"));
    }
    match (kept, turns.is_empty()) {
        (false, true) => Ok(ArrivalPage::Reread { commit }),
        (false, false) => Err(invalid("turns are named with `kept` false")),
        (true, false) if commit == cursor => Err(invalid("turns are named at the cursor's commit")),
        (true, _) => Ok(ArrivalPage::Turns { commit, turns }),
    }
}

/// The ids of `turns`: a list of ids as the door writes a stored id (the lowercase hex of its 33
/// stored bytes), none twice.
fn turn_ids(turns: Option<&Value>) -> io::Result<Vec<String>> {
    let listed = turns
        .and_then(Value::as_array)
        .ok_or_else(|| invalid("`turns` is no list"))?;
    let mut seen = HashSet::new();
    let mut ids = Vec::with_capacity(listed.len());
    for turn in listed {
        let id = turn
            .as_str()
            .filter(|id| is_stored_id(id))
            .ok_or_else(|| invalid("a turn is no id in the door's hex"))?;
        if !seen.insert(id) {
            return Err(invalid("a turn is named twice"));
        }
        ids.push(id.to_string());
    }
    Ok(ids)
}

/// Whether `text` is an id as the door writes one: the lowercase hex of its stored form.
fn is_stored_id(text: &str) -> bool {
    core_base::hex::decode::<33>(text)
        .is_some_and(|stored| core_base::Id::from_stored(&stored).is_some())
}
