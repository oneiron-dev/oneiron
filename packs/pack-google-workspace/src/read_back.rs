//! What the read back proves of a batch: the read that follows a write is compared with what the batch asked
//! (old `workspace_connector/run.rs` and `receipt.rs`: the read back settles a write; an answer that is lost is
//! unknown, never failed, and the batch is not sent again by itself).
//!
//! Google applies a batch whole or not at all. Four outcomes, each only on proof:
//! - TAKEN: a mark the batch itself made stands (a sheetId or an objectId the caller chose for what it adds), and
//!   nothing the batch asked reads otherwise; or a RAW values write reads back, UNFORMATTED, exactly as written.
//! - NOT THERE: the file is still at the revision the batch was pinned to, so the batch was not applied.
//! - DIFFERS: a mark proves the batch went, and what stands differs from what it asked; the text names the places.
//! - NOT KNOWN: everything else (a title, an absence, a revision that moved, a cell that reads otherwise: another
//!   hand can make each of them). To the port: `Taken`, `NotThere`, `Differs` with the places, `CannotTell`.

use crate::forms::{ModuleReadBackAnswer, READ_BACK_DIFFERS_BYTES};
use crate::plan::{Call, ValuesBatchUpdate};
use core_pack_api::base::register::Name;
use serde_json::{Map, Value};
use std::collections::HashSet;

/// What a read back says of its batch. The texts name places (a range, a request, an id), never a cell's content.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReadBack {
    Matches,
    NotThere(String),
    Differs(String),
    NotKnown(String),
}

impl ReadBack {
    /// The word the entry's own receipt ends in: the one place the pack says "differs" apart from "not known".
    pub fn word(&self) -> Name {
        match self {
            ReadBack::Matches => crate::words::READ_BACK_MATCHES,
            ReadBack::NotThere(_) => crate::words::READ_BACK_NOT_THERE,
            ReadBack::Differs(_) => crate::words::READ_BACK_DIFFERS,
            ReadBack::NotKnown(_) => crate::words::READ_BACK_NOT_KNOWN,
        }
    }

    /// The outcome as the port's answer. A text that differs is cut at the port's bound; the texts are ASCII.
    // NAMES[tool-connectors]: `ModuleReadBackAnswer` and `READ_BACK_DIFFERS_BYTES`.
    pub fn answer(&self) -> ModuleReadBackAnswer {
        match self {
            ReadBack::Matches => ModuleReadBackAnswer::Taken,
            ReadBack::NotThere(_) => ModuleReadBackAnswer::NotThere,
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
/// the pinned revision proves the batch was not applied.
fn still_pinned(pinned: Option<&str>, reply: &Value) -> Option<ReadBack> {
    let pinned = pinned?;
    (reply.get("revisionId").and_then(Value::as_str) == Some(pinned)).then(|| ReadBack::NotThere("the file is still at the revision the batch was pinned to".to_owned()))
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
/// is and is not compared. A values write leaves no mark of its own: what it asks is the cells' values, so a RAW
/// write read back UNFORMATTED exactly as written leaves the file as the batch asks, went or not, and is taken.
/// A cell that reads otherwise proves nothing either way (the batch may not have arrived, or another hand wrote
/// after it; entered or shown through Sheets' formatting, it may read otherwise as written): not known.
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
                if !exact || cell(Some(asked)) != cell(found) {
                    return ReadBack::NotKnown(format!("range {at}, row {row}, column {column} reads otherwise, or the values went through Sheets' own formatting"));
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

/// Folds what each request proves. `proof` answers `Some(true)` when a mark the request itself made stands,
/// `Some(false)` when what it asked is not in the read back (its mark is missing, what it deleted still stands),
/// `None` when the read back shows nothing of it. A batch is whole or nothing: one mark proves it went; then a
/// request that reads otherwise DIFFERS; with no mark, nothing is proved.
fn fold(requests: &[Map<String, Value>], proof: impl Fn(&str, &Value) -> Option<bool>) -> ReadBack {
    let mut marked = false;
    let mut otherwise = Vec::new();
    for (at, request) in requests.iter().enumerate() {
        match kind_and_body(request).and_then(|(kind, body)| proof(kind, body)) {
            Some(true) => marked = true,
            Some(false) => otherwise.push(format!("request {at}")),
            None => {}
        }
    }
    match (marked, otherwise.is_empty()) {
        (true, true) => ReadBack::Matches,
        (true, false) => ReadBack::Differs(format!("the batch went; {} not as it left them", otherwise.join(", "))),
        (false, _) => not_known("the read back holds no mark the batch itself made"),
    }
}

/// A Sheets batch against the sheets read back: a sheet added or duplicated under a sheetId the caller chose is
/// there (a mark), a deleted sheet that still stands reads otherwise. A title or an absence proves nothing.
fn sheets(requests: &[Map<String, Value>], reply: &Value) -> ReadBack {
    let Some(sheets) = reply.get("sheets").and_then(Value::as_array) else { return not_known("the read back holds no sheets") };
    let has = |id: &Value| sheets.iter().any(|sheet| sheet.get("properties").and_then(|p| p.get("sheetId")) == Some(id));
    fold(requests, |kind, body| match kind {
        "deleteSheet" => body.get("sheetId").filter(|id| has(id)).map(|_| false),
        "addSheet" => body.get("properties").and_then(|p| p.get("sheetId")).map(has),
        "duplicateSheet" => body.get("newSheetId").map(has),
        _ => None,
    })
}

/// Every `objectId` the value holds at any depth, in one walk. The depth is the reply's own; the JSON reader
/// bounds it.
fn object_ids<'a>(value: &'a Value, into: &mut HashSet<&'a str>) {
    match value {
        Value::Object(fields) => fields.iter().for_each(|(name, inner)| {
            if let (true, Some(id)) = (name == "objectId", inner.as_str()) {
                into.insert(id);
            }
            object_ids(inner, into);
        }),
        Value::Array(items) => items.iter().for_each(|inner| object_ids(inner, into)),
        _ => {}
    }
}

/// A Slides batch against the deck read back: an object created under an id the caller chose is there (a mark), a
/// deleted object that still stands reads otherwise. The deck is walked once; each request is one lookup.
fn objects(requests: &[Map<String, Value>], reply: &Value) -> ReadBack {
    let mut ids = HashSet::new();
    object_ids(reply, &mut ids);
    fold(requests, |kind, body| {
        let id = body.get("objectId").and_then(Value::as_str)?;
        match kind {
            "deleteObject" => ids.contains(id).then_some(false),
            "createSlide" | "createShape" | "createTable" | "createImage" | "createVideo" | "createLine" | "createSheetsChart" => Some(ids.contains(id)),
            _ => None,
        }
    })
}
