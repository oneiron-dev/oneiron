//! A file handed in: what a run takes and what it keeps, what a discard destroys, and that no other machine gives
//! it back after an erase of what it became.

use crate::fixtures::{attach, documents_of, folder, home, installed, run, upload, zip_of};
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::setting::Loss;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::store::RowKey;
use core_pack_api::{Access, Undo};
use pack_source_import::forms::{Adapter, ArchiveChecked, Counts, Format, LeftOutWhy, Ran, Run, UploadNamed};
use pack_source_import::{PACK, declaration, kinds, verbs, words};
use proofs_host::{Vault, decode, done, refused};

fn uploads(vault: &mut Vault) -> usize {
    let count = vault.stored_rows().into_iter().filter(|(_, row)| row.kind == kinds::UPLOAD).count();
    vault.reopen();
    count
}

fn bytes_holding(vault: &mut Vault, value: &[u8]) -> Vec<String> {
    let found = vault.large_bytes_holding(value);
    vault.reopen();
    found
}

/// Nothing is lost unseen: a run takes the file handed in only when everything in it landed. When an entry was
/// left out the file, the last copy of those bytes, is kept, and the run says so. The discard is the verb that
/// destroys it, and its declaration says what it destroys.
#[test]
fn a_run_takes_the_file_handed_in_only_when_everything_in_it_landed_and_a_discard_declares_the_bytes_it_destroys() {
    let mut vault = installed();
    let source = folder(&mut vault, false);
    let mixed = zip_of(&[("heron.md", b"A heron stands in the reeds.\n"), ("otter-weir.txt", &[0xff, 0xfe, 0x00, 0xc3])], &[]);
    let handed = upload(&mut vault, &mixed);
    let ran: Ran = vault.owner(verbs::RUN, &Run { source, upload: Some(handed), file_stem: None, lose_unlanded: false }, home());
    assert_eq!(ran.counts, Counts { seen: 2, landed: 1, left_out: 1, ..Counts::default() });
    assert!(ran.upload_kept, "the run says that the file handed in is kept");
    assert_eq!((ran.upload_erased_with, ran.upload_lost), (0, false), "a folder is cut by entry: what is kept is written from no document");
    assert!(!bytes_holding(&mut vault, b"otter-weir.txt").is_empty(), "the bytes that were left out are still stored");
    assert_eq!(decode::<ArchiveChecked>(&done(vault.owner_answer(verbs::ARCHIVE_CHECK, &UploadNamed { upload: handed }, home()), &verbs::ARCHIVE_CHECK).0).entries, 1, "and the upload is still there to be read, with the left-out entry alone");

    // The discard: a delete of items with no way back, which destroys data that has no copy.
    let d = declaration();
    let discard = d.verbs.iter().find(|verb| verb.name == verbs::UPLOAD_DISCARD).expect("the discard");
    assert_eq!(discard.losses, [Loss::DataWithNoCopy]);
    assert_eq!(discard.access, Access::Write { class: classes::DELETE_ITEMS, undo: Undo::OneWay });
    let answer = vault.owner_answer(verbs::UPLOAD_DISCARD, &UploadNamed { upload: handed }, home());
    vault.done_or_confirmed(answer, &verbs::UPLOAD_DISCARD);
    assert!(bytes_holding(&mut vault, b"otter-weir.txt").is_empty(), "a discarded upload leaves no byte");
    assert_eq!(refused(vault.owner_answer(verbs::ARCHIVE_CHECK, &UploadNamed { upload: handed }, home())).word, words::NO_SUCH_UPLOAD);

    // Everything landed: the run takes the upload, whose bytes stay as the originals of the documents alone.
    let whole = upload(&mut vault, &zip_of(&[("plover.md", b"A plover runs on the shingle.\n")], &[]));
    let ran: Ran = vault.owner(verbs::RUN, &Run { source, upload: Some(whole), file_stem: None, lose_unlanded: false }, home());
    assert_eq!(ran.counts, Counts { seen: 1, landed: 1, ..Counts::default() });
    assert!(!ran.upload_kept);
    assert_eq!(uploads(&mut vault), 0, "no upload is left");
}

/// A file handed in stays on the machine it was handed to: a run's taking of it and a discard need not be carried,
/// and after an erase of the document it became no machine holds a byte of it or gives it back.
#[test]
fn a_file_handed_in_stays_on_the_machine_it_was_handed_to_and_after_an_erase_of_the_document_it_became_no_machine_gives_it_back() {
    let ledger_file: [(&str, &[u8]); 1] = [("ledgers/curlew.md", b"---\ntitle: Godwit ledger\n---\nThe sandpiper count was forty.\n")];
    let mut vault = installed();
    let source = folder(&mut vault, false);
    let handed = upload(&mut vault, &zip_of(&ledger_file, &[]));
    let mut second = vault.pair_a_second_machine();
    vault.give_a_full_copy(&mut second);
    second.reopen();
    assert_eq!(uploads(&mut second), 0, "the second machine is handed no upload");
    assert!(bytes_holding(&mut second, b"sandpiper").is_empty(), "and no byte of the file");

    let ran: Ran = vault.owner(verbs::RUN, &Run { source, upload: Some(handed), file_stem: None, lose_unlanded: false }, home());
    let ledger = documents_of(&mut vault, ran.batch)[0];
    vault.exchange_with(&mut second);
    assert!(!bytes_holding(&mut second, b"sandpiper").is_empty(), "the landed document travels, with its original");
    vault.erase(&RowKey::by_id(TABLE_ENTITY, ledger), home());
    for _ in 0..2 {
        vault.exchange_after_an_erase_with(&mut second);
        second.ticks(2);
        vault.ticks(2);
    }
    for (machine, name) in [(&mut vault, "first"), (&mut second, "second")] {
        let rows = machine.tables_holding(b"sandpiper");
        machine.reopen();
        assert!(rows.is_empty(), "rows of the {name} machine that hold a word of the erased document: {rows:?}");
        assert!(bytes_holding(machine, b"sandpiper").is_empty(), "the {name} machine holds no byte of it");
        assert_eq!(uploads(machine), 0, "and no upload stands on the {name} machine");
    }
}

fn switch(vault: &mut Vault, verb: core_pack_api::base::register::Name) {
    done(vault.owner_answer(verb.clone(), &PACK, core_vault::log::log_place()), &verb);
}

fn nothing_holds(vault: &mut Vault, words: &[&[u8]]) {
    for value in words {
        let rows = vault.tables_holding(value);
        vault.reopen();
        assert!(rows.is_empty(), "rows that still hold {:?}: {rows:?}", String::from_utf8_lossy(value));
        let bytes = bytes_holding(vault, value);
        assert!(bytes.is_empty(), "large bytes that still hold {:?}: {bytes:?}", String::from_utf8_lossy(value));
    }
}

/// Way (1), for a format whose entries stand apart (a folder's zip): a run that keeps the file REPLACES it with an
/// archive of the left-out entries alone, so the bytes of what landed are not kept a second time. With the body
/// switched off, the erase of a landed document reaches none of it: the left-out entry's bytes are still there and
/// no word of the erased document is in the kept file. The same file handed in again is cut the same way: the
/// erased item does not land again and is not kept.
#[test]
fn a_kept_folder_holds_its_left_out_entries_alone_and_an_erase_of_a_landed_document_with_the_body_switched_off_leaves_every_byte_of_them() {
    let mut vault = installed();
    let source = folder(&mut vault, false);
    let left_out: &[u8] = b"\xff\xfe kittiwake tally \xc3";
    let mixed = zip_of(&[("heron.md", b"A heron stands in the reeds.\n"), ("plover.md", b"A plover runs on the shingle.\n"), ("otter-weir.txt", left_out)], &[]);
    let handed = upload(&mut vault, &mixed);
    let ran: Ran = vault.owner(verbs::RUN, &Run { source, upload: Some(handed), file_stem: None, lose_unlanded: false }, home());
    assert_eq!(ran.counts, Counts { seen: 3, landed: 2, left_out: 1, ..Counts::default() });
    assert_eq!((ran.upload_kept, ran.upload_erased_with, ran.upload_lost), (true, 0, false), "the file is kept, written from no document");
    let landed_entries = [bytes_holding(&mut vault, b"heron.md"), bytes_holding(&mut vault, b"plover.md")];
    assert!(landed_entries.iter().all(Vec::is_empty), "no landed entry is kept a second time: {landed_entries:?}");
    let heron = documents_of(&mut vault, ran.batch).into_iter().find(|document| crate::fixtures::document(&mut vault, *document).text.contains("heron")).expect("the heron");

    switch(&mut vault, core_pack::verbs::SWITCH_OFF);
    vault.erase(&RowKey::by_id(TABLE_ENTITY, heron), home());
    nothing_holds(&mut vault, &[b"reeds", b"heron.md"]);
    assert!(!bytes_holding(&mut vault, b"kittiwake tally").is_empty(), "the left-out entry's bytes are still there");
    assert_eq!(uploads(&mut vault), 1, "the kept file stands");

    switch(&mut vault, core_pack::verbs::SWITCH_ON);
    let again = upload(&mut vault, &mixed);
    let after: Ran = vault.owner(verbs::RUN, &Run { source, upload: Some(again), file_stem: None, lose_unlanded: false }, home());
    assert_eq!(after.counts, Counts { seen: 3, known: 2, left_out: 1, ..Counts::default() }, "the erased item does not land again");
    assert_eq!((after.upload_kept, after.upload_erased_with, after.upload_lost), (true, 0, false), "the file is cut again, with nothing lost");
    nothing_holds(&mut vault, &[b"reeds", b"heron.md"]);
}

/// The erase of a source takes what it brought. With the body switched off, the erase of a folder source takes
/// the document it landed (with its landed hash), its item rows and the file a run kept (the left-out entry): no
/// row and no large bytes hold a word of any of them. A document is written from its source's row.
#[test]
fn an_erase_of_a_source_with_the_body_switched_off_takes_every_document_item_and_kept_file_it_brought() {
    let mut vault = installed();
    let source = folder(&mut vault, false);
    let mixed = zip_of(&[("heron.md", b"A heron stands in the reeds.\n"), ("otter-weir.txt", b"\xff\xfe kittiwake tally \xc3")], &[]);
    let handed = upload(&mut vault, &mixed);
    let ran: Ran = vault.owner(verbs::RUN, &Run { source, upload: Some(handed), file_stem: None, lose_unlanded: false }, home());
    assert_eq!((ran.counts.landed, ran.counts.left_out, ran.upload_kept), (1, 1, true));

    switch(&mut vault, core_pack::verbs::SWITCH_OFF);
    vault.erase(&RowKey::by_id(kinds::SOURCE, source), home());
    nothing_holds(&mut vault, &[b"reeds", b"heron.md", b"kittiwake tally"]);
    let brought = [kinds::DOCUMENT, kinds::LANDED, kinds::ITEM, kinds::UPLOAD];
    let left: Vec<_> = vault.stored_rows().into_iter().filter(|(_, row)| brought.contains(&row.kind)).map(|(_, row)| row.kind).collect();
    vault.reopen();
    assert!(left.is_empty(), "rows the source brought outlive its erase: {left:?}");
}

/// A Slack export kept by a run: its conversations name their readers, so in this build each is left out
/// `ReadersNotKept` (no door keeps a source's readers yet: G120) and the kept file is written from no document. The
/// cut by entry gives no landed item, so every entry stays whole; with the body switched off, the erase of a
/// document landed at the same place reaches none of the direct message's bytes. (The order's door, a landed
/// channel whose erase leaves the direct message, needs that channel to land: it waits on G120, and the cut it
/// needs is proved on the adapters' values in `a_kept_slack_export_is_cut_to_the_entries_no_given_conversation_...`.)
#[test]
fn a_kept_slack_export_whose_conversations_name_their_readers_is_written_from_no_document_and_an_erase_at_its_place_leaves_every_byte_of_it() {
    let files: [(&str, &[u8]); 5] = [
        ("users.json", br#"[{"id": "U0", "team_id": "T1", "name": "warden", "profile": {"display_name": "warden"}}, {"id": "U1", "team_id": "T1", "name": "ringer", "profile": {"display_name": "ringer"}}]"#),
        ("channels.json", br#"[{"id": "C1", "name": "general", "members": ["U0", "U1"]}]"#),
        ("dms.json", br#"[{"id": "D1", "members": ["U0", "U1"]}]"#),
        ("general/2026-11-01.json", br#"[{"type": "message", "user": "U0", "text": "eleven grey herons on the weir", "ts": "1761955300.000100"}]"#),
        ("D1/2026-11-01.json", br#"[{"type": "message", "user": "U1", "text": "the kittiwake tally stays between us", "ts": "1761955400.000200"}]"#),
    ];
    let mut vault = installed();
    let source = attach(&mut vault, Adapter::Shipped(Format::SlackExport), false);
    let ran = run(&mut vault, source, &zip_of(&files, &[]), Some("Example"));
    assert_eq!((ran.counts.landed, ran.counts.left_out), (0, 2), "no conversation lands: {:?}", ran.left_out);
    assert!(ran.left_out.iter().all(|left| left.why == LeftOutWhy::ReadersNotKept), "each is left out for its readers");
    assert_eq!((ran.upload_kept, ran.upload_erased_with, ran.upload_lost), (true, 0, false), "the file is kept, written from no document");
    let notes = folder(&mut vault, false);
    let landed = run(&mut vault, notes, &zip_of(&[("heron.md", b"A heron stands in the reeds.\n")], &[]), None);
    let heron = documents_of(&mut vault, landed.batch)[0];
    switch(&mut vault, core_pack::verbs::SWITCH_OFF);
    vault.erase(&RowKey::by_id(TABLE_ENTITY, heron), home());
    nothing_holds(&mut vault, &[b"reeds"]);
    assert!(!bytes_holding(&mut vault, b"kittiwake tally").is_empty(), "the direct message's bytes are still there");
    assert_eq!(uploads(&mut vault), 1, "the kept export stands");
}

/// A run never deletes unseen the last copy of bytes it did not land. A history whose conversations all land still
/// has its tool call's arguments counted and not landed: the file handed in stays, written from the document, and
/// an erase of that document takes it. The run's declaration names the loss of the case where it takes such a file.
#[test]
fn a_history_whose_tool_calls_did_not_land_keeps_its_file_and_an_erase_of_its_document_takes_the_file_and_every_byte_of_it() {
    let log = [
        r#"{"type":"user","uuid":"u-1","sessionId":"s-1","timestamp":"2026-09-20T10:00:00Z","message":{"role":"user","content":"Task for Friday: pay the plumber 500 and send him the receipt."}}"#,
        r#"{"type":"assistant","uuid":"a-1","parentUuid":"u-1","sessionId":"s-1","timestamp":"2026-09-20T10:00:02Z","message":{"role":"assistant","content":[{"type":"text","text":"I am sending the mail now."},{"type":"tool_use","id":"t-1","name":"mail.message.send","input":{"to":"plumber@example.com","body":"The money is on its way"}}]}}"#,
    ]
    .join("\n");
    let mut vault = installed();
    let source = attach(&mut vault, Adapter::Shipped(Format::ClaudeCodeLog), false);
    let ran = run(&mut vault, source, log.as_bytes(), Some("s-1"));
    assert_eq!((ran.counts.landed, ran.counts.left_out, ran.not_landed.tool_calls), (1, 0, 1), "every conversation landed; the call's arguments did not");
    assert_eq!((ran.upload_kept, ran.upload_erased_with, ran.upload_lost), (true, 1, false), "the file, the last copy of those bytes, stays");
    assert!(!bytes_holding(&mut vault, b"The money is on its way").is_empty(), "the bytes that did not land are still stored");
    let d = declaration();
    assert_eq!(d.verbs.iter().find(|verb| verb.name == verbs::RUN).expect("the run").losses, [Loss::DataWithNoCopy], "the run declares the loss of the case where it takes a file with bytes it did not land");
    let thread = documents_of(&mut vault, ran.batch)[0];
    switch(&mut vault, core_pack::verbs::SWITCH_OFF);
    vault.erase(&RowKey::by_id(TABLE_ENTITY, thread), home());
    nothing_holds(&mut vault, &[b"plumber", b"The money is on its way", b"mail.message.send"]);
    assert_eq!(uploads(&mut vault), 0, "the kept file went with its document");

    // Way (2) keeps no file that holds an item erased here: unasked, the run is refused and writes nothing.
    switch(&mut vault, core_pack::verbs::SWITCH_ON);
    let again = upload(&mut vault, log.as_bytes());
    let named = |lose_unlanded| Run { source, upload: Some(again), file_stem: Some("s-1".to_owned()), lose_unlanded };
    assert_eq!(refused(vault.owner_answer(verbs::RUN, &named(false), home())).word, words::UPLOAD_CANNOT_BE_KEPT);
    assert_eq!(uploads(&mut vault), 1, "the refused run wrote nothing");
    let after: Ran = vault.owner(verbs::RUN, &named(true), home());
    assert_eq!((after.counts.known, after.upload_kept, after.upload_erased_with, after.upload_lost), (1, false, 0, true), "on the caller's word the file is taken, and the answer says the loss");
    nothing_holds(&mut vault, &[b"plumber", b"The money is on its way"]);
}

/// Way (2), for a format whose parts are woven together (a session log): a put again of a plain row replaces the
/// sources it had, so a kept file that a second source runs is written from the documents of BOTH runs, and the
/// erase of a document of the first run still takes the file.
#[test]
fn a_kept_log_run_by_a_second_source_is_still_taken_by_the_erase_of_a_document_of_its_first_run() {
    let log = [
        r#"{"type":"user","uuid":"u-1","sessionId":"s-1","timestamp":"2026-09-20T10:00:00Z","message":{"role":"user","content":"Count the herons on the weir."}}"#,
        r#"{"type":"assistant","uuid":"a-1","parentUuid":"u-1","sessionId":"s-1","timestamp":"2026-09-20T10:00:02Z","message":{"role":"assistant","content":[{"type":"text","text":"Counting now."},{"type":"tool_use","id":"t-1","name":"tally.add","input":{"note":"eleven grey herons"}}]}}"#,
    ]
    .join("\n");
    let mut vault = installed();
    let (first, second) = (attach(&mut vault, Adapter::Shipped(Format::ClaudeCodeLog), false), attach(&mut vault, Adapter::Shipped(Format::ClaudeCodeLog), false));
    let handed = upload(&mut vault, log.as_bytes());
    let named = |source| Run { source, upload: Some(handed), file_stem: Some("s-1".to_owned()), lose_unlanded: false };
    let ran: Ran = vault.owner(verbs::RUN, &named(first), home());
    assert_eq!((ran.counts.landed, ran.upload_kept, ran.upload_erased_with), (1, true, 1));
    let again: Ran = vault.owner(verbs::RUN, &named(second), home());
    assert_eq!((again.counts.landed, again.upload_kept, again.upload_erased_with), (1, true, 2), "the kept file is written from the documents of both runs");
    let of_the_first_run = documents_of(&mut vault, ran.batch)[0];
    switch(&mut vault, core_pack::verbs::SWITCH_OFF);
    vault.erase(&RowKey::by_id(TABLE_ENTITY, of_the_first_run), home());
    assert_eq!(uploads(&mut vault), 0, "the erase of the first run's document took the kept file");
    assert!(bytes_holding(&mut vault, b"eleven grey herons").is_empty(), "and its bytes");
}
