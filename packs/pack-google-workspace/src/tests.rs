//! The declaration and the pure parts: the listing, the plan of each tool with every bound of the old files, the
//! class of a batch, and what a read back proves.

use crate::batch::{Api, class_of_batch, class_of_kind};
use crate::forms::{ModuleReadBackAnswer, ModuleRequestShape, PlannedRequest, ToolClass};
use crate::plan::{Bounds, Call, NoPlan, plan};
use crate::read_back::{ReadBack, read_back};
use crate::tools::{Tool, describe};
use crate::wire::{self, rows};
use crate::{declaration, keys};
use core_pack_api::decls::secret::{RequestClass, RequestShape};
use core_secret::broker::{Classified, OutsideRequest, classify, path_matches};
use proptest::prelude::*;
use serde_json::{Map, Value, json};

const BOUNDS: Bounds = Bounds { batch_requests: 500, sheets_ranges: 100, drive_page_size: 1000 };

/// Arguments each tool takes, with made-up ids.
fn sample(tool: Tool) -> Value {
    match tool {
        Tool::SpreadsheetGet => json!({ "spreadsheetId": "made-up-sheet-0001" }),
        Tool::ValuesBatchGet => json!({ "spreadsheetId": "made-up-sheet-0001", "ranges": ["Sheet1!A1:B2", "'My sheet'!C3"], "valueRenderOption": "FORMULA", "majorDimension": "COLUMNS" }),
        Tool::ValuesBatchUpdate => json!({ "spreadsheetId": "made-up-sheet-0001", "valueInputOption": "RAW", "responseValueRenderOption": "UNFORMATTED_VALUE", "data": [{ "range": "Sheet1!A1:B2", "values": [["a", 2], [true, null]] }] }),
        Tool::SpreadsheetBatchUpdate => json!({ "spreadsheetId": "made-up-sheet-0001", "requests": [{ "addSheet": { "properties": { "title": "Plan" } } }] }),
        Tool::DocumentGet => json!({ "documentId": "made-up-doc-0001", "suggestionsViewMode": "SUGGESTIONS_INLINE", "includeTabsContent": true }),
        Tool::DocumentBatchUpdate => json!({ "documentId": "made-up-doc-0001", "requests": [{ "insertText": { "location": { "index": 1 }, "text": "hello" } }], "writeControl": { "requiredRevisionId": "made-up-revision-7" } }),
        Tool::PresentationGet => json!({ "presentationId": "made-up-deck-0001" }),
        Tool::PresentationBatchUpdate => json!({ "presentationId": "made-up-deck-0001", "requests": [{ "createSlide": { "objectId": "slide_made_up_1" } }], "writeControl": { "requiredRevisionId": "made-up-revision-3" } }),
        Tool::ChangesStartPageToken => json!({ "driveId": "made-up-drive-0001" }),
        Tool::ChangesList => json!({ "pageToken": "42", "pageSize": 100, "includeRemoved": true, "restrictToMyDrive": false, "driveId": "made-up-drive-0001" }),
        Tool::FileGet => json!({ "fileId": "made-up-file-0001" }),
        Tool::FileExport => json!({ "fileId": "made-up-file-0001", "mimeType": "text/plain" }),
    }
}

/// The offerer's published fit rule: the same host and method (ASCII case ignored), and the path segment by segment: a segment
/// `*` is one segment, a LAST segment `**` one or more, a segment `*<end>` one segment that ends in `<end>`, every
/// other segment itself. No `*` crosses a `/`; the query is no part of the path.
fn fits_a_described_shape(shapes: &[ModuleRequestShape], request: &PlannedRequest) -> bool {
    let segments = |path: &str| path.split('/').filter(|segment| !segment.is_empty()).map(str::to_owned).collect::<Vec<_>>();
    let one = |pattern: &str, segment: &str| pattern == "*" || pattern == segment || pattern.strip_prefix('*').is_some_and(|end| !end.is_empty() && segment.len() > end.len() && segment.ends_with(end));
    shapes.iter().any(|shape| {
        let (pattern, path) = (segments(&shape.path), segments(&request.path));
        let rest = pattern.last().is_some_and(|last| last == "**");
        let head = if rest { &pattern[..pattern.len() - 1] } else { &pattern[..] };
        let lengths = if rest { path.len() > head.len() } else { path.len() == head.len() };
        shape.host.eq_ignore_ascii_case(&request.host) && shape.method.eq_ignore_ascii_case(&request.method) && lengths && head.iter().zip(&path).all(|(p, s)| one(p, s))
    })
}

/// The rows of the pack's declared table that take a request, as the core's own matcher reads a row.
fn rows_taking(request: &PlannedRequest) -> Vec<RequestShape> {
    declaration().requests.shapes.into_iter().filter(|row| row.host.eq_ignore_ascii_case(&request.host) && row.method.eq_ignore_ascii_case(&request.method) && path_matches(&row.path, &request.path)).collect()
}

/// The class the core sorts a request as by the pack's declared table; `None` when no row lists it.
fn sorted_as(request: &PlannedRequest) -> Option<RequestClass> {
    match classify(&declaration().requests, &OutsideRequest { host: request.host.clone(), method: request.method.clone(), path: request.path.clone() }) {
        Classified::Listed(class) => Some(class),
        Classified::Unlisted => None,
    }
}

fn batch_of(kinds: &[&str]) -> Vec<Map<String, Value>> {
    kinds.iter().map(|kind| Map::from_iter([(kind.to_string(), json!({}))])).collect()
}

fn query(request: &PlannedRequest) -> String {
    request.query.iter().map(|(name, value)| format!("{name}={value}")).collect::<Vec<_>>().join("&")
}

#[test]
fn the_declaration_declares_three_entries_three_keys_and_no_row() {
    let d = declaration();
    assert_eq!(d.pin(), declaration().pin(), "the pin is stable");
    assert!(d.kinds.is_empty() && d.jobs.is_empty() && d.hooks.is_empty() && d.hears.is_empty() && d.ports_offered.is_empty(), "a pure wire");
    assert_eq!(d.verbs.len(), 3);
    assert!(d.verbs.iter().all(|verb| !verb.is_write() && verb.fills.is_some() && d.grant_asked.powers.contains(&verb.name)), "three reads, each an entry of the port, each power asked for the pack itself");
    assert_eq!(d.words.receipt_words, crate::words::RECEIPT_WORDS.to_vec());
    assert_eq!(d.files.iter().map(|file| file.path.as_str()).collect::<Vec<_>>(), vec!["PACK.md", "SETUP.md"]);
    assert_eq!(d.keys.iter().map(|key| key.name.clone()).collect::<Vec<_>>(), vec![keys::BATCH_REQUESTS, keys::SHEETS_RANGES, keys::DRIVE_PAGE_SIZE]);
    assert_eq!(d.requests.shapes.len(), rows::ALL.len());
    let hosts: std::collections::BTreeSet<&str> = d.requests.shapes.iter().map(|shape| shape.host.as_str()).collect();
    assert_eq!(hosts.into_iter().collect::<Vec<_>>(), vec![wire::DOCS, wire::SHEETS, wire::SLIDES, wire::DRIVE], "four hosts and no other");
}

#[test]
fn describe_lists_twelve_tools_eight_that_read_and_four_writes_that_send() {
    let described = describe();
    assert_eq!(described.tools.len(), 12);
    let names: std::collections::BTreeSet<&str> = described.tools.iter().map(|tool| tool.name.as_str()).collect();
    assert_eq!(names.len(), 12, "each name once");
    // No tool offers a reply the port's JSON text cannot carry: no download of a stored file's bytes, and an export
    // only to a text format.
    assert!(!names.contains("files.download") && Tool::parse("files.download").is_none(), "files.download is not offered");
    // The text for models names the three verbs a call comes under, and never the plain write verb.
    let text = String::from_utf8_lossy(crate::declaration::PACK_TEXT);
    assert!(["tools.call.read", "tools.call.send", "tools.call.destructive"].iter().all(|verb| text.contains(verb)) && !text.contains("tools.call.write"), "{text}");
    let export = described.tools.iter().find(|tool| tool.name == "files.export").expect("listed");
    let schema: Value = serde_json::from_str(&export.input_schema).expect("JSON");
    assert_eq!(schema["properties"]["mimeType"]["enum"], json!(["text/plain", "text/markdown", "text/html", "text/csv", "text/tab-separated-values"]));
    for bytes in ["application/pdf", "image/png", "application/vnd.openxmlformats-officedocument.wordprocessingml.document"] {
        assert_eq!(plan(Tool::FileExport, &json!({ "fileId": "made-up-file-0001", "mimeType": bytes }), &BOUNDS).err(), Some(NoPlan::Invalid), "{bytes}");
    }
    let writes: Vec<&str> = described.tools.iter().filter(|tool| tool.sends_outward == Some(true)).map(|tool| tool.name.as_str()).collect();
    assert_eq!(writes, vec!["values.batchUpdate", "spreadsheets.batchUpdate", "documents.batchUpdate", "presentations.batchUpdate"]);
    for tool in &described.tools {
        assert_eq!(tool.sends_outward.is_some_and(|sends| sends), tool.class != ToolClass::Read, "{}: a write is a send, a read is not", tool.name);
        assert!(tool.sends_outward.is_some(), "{}: said, never left open", tool.name);
        assert!(tool.header_parameters.is_empty(), "{}: no header of the pack's own", tool.name);
        assert!(serde_json::from_str::<Value>(&tool.input_schema).is_ok_and(|schema| schema["type"] == "object" && schema["additionalProperties"] == false), "{}: a closed object", tool.name);
        assert!(tool.requests.iter().all(|shape| shape.host != wire::DRIVE || shape.method == "GET"), "{}: Drive is read only", tool.name);
    }
}

#[test]
fn every_request_a_tool_plans_is_one_row_of_the_table_and_fits_a_shape_the_tool_described() {
    for tool in Tool::ALL {
        let planned = plan(tool, &sample(tool), &BOUNDS).unwrap_or_else(|no| panic!("{}: {no:?}", tool.name()));
        assert_eq!(planned.requests.len(), if tool.writes() { 2 } else { 1 }, "{}: a read is one request, a write the batch and the read back", tool.name());
        assert_eq!(planned.preview.is_some(), tool.writes(), "{}: a write has a preview", tool.name());
        // The class this call holds: a read is a read; a batch that only writes is a send, and the batch is the
        // request that sets it.
        let class = if tool.writes() { (Some(ToolClass::Send), Some(0)) } else { (Some(ToolClass::Read), None) };
        assert_eq!((planned.class, planned.class_set_by), class, "{}", tool.name());
        let shapes = tool.described().requests;
        for (at, request) in planned.requests.iter().enumerate() {
            assert_eq!(sorted_as(request), Some(tool.rows()[at].class), "{} request {at}: {} {} is sorted by the row the tool names", tool.name(), request.method, request.path);
            assert_eq!(rows_taking(request).len(), 1, "{} request {at}: one row of the table and no second", tool.name());
            assert!(core_secret::broker::plain_path(&request.path), "{} request {at}: a plain path", tool.name());
            assert!(fits_a_described_shape(&shapes, request), "{} request {at} fits a described shape", tool.name());
            assert!(request.headers.is_empty(), "{}: no header is planned, so none carries a login", tool.name());
            assert!(request.query.iter().all(|(name, _)| !["access_token", "oauth_token", "key"].contains(&name.as_str())), "{}: no login in a query", tool.name());
        }
        if tool.writes() {
            assert_eq!((planned.requests[0].method.as_str(), planned.requests[1].method.as_str()), ("POST", "GET"), "{}: the batch, then the read back", tool.name());
            assert!(planned.requests[1].body.is_empty());
        }
    }
}

/// The core's need G17, as the core is today: a pattern cannot name the end of a segment, so the brief's row
/// `POST /v4/spreadsheets/*:batchUpdate` would take no request. The declared row is every POST of one segment, at
/// the strictest class; a values write, one segment deeper, keeps its own row and class.
#[test]
fn a_pattern_cannot_name_the_end_of_a_segment_so_a_batch_update_is_sorted_by_a_row_of_one_segment() {
    assert!(!path_matches("/v4/spreadsheets/*:batchUpdate", "/v4/spreadsheets/made-up-sheet-0001:batchUpdate"), "today a `*` is a whole segment");
    let of = |tool: Tool| plan(tool, &sample(tool), &BOUNDS).expect("a plan").requests.remove(0);
    assert_eq!(sorted_as(&of(Tool::SpreadsheetBatchUpdate)), Some(RequestClass::Destructive));
    assert_eq!(sorted_as(&of(Tool::DocumentBatchUpdate)), Some(RequestClass::Destructive));
    assert_eq!(sorted_as(&of(Tool::PresentationBatchUpdate)), Some(RequestClass::Destructive));
    assert_eq!(sorted_as(&of(Tool::ValuesBatchUpdate)), Some(RequestClass::Write));
    let unlisted = PlannedRequest { host: wire::DRIVE.into(), method: "POST".into(), path: "/drive/v3/files".into(), query: Vec::new(), headers: Vec::new(), body: Vec::new() };
    assert_eq!(sorted_as(&unlisted), None, "a create of a file is no row: Drive is read only");
    let delete = PlannedRequest { method: "DELETE".into(), path: "/drive/v3/files/made-up-file-0001".into(), ..unlisted.clone() };
    let share = PlannedRequest { path: "/drive/v3/files/made-up-file-0001/permissions".into(), ..unlisted };
    assert_eq!((sorted_as(&delete), sorted_as(&share)), (Some(RequestClass::Destructive), Some(RequestClass::Send)), "the two no tool makes are listed, so they are judged");
}

#[test]
fn a_request_outside_the_described_shapes_does_not_fit() {
    // The shapes are exact: a values read is no path under a spreadsheet's own shape, and a batch update's shape
    // names the end of its segment.
    let described = |tool: Tool| tool.described().requests.into_iter().map(|shape| format!("{} {}", shape.method, shape.path)).collect::<Vec<_>>();
    assert_eq!(described(Tool::ValuesBatchUpdate), vec!["POST /v4/spreadsheets/*/values:batchUpdate", "GET /v4/spreadsheets/*/values:batchGet"]);
    assert_eq!(described(Tool::SpreadsheetBatchUpdate), vec!["POST /v4/spreadsheets/*:batchUpdate", "GET /v4/spreadsheets/*"]);
    assert_eq!(described(Tool::DocumentBatchUpdate), vec!["POST /v1/documents/*:batchUpdate", "GET /v1/documents/*"]);
    assert_eq!(described(Tool::FileExport), vec!["GET /drive/v3/files/*/export"]);
    let values = plan(Tool::ValuesBatchGet, &sample(Tool::ValuesBatchGet), &BOUNDS).expect("a plan").requests.remove(0);
    assert!(!fits_a_described_shape(&Tool::SpreadsheetGet.described().requests, &values), "a `*` is one segment, not everything under");
    let values_write = plan(Tool::ValuesBatchUpdate, &sample(Tool::ValuesBatchUpdate), &BOUNDS).expect("a plan").requests.remove(0);
    assert!(!fits_a_described_shape(&Tool::SpreadsheetBatchUpdate.described().requests, &values_write), "a values write is not what the structural tool described");
    let shapes = Tool::FileGet.described().requests;
    let mut request = plan(Tool::FileGet, &sample(Tool::FileGet), &BOUNDS).expect("a plan").requests.remove(0);
    assert!(fits_a_described_shape(&shapes, &request));
    request.method = "DELETE".into();
    assert!(!fits_a_described_shape(&shapes, &request), "a delete of the same file is outside what files.get described");
    request.method = "GET".into();
    request.host = wire::SHEETS.into();
    assert!(!fits_a_described_shape(&shapes, &request), "another host is outside");
}

#[test]
fn no_tool_plans_a_delete_of_a_file_or_a_share_and_the_table_lists_both() {
    assert_eq!((rows::FILE_DELETE.method, rows::FILE_SHARE.path), ("DELETE", "/drive/v3/files/*/permissions"));
    assert!(declaration().requests.shapes.iter().any(|shape| shape.method == "DELETE" && shape.path == "/drive/v3/files/*"), "the delete is listed, so it is judged");
    for tool in Tool::ALL {
        assert!(!tool.rows().contains(&rows::FILE_DELETE) && !tool.rows().contains(&rows::FILE_SHARE), "{} names neither row", tool.name());
        for request in plan(tool, &sample(tool), &BOUNDS).expect("a plan").requests {
            assert!(rows_taking(&request).iter().all(|row| row.method != "DELETE" && !row.path.ends_with("/permissions")), "{}", tool.name());
            assert!(request.host != wire::DRIVE || request.method == "GET", "{}: every request to Drive is a GET", tool.name());
        }
    }
}

#[test]
fn the_requests_are_the_old_wires_paths_queries_and_bodies() {
    let of = |tool: Tool| plan(tool, &sample(tool), &BOUNDS).expect("a plan").requests;
    let read = &of(Tool::ValuesBatchGet)[0];
    assert_eq!((read.host.as_str(), read.path.as_str()), (wire::SHEETS, "/v4/spreadsheets/made-up-sheet-0001/values:batchGet"));
    assert_eq!(query(read), "ranges=Sheet1!A1:B2&ranges='My sheet'!C3&valueRenderOption=FORMULA&majorDimension=COLUMNS");
    let write = of(Tool::ValuesBatchUpdate);
    assert_eq!(write[0].path, "/v4/spreadsheets/made-up-sheet-0001/values:batchUpdate");
    let body: Value = serde_json::from_slice(&write[0].body).expect("JSON");
    assert_eq!(body, json!({ "valueInputOption": "RAW", "includeValuesInResponse": false, "data": [{ "range": "Sheet1!A1:B2", "values": [["a", 2], [true, null]] }] }));
    assert_eq!(query(&write[1]), "ranges=Sheet1!A1:B2&valueRenderOption=UNFORMATTED_VALUE", "the read back reads the written ranges, rendered as the call asked");
    let structural = of(Tool::SpreadsheetBatchUpdate);
    assert_eq!(structural[0].path, "/v4/spreadsheets/made-up-sheet-0001:batchUpdate");
    assert_eq!(serde_json::from_slice::<Value>(&structural[0].body).expect("JSON")["includeSpreadsheetInResponse"], false);
    assert!(query(&structural[1]).starts_with("fields=spreadsheetId,spreadsheetUrl,properties(title,locale,timeZone),sheets("));
    let document = of(Tool::DocumentBatchUpdate);
    assert_eq!(serde_json::from_slice::<Value>(&document[0].body).expect("JSON")["writeControl"], json!({ "requiredRevisionId": "made-up-revision-7" }));
    assert_eq!((document[1].path.as_str(), document[1].query.len()), ("/v1/documents/made-up-doc-0001", 0), "the read back asks for the document as it is");
    assert_eq!(query(&of(Tool::DocumentGet)[0]), "suggestionsViewMode=SUGGESTIONS_INLINE&includeTabsContent=true");
    assert_eq!(query(&of(Tool::ChangesStartPageToken)[0]), "supportsAllDrives=true&driveId=made-up-drive-0001");
    let changes = query(&of(Tool::ChangesList)[0]);
    assert!(changes.starts_with("pageToken=42&pageSize=100&includeRemoved=true&restrictToMyDrive=false&driveId=made-up-drive-0001&supportsAllDrives=true&includeItemsFromAllDrives=true&fields=nextPageToken,newStartPageToken,changes("), "{changes}");
    assert_eq!((of(Tool::FileExport)[0].path.as_str(), query(&of(Tool::FileExport)[0])), ("/drive/v3/files/made-up-file-0001/export", "mimeType=text/plain".to_owned()));
}

#[test]
fn a_call_above_a_setting_has_no_plan_and_names_the_key() {
    let two = Bounds { batch_requests: 2, sheets_ranges: 2, drive_page_size: 50 };
    let three = json!({ "spreadsheetId": "made-up-sheet-0001", "requests": [{ "addSheet": {} }, { "addSheet": {} }, { "addSheet": {} }] });
    assert_eq!(plan(Tool::SpreadsheetBatchUpdate, &three, &two), Err(NoPlan::Above { key: keys::BATCH_REQUESTS, asked: 3, bound: 2 }));
    assert!(plan(Tool::SpreadsheetBatchUpdate, &three, &BOUNDS).is_ok(), "the same batch under the default");
    let ranges = json!({ "spreadsheetId": "made-up-sheet-0001", "ranges": ["A1", "B1", "C1"] });
    assert_eq!(plan(Tool::ValuesBatchGet, &ranges, &two), Err(NoPlan::Above { key: keys::SHEETS_RANGES, asked: 3, bound: 2 }));
    let written = json!({ "spreadsheetId": "made-up-sheet-0001", "valueInputOption": "RAW", "data": [{ "range": "A1", "values": [] }, { "range": "B1", "values": [] }, { "range": "C1", "values": [] }] });
    assert_eq!(plan(Tool::ValuesBatchUpdate, &written, &two), Err(NoPlan::Above { key: keys::SHEETS_RANGES, asked: 3, bound: 2 }));
    assert_eq!(plan(Tool::ChangesList, &sample(Tool::ChangesList), &two), Err(NoPlan::Above { key: keys::DRIVE_PAGE_SIZE, asked: 100, bound: 50 }));
    assert!(plan(Tool::ChangesList, &json!({ "pageToken": "42" }), &two).is_ok(), "a page with no size asked is Drive's own default");
}

#[test]
fn the_old_files_refusals_are_kept() {
    let invalid = |tool: Tool, arguments: Value| assert_eq!(plan(tool, &arguments, &BOUNDS).err(), Some(NoPlan::Invalid), "{}: {arguments}", tool.name());
    // An unknown field, a missing field, an empty batch, a request of two kinds, a kind not in letters, a body that
    // is no object (old `requests.rs`).
    invalid(Tool::SpreadsheetGet, json!({ "spreadsheetId": "made-up-sheet-0001", "extra": 1 }));
    invalid(Tool::SpreadsheetGet, json!({}));
    invalid(Tool::SpreadsheetBatchUpdate, json!({ "spreadsheetId": "made-up-sheet-0001", "requests": [] }));
    invalid(Tool::SpreadsheetBatchUpdate, json!({ "spreadsheetId": "made-up-sheet-0001", "requests": [{ "addSheet": {}, "deleteSheet": {} }] }));
    invalid(Tool::DocumentBatchUpdate, json!({ "documentId": "made-up-doc-0001", "requests": [{ "insert_text": {} }] }));
    invalid(Tool::PresentationBatchUpdate, json!({ "presentationId": "made-up-deck-0001", "requests": [{ "createSlide": 7 }] }));
    // No range, a blank range, a control character, a cell that is no scalar, an option outside its list (old
    // `sheets/tools.rs`).
    invalid(Tool::ValuesBatchGet, json!({ "spreadsheetId": "made-up-sheet-0001", "ranges": [] }));
    invalid(Tool::ValuesBatchGet, json!({ "spreadsheetId": "made-up-sheet-0001", "ranges": ["  "] }));
    invalid(Tool::ValuesBatchGet, json!({ "spreadsheetId": "made-up-sheet-0001", "ranges": ["A1\n"] }));
    invalid(Tool::ValuesBatchGet, json!({ "spreadsheetId": "made-up-sheet-0001", "ranges": ["A1"], "valueRenderOption": "formula" }));
    invalid(Tool::ValuesBatchUpdate, json!({ "spreadsheetId": "made-up-sheet-0001", "valueInputOption": "RAW", "data": [{ "range": "A1", "values": [[{ "a": 1 }]] }] }));
    invalid(Tool::ValuesBatchUpdate, json!({ "spreadsheetId": "made-up-sheet-0001", "valueInputOption": "TYPED", "data": [{ "range": "A1", "values": [[1]] }] }));
    // The write control names exactly one plain revision (old `docs.rs`); a pinned revision is plain (old `slides.rs`).
    invalid(Tool::DocumentBatchUpdate, json!({ "documentId": "made-up-doc-0001", "requests": [{ "insertText": {} }], "writeControl": {} }));
    invalid(Tool::DocumentBatchUpdate, json!({ "documentId": "made-up-doc-0001", "requests": [{ "insertText": {} }], "writeControl": { "requiredRevisionId": "a", "targetRevisionId": "b" } }));
    invalid(Tool::PresentationBatchUpdate, json!({ "presentationId": "made-up-deck-0001", "requests": [{ "createSlide": {} }], "writeControl": { "requiredRevisionId": " " } }));
    // A view mode outside the four, a page token with a space, a page of no change, a format outside the twelve
    // (old `docs.rs`, `drive.rs`).
    invalid(Tool::DocumentGet, json!({ "documentId": "made-up-doc-0001", "suggestionsViewMode": "ALL" }));
    invalid(Tool::ChangesList, json!({ "pageToken": "4 2" }));
    invalid(Tool::ChangesList, json!({ "pageToken": "42", "pageSize": 0 }));
    invalid(Tool::FileExport, json!({ "fileId": "made-up-file-0001", "mimeType": "application/zip" }));
    // A target revision merges into the latest one: it is sent, and it pins nothing for the read back.
    let merged = json!({ "documentId": "made-up-doc-0001", "requests": [{ "insertText": {} }], "writeControl": { "targetRevisionId": "made-up-revision-7" } });
    assert!(matches!(Call::parse(Tool::DocumentBatchUpdate, &merged, &BOUNDS), Ok(Call::DocumentBatchUpdate { pinned: None, write_control: Some(_), .. })));
}

#[test]
fn a_request_past_the_old_wires_bounds_on_a_path_or_a_body_has_no_plan() {
    // 40 ranges of 500 bytes are within every count, and past the 16 KiB a path with its query may be.
    let long: Vec<String> = (0..40).map(|n| format!("{n:0>500}")).collect();
    assert_eq!(plan(Tool::ValuesBatchGet, &json!({ "spreadsheetId": "made-up-sheet-0001", "ranges": long }), &BOUNDS).err(), Some(NoPlan::Invalid));
    // A range of 513 bytes is past the longest A1 range; a file id of 129 bytes past the longest id; a pinned
    // revision of 257 bytes past the longest revision; a page token of 257 bytes past the longest token.
    assert_eq!(plan(Tool::ValuesBatchGet, &json!({ "spreadsheetId": "made-up-sheet-0001", "ranges": ["A".repeat(513)] }), &BOUNDS).err(), Some(NoPlan::Invalid));
    assert!(plan(Tool::ValuesBatchGet, &json!({ "spreadsheetId": "made-up-sheet-0001", "ranges": ["A".repeat(512)] }), &BOUNDS).is_ok());
    assert_eq!(plan(Tool::FileGet, &json!({ "fileId": "f".repeat(129) }), &BOUNDS).err(), Some(NoPlan::Invalid));
    assert!(plan(Tool::FileGet, &json!({ "fileId": "f".repeat(128) }), &BOUNDS).is_ok());
    let pinned = |bytes: usize| json!({ "presentationId": "made-up-deck-0001", "requests": [{ "createSlide": {} }], "writeControl": { "requiredRevisionId": "r".repeat(bytes) } });
    assert_eq!((plan(Tool::PresentationBatchUpdate, &pinned(257), &BOUNDS).err(), plan(Tool::PresentationBatchUpdate, &pinned(256), &BOUNDS).is_ok()), (Some(NoPlan::Invalid), true));
    assert_eq!(plan(Tool::ChangesList, &json!({ "pageToken": "7".repeat(257) }), &BOUNDS).err(), Some(NoPlan::Invalid));
    // A body past 8 MiB.
    let large = json!({ "spreadsheetId": "made-up-sheet-0001", "valueInputOption": "RAW", "data": [{ "range": "A1", "values": [["x".repeat((8 << 20) + 1)]] }] });
    assert_eq!(plan(Tool::ValuesBatchUpdate, &large, &BOUNDS).err(), Some(NoPlan::Invalid));
}

/// One cell as `updateCells` writes it and nothing more: `start` and one row of one value.
fn one_cell_request() -> Value {
    json!({ "updateCells": { "start": { "sheetId": 0, "rowIndex": 0, "columnIndex": 0 }, "rows": [{ "values": [{ "userEnteredValue": { "stringValue": "made-up value" } }] }], "fields": "userEnteredValue" } })
}

fn requests(list: Value) -> Vec<Map<String, Value>> {
    serde_json::from_value(list).expect("requests")
}

#[test]
fn a_batch_is_as_strict_as_its_strictest_request_and_says_which_made_it_so() {
    assert_eq!(class_of_batch(Api::Sheets, &requests(json!([one_cell_request(), { "addSheet": {} }]))), (ToolClass::Write, vec![0, 1]));
    assert_eq!(class_of_batch(Api::Sheets, &requests(json!([one_cell_request(), { "deleteSheet": {} }, { "addSheet": {} }]))), (ToolClass::Destructive, vec![1]));
    assert_eq!(class_of_batch(Api::Docs, &batch_of(&["insertText", "deleteContentRange", "replaceAllText"])), (ToolClass::Destructive, vec![1, 2]));
    assert_eq!(class_of_batch(Api::Slides, &batch_of(&["createSlide", "aKindNobodyKnows"])), (ToolClass::Destructive, vec![1]), "a kind the pack does not know is destructive, never a write");
    assert_eq!(class_of_batch(Api::Sheets, &[]).0, ToolClass::Destructive, "nothing known is destructive");
    // A kind of one API is not known in another.
    assert_eq!((class_of_kind(Api::Sheets, "updateCells"), class_of_kind(Api::Docs, "updateCells")), (ToolClass::Write, ToolClass::Destructive));
    // The preview of a batch that deletes a sheet names the sheet and why; the preview of a batch that writes one
    // cell says send and names no request.
    let deletes = json!({ "spreadsheetId": "made-up-sheet-0001", "requests": [one_cell_request(), { "deleteSheet": { "sheetId": 7001 } }] });
    let planned = plan(Tool::SpreadsheetBatchUpdate, &deletes, &BOUNDS).expect("a plan");
    assert_eq!((planned.class, planned.class_set_by), (Some(ToolClass::Destructive), Some(0)), "the plan answers the class this batch holds, set by the batch");
    let preview: Value = serde_json::from_str(&planned.preview.expect("a preview")).expect("JSON");
    assert_eq!((preview["class"].as_str(), preview["kinds"].clone()), (Some("destructive"), json!(["updateCells", "deleteSheet"])));
    assert_eq!(preview["destructive_because"], json!([{ "request": 1, "kind": "deleteSheet", "why": crate::batch::NOT_A_WRITE, "as_written": "{\"deleteSheet\":{\"sheetId\":7001}}" }]));
    let one_cell = json!({ "spreadsheetId": "made-up-sheet-0001", "requests": [one_cell_request()] });
    let planned = plan(Tool::SpreadsheetBatchUpdate, &one_cell, &BOUNDS).expect("a plan");
    assert_eq!(planned.class, Some(ToolClass::Send), "a write into a file that may be shared is a send, and no more");
    let preview: Value = serde_json::from_str(&planned.preview.expect("a preview")).expect("JSON");
    assert_eq!((preview["class"].as_str(), preview.get("destructive_because")), (Some("send"), None));
    assert_eq!((crate::batch::planned_class(ToolClass::Write), crate::batch::planned_class(ToolClass::Destructive)), (ToolClass::Send, ToolClass::Destructive));
    // The page's `within`: Send and Destructive are each their own class.
    assert!(ToolClass::Write.within(ToolClass::Destructive) && ToolClass::Write.within(ToolClass::Send) && !ToolClass::Send.within(ToolClass::Destructive) && !ToolClass::Destructive.within(ToolClass::Send));
}

/// Every request kind whose documented effect erases or overwrites more than the cells or objects it names is
/// destructive, with why; the clear form of `updateCells` (a range, a whole sheet) too, its preview naming the
/// range. The write forms of the two kinds read by their fields stay writes.
#[test]
fn every_request_that_erases_or_overwrites_more_than_it_names_is_destructive_and_says_why() {
    let reaches = [
        (Api::Sheets, vec!["repeatCell", "copyPaste", "cutPaste", "pasteData", "autoFill", "sortRange", "setBasicFilter", "findReplace", "deleteDuplicates", "trimWhitespace", "randomizeRange", "textToColumns", "mergeCells", "deleteRange", "deleteDimension", "deleteSheet", "deleteNamedRange", "deleteEmbeddedObject"]),
        (Api::Docs, vec!["replaceAllText", "deleteContentRange", "replaceNamedRangeContent", "replaceImage", "deleteTableRow", "deleteTableColumn", "deletePositionedObject", "deleteNamedRange", "deleteHeader", "deleteFooter", "deleteParagraphBullets", "mergeTableCells"]),
        (Api::Slides, vec!["replaceAllText", "replaceAllShapesWithImage", "replaceAllShapesWithSheetsChart", "deleteObject", "deleteText", "deleteTableRow", "deleteTableColumn", "replaceImage", "refreshSheetsChart", "ungroupObjects", "mergeTableCells", "deleteParagraphBullets"]),
    ];
    for (api, kinds) in reaches {
        for kind in kinds {
            assert_eq!(crate::batch::why_destructive(api, &batch_of(&[kind])[0]), Some(crate::batch::NOT_A_WRITE), "{api:?} {kind}");
        }
    }
    let why = |request: Value| crate::batch::why_destructive(Api::Sheets, &requests(json!([request]))[0]);
    assert_eq!(why(json!({ "updateCells": { "range": { "sheetId": 0 }, "fields": "userEnteredValue" } })), Some(crate::batch::CLEARS_THE_RANGE), "a range of only a sheetId clears the whole sheet");
    assert_eq!(why(json!({ "updateCells": { "range": { "sheetId": 0, "startRowIndex": 0, "endRowIndex": 9 }, "rows": [{ "values": [{}] }], "fields": "*" } })), Some(crate::batch::CLEARS_THE_RANGE), "rows inside a range clear the rest of it");
    assert_eq!(why(json!({ "updateCells": { "start": { "sheetId": 0 }, "fields": "userEnteredValue" } })), Some(crate::batch::CLEARS_THE_RANGE), "no rows: no form this pack can bound");
    assert_eq!(why(one_cell_request()), None, "start with rows changes exactly the cells it gives");
    for fields in ["gridProperties.rowCount", "title,gridProperties", "*", ""] {
        assert_eq!(why(json!({ "updateSheetProperties": { "properties": { "sheetId": 0 }, "fields": fields } })), Some(crate::batch::MAY_SHRINK_THE_GRID), "{fields}");
    }
    assert_eq!(why(json!({ "updateSheetProperties": { "properties": { "sheetId": 0, "title": "Plan" }, "fields": "title,tabColorStyle" } })), None);
    let clears = json!({ "spreadsheetId": "made-up-sheet-0001", "requests": [{ "updateCells": { "range": { "sheetId": 0 }, "fields": "userEnteredValue" } }] });
    let planned = plan(Tool::SpreadsheetBatchUpdate, &clears, &BOUNDS).expect("a plan");
    assert_eq!(planned.class, Some(ToolClass::Destructive));
    let preview: Value = serde_json::from_str(&planned.preview.expect("a preview")).expect("JSON");
    assert_eq!(preview["destructive_because"][0]["why"], crate::batch::CLEARS_THE_RANGE);
    assert!(preview["destructive_because"][0]["as_written"].as_str().is_some_and(|written| written.contains("\"range\":{\"sheetId\":0}")), "the preview names the range: {preview}");
}

#[test]
fn a_read_back_is_taken_only_on_a_mark_not_there_only_at_the_pinned_revision_and_differs_only_after_a_mark() {
    let call = |tool: Tool, arguments: Value| Call::parse(tool, &arguments, &BOUNDS).expect("a call");
    let not_known = |answer: ReadBack| matches!(answer, ReadBack::NotKnown(_));
    let raw = call(Tool::ValuesBatchUpdate, sample(Tool::ValuesBatchUpdate));
    let read = |values: Value| serde_json::to_vec(&json!({ "spreadsheetId": "made-up-sheet-0001", "valueRanges": [{ "range": "Sheet1!A1:B2", "majorDimension": "ROWS", "values": values }] })).expect("JSON");
    // Written [["a", 2], [true, null]]: the null leaves its cell; Sheets leaves trailing empty cells out.
    assert_eq!(read_back(&raw, 200, &read(json!([["a", 2], [true, "kept as it was"]]))), ReadBack::Matches);
    assert_eq!(read_back(&raw, 200, &read(json!([["a", 2.0], [true]]))), ReadBack::Matches);
    // A cell that reads otherwise proves neither that the batch went nor that it did not.
    let otherwise = read_back(&raw, 200, &read(json!([["a", 3], [true]])));
    assert_eq!(otherwise, ReadBack::NotKnown("range 0, row 0, column 1 reads otherwise, or the values went through Sheets' own formatting".into()), "the place, never the cell's content");
    assert_eq!(otherwise.answer(), ModuleReadBackAnswer::CannotTell);
    assert!(not_known(read_back(&raw, 200, &read(json!([])))));
    // Entered as a person types it, or shown formatted: nothing is proved.
    let entered = call(Tool::ValuesBatchUpdate, json!({ "spreadsheetId": "made-up-sheet-0001", "valueInputOption": "USER_ENTERED", "data": [{ "range": "A1", "values": [["=1+1"]] }] }));
    assert!(not_known(read_back(&entered, 200, &read(json!([["2"]])))));
    assert!(not_known(read_back(&entered, 200, &read(json!([["=1+1"]])))));
    // A range written by columns is read back by rows.
    let columns = call(Tool::ValuesBatchUpdate, json!({ "spreadsheetId": "made-up-sheet-0001", "valueInputOption": "RAW", "responseValueRenderOption": "UNFORMATTED_VALUE", "data": [{ "range": "A1:B2", "majorDimension": "COLUMNS", "values": [["a", "b"], ["c", "d"]] }] }));
    assert_eq!(read_back(&columns, 200, &read(json!([["a", "c"], ["b", "d"]]))), ReadBack::Matches);
    // A status that is no success, a reply that is no JSON: not known, never failed.
    assert!(not_known(read_back(&raw, 503, b"{}")));
    assert!(not_known(read_back(&raw, 200, b"<html>")));
    // Sheets: a sheetId the caller chose is the batch's own mark; a title or an absence proves nothing.
    let sheets = serde_json::to_vec(&json!({ "sheets": [{ "properties": { "sheetId": 0, "title": "Sheet1" } }, { "properties": { "sheetId": 9, "title": "Plan" } }] })).expect("JSON");
    let structural = |requests: Value| call(Tool::SpreadsheetBatchUpdate, json!({ "spreadsheetId": "made-up-sheet-0001", "requests": requests }));
    assert_eq!(read_back(&structural(json!([{ "deleteSheet": { "sheetId": 7001 } }, { "addSheet": { "properties": { "sheetId": 9 } } }])), 200, &sheets), ReadBack::Matches);
    assert!(not_known(read_back(&structural(json!([{ "addSheet": { "properties": { "title": "Plan" } } }])), 200, &sheets)), "a title may have stood before");
    assert!(not_known(read_back(&structural(json!([{ "deleteSheet": { "sheetId": 7001 } }])), 200, &sheets)), "an absence may have stood before");
    assert!(not_known(read_back(&structural(json!([{ "deleteSheet": { "sheetId": 9 } }])), 200, &sheets)), "a sheet that stands, and no mark: the batch may not have gone");
    assert_eq!(read_back(&structural(json!([{ "addSheet": { "properties": { "sheetId": 0 } } }, { "deleteSheet": { "sheetId": 9 } }])), 200, &sheets), ReadBack::Differs("the batch went; request 1 not as it left them".into()));
    assert!(not_known(read_back(&structural(json!([{ "addSheet": { "properties": { "sheetId": 77 } } }])), 200, &sheets)));
    // Slides: an object created under the caller's id is the mark.
    let deck = serde_json::to_vec(&json!({ "revisionId": "made-up-revision-4", "slides": [{ "objectId": "slide_made_up_1", "pageElements": [{ "objectId": "shape_made_up_2" }] }] })).expect("JSON");
    assert_eq!(read_back(&call(Tool::PresentationBatchUpdate, sample(Tool::PresentationBatchUpdate)), 200, &deck), ReadBack::Matches);
    let deletes = call(Tool::PresentationBatchUpdate, json!({ "presentationId": "made-up-deck-0001", "requests": [{ "deleteObject": { "objectId": "shape_made_up_2" } }] }));
    assert!(not_known(read_back(&deletes, 200, &deck)), "a deleted object that stands, and no mark: not known");
    let went = call(Tool::PresentationBatchUpdate, json!({ "presentationId": "made-up-deck-0001", "requests": [{ "createSlide": { "objectId": "slide_made_up_1" } }, { "deleteObject": { "objectId": "shape_made_up_2" } }] }));
    assert_eq!(read_back(&went, 200, &deck).answer(), ModuleReadBackAnswer::Differs("the batch went; request 1 not as it left them".into()));
    // A batch pinned to a revision: a file still at that revision does not hold it; one that moved proves nothing.
    let still = serde_json::to_vec(&json!({ "revisionId": "made-up-revision-7", "body": {} })).expect("JSON");
    let moved = serde_json::to_vec(&json!({ "revisionId": "made-up-revision-8", "body": {} })).expect("JSON");
    let document = call(Tool::DocumentBatchUpdate, sample(Tool::DocumentBatchUpdate));
    assert_eq!(read_back(&document, 200, &still).answer(), ModuleReadBackAnswer::NotThere);
    assert!(not_known(read_back(&document, 200, &moved)), "a revision that moved does not say whose change moved it");
    let pinned_deck = serde_json::to_vec(&json!({ "revisionId": "made-up-revision-3", "slides": [{ "objectId": "slide_made_up_1" }] })).expect("JSON");
    assert_eq!(read_back(&call(Tool::PresentationBatchUpdate, sample(Tool::PresentationBatchUpdate)), 200, &pinned_deck).answer(), ModuleReadBackAnswer::NotThere, "the pinned revision wins over an id that may have stood before");
    // A read has no read back.
    assert!(not_known(read_back(&call(Tool::FileGet, sample(Tool::FileGet)), 200, b"{}")));
}

/// A batch of `google.batch.requests` requests against a deck of many objects is read back in one walk of the
/// deck and one lookup per request, within a bound.
#[test]
fn a_full_batch_over_a_large_deck_is_read_back_within_a_bound() {
    let objects: Vec<Value> = (0..60_000).map(|at| json!({ "objectId": format!("shape_made_up_{at}"), "shape": { "text": {} } })).collect();
    let deck = serde_json::to_vec(&json!({ "revisionId": "made-up-revision-9", "slides": [{ "objectId": "slide_made_up_0", "pageElements": objects }] })).expect("JSON");
    let mut requests = vec![json!({ "createSlide": { "objectId": "slide_made_up_0" } })];
    requests.extend((1..BOUNDS.batch_requests).map(|at| json!({ "deleteObject": { "objectId": format!("shape_gone_{at}") } })));
    let call = Call::parse(Tool::PresentationBatchUpdate, &json!({ "presentationId": "made-up-deck-0001", "requests": requests }), &BOUNDS).expect("a call");
    let started = std::time::Instant::now();
    assert_eq!(read_back(&call, 200, &deck), ReadBack::Matches);
    assert!(started.elapsed() < std::time::Duration::from_secs(2), "one walk, not one per request: {:?}", started.elapsed());
}

/// A cell a RAW write holds and Sheets answers back unformatted as it is: text that is not empty, a whole number,
/// a boolean.
fn written_cell() -> impl Strategy<Value = Value> {
    prop_oneof!["[a-z]{1,6}".prop_map(Value::from), (-1000i64..1000).prop_map(Value::from), any::<bool>().prop_map(Value::from)]
}

fn kind() -> impl Strategy<Value = String> {
    prop_oneof![Just("updateCells".to_owned()), Just("addSheet".to_owned()), Just("deleteSheet".to_owned()), Just("insertText".to_owned()), Just("createSlide".to_owned()), "[a-zA-Z]{1,24}"]
}

proptest! {
    /// Only an id in Google's alphabet reaches a path: the path of every plan is the fixed template around the id.
    #[test]
    fn only_a_plain_file_id_reaches_a_path(id in "\\PC{0,140}") {
        let plain = (1..=128).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
        for (tool, field) in [(Tool::SpreadsheetGet, "spreadsheetId"), (Tool::DocumentGet, "documentId"), (Tool::PresentationGet, "presentationId"), (Tool::FileGet, "fileId")] {
            let planned = plan(tool, &json!({ field: id }), &BOUNDS);
            prop_assert_eq!(planned.is_ok(), plain);
            if let Ok(planned) = planned {
                prop_assert_eq!(sorted_as(&planned.requests[0]), Some(RequestClass::Read));
                prop_assert_eq!(planned.requests[0].path.matches('/').count(), tool.rows()[0].path.matches('/').count(), "the id is one segment");
            }
        }
        prop_assert_eq!(plan(Tool::ChangesStartPageToken, &json!({ "driveId": id }), &BOUNDS).is_ok(), plain);
    }

    /// The class of a batch fails closed: a batch is a write only when every request in it is a known write of its
    /// API in a form that changes only what it names.
    #[test]
    fn a_batch_is_a_write_only_when_every_kind_is_a_known_write(kinds in proptest::collection::vec(kind(), 0..12)) {
        let names: Vec<&str> = kinds.iter().map(String::as_str).collect();
        for api in [Api::Sheets, Api::Docs, Api::Slides] {
            let (class, because) = class_of_batch(api, &batch_of(&names));
            let batch = batch_of(&names);
            let all_known = !names.is_empty() && batch.iter().all(|request| crate::batch::why_destructive(api, request).is_none());
            prop_assert_eq!(class == ToolClass::Write, all_known);
            prop_assert!(class == ToolClass::Write || class == ToolClass::Destructive);
            prop_assert_eq!(crate::batch::planned_class(class) == ToolClass::Send, all_known, "a batch is a send only when every kind is a known write, else destructive");
            prop_assert!(names.is_empty() || !because.is_empty(), "the requests that made it so are named");
            prop_assert!(because.iter().all(|at| crate::batch::why_destructive(api, &batch[*at]).is_some() == (class == ToolClass::Destructive)));
        }
    }

    /// A pin of the type: whatever bytes a read back holds, `NotThere` comes only of a reply still at the pinned
    /// revision, and a `Differs` text keeps the port's bound.
    #[test]
    fn only_a_read_back_still_at_the_pinned_revision_answers_not_there(status in 100u16..600, reply in proptest::collection::vec(any::<u8>(), 0..200)) {
        for tool in [Tool::ValuesBatchUpdate, Tool::SpreadsheetBatchUpdate, Tool::DocumentBatchUpdate, Tool::PresentationBatchUpdate] {
            let call = Call::parse(tool, &sample(tool), &BOUNDS).expect("a call");
            let answer = read_back(&call, status, &reply).answer();
            let pinned = serde_json::from_slice::<Value>(&reply).ok().and_then(|reply| reply.get("revisionId").cloned()).is_some_and(|id| id == "made-up-revision-7" || id == "made-up-revision-3");
            prop_assert!(answer != ModuleReadBackAnswer::NotThere || ((200..300).contains(&status) && pinned));
            prop_assert!(!matches!(&answer, ModuleReadBackAnswer::Differs(places) if places.len() > crate::forms::READ_BACK_DIFFERS_BYTES));
        }
    }

    /// A RAW batch read back unformatted as it was written is taken; with one cell changed nothing is proved, the
    /// text names that cell's place and holds no cell's content.
    #[test]
    fn a_read_back_as_written_is_taken_and_one_changed_cell_proves_nothing_at_its_place(grid in proptest::collection::vec(proptest::collection::vec(written_cell(), 1..5), 1..5), row in 0usize..5, column in 0usize..5) {
        let arguments = json!({ "spreadsheetId": "made-up-sheet-0001", "valueInputOption": "RAW", "responseValueRenderOption": "UNFORMATTED_VALUE", "data": [{ "range": "Sheet1!A1:E5", "values": grid }] });
        let call = Call::parse(Tool::ValuesBatchUpdate, &arguments, &BOUNDS).expect("a call");
        let reply = |values: &Vec<Vec<Value>>| serde_json::to_vec(&json!({ "valueRanges": [{ "range": "Sheet1!A1:E5", "majorDimension": "ROWS", "values": values }] })).expect("JSON");
        prop_assert_eq!(read_back(&call, 200, &reply(&grid)), ReadBack::Matches);
        let (row, column) = (row % grid.len(), column % grid[row % grid.len()].len());
        let mut changed = grid.clone();
        changed[row][column] = Value::from("CHANGED-BY-ANOTHER-HAND");
        let differs = read_back(&call, 200, &reply(&changed));
        prop_assert_eq!(&differs, &ReadBack::NotKnown(format!("range 0, row {row}, column {column} reads otherwise, or the values went through Sheets' own formatting")));
        prop_assert_eq!(differs.answer(), ModuleReadBackAnswer::CannotTell);
    }

    /// A batch above the Setting has no plan, at every bound; a batch within it has one.
    #[test]
    fn a_batch_has_a_plan_exactly_when_it_is_within_the_setting(count in 1usize..40, bound in 0u64..40) {
        let requests: Vec<Value> = (0..count).map(|_| json!({ "addSheet": {} })).collect();
        let planned = plan(Tool::SpreadsheetBatchUpdate, &json!({ "spreadsheetId": "made-up-sheet-0001", "requests": requests }), &Bounds { batch_requests: bound, ..BOUNDS });
        prop_assert_eq!(planned.is_ok(), count as u64 <= bound);
    }

    /// The old wire's spelling of a query value: letters, digits and `-._~` as they are, every other byte as `%XX`.
    #[test]
    fn a_query_value_is_spelled_as_the_old_wire_spelled_it(value in "\\PC{0,40}") {
        let spelled = wire::query_value(&value);
        prop_assert!(spelled.bytes().all(|b| b.is_ascii_alphanumeric() || b"-._~%".contains(&b)));
        prop_assert_eq!(spelled.len(), value.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { 1 } else { 3 }).sum::<usize>());
    }
}
