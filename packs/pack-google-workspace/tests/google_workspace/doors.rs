//! The doors: the pack installed in a rooted vault beside the stand-in offerer, called only through the Gate.

use crate::google::{self, CELL, SHEET};
use crate::offerer::{self, CallArgs, CallReply, PlanUnder, verbs};
use crate::rogue;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::Declaration;
use core_pack_api::decls::secret::{RequestClass, RequestTable};
use core_pack_api::decls::setting::Value as SettingValue;
use core_pack_api::rows::scope::Place;
use core_secret::broker::{Classified, OutsideRequest, classify};
use pack_google_workspace::forms::{ModuleDescribe, ModuleDescribed, ModulePlan, ModulePlanned, ModuleReadBack, ModuleReadBackAnswer, ToolClass};
use pack_google_workspace::wire::{self, rows};
use pack_google_workspace::{body, declaration, entries, keys, words};
use proofs_host::{Build, Service, Vault, done, refused};
use serde_json::{Value, json};

const TEST: Purpose = Purpose::new("google.gate_test");

fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home world"]))
}

fn elsewhere() -> Place {
    Place::whole_world(Id::of(TEST, &[b"another world"]))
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

/// The clear form: `updateCells` with a range of only a sheetId clears the given fields of the whole sheet.
fn clears_a_sheet() -> CallArgs {
    call("spreadsheets.batchUpdate", json!({ "spreadsheetId": SHEET, "requests": [{ "updateCells": { "range": { "sheetId": 0 }, "fields": "userEnteredValue" } }] }))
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

fn three_sheets() -> CallArgs {
    call("spreadsheets.batchUpdate", json!({ "spreadsheetId": SHEET, "requests": [{ "addSheet": {} }, { "addSheet": {} }, { "addSheet": {} }] }))
}

/// Sentence 1 of the gate. The table that sorts the request is the stand-in's copy of the pack's table: that the
/// core reads the filler's own table is its need G17.
#[test]
fn a_read_of_a_range_through_tools_call_leaves_as_a_request_of_the_class_read_and_its_answer_comes_back_in_the_call() {
    let service = google::start();
    let mut vault = vault_reaching(&service);
    let reply: CallReply = vault.owner(verbs::CALL_READ, &range_read(), home());
    assert!(!reply.is_error);
    let answered: Value = serde_json::from_str(&reply.content).expect("Google's JSON");
    assert_eq!(answered["valueRanges"][0]["values"][0][0], CELL, "the answer came back in the call");
    let seen = service.seen();
    assert_eq!(seen.len(), 1, "one request left");
    assert_eq!(seen[0].method, "GET");
    assert!(seen[0].path.starts_with("/v4/spreadsheets/made-up-sheet-0001/values:batchGet?ranges=Sheet1"), "{}", seen[0].path);
    let left = OutsideRequest { host: wire::SHEETS.into(), method: seen[0].method.clone(), path: seen[0].path.clone() };
    assert_eq!(classify(&declaration().requests, &left), Classified::Listed(RequestClass::Read), "the pack's table sorts what left as a read");
    assert_eq!(rows::VALUES_BATCH_GET.class, RequestClass::Read);
    assert!(seen[0].header("authorization").is_none() && seen[0].header("cookie").is_none(), "the pack planned no login and the test gave none");
}

/// The core's need G17, as the core is today: the table that sorts a request is the table of the pack whose verb
/// sends. With the filler's table alone (the offerer declares none) the same read is refused and nothing leaves.
/// When the core reads the filler's table this test turns round, and the stand-in's copy of the table goes.
#[test]
fn today_the_fillers_own_table_alone_lets_no_request_leave() {
    let service = google::start();
    let mut vault = vault_with(offerer::declaration_with(RequestTable::default()), &service);
    assert!(!declaration().requests.shapes.is_empty(), "the filler declares its table all the same");
    let refusal = refused(vault.owner_answer(verbs::CALL_READ, &range_read(), home()));
    assert_eq!(refusal.word.as_str(), "gate.read_outside_not_a_read", "{refusal:?}");
    assert!(service.seen().is_empty(), "nothing left");
}

/// A test of the stand-in offerer, cited by no sentence of the gate: its fence refuses a module whose plan holds a
/// request its tool did not describe (here a DELETE of the file, under the listing of `files.get`) before anything
/// leaves, and lets the pack's own call leave as the one GET it described. It goes to the hub's tests when pack
/// `tools` lands.
#[test]
fn the_stand_in_refuses_a_plan_outside_the_shapes_its_tool_described() {
    let service = google::start();
    let mut build = Build::default().with_pack(offerer::declaration(), offerer::body_of(offerer::declaration())).with_pack(declaration(), body()).with_pack(rogue::declaration(), rogue::body());
    build = build.reaching(wire::DRIVE, &service);
    let mut vault = Vault::open(build);
    for installed in [offerer::declaration(), declaration(), rogue::declaration()] {
        vault.install(&installed);
    }
    let file = call("files.get", json!({ "fileId": "made-up-file-0001" }));
    let refusal = refused(vault.owner_answer(verbs::CALL_READ, &CallArgs { server: offerer::server_of(&rogue::ROGUE), ..file.clone() }, home()));
    assert_eq!(refusal.word.as_str(), "tools.not_admitted", "{refusal:?}");
    assert!(refusal.why.contains("DELETE"), "the refusal says which request: {}", refusal.why);
    assert!(service.seen().is_empty(), "nothing left");
    let reply: CallReply = vault.owner(verbs::CALL_READ, &file, home());
    assert!(!reply.is_error);
    assert_eq!(service.seen().iter().map(|request| request.method.as_str()).collect::<Vec<_>>(), vec!["GET"]);
}

/// Sentence 7 of the gate: every tool is called (a read is sent, a write is planned as a call's plan is), and
/// neither request is among what left or what was planned.
#[test]
fn no_call_of_any_tool_makes_a_delete_of_a_file_or_a_share() {
    let service = google::start();
    let mut vault = vault_reaching(&service);
    for read in reads() {
        let reply: CallReply = vault.owner(verbs::CALL_READ, &read, home());
        assert!(!reply.is_error, "{}: {}", read.tool, reply.content);
    }
    // The first write holds values alone (a send); each of the three others holds a request that removes.
    let classes = [ToolClass::Send, ToolClass::Destructive, ToolClass::Destructive, ToolClass::Destructive];
    let planned: Vec<_> = writes().into_iter().zip(classes).flat_map(|(write, class)| vault.owner::<_, ModulePlanned>(verbs::PLAN_UNDER, &under(class, write), home()).requests).collect();
    assert_eq!(planned.len(), 8, "four batches, each with its read back");
    let seen = service.seen();
    assert_eq!(seen.len(), 8, "each read left once");
    assert!(seen.iter().all(|request| request.method == "GET"), "nothing but a GET left");
    assert!(seen.iter().all(|request| !request.path.contains("/permissions")));
    for request in &planned {
        let sorted = classify(&declaration().requests, &OutsideRequest { host: request.host.clone(), method: request.method.clone(), path: request.path.clone() });
        assert!(matches!(sorted, Classified::Listed(RequestClass::Read | RequestClass::Write | RequestClass::Destructive)), "{} {}: {sorted:?}", request.method, request.path);
        assert!(!request.path.ends_with("/permissions"), "{}", request.path);
        assert!(request.method != "DELETE" && request.host != wire::DRIVE, "no write goes to Drive: {} {}", request.method, request.host);
    }
    // A tool that writes is refused under the read verb, and nothing more left.
    let refusal = refused(vault.owner_answer(verbs::CALL_READ, &writes()[1], home()));
    assert_eq!(refusal.word.as_str(), "tools.wrong_class");
    assert_eq!(service.seen().len(), 8);
}

/// The need the brief calls NEW: the filler's own Settings are in force when it is called through another pack's
/// verb. Each of the three keys changes what the door sees, and nothing is sent above a key.
#[test]
fn a_call_above_a_key_of_the_pack_is_refused_before_it_is_sent_and_names_the_key() {
    let service = google::start();
    let mut vault = vault_reaching(&service);
    let planned: ModulePlanned = vault.owner(verbs::PLAN_UNDER, &under(ToolClass::Send, three_sheets()), home());
    assert_eq!(planned.requests.len(), 2, "under the default of 500 a batch of three has its plan");
    done(vault.set(None, keys::BATCH_REQUESTS, SettingValue::Int(2)), &keys::BATCH_REQUESTS);
    let refusal = refused(vault.owner_answer(verbs::PLAN_UNDER, &under(ToolClass::Send, three_sheets()), home()));
    assert_eq!(refusal.word, words::ABOVE_SETTING, "{refusal:?}");
    assert!(refusal.why.contains("google.batch.requests") && refusal.why.contains("nothing was sent"), "{}", refusal.why);
    done(vault.set(None, keys::SHEETS_RANGES, SettingValue::Int(1)), &keys::SHEETS_RANGES);
    let two_ranges = call("values.batchGet", json!({ "spreadsheetId": SHEET, "ranges": ["Sheet1!A1", "Sheet1!B1"] }));
    let refusal = refused(vault.owner_answer(verbs::CALL_READ, &two_ranges, home()));
    assert!(refusal.word == words::ABOVE_SETTING && refusal.why.contains("google.sheets.ranges"), "{refusal:?}");
    done(vault.set(None, keys::DRIVE_PAGE_SIZE, SettingValue::Int(10)), &keys::DRIVE_PAGE_SIZE);
    let refusal = refused(vault.owner_answer(verbs::CALL_READ, &call("changes.list", json!({ "pageToken": "42", "pageSize": 100 })), home()));
    assert!(refusal.word == words::ABOVE_SETTING && refusal.why.contains("google.drive.page_size"), "{refusal:?}");
    assert!(service.seen().is_empty(), "nothing left the vault");
    // Within the keys the same tools go on.
    let reply: CallReply = vault.owner(verbs::CALL_READ, &range_read(), home());
    assert!(!reply.is_error);
    assert_eq!(service.seen().len(), 1);
}

/// The class of a batch, fail closed, through the Gate: `plan` reads every request of the batch and answers the
/// strictest class it holds; a call under a lighter verb than that class is refused before anything is sent, and
/// the refusal names the right verb and the request that made it so. A request kind the pack does not know is
/// destructive. A batch that only writes is a send (a Google file may be shared): it is refused under the plain
/// write verb too. The class read by the core itself from the body is its need G27.
#[test]
fn a_batch_under_a_lighter_verb_than_its_class_is_refused_before_anything_is_sent_and_says_which_request() {
    let service = google::start();
    let mut vault = vault_reaching(&service);
    let deletes = writes()[1].clone();
    for lighter in [ToolClass::Read, ToolClass::Write, ToolClass::Send] {
        let refusal = refused(vault.owner_answer(verbs::PLAN_UNDER, &under(lighter, deletes.clone()), home()));
        assert_eq!(refusal.word.as_str(), "tools.wrong_class", "{lighter:?}: {refusal:?}");
        assert!(refusal.why.contains("tools.call.destructive") && refusal.why.contains("request 0"), "{}", refusal.why);
    }
    let unknown = call("documents.batchUpdate", json!({ "documentId": "made-up-doc-0001", "requests": [{ "insertText": { "text": "a" } }, { "aKindNobodyKnows": {} }] }));
    let refusal = refused(vault.owner_answer(verbs::PLAN_UNDER, &under(ToolClass::Send, unknown.clone()), home()));
    assert!(refusal.word.as_str() == "tools.wrong_class" && refusal.why.contains("tools.call.destructive"), "a kind the pack does not know is destructive: {refusal:?}");
    let planned: ModulePlanned = vault.owner(verbs::PLAN_UNDER, &under(ToolClass::Destructive, unknown), home());
    let preview: Value = serde_json::from_str(&planned.preview.expect("a preview")).expect("JSON");
    assert_eq!(preview["destructive_because"][0]["request"], 1, "the preview names the request of the batch that made it so");
    // A batch that only writes: a send, under the send verb alone.
    for other in [ToolClass::Read, ToolClass::Write, ToolClass::Destructive] {
        let refusal = refused(vault.owner_answer(verbs::PLAN_UNDER, &under(other, one_cell()), home()));
        assert!(refusal.word.as_str() == "tools.wrong_class" && refusal.why.contains("tools.call.send"), "{other:?}: {refusal:?}");
    }
    let planned: ModulePlanned = vault.owner(verbs::PLAN_UNDER, &under(ToolClass::Send, one_cell()), home());
    assert_eq!(planned.class, Some(ToolClass::Send));
    assert!(service.seen().is_empty(), "nothing left the vault");
}

/// Sentence 3 of the gate, the pack's side: the batch's class and its preview, through the port. That the call then
/// asks is the offerer's verb (`tools.call.destructive` for this batch, `tools.call.send` for one cell), which this
/// stand-in judges and does not send.
#[test]
fn a_batch_that_deletes_a_sheet_is_destructive_with_a_preview_that_names_the_sheet_and_one_cell_is_not() {
    let service = google::start();
    let mut vault = vault_reaching(&service);
    let described: ModuleDescribed = vault.owner(verbs::DESCRIBE, &ModuleDescribe { pinned_revision: None }, home());
    let tool = described.tools.iter().find(|tool| tool.name == "spreadsheets.batchUpdate").expect("the tool is listed");
    assert_eq!((tool.class, tool.sends_outward), (ToolClass::Destructive, Some(true)), "listed at the strictest class a batch can hold, and as a send");
    let deletes: ModulePlanned = vault.owner(verbs::PLAN_UNDER, &under(ToolClass::Destructive, writes()[1].clone()), home());
    assert_eq!((deletes.class, deletes.class_set_by), (Some(ToolClass::Destructive), Some(0)), "the plan answers the class this batch holds");
    let preview: Value = serde_json::from_str(&deletes.preview.expect("a preview")).expect("JSON");
    assert_eq!(preview["class"], "destructive");
    assert_eq!(preview["destructive_because"][0]["kind"], "deleteSheet");
    assert!(preview["destructive_because"][0]["as_written"].as_str().is_some_and(|written| written.contains("\"sheetId\":7001")), "the preview names the sheet: {preview}");
    // The clear form of `updateCells` is destructive: refused under the send verb, its preview naming the range.
    let refusal = refused(vault.owner_answer(verbs::PLAN_UNDER, &under(ToolClass::Send, clears_a_sheet()), home()));
    assert!(refusal.word.as_str() == "tools.wrong_class" && refusal.why.contains("tools.call.destructive") && refusal.why.contains("request 0"), "{refusal:?}");
    let clears: ModulePlanned = vault.owner(verbs::PLAN_UNDER, &under(ToolClass::Destructive, clears_a_sheet()), home());
    let preview: Value = serde_json::from_str(&clears.preview.expect("a preview")).expect("JSON");
    assert!(preview["destructive_because"][0]["as_written"].as_str().is_some_and(|written| written.contains("\"range\":{\"sheetId\":0}")), "the preview names the range: {preview}");
    let writes_a_cell: ModulePlanned = vault.owner(verbs::PLAN_UNDER, &under(ToolClass::Send, one_cell()), home());
    assert_eq!(writes_a_cell.class, Some(ToolClass::Send), "the same tool, and this batch is no destructive one");
    let preview: Value = serde_json::from_str(&writes_a_cell.preview.expect("a preview")).expect("JSON");
    assert_eq!((preview["class"].as_str(), preview.get("destructive_because")), (Some("send"), None), "a batch that writes one cell is not destructive");
    assert!(service.seen().is_empty(), "a plan sends nothing");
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

/// The wall: an entry of the module is reached through the port alone. A person who calls it by hand is refused,
/// the Owner too.
#[test]
fn nobody_calls_an_entry_of_the_module_by_hand() {
    let service = google::start();
    let mut vault = vault_reaching(&service);
    let bea = vault.let_in("Bea", Some(home()));
    let plan = ModulePlan { tool: "values.batchGet".into(), arguments: range_read().arguments, repeat_safe_key: Id::of(TEST, &[b"a made-up act"]) };
    let by_owner = refused(vault.owner_answer(entries::PLAN, &plan, home()));
    let by_member = refused(vault.call_as(&bea.key, entries::PLAN, &plan, home()));
    let described = refused(vault.owner_answer(entries::DESCRIBE, &ModuleDescribe { pinned_revision: None }, home()));
    assert_eq!((by_owner.word.as_str(), by_member.word.as_str(), described.word.as_str()), ("gate.no_such_verb", "gate.no_such_verb", "gate.no_such_verb"), "an entry is one only the core calls: {by_owner:?} {by_member:?}");
    assert!(service.seen().is_empty());
}

/// What every pack owes, the second reader: a member calls a tool where the member's role reaches; in another
/// place, and with no Grant at all, the call is refused and nothing leaves.
#[test]
fn a_member_calls_a_tool_where_their_role_reaches_and_nowhere_else() {
    let service = google::start();
    let mut vault = vault_reaching(&service);
    let bea = vault.let_in("Bea", Some(home()));
    let cy = vault.let_in("Cy", None);
    let reply: CallReply = vault.done_by(Some(bea.key), verbs::CALL_READ, &range_read(), home());
    assert!(!reply.is_error);
    assert_eq!(service.seen().len(), 1);
    let elsewhere = refused(vault.call_as(&bea.key, verbs::CALL_READ, &range_read(), elsewhere()));
    let no_grant = refused(vault.call_as(&cy.key, verbs::CALL_READ, &range_read(), home()));
    assert_eq!((elsewhere.word.as_str(), no_grant.word.as_str()), ("grant.missing_power", "grant.missing_power"), "{elsewhere:?} {no_grant:?}");
    assert_eq!(service.seen().len(), 1, "a refused call sent nothing");
}

/// What every pack owes: installed and used with no step by hand; closed, reopened and ticked with the same
/// result; and nothing to erase, because the pack keeps no row: no stored row is of a kind or a table of this
/// pack, and none holds a cell a read answered.
#[test]
fn after_a_close_and_a_reopen_a_tool_answers_the_same_and_the_vault_holds_no_row_of_this_pack() {
    let service = google::start();
    let mut vault = vault_reaching(&service);
    let first: CallReply = vault.owner(verbs::CALL_READ, &range_read(), home());
    assert!(first.content.contains(CELL), "the cell is in the answer of the call");
    vault.reopen();
    vault.ticks(2);
    let second: CallReply = vault.owner(verbs::CALL_READ, &range_read(), home());
    assert_eq!(first, second);
    assert_eq!(service.seen().len(), 2, "a read's answer is not kept: the second call asked again");
    let stored = vault.stored_rows();
    assert!(!stored.is_empty());
    assert!(stored.iter().all(|(key, row)| !key.table.as_str().starts_with("google.") && !row.kind.as_str().starts_with("google.")), "no row of a kind or a table of this pack");
    assert!(vault.tables_holding(CELL.as_bytes()).is_empty(), "no stored row holds the cell: {:?}", vault.tables_holding(CELL.as_bytes()));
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

/// The declaration is one the core installs: it validates as the core's own check reads it.
#[test]
fn the_declaration_validates_as_the_core_reads_it() {
    core_pack::validate::validate(&declaration()).expect("the declaration validates");
}
