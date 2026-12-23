//! The doors: the pack installed in a rooted vault beside the stand-in offerer, called only through the Gate.

use crate::google::{self, CELL, SHEET};
use crate::offerer::{self, CallArgs, CallReply, PlanUnder, verbs};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::Declaration;
use core_pack_api::decls::setting::Value as SettingValue;
use core_pack_api::rows::scope::Place;
use pack_google_workspace::forms::{ModuleDescribe, ModuleDescribed, ModulePlanned, ModuleReadBack, ModuleReadBackAnswer, ToolClass};
use pack_google_workspace::wire::{self};
use pack_google_workspace::{body, declaration, keys, words};
use proofs_host::{Build, Service, Vault, done, refused};
use serde_json::{Value, json};

const TEST: Purpose = Purpose::new("google.gate_test");

fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home world"]))
}

/// A rooted vault with the stand-in offerer and the pack, each installed with the core's verb and one tick, on a
/// base host whose network leads the four hosts to `service`.
fn vault_reaching(service: &Service) -> Vault {
    vault_with(offerer::declaration(), service)
}

fn vault_with(offerer: Declaration, service: &Service) -> Vault {
    let mut build = Build::default().with_pack(offerer.clone(), offerer::body_of(offerer.clone())).with_pack(declaration(), body());
    for host in [wire::SHEETS, wire::DOCS, wire::SLIDES, wire::DRIVE] {
        build = build.reaching(host, service);
    }
    let mut vault = Vault::open(build);
    vault.install(&offerer);
    vault.install(&declaration());
    vault
}

fn call(tool: &str, arguments: Value) -> CallArgs {
    CallArgs { server: offerer::server_of(&pack_google_workspace::PACK), tool: tool.into(), hash: Id::of(TEST, &[b"a made-up hash"]), arguments: arguments.to_string(), explicit: false }
}

/// A call as it comes under the verb of `class`.
fn under(class: ToolClass, call: CallArgs) -> PlanUnder {
    PlanUnder { call, under: class }
}

/// One cell and nothing more: `updateCells` with `start` and one row of one value.
fn one_cell() -> CallArgs {
    let cell = json!({ "start": { "sheetId": 0, "rowIndex": 0, "columnIndex": 0 }, "rows": [{ "values": [{ "userEnteredValue": { "stringValue": "made-up value" } }] }], "fields": "userEnteredValue" });
    call("spreadsheets.batchUpdate", json!({ "spreadsheetId": SHEET, "requests": [{ "updateCells": cell }] }))
}

fn range_read() -> CallArgs {
    call("values.batchGet", json!({ "spreadsheetId": SHEET, "ranges": ["Sheet1!A1:B2"] }))
}

/// One call of each of the eight tools that read.
fn reads() -> Vec<CallArgs> {
    vec![
        call("spreadsheets.get", json!({ "spreadsheetId": SHEET })),
        range_read(),
        call("documents.get", json!({ "documentId": "made-up-doc-0001" })),
        call("presentations.get", json!({ "presentationId": "made-up-deck-0001" })),
        call("changes.getStartPageToken", json!({})),
        call("changes.list", json!({ "pageToken": "42", "pageSize": 100 })),
        call("files.get", json!({ "fileId": "made-up-file-0001" })),
        call("files.export", json!({ "fileId": "made-up-file-0001", "mimeType": "text/plain" })),
    ]
}

/// One call of each of the four tools that write.
fn writes() -> Vec<CallArgs> {
    vec![
        call("values.batchUpdate", json!({ "spreadsheetId": SHEET, "valueInputOption": "RAW", "data": [{ "range": "Sheet1!A1", "values": [["a"]] }] })),
        call("spreadsheets.batchUpdate", json!({ "spreadsheetId": SHEET, "requests": [{ "deleteSheet": { "sheetId": 7001 } }] })),
        call("documents.batchUpdate", json!({ "documentId": "made-up-doc-0001", "requests": [{ "deleteContentRange": { "range": { "startIndex": 1, "endIndex": 5 } } }] })),
        call("presentations.batchUpdate", json!({ "presentationId": "made-up-deck-0001", "requests": [{ "deleteObject": { "objectId": "slide_made_up_1" } }] })),
    ]
}

/// Nothing set, a batch holds as many requests and a read as many ranges as the caller asks. A number the Owner sets
/// binds: the call above it is refused before anything is sent, and the refusal names the key.
#[test]
fn a_batch_and_a_read_are_as_large_as_their_caller_asks_until_the_owner_sets_a_bound() {
    let service = google::start();
    let mut vault = vault_reaching(&service);
    let batch = call(
        "spreadsheets.batchUpdate",
        json!({ "spreadsheetId": SHEET, "requests": vec![json!({ "deleteSheet": { "sheetId": 7001 } }); 501] }),
    );
    let ranges = call(
        "values.batchGet",
        json!({ "spreadsheetId": SHEET, "ranges": vec!["Sheet1!A1:B2"; 101] }),
    );
    for (asked, key, above) in [
        (
            under(ToolClass::Destructive, batch),
            keys::BATCH_REQUESTS,
            500,
        ),
        (under(ToolClass::Read, ranges), keys::SHEETS_RANGES, 100),
    ] {
        let planned: ModulePlanned = vault.owner(verbs::PLAN_UNDER, &asked, home());
        assert!(
            !planned.requests.is_empty(),
            "with nothing set the call has its plan"
        );
        done(vault.set(None, key.clone(), SettingValue::Int(above)), &key);
        let refusal = refused(vault.owner_answer(verbs::PLAN_UNDER, &asked, home()));
        assert_eq!(refusal.word, words::ABOVE_SETTING, "{refusal:?}");
        assert!(refusal.why.contains(key.as_str()), "{refusal:?}");
    }
    assert!(service.seen().is_empty(), "nothing left the vault");
}

/// Sentences 2 and 4 of the gate, the pack's side: the plan of a write is one batch and one read back, and the read
/// back's answer settles it, each answer only on proof: taken on a mark, not there at the pinned revision, differs
/// after a mark, else cannot tell. The offerer's side (the batch sent once, the receipt, the reopened vault) waits for
/// the offerer's outcome, which its page says is not built.
#[test]
fn a_write_is_planned_as_one_batch_and_one_read_back_whose_answer_comes_only_on_proof() {
    let service = google::start();
    let mut vault = vault_reaching(&service);
    let wrote = |cell: &str| json!({ "spreadsheetId": SHEET, "valueInputOption": "RAW", "responseValueRenderOption": "UNFORMATTED_VALUE", "data": [{ "range": "Sheet1!A1:B2", "values": [[cell, "b"], ["c", "d"]] }] });
    let planned: ModulePlanned = vault.owner(verbs::PLAN_UNDER, &under(ToolClass::Send, call("values.batchUpdate", wrote(CELL))), home());
    assert_eq!(planned.requests.iter().map(|request| request.method.as_str()).collect::<Vec<_>>(), vec!["POST", "GET"], "one batch, then one read back");
    assert!(planned.requests[1].path.ends_with("/values:batchGet") && planned.requests[0].path.ends_with("/values:batchUpdate"));
    // The read back as the service answers it: the ranges read through the read tool.
    let read: CallReply = vault.owner(verbs::CALL_READ, &range_read(), home());
    let read_back = |cell: &str| ModuleReadBack { tool: "values.batchUpdate".into(), arguments: wrote(cell).to_string(), status: 200, reply: read.content.clone().into_bytes() };
    let matches: ModuleReadBackAnswer = vault.owner(verbs::READ_BACK, &read_back(CELL), home());
    assert_eq!(matches, ModuleReadBackAnswer::Taken, "the read back holds what the batch asked");
    let otherwise: ModuleReadBackAnswer = vault.owner(verbs::READ_BACK, &read_back("another cell"), home());
    assert_eq!(otherwise, ModuleReadBackAnswer::CannotTell, "a cell that reads otherwise proves neither that the batch went nor that it did not");
    let lost: ModuleReadBackAnswer = vault.owner(verbs::READ_BACK, &ModuleReadBack { status: 503, reply: Vec::new(), ..read_back(CELL) }, home());
    assert_eq!(lost, ModuleReadBackAnswer::CannotTell, "a read back that was not answered is not known, never failed");
    assert_eq!(service.seen().len(), 1, "the one read; no batch left, and the pack made no request of its own");
    // A deck batch pinned to a revision, which makes a mark of its own (a slide under the caller's id) and deletes
    // a shape: still at the pinned revision, it is not there; the mark and the shape still standing, it went and
    // differs at the request's place.
    let deck = json!({ "presentationId": "made-up-deck-0001", "requests": [{ "createSlide": { "objectId": "slide_made_up_1" } }, { "deleteObject": { "objectId": "shape_made_up_2" } }], "writeControl": { "requiredRevisionId": "made-up-revision-3" } });
    let deck_read = |revision: &str| ModuleReadBack {
        tool: "presentations.batchUpdate".into(),
        arguments: deck.to_string(),
        status: 200,
        reply: json!({ "revisionId": revision, "slides": [{ "objectId": "slide_made_up_1", "pageElements": [{ "objectId": "shape_made_up_2" }] }] }).to_string().into_bytes(),
    };
    let not_there: ModuleReadBackAnswer = vault.owner(verbs::READ_BACK, &deck_read("made-up-revision-3"), home());
    assert_eq!(not_there, ModuleReadBackAnswer::NotThere, "still at the pinned revision: the batch was not applied");
    let differs: ModuleReadBackAnswer = vault.owner(verbs::READ_BACK, &deck_read("made-up-revision-4"), home());
    assert_eq!(differs, ModuleReadBackAnswer::Differs("the batch went; request 1 not as it left them".into()), "the place, never the content");
    // The entry's own receipt says which of the four it was.
    for (word, count) in [(words::READ_BACK_MATCHES, 1), (words::READ_BACK_NOT_THERE, 1), (words::READ_BACK_DIFFERS, 1), (words::READ_BACK_NOT_KNOWN, 2)] {
        let receipts = vault.tables_holding(word.as_str().as_bytes()).into_iter().filter(|table| table.starts_with("gate.receipt ")).count();
        assert_eq!(receipts, count, "receipts ending in {word}");
    }
}

/// Sentence 5 of the gate, the pack's side: the login is never in this pack's hands. No plan names a header, no
/// tool takes one, and a login a reply happens to show (a made-up one, written into a cell and a revision) is in no
/// answer of the pack, no receipt, no stored row, and not in the answer replayed after a close and a reopen. That
/// the broker places the login named by the offerer's server row waits for pack `tools`' landing.
#[test]
fn no_plan_answer_receipt_or_row_of_this_pack_holds_a_login_even_when_a_reply_shows_one() {
    const LOGIN: &str = "Bearer stand-in-token-0001";
    let service = google::start();
    let mut vault = vault_reaching(&service);
    let described: ModuleDescribed = vault.owner(verbs::DESCRIBE, &ModuleDescribe { pinned_revision: None }, home());
    assert!(described.tools.iter().all(|tool| tool.header_parameters.is_empty()), "no tool takes a header");
    for (write, class) in writes().into_iter().zip([ToolClass::Send, ToolClass::Destructive, ToolClass::Destructive, ToolClass::Destructive]) {
        let planned: ModulePlanned = vault.owner(verbs::PLAN_UNDER, &under(class, write), home());
        assert!(planned.requests.iter().all(|request| request.headers.is_empty()), "the broker places the login; the pack plans no header");
    }
    let shows = json!({ "valueRanges": [{ "range": "Sheet1!A1", "values": [[LOGIN]] }], "revisionId": LOGIN }).to_string().into_bytes();
    let wrote = json!({ "spreadsheetId": SHEET, "valueInputOption": "RAW", "responseValueRenderOption": "UNFORMATTED_VALUE", "data": [{ "range": "Sheet1!A1", "values": [["made-up value"]] }] });
    let asked = ModuleReadBack { tool: "values.batchUpdate".into(), arguments: wrote.to_string(), status: 200, reply: shows };
    let first: ModuleReadBackAnswer = vault.owner(verbs::READ_BACK, &asked, home());
    assert!(!format!("{first:?}").contains("stand-in-token"), "{first:?}");
    vault.reopen();
    vault.ticks(2);
    let replayed: ModuleReadBackAnswer = vault.owner(verbs::READ_BACK, &asked, home());
    assert_eq!(first, replayed);
    assert!(vault.tables_holding(b"stand-in-token").is_empty(), "rows that hold the login: {:?}", vault.tables_holding(b"stand-in-token"));
}

/// A test of the stand-in's copy of the hub's fit rule, the one copy in this crate: every request each tool plans
/// fits a shape that tool described, and a request outside them does not. Cited by no sentence of the gate.
#[test]
fn the_stand_ins_fit_takes_every_planned_request_and_nothing_outside_what_its_tool_described() {
    use pack_google_workspace::plan::{Bounds, plan};
    use pack_google_workspace::tools::Tool;
    let bounds = Bounds { batch_requests: 500, sheets_ranges: 100, drive_page_size: 1000 };
    let planned = |call: &CallArgs| plan(Tool::parse(&call.tool).expect("a tool"), &serde_json::from_str(&call.arguments).expect("JSON"), &bounds).expect("a plan").requests;
    for call in reads().iter().chain(&writes()) {
        let shapes = Tool::parse(&call.tool).expect("a tool").described().requests;
        assert!(planned(call).iter().all(|request| offerer::fits(&shapes, request)), "{}", call.tool);
    }
    let values = planned(&range_read()).remove(0);
    assert!(!offerer::fits(&Tool::SpreadsheetGet.described().requests, &values), "a `*` is one segment, not everything under");
    assert!(!offerer::fits(&Tool::SpreadsheetBatchUpdate.described().requests, &planned(&writes()[0])[0]), "a values write is not what the structural tool described");
    let shapes = Tool::FileGet.described().requests;
    let mut request = planned(&call("files.get", json!({ "fileId": "made-up-file-0001" }))).remove(0);
    request.method = "DELETE".into();
    assert!(!offerer::fits(&shapes, &request), "a delete of the same file is outside what files.get described");
    request.method = "GET".into();
    request.host = wire::SHEETS.into();
    assert!(!offerer::fits(&shapes, &request), "another host is outside");
}
