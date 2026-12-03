//! A service on this machine's loopback that answers as the four Google APIs do. No door reaches the real service.
//!
//! Where each shape is from. The REQUESTS (paths, queries, field masks) are the old transports' own: old
//! `workspace_connector/sheets/wire.rs`, `docs.rs`, `slides.rs`, `drive.rs`. The old connector handed every reply
//! on as it came and read none, so the ANSWERS below are made from the field masks those files ask for
//! (`sheets/wire.rs` `SPREADSHEET_FIELDS`; `drive.rs` `DRIVE_FILE_FIELDS` and the fields of a page of changes) and,
//! for `valueRanges`, a document and a deck, from the vendor's reference as the builder knows it: those three could
//! not be checked against the vendor's own text in this build.

use proofs_host::{Answer, Route, Service};
use serde_json::json;

/// The made-up file every door names.
pub const SHEET: &str = "made-up-sheet-0001";
/// A cell's content that no stored row may hold after a read.
pub const CELL: &str = "kestrel-cell-7731";

pub fn start() -> Service {
    Service::start(vec![
        Route::new("GET", "/v4/spreadsheets/*", |seen| {
            if seen.path.contains("/values:batchGet") {
                Answer::new(200, json!({ "spreadsheetId": SHEET, "valueRanges": [{ "range": "Sheet1!A1:B2", "majorDimension": "ROWS", "values": [[CELL, "b"], ["c", "d"]] }] }).to_string())
            } else {
                Answer::new(200, json!({ "spreadsheetId": SHEET, "spreadsheetUrl": "https://docs.example.com/spreadsheets/d/made-up-sheet-0001/edit", "properties": { "title": "Budget", "locale": "en_US", "timeZone": "Etc/UTC" },
                    "sheets": [{ "properties": { "sheetId": 0, "title": "Sheet1", "index": 0, "sheetType": "GRID", "gridProperties": { "rowCount": 1000, "columnCount": 26 } } }] }).to_string())
            }
        }),
        Route::new("GET", "/v1/documents/*", |_| Answer::new(200, json!({ "documentId": "made-up-doc-0001", "title": "Notes", "revisionId": "made-up-revision-7", "body": { "content": [] } }).to_string())),
        Route::new("GET", "/v1/presentations/*", |_| Answer::new(200, json!({ "presentationId": "made-up-deck-0001", "revisionId": "made-up-revision-3", "slides": [{ "objectId": "slide_made_up_1" }] }).to_string())),
        Route::new("GET", "/drive/v3/changes/startPageToken", |_| Answer::new(200, json!({ "startPageToken": "42" }).to_string())),
        Route::new("GET", "/drive/v3/changes", |_| {
            Answer::new(200, json!({ "newStartPageToken": "43", "changes": [{ "changeType": "file", "time": "2026-01-01T00:00:00.000Z", "removed": false, "fileId": "made-up-file-0001",
                "file": { "id": "made-up-file-0001", "name": "Plan", "mimeType": "application/vnd.google-apps.document", "trashed": false } }] }).to_string())
        }),
        Route::new("GET", "/drive/v3/files/*", |seen| {
            if seen.path.contains("/export") || seen.path.contains("alt=media") {
                Answer::new(200, "the text of a made-up file")
            } else {
                Answer::new(200, json!({ "id": "made-up-file-0001", "name": "Plan", "mimeType": "application/vnd.google-apps.document", "trashed": false }).to_string())
            }
        }),
    ])
}
