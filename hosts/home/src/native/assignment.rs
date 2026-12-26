//! Verify one ready or claimed task dispatch against its real brief at table place `T`
//! without claiming.

use core_pack_api::base::fingerprint::{Id, file_hash};
use core_pack_api::base::hex;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::scope::{Axis, Place};
use core_pack_api::rows::store::{Row, RowKey, row_positional};
use host_node::door::{self, OwnKey};
use pack_tasks::forms::{
    Brief, BriefRef, BriefSeen, DispatchQuery, DispatchSeen, TaskSeen, TaskState,
};
use pack_tasks::{kinds, words};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::fmt;
use std::path::Path;

const GET_VERB: &str = "tasks.get";
const BRIEF_VERB: &str = "tasks.brief";
const READ_ROW_VERB: &str = "memory.read_row";
const MISSING_POWER_WORD: &str = "grant.missing_power";
const WRONG_PLACE_PREFIX: &str = "wrong place: ";
const DOOR_PREFIX: &str = "door ";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub table: Place,
    pub task: Id,
    pub builder: Id,
    pub revision: u32,
    pub digest: [u8; 32],
    pub claimed_try: Option<Id>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Verified {
    pub table: Place,
    pub task: Id,
    pub builder: Id,
    pub revision: u32,
    pub digest: [u8; 32],
    pub claimed_try: Option<Id>,
    pub key: RowKey,
    pub brief: Brief,
    pub brief_bytes: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stop {
    Door(String),
    Read(String),
    WrongPlace(String),
    WrongTask {
        expected: Id,
        actual: Id,
    },
    WrongAssignee {
        expected: Id,
        actual: Option<Id>,
    },
    WrongState {
        expected: TaskState,
        actual: TaskState,
    },
    NotReady,
    Forked {
        pair: Option<(Id, Id)>,
    },
    WrongHolder {
        expected: Option<Id>,
        actual: Option<Id>,
    },
    OpenTry {
        actual: Id,
    },
    TryMismatch {
        expected: Id,
        actual: Option<Id>,
    },
    RevisionMismatch {
        expected: u32,
        numbered: u32,
        newest: u32,
    },
    DigestMismatch {
        expected: [u8; 32],
        actual: [u8; 32],
    },
}

impl fmt::Display for Stop {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Stop::Door(detail) => f.write_str(detail),
            Stop::Read(detail) => write!(f, "read error: {detail}"),
            Stop::WrongPlace(detail) => f.write_str(detail),
            Stop::WrongTask { expected, actual } => {
                write!(f, "wrong task: expected {expected}, got {actual}")
            }
            Stop::WrongAssignee { expected, actual } => {
                write!(f, "wrong assignee: expected {expected}, got {actual:?}")
            }
            Stop::WrongState { expected, actual } => {
                write!(
                    f,
                    "wrong state: expected {}, got {}",
                    expected.word(),
                    actual.word()
                )
            }
            Stop::NotReady => write!(f, "task is not ready"),
            Stop::Forked { pair } => write!(f, "task assignment is forked: {pair:?}"),
            Stop::WrongHolder { expected, actual } => {
                write!(f, "wrong holder: expected {expected:?}, got {actual:?}")
            }
            Stop::OpenTry { actual } => write!(f, "unexpected open try {actual}"),
            Stop::TryMismatch { expected, actual } => {
                write!(f, "try mismatch: expected {expected}, got {actual:?}")
            }
            Stop::RevisionMismatch {
                expected,
                numbered,
                newest,
            } => write!(
                f,
                "revision mismatch: expected {expected}, numbered {numbered}, newest {newest}"
            ),
            Stop::DigestMismatch { expected, actual } => write!(
                f,
                "digest mismatch: expected {}, got {}",
                hex::encode(expected),
                hex::encode(actual)
            ),
        }
    }
}

impl std::error::Error for Stop {}

impl From<String> for Stop {
    fn from(detail: String) -> Self {
        if detail.starts_with(WRONG_PLACE_PREFIX) {
            Stop::WrongPlace(detail)
        } else if detail.starts_with(DOOR_PREFIX) {
            Stop::Door(detail)
        } else {
            Stop::Read(detail)
        }
    }
}

impl From<&str> for Stop {
    fn from(detail: &str) -> Self {
        Stop::from(detail.to_string())
    }
}

pub trait TaskReader {
    fn get_task(&mut self, table: Place, task: Id) -> Result<TaskSeen, String>;
    fn get_brief(&mut self, table: Place, task: Id, revision: u32) -> Result<BriefSeen, String>;
}

pub struct DoorReader<'a> {
    door: &'a Path,
    key: &'a OwnKey,
    lost: bool,
}

#[derive(Deserialize)]
struct SeenRowWire {
    key: RowKey,
    #[serde(with = "row_positional")]
    row: Row,
}

#[derive(Deserialize)]
struct ReceiptMeta {
    verb: String,
    end: String,
    place: Place,
    changed: Vec<Value>,
    acts: Vec<Value>,
}

struct ConfirmedPlace(Place);

fn confirm_place(expected: Place, actual: Place) -> Result<ConfirmedPlace, String> {
    if actual != expected {
        return Err(wrong_place_msg(expected, actual));
    }
    Ok(ConfirmedPlace(actual))
}

fn axis_or_whole(axis: Axis, keep: bool) -> Axis {
    if keep { axis } else { Axis::Whole }
}

fn wider_places(table: Place) -> Vec<Place> {
    let mut out = Vec::new();
    for mask in 0u8..7 {
        let place = Place {
            world: table.world,
            facet: axis_or_whole(table.facet, mask & 1 != 0),
            relationship: axis_or_whole(table.relationship, mask & 2 != 0),
            project: axis_or_whole(table.project, mask & 4 != 0),
        };
        if place != table && !out.contains(&place) {
            out.push(place);
        }
    }
    out
}

impl<'a> DoorReader<'a> {
    pub fn new(door: &'a Path, key: &'a OwnKey) -> Self {
        Self {
            door,
            key,
            lost: false,
        }
    }

    #[allow(dead_code)]
    pub fn was_lost(&self) -> bool {
        self.lost
    }

    fn call_bytes<A: Serialize>(
        &mut self,
        verb: &'static str,
        place: Place,
        args: &A,
    ) -> Result<(Vec<u8>, Place), String> {
        let raw = postcard::to_allocvec(args).map_err(|err| format!("{verb} encode: {err}"))?;
        let mut proofs = door::fresh_proofs_as(self.door, self.key, 1).map_err(|err| {
            self.lost = true;
            format!("door {verb} failed: {err}")
        })?;
        let (call, proof) = proofs
            .pop()
            .ok_or_else(|| format!("{verb}: missing challenge proof"))?;
        let params = json!({
            "call": call,
            "as": proof,
            "verb": verb,
            "place": place,
            "args_raw": hex::encode(&raw),
        });
        let reply = door::ask(self.door, "call", &params).map_err(|err| {
            self.lost = true;
            format!("door {verb} failed: {err}")
        })?;
        decode_reply_bytes(verb, &reply)
    }

    fn call_raw<A: Serialize, O: DeserializeOwned>(
        &mut self,
        verb: &'static str,
        place: Place,
        args: &A,
    ) -> Result<(O, Place), String> {
        let (bytes, receipt_place) = self.call_bytes(verb, place, args)?;
        Ok((decode_exact(verb, &bytes)?, receipt_place))
    }

    fn call_task_get(
        &mut self,
        place: Place,
        task: Id,
    ) -> Result<(TaskSeen, Option<DispatchSeen>, Place), String> {
        let query = DispatchQuery {
            task,
            dispatch_view: true,
        };
        let (bytes, receipt_place) = self.call_bytes(GET_VERB, place, &query)?;
        let (seen, dispatch) = decode_task_reply(&bytes)?;
        Ok((seen, dispatch, receipt_place))
    }

    fn read_row(&mut self, table: Place, key: &RowKey) -> Result<Option<SeenRowWire>, String> {
        let (row, receipt_place) =
            self.call_raw::<RowKey, Option<SeenRowWire>>(READ_ROW_VERB, table, key)?;
        if receipt_place != table {
            return Err(wrong_place_msg(table, receipt_place));
        }
        Ok(row)
    }

    fn verify_task_place(
        &mut self,
        table: Place,
        task: Id,
        dispatch: Option<DispatchSeen>,
    ) -> Result<ConfirmedPlace, String> {
        if let Some(dispatch) = dispatch {
            if dispatch.task != task {
                return Err("task dispatch view does not match task id".into());
            }
            return confirm_place(table, dispatch.place);
        }
        let expected_key = RowKey::by_id(TABLE_ENTITY, task);
        let stored = self
            .read_row(table, &expected_key)?
            .ok_or_else(|| "task entity row missing".to_string())?;
        if stored.key != expected_key || stored.row.kind != kinds::TASK {
            return Err("task entity row has unexpected key or kind".into());
        }
        confirm_place(table, stored.row.place)
    }

    fn probe_wrong_place(&mut self, table: Place, task: Id) -> Option<Place> {
        if let Some(actual) = self.probe_dispatch_place(table, task) {
            return Some(actual);
        }
        let key = RowKey::by_id(TABLE_ENTITY, task);
        let found = self.read_row(table, &key).ok().flatten()?;
        (found.key == key && found.row.kind == kinds::TASK && found.row.place != table)
            .then_some(found.row.place)
    }

    fn probe_dispatch_place(&mut self, table: Place, task: Id) -> Option<Place> {
        let expected_key = RowKey::by_id(TABLE_ENTITY, task);
        let whole = Place::whole_world(table.world);
        for ancestor in wider_places(table) {
            match self.call_task_get(ancestor, task) {
                Ok((seen, Some(dispatch), receipt_place))
                    if receipt_place == ancestor
                        && seen.task == task
                        && seen.key == expected_key
                        && dispatch.task == task
                        && dispatch.place != table =>
                {
                    return Some(dispatch.place);
                }
                Ok(_) => return None,
                Err(err)
                    if err.contains(MISSING_POWER_WORD)
                        || (ancestor != whole && err.contains(words::NO_SUCH_TASK.as_str())) =>
                {
                    continue;
                }
                Err(_) => return None,
            }
        }
        None
    }
}

fn wrong_place_msg(expected: Place, actual: Place) -> String {
    format!("{WRONG_PLACE_PREFIX}expected {expected:?}, got {actual:?}")
}

fn decode_reply_bytes(verb: &'static str, reply: &Value) -> Result<(Vec<u8>, Place), String> {
    if let Some(error) = reply.get("error") {
        let word = error.pointer("/data/word").and_then(Value::as_str);
        let detail = error
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("door error");
        return match word {
            Some(word) => Err(format!("door {verb} refused ({word}): {detail}")),
            None => Err(format!("door {verb} failed: {detail}")),
        };
    }
    let answer = reply.pointer("/result/answer").and_then(Value::as_str);
    if answer != Some("done") {
        return Err(format!("door {verb} failed: unexpected answer: {answer:?}"));
    }
    let receipt = decode_receipt(verb, reply)?;
    let raw_hex = reply
        .pointer("/result/output_raw")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("{verb}: missing output_raw"))?;
    let bytes = hex::decode_vec_any_case(raw_hex)
        .ok_or_else(|| format!("{verb}: invalid output_raw hex"))?;
    Ok((bytes, receipt.place))
}

fn decode_exact<O: DeserializeOwned>(verb: &'static str, bytes: &[u8]) -> Result<O, String> {
    let (out, rest) = postcard::take_from_bytes(bytes)
        .map_err(|err| format!("{verb}: invalid output postcard: {err}"))?;
    if !rest.is_empty() {
        return Err(format!("{verb}: trailing output bytes ({})", rest.len()));
    }
    Ok(out)
}

fn decode_task_reply(bytes: &[u8]) -> Result<(TaskSeen, Option<DispatchSeen>), String> {
    let (seen, rest) = postcard::take_from_bytes::<TaskSeen>(bytes)
        .map_err(|err| format!("{GET_VERB}: invalid output postcard: {err}"))?;
    if rest.is_empty() {
        return Ok((seen, None));
    }
    let Some((body, len_bytes)) = rest.split_last_chunk::<4>() else {
        return Err(format!(
            "{GET_VERB}: trailing output bytes ({})",
            rest.len()
        ));
    };
    let expected_len = u32::from_le_bytes(*len_bytes) as usize;
    if body.len() != expected_len {
        return Err(format!(
            "{GET_VERB}: dispatch view length mismatch ({} != {expected_len})",
            body.len()
        ));
    }
    let (dispatch, tail) = postcard::take_from_bytes::<Option<DispatchSeen>>(body)
        .map_err(|err| format!("{GET_VERB}: invalid dispatch view postcard: {err}"))?;
    if !tail.is_empty() {
        return Err(format!(
            "{GET_VERB}: trailing dispatch view bytes ({})",
            tail.len()
        ));
    }
    Ok((seen, dispatch))
}

fn decode_receipt(verb: &'static str, reply: &Value) -> Result<ReceiptMeta, String> {
    let val = reply
        .pointer("/result/receipt")
        .cloned()
        .ok_or_else(|| format!("{verb}: missing receipt"))?;
    let receipt: ReceiptMeta =
        serde_json::from_value(val).map_err(|err| format!("{verb}: invalid receipt: {err}"))?;
    if receipt.verb != verb {
        return Err(format!("{verb}: receipt verb mismatch ({})", receipt.verb));
    }
    if receipt.end != "Applied" {
        return Err(format!("{verb}: unexpected receipt end ({})", receipt.end));
    }
    if !receipt.changed.is_empty() || !receipt.acts.is_empty() {
        return Err(format!("{verb} receipt reported writes"));
    }
    Ok(receipt)
}

impl TaskReader for DoorReader<'_> {
    fn get_task(&mut self, table: Place, task: Id) -> Result<TaskSeen, String> {
        match self.call_task_get(table, task) {
            Ok((seen, dispatch, receipt_place)) => {
                if receipt_place != table {
                    return Err(wrong_place_msg(table, receipt_place));
                }
                if seen.task != task {
                    return Ok(seen);
                }
                if seen.key != RowKey::by_id(TABLE_ENTITY, task) {
                    return Err("task row key does not match task id".into());
                }
                let confirmed = self.verify_task_place(table, task, dispatch)?;
                debug_assert_eq!(confirmed.0, table);
                Ok(seen)
            }
            Err(err) if err.contains(words::NO_SUCH_TASK.as_str()) => {
                if let Some(actual) = self.probe_wrong_place(table, task) {
                    return Err(wrong_place_msg(table, actual));
                }
                Err(err)
            }
            Err(err) => Err(err),
        }
    }

    fn get_brief(&mut self, table: Place, task: Id, revision: u32) -> Result<BriefSeen, String> {
        let (seen, receipt_place) =
            self.call_raw::<BriefRef, BriefSeen>(BRIEF_VERB, table, &BriefRef { task, revision })?;
        if receipt_place != table {
            return Err(wrong_place_msg(table, receipt_place));
        }
        Ok(seen)
    }
}

/// Canonical postcard bytes and 32-byte `file_hash` (`core_pack_api::base::fingerprint::file_hash`)
/// of `brief`.
pub fn brief_digest(brief: &Brief) -> Result<([u8; 32], Vec<u8>), Stop> {
    let bytes = postcard::to_allocvec(brief)
        .map_err(|err| Stop::Read(format!("brief encode failed: {err}")))?;
    Ok((file_hash(&bytes), bytes))
}

/// Bind `target` to its verified task row and brief at `target.table`, without claiming.
pub fn verify(reader: &mut impl TaskReader, target: &Target) -> Result<Verified, Stop> {
    let seen = reader
        .get_task(target.table, target.task)
        .map_err(Stop::from)?;
    check_identity(&seen, target)?;
    check_claim_state(&seen, target)?;
    let (brief, digest, brief_bytes) = check_brief(reader, target)?;
    Ok(Verified {
        table: target.table,
        task: target.task,
        builder: target.builder,
        revision: target.revision,
        digest,
        claimed_try: target.claimed_try,
        key: seen.key,
        brief,
        brief_bytes,
    })
}

fn check_identity(seen: &TaskSeen, target: &Target) -> Result<(), Stop> {
    if seen.task != target.task {
        return Err(Stop::WrongTask {
            expected: target.task,
            actual: seen.task,
        });
    }
    if seen.fork.is_some() || seen.state == TaskState::Forked {
        return Err(Stop::Forked { pair: seen.fork });
    }
    Ok(())
}

fn check_claim_state(seen: &TaskSeen, target: &Target) -> Result<(), Stop> {
    let expected_state = match target.claimed_try {
        None => TaskState::Assigned,
        Some(_) => TaskState::Taken,
    };
    if seen.state != expected_state {
        return Err(Stop::WrongState {
            expected: expected_state,
            actual: seen.state,
        });
    }
    if seen.assignee != Some(target.builder) {
        return Err(Stop::WrongAssignee {
            expected: target.builder,
            actual: seen.assignee,
        });
    }
    match target.claimed_try {
        None => check_pre_claim(seen),
        Some(expected_try) => check_post_claim(seen, target.builder, expected_try),
    }
}

fn check_pre_claim(seen: &TaskSeen) -> Result<(), Stop> {
    if !seen.ready {
        return Err(Stop::NotReady);
    }
    if let Some(holder) = seen.holder {
        return Err(Stop::WrongHolder {
            expected: None,
            actual: Some(holder),
        });
    }
    if let Some(actual) = seen.attempt {
        return Err(Stop::OpenTry { actual });
    }
    Ok(())
}

fn check_post_claim(seen: &TaskSeen, builder: Id, expected_try: Id) -> Result<(), Stop> {
    if seen.holder != Some(builder) {
        return Err(Stop::WrongHolder {
            expected: Some(builder),
            actual: seen.holder,
        });
    }
    if seen.attempt != Some(expected_try) {
        return Err(Stop::TryMismatch {
            expected: expected_try,
            actual: seen.attempt,
        });
    }
    Ok(())
}

fn check_brief(
    reader: &mut impl TaskReader,
    target: &Target,
) -> Result<(Brief, [u8; 32], Vec<u8>), Stop> {
    if target.revision == 0 {
        return Err(Stop::RevisionMismatch {
            expected: 0,
            numbered: 0,
            newest: 0,
        });
    }
    let newest = reader
        .get_brief(target.table, target.task, 0)
        .map_err(Stop::from)?;
    if newest.task != target.task {
        return Err(Stop::WrongTask {
            expected: target.task,
            actual: newest.task,
        });
    }
    if target.revision > newest.newest {
        return Err(Stop::RevisionMismatch {
            expected: target.revision,
            numbered: newest.revision,
            newest: newest.newest,
        });
    }
    let numbered = reader
        .get_brief(target.table, target.task, target.revision)
        .map_err(Stop::from)?;
    if numbered.task != target.task {
        return Err(Stop::WrongTask {
            expected: target.task,
            actual: numbered.task,
        });
    }
    let current = if numbered.newest != target.revision {
        numbered.newest
    } else {
        newest.newest
    };
    if numbered.revision != target.revision
        || numbered.newest != target.revision
        || newest.revision != target.revision
        || newest.newest != target.revision
    {
        return Err(Stop::RevisionMismatch {
            expected: target.revision,
            numbered: numbered.revision,
            newest: current,
        });
    }
    check_brief_bytes(&newest.brief, numbered.brief, target.digest)
}

fn check_brief_bytes(
    newest_brief: &Brief,
    numbered_brief: Brief,
    expected_digest: [u8; 32],
) -> Result<(Brief, [u8; 32], Vec<u8>), Stop> {
    let (digest, brief_bytes) = brief_digest(&numbered_brief)?;
    if digest != expected_digest {
        return Err(Stop::DigestMismatch {
            expected: expected_digest,
            actual: digest,
        });
    }
    let (newest_digest, _) = brief_digest(newest_brief)?;
    if newest_digest != expected_digest {
        return Err(Stop::DigestMismatch {
            expected: expected_digest,
            actual: newest_digest,
        });
    }
    if numbered_brief != *newest_brief {
        return Err(Stop::Read(
            "brief content disagreed across tasks.brief reads".into(),
        ));
    }
    Ok((numbered_brief, digest, brief_bytes))
}
