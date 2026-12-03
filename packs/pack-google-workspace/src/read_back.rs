//! What the read back proves of a batch: the read that follows a write is compared with what the batch asked
//! (old `workspace_connector/run.rs` and `receipt.rs`: the read back settles a write; an answer that is lost is
//! unknown, never failed, and the batch is not sent again by itself).
//!
//! Three outcomes. MATCHES: every request of the batch is one the read back can prove, and it proves each.
//! DIFFERS: the read back disproves a request, and the text says which. NOT KNOWN: the read back cannot be read, or
//! holds no proof either way. To the port MATCHES is `Taken`, DIFFERS is `Differs` with the text, NOT KNOWN is
//! `CannotTell`. `NotThere` is never answered: it makes the batch leave again, and no read of a file that other
//! people edit proves that a batch never arrived.

use crate::forms::{ModuleReadBackAnswer, READ_BACK_DIFFERS_BYTES};
use crate::plan::{Call, ValuesBatchUpdate};
use core_pack_api::base::register::Name;
use serde_json::{Map, Value};

/// What a read back says of its batch. The texts name places (a range, a request, an id), never a cell's content.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReadBack {
    Matches,
    Differs(String),
    NotKnown(String),
}

impl ReadBack {
    /// The word the entry's own receipt ends in: the one place the pack says "differs" apart from "not known".
    pub fn word(&self) -> Name {
        match self {
            ReadBack::Matches => crate::words::READ_BACK_MATCHES,
            ReadBack::Differs(_) => crate::words::READ_BACK_DIFFERS,
            ReadBack::NotKnown(_) => crate::words::READ_BACK_NOT_KNOWN,
        }
    }

    /// The outcome as the port's answer. A text that differs is cut at the port's bound; the texts are ASCII.
    // NAMES[tool-connectors]: `ModuleReadBackAnswer` and `READ_BACK_DIFFERS_BYTES`.
    pub fn answer(&self) -> ModuleReadBackAnswer {
        match self {
            ReadBack::Matches => ModuleReadBackAnswer::Taken,
            ReadBack::Differs(places) => ModuleReadBackAnswer::Differs(places.chars().take(READ_BACK_DIFFERS_BYTES).filter(char::is_ascii).collect()),
            ReadBack::NotKnown(_) => ModuleReadBackAnswer::CannotTell,
        }
    }
}

fn not_known(why: &str) -> ReadBack {
    ReadBack::NotKnown(why.to_owned())
}

/// What the read back of `call`, answered with `status` and `reply`, proves. A call that is no write has no read
/// back: not known.
pub fn read_back(call: &Call, status: u16, reply: &[u8]) -> ReadBack {
    if !(200..300).contains(&status) {
        return ReadBack::NotKnown(format!("the read back was answered with status {status}"));
    }
    let Ok(reply) = serde_json::from_slice::<Value>(reply) else { return not_known("the read back does not read as JSON") };
    match call {
        Call::ValuesBatchUpdate(input) => values(input, &reply),
        Call::SpreadsheetBatchUpdate { requests, .. } => sheets(requests, &reply),
        Call::DocumentBatchUpdate { pinned, .. } => still_pinned(pinned.as_deref(), &reply).unwrap_or_else(|| not_known("a document's read back proves no request of a batch")),
        Call::PresentationBatchUpdate { requests, pinned, .. } => still_pinned(pinned.as_deref(), &reply).unwrap_or_else(|| objects(requests, &reply)),
        _ => not_known("the tool is a read: it has no read back"),
    }
}

/// A batch pinned to a revision changes the file's revision when Google applies it: a read back that is still at
/// the pinned revision does not hold the batch.
fn still_pinned(pinned: Option<&str>, reply: &Value) -> Option<ReadBack> {
    let pinned = pinned?;
    (reply.get("revisionId").and_then(Value::as_str) == Some(pinned)).then(|| ReadBack::Differs("the file is still at the revision the batch was pinned to".to_owned()))
}

/// A cell as it is compared: text as it is, a number by its value, a boolean as Sheets spells it; nothing is the
/// empty text (Sheets leaves trailing empty cells out of an answer).
fn cell(value: Option<&Value>) -> String {
    match value {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(text)) => text.clone(),
        Some(Value::Bool(yes)) => if *yes { "TRUE" } else { "FALSE" }.to_owned(),
        Some(Value::Number(number)) => number.as_f64().map_or_else(|| number.to_string(), |n| n.to_string()),
        Some(other) => other.to_string(),
    }
}

/// The written ranges against the ranges read back, in the order asked. A written `null` leaves its cell as it
/// is and is not compared. The comparison is exact when the values were written RAW and read back UNFORMATTED;
/// otherwise Sheets parses what is entered and formats what it shows, so a cell that reads otherwise proves nothing.
fn values(input: &ValuesBatchUpdate, reply: &Value) -> ReadBack {
    let exact = input.value_input_option == "RAW" && input.response_value_render_option.as_deref() == Some("UNFORMATTED_VALUE");
    let Some(read) = reply.get("valueRanges").and_then(Value::as_array) else { return not_known("the read back holds no valueRanges") };
    if read.len() != input.data.len() {
        return not_known("the read back does not hold one range for each range written");
    }
    for (at, (written, read)) in input.data.iter().zip(read).enumerate() {
        let read_rows = read.get("values").and_then(Value::as_array);
        let columns = written.major_dimension.as_deref() == Some("COLUMNS");
        for (outer, line) in written.values.iter().enumerate() {
            for (inner, asked) in line.iter().enumerate() {
                if asked.is_null() {
                    continue;
                }
                // The read back is asked row by row; a range written by columns is read with its two places turned.
                let (row, column) = if columns { (inner, outer) } else { (outer, inner) };
                let found = read_rows.and_then(|rows| rows.get(row)).and_then(Value::as_array).and_then(|cells| cells.get(column));
                if cell(Some(asked)) != cell(found) {
                    let place = format!("range {at}, row {row}, column {column}");
                    return if exact { ReadBack::Differs(format!("{place} does not read as written")) } else { ReadBack::NotKnown(format!("{place} reads otherwise, and the values were entered or shown through Sheets' own formatting")) };
                }
            }
        }
    }
    ReadBack::Matches
}

/// The one object a request holds under its kind.
fn kind_and_body(request: &Map<String, Value>) -> Option<(&str, &Value)> {
    if request.len() == 1 { request.iter().next().map(|(kind, body)| (kind.as_str(), body)) } else { None }
}

/// Folds what each request proves: one disproved request is DIFFERS; every request proved is MATCHES; else NOT
/// KNOWN. `proof` answers `Some(true)` proved, `Some(false)` disproved, `None` no proof either way.
fn fold(requests: &[Map<String, Value>], proof: impl Fn(&str, &Value) -> Option<bool>) -> ReadBack {
    let mut unproved = 0usize;
    for (at, request) in requests.iter().enumerate() {
        match kind_and_body(request).and_then(|(kind, body)| proof(kind, body)) {
            Some(true) => {}
            Some(false) => return ReadBack::Differs(format!("request {at} is not in the read back")),
            None => unproved += 1,
        }
    }
    if unproved == 0 && !requests.is_empty() { ReadBack::Matches } else { ReadBack::NotKnown(format!("the read back proves nothing of {unproved} of the batch's {} requests", requests.len())) }
}

/// A Sheets batch against the sheets read back: a deleted sheet is gone, an added sheet is there (by its id, else by
/// its title). Every other kind changes what this read does not show.
fn sheets(requests: &[Map<String, Value>], reply: &Value) -> ReadBack {
    let Some(sheets) = reply.get("sheets").and_then(Value::as_array) else { return not_known("the read back holds no sheets") };
    let has = |field: &str, wanted: &Value| sheets.iter().any(|sheet| sheet.get("properties").and_then(|p| p.get(field)) == Some(wanted));
    fold(requests, |kind, body| match kind {
        "deleteSheet" => body.get("sheetId").map(|id| !has("sheetId", id)),
        "addSheet" => {
            let properties = body.get("properties")?;
            properties.get("sheetId").map(|id| has("sheetId", id)).or_else(|| properties.get("title").map(|title| has("title", title)))
        }
        _ => None,
    })
}

/// Whether `value` holds an `objectId` of `wanted` at any depth. The depth is the reply's own; the JSON reader
/// bounds it.
fn holds_object(value: &Value, wanted: &str) -> bool {
    match value {
        Value::Object(fields) => fields.iter().any(|(name, inner)| (name == "objectId" && inner.as_str() == Some(wanted)) || holds_object(inner, wanted)),
        Value::Array(items) => items.iter().any(|inner| holds_object(inner, wanted)),
        _ => false,
    }
}

/// A Slides batch against the deck read back: a deleted object is gone, an object created under an id the caller
/// chose is there. Every other kind changes what an id does not show.
fn objects(requests: &[Map<String, Value>], reply: &Value) -> ReadBack {
    fold(requests, |kind, body| {
        let id = body.get("objectId").and_then(Value::as_str)?;
        match kind {
            "deleteObject" => Some(!holds_object(reply, id)),
            "createSlide" | "createShape" | "createTable" | "createImage" | "createVideo" | "createLine" | "createSheetsChart" => Some(holds_object(reply, id)),
            _ => None,
        }
    })
}
