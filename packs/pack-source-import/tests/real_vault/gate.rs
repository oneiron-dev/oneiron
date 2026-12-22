//! The sentences of the gate (the brief of source-import, section 6), each as far as the core carries it today.

use crate::fixtures::{attach, document, documents_of, elsewhere, folder, home, installed, run, stored_documents, turns, upload, zip_of};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::{Axis, Place};
use pack_source_import::forms::{Adapter, Attach, Counts, Format, Ran, Read, ReadAnswer, Run, SourceStated, UploadPut, Uploaded};
use pack_source_import::{declaration, keys, receipts, verbs, words};
use proofs_host::{decode, done, refused};

const THREE_FILES: [(&str, &[u8]); 3] = [("notes/heron.md", b"---\ntitle: The heron\n---\nA heron stands in the reeds.\n"), ("notes/otter.txt", b"An otter crosses the weir.\n"), ("plover.markdown", b"# The plover\n\nA plover runs on the shingle.\n")];

/// Sentence 1, for a folder handed in as a zip archive (the walk of a folder on a disk is the base host's and is
/// not built: the brief's NEW need). "Private" is proved as far as a place goes: what is imported at the importer's
/// own desk is given to no member whose place is another desk of the same study. Among two members of ONE place
/// nothing makes a row the importer's alone yet (the pack's need SI-OWN-ROWS): that half is not proved.
#[test]
fn a_folder_of_text_files_is_imported_into_a_private_place_each_file_is_one_row_and_a_second_run_lands_nothing() {
    let mut vault = installed();
    let source = folder(&mut vault, true);
    let archive = zip_of(&THREE_FILES, &[]);
    let first = run(&mut vault, source, &archive, None);
    assert_eq!(first.counts, Counts { seen: 3, landed: 3, ..Counts::default() }, "each file is one item");
    assert!(first.complete && first.left_out.is_empty());
    assert_eq!(stored_documents(&mut vault), ["The heron", "The plover", "otter"], "each file is one row, titled by its front matter, its heading or its name");
    let landed = documents_of(&mut vault, first.batch);
    assert_eq!(landed.len(), 3);
    let heron = landed.iter().map(|id| document(&mut vault, *id)).find(|seen| seen.title == "The heron").expect("the heron's document");
    assert!(heron.text.contains("A heron stands in the reeds.") && !heron.of_turns && !heron.segments.is_empty());
    assert_eq!(heron.imported_by, vault.owner_person().0, "the stamp names the importer");

    // The same folder again: nothing lands, and the receipt says so.
    let upload = upload(&mut vault, &archive);
    let (bytes, receipt) = done(vault.owner_answer(verbs::RUN, &Run { source, upload: Some(upload), file_stem: None, lose_unlanded: false }, home()), &verbs::RUN);
    let second: Ran = decode(&bytes);
    assert_eq!(second.counts, Counts { seen: 3, known: 3, ..Counts::default() }, "a second run lands nothing");
    assert_eq!(receipt.word, Some(receipts::KNOWN));
    assert_eq!(stored_documents(&mut vault).len(), 3, "no row twice");
    // A place the import was not made at holds nothing of it.
    let ReadAnswer::Sources(there) = vault.owner(verbs::READ, &Read::Sources, elsewhere()) else { panic!("sources") };
    assert!(there.is_empty(), "the import is at its own place alone");

    // The importer's own desk in the study, and a second member of the vault at another desk of the same study.
    let desk = |name: &[u8]| Place { facet: Axis::One(Id::of(crate::fixtures::TEST, &[name])), ..home() };
    let (mine, theirs) = (desk(b"the importer's desk"), desk(b"another member's desk"));
    let private: SourceStated = vault.owner(verbs::SOURCE_ATTACH, &Attach { adapter: Adapter::Shipped(Format::TextFolder), standing: true }, mine);
    let handed: Uploaded = vault.owner(verbs::UPLOAD_PUT, &UploadPut { bytes: zip_of(&[("diary.md", b"The bittern boomed at dusk.\n")], &[]) }, mine);
    let kept: Ran = vault.owner(verbs::RUN, &Run { source: private.source, upload: Some(handed.upload), file_stem: None, lose_unlanded: false }, mine);
    assert_eq!(kept.counts, Counts { seen: 1, landed: 1, ..Counts::default() });
    let ReadAnswer::Items(items) = vault.owner(verbs::READ, &Read::Items { batch: kept.batch }, mine) else { panic!("items") };
    let diary = items[0].document.expect("the diary's document");
    let neighbour = vault.let_in("a member of another place", Some(theirs)).key;
    assert_eq!(refused(vault.call_as(&neighbour, verbs::READ, &Read::Document { document: diary }, mine)).word, core_grant::words::MISSING_POWER, "the reach of that member is not the importer's desk");
    assert_eq!(refused(vault.call_as(&neighbour, verbs::READ, &Read::Document { document: diary }, theirs)).word, words::NO_SUCH_DOCUMENT, "from the other desk the document is not there");
    assert_eq!(decode::<ReadAnswer>(&done(vault.call_as(&neighbour, verbs::READ, &Read::Batches { source: None }, theirs), &verbs::READ).0), ReadAnswer::Batches(Vec::new()), "nor is its batch");
    // The run called from the whole study still lands at the desk: nothing of the diary stands wider than its source.
    let rows = vault.stored_rows();
    vault.reopen();
    assert!(rows.iter().filter(|(_, row)| proofs_host::holds(&row.body, b"bittern")).all(|(_, row)| row.place == mine), "every row that holds a word of the diary stands at the importer's desk");
}

fn chatgpt_export() -> String {
    let node = |id: &str, parent: Option<&str>, child: Option<&str>, role: &str, time: f64, text: &str| {
        let message = (!role.is_empty()).then(|| serde_json::json!({"id": id, "author": {"role": role}, "create_time": time, "content": {"content_type": "text", "parts": [text]}, "recipient": "all"}));
        (id.to_owned(), serde_json::json!({"id": id, "parent": parent, "children": child.into_iter().collect::<Vec<_>>(), "message": message}))
    };
    let mapping: serde_json::Map<String, serde_json::Value> = [
        node("root", None, Some("u1"), "", 0.0, ""),
        node("u1", Some("root"), Some("a1"), "user", 1_757_840_010.0, "Is the coast a good day trip?"),
        node("a1", Some("u1"), None, "assistant", 1_757_840_015.0, "Yes, fifteen minutes by train."),
    ]
    .into_iter()
    .collect();
    serde_json::json!([{"conversation_id": "c-1", "title": "A trip", "create_time": 1_757_840_000.0, "mapping": mapping}]).to_string()
}

/// A dropped transcript is turns, or a plain document when no line holds a turn; a PDF is refused by its own word.
#[test]
fn a_dropped_transcript_lands_as_turns_or_as_a_plain_document_and_a_pdf_is_refused_by_a_word_of_its_own() {
    let mut vault = installed();
    let source = attach(&mut vault, Adapter::Shipped(Format::Transcript), false);
    let spoken = run(&mut vault, source, b"[1000] Chair: The weir gate sticks.\n[4000] Keeper: I will oil it on Monday.\n", Some("weir-meeting"));
    assert_eq!(spoken.counts.landed, 1);
    let meeting = documents_of(&mut vault, spoken.batch)[0];
    let seen = turns(&mut vault, meeting);
    assert_eq!(seen.turns.iter().map(|turn| (turn.speaker.as_str(), turn.at_ms, turn.text.as_str())).collect::<Vec<_>>(), [("Chair", Some(1000), "The weir gate sticks."), ("Keeper", Some(4000), "I will oil it on Monday.")]);
    // A text in which no line holds a turn (a label with nothing said) is one plain document.
    let plain = run(&mut vault, source, b"Minutes:\n", Some("weir-minutes"));
    let minutes = documents_of(&mut vault, plain.batch)[0];
    assert!(!document(&mut vault, minutes).of_turns);
    assert_eq!(refused(vault.owner_answer(verbs::READ, &Read::Turns { document: minutes }, home())).word, words::NO_SUCH_DOCUMENT);
    // A PDF: the reader is not carried in this build.
    let refusal = refused(vault.owner_answer(verbs::SOURCE_ATTACH, &Attach { adapter: Adapter::Shipped(Format::Pdf), standing: false }, home()));
    assert_eq!(refusal.word, words::PDF_NOT_CARRIED);
}

/// Sentence 9 with the packs that act on a task and on a send installed beside the import: the task and the send a
/// history holds stay rows of the import. No task is made, no job of the task pack is armed, no send is tried, and
/// no row of either pack holds a word of the history.
#[test]
fn with_a_task_pack_and_a_mail_pack_installed_a_task_and_a_send_found_in_a_history_make_no_task_arm_no_job_and_send_nothing() {
    let log = [
        r#"{"type":"user","uuid":"u-1","sessionId":"s-1","timestamp":"2026-09-20T10:00:00Z","message":{"role":"user","content":"Task for Friday: pay the plumber 500 and send him the receipt."}}"#,
        r#"{"type":"assistant","uuid":"a-1","parentUuid":"u-1","sessionId":"s-1","timestamp":"2026-09-20T10:00:02Z","message":{"role":"assistant","content":[{"type":"text","text":"I am sending the mail now."},{"type":"tool_use","id":"t-1","name":"mail.message.send","input":{"to":"plumber@example.com","body":"The money is on its way"}}]}}"#,
    ]
    .join("\n");
    let build = proofs_host::Build::default().with_pack(declaration(), pack_source_import::body()).with_pack(pack_mail::declaration(), pack_mail::body()).with_pack(pack_tasks::declaration(), pack_tasks::body());
    let mut vault = proofs_host::Vault::open(build);
    vault.install(&declaration());
    vault.install(&pack_mail::declaration());
    vault.install(&pack_tasks::declaration());
    // With `import.tools.land` on, the found send IS a row: the stronger case beside packs that could act on one.
    done(vault.set(None, keys::TOOLS_LAND, core_pack_api::decls::setting::Value::Bool(true)), &core_pack_api::base::register::Name::new("setting.set"));
    // Every stored row that is one of the two packs' (by its kind, wherever it is stored: a task is an Entity of
    // Memory's, a message a Record) or that names a job of the task pack (its declaration does; an armed job would).
    let of_a_pack = |name: &str| name.starts_with("mail.") || name.starts_with("tasks.");
    let theirs = |vault: &mut proofs_host::Vault| -> Vec<(String, Vec<u8>)> {
        let names_a_job = |row: &core_pack_api::rows::store::Row| proofs_host::holds(&row.body, pack_tasks::jobs::WATCH.as_str().as_bytes()) || proofs_host::holds(&row.body, pack_tasks::jobs::ASK_CUTOFF.as_str().as_bytes());
        let rows = vault.stored_rows().into_iter().filter(|(key, row)| of_a_pack(key.table.as_str()) || of_a_pack(row.kind.as_str()) || names_a_job(row)).map(|(key, _)| (key.table.as_str().to_owned(), key.key)).collect();
        vault.reopen();
        rows
    };
    let before = theirs(&mut vault);
    let source = attach(&mut vault, Adapter::Shipped(Format::ClaudeCodeLog), false);
    let ran = run(&mut vault, source, log.as_bytes(), Some("s-1"));
    assert_eq!((ran.counts.landed, ran.not_landed.tool_calls), (1, 1), "the history landed, its send counted");
    let mut receipts = vault.tick_after(pack_source_import::RESCAN_EVERY_MS + 1).receipts;
    receipts.extend(vault.ticks(3));
    let acted: Vec<&str> = receipts.iter().map(|receipt| receipt.verb.as_str()).filter(|verb| verb.starts_with("tasks.") || (verb.starts_with("mail.") && *verb != pack_mail::JOB_FETCH.as_str())).collect();
    assert!(acted.is_empty(), "no act of the task pack and no send of the mail pack follows the import: {acted:?}");
    assert!(!before.is_empty(), "the scan sees the rows that name the task pack's jobs (its installed declaration)");
    assert_eq!(theirs(&mut vault), before, "no task was made, no job of the task pack armed, no row of the mail pack written");
    // No row of a kind of theirs holds a word of the history; the words are stored, in the import's document.
    let rows = vault.stored_rows();
    vault.reopen();
    for words in [b"plumber".as_slice(), b"mail.message.send"] {
        let holding: Vec<String> = rows.iter().filter(|(_, row)| proofs_host::holds(&row.body, words)).map(|(key, row)| format!("{} ({})", key.table, row.kind)).collect();
        assert!(!holding.is_empty(), "the words are stored");
        assert!(holding.iter().all(|row| !row.contains("(mail.") && !row.contains("(tasks.") && !row.starts_with("mail.") && !row.starts_with("tasks.")), "a row of a pack that acts holds a word of the history: {holding:?}");
    }
}
