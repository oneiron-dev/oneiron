//! The sentences of the gate (the brief of source-import, section 6), each as far as the core carries it today.

use crate::fixtures::{attach, document, documents_of, elsewhere, folder, home, installed, read, run, stored_documents, turns, upload, zip_of};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::{Axis, Place};
use core_pack_api::rows::store::RowKey;
use pack_source_import::forms::{Adapter, ArchiveChecked, Attach, BatchNamed, BatchState, Counts, Format, ItemState, LeftOutWhy, Planned, Ran, Read, ReadAnswer, Run, SourceStated, Turn, Undone, UploadNamed, UploadPut, Uploaded};
use pack_source_import::{JOB_RESCAN, declaration, keys, kinds, receipts, verbs, words};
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

/// Sentence 2, for a rescan by a second archive of the same standing source.
#[test]
fn one_file_is_changed_one_removed_and_one_made_unreadable_the_rescan_leaves_one_new_version_one_retraction_and_the_unreadable_one_alone_and_after_a_close_a_reopen_and_a_tick_the_same_holds_and_nothing_landed_twice() {
    let mut vault = installed();
    let source = folder(&mut vault, true);
    let first = run(&mut vault, source, &zip_of(&THREE_FILES, &[]), None);
    assert_eq!(first.counts.landed, 3);
    let first_rows = documents_of(&mut vault, first.batch);
    let old_heron = first_rows.iter().copied().find(|id| document(&mut vault, *id).title == "The heron").expect("the first heron");
    let old_plover = first_rows.iter().copied().find(|id| document(&mut vault, *id).title == "The plover").expect("the first plover");
    // The heron is changed, the plover is gone, the otter is no longer text.
    let later = zip_of(&[("notes/heron.md", b"---\ntitle: The heron\n---\nThe heron has flown to the estuary.\n"), ("notes/otter.txt", &[0xff, 0xfe, 0x00, 0xc3])], &[]);
    let rescan = run(&mut vault, source, &later, None);
    assert_eq!(rescan.counts, Counts { seen: 2, superseded: 1, retracted: 1, left_out: 1, ..Counts::default() });
    assert_eq!(rescan.left_out.iter().map(|left| left.why).collect::<Vec<_>>(), [LeftOutWhy::Unreadable]);

    let check = |vault: &mut proofs_host::Vault| {
        let ReadAnswer::Items(items) = read(vault, Read::Items { batch: rescan.batch }) else { panic!("items") };
        let mut states: Vec<ItemState> = items.iter().map(|item| item.state).collect();
        states.sort_by_key(|state| *state == ItemState::Retracted);
        assert_eq!(states, [ItemState::Landed, ItemState::Retracted], "one new version and one retraction are the rescan's");
        let new = items.iter().find(|item| item.state == ItemState::Landed).and_then(|item| item.document).expect("the new version");
        assert!(document(vault, new).text.contains("flown to the estuary"));
        // The version it superseded is archived: a read is given the new one alone.
        assert_eq!(refused(vault.owner_answer(verbs::READ, &Read::Document { document: old_heron }, home())).word, words::NO_SUCH_DOCUMENT);
        // The unreadable one is left alone: its first words still stand, as the first batch's item.
        let otter = documents_of(vault, first.batch);
        assert_eq!(otter.len(), 1, "of the first batch's items one still names a row the reader is given: {otter:?}");
        assert!(document(vault, otter[0]).text.contains("An otter crosses the weir."));
        // The removed file's document is archived in the store, not only said so by its item: a read is refused
        // it, its archive mark stands, and the row itself is still stored (a retraction erases nothing).
        assert_eq!(refused(vault.owner_answer(verbs::READ, &Read::Document { document: old_plover }, home())).word, words::NO_SUCH_DOCUMENT);
        let (rows, id) = (vault.stored_rows(), old_plover.to_stored());
        vault.reopen();
        assert!(rows.iter().any(|(key, row)| row.kind == core_pack_api::rows::memory::KIND_ARCHIVE_MARK && (proofs_host::holds(&key.key, &id) || proofs_host::holds(&row.body, &id))), "the plover's archive mark is stored");
        assert!(rows.iter().any(|(key, row)| row.kind == kinds::DOCUMENT && key.key == id), "and so is the plover's own row");
        // Every version is a row: the old heron and the plover are archived, not erased, and nothing is twice.
        assert_eq!(stored_documents(vault), ["The heron", "The heron", "The plover", "otter"]);
    };
    check(&mut vault);
    vault.close();
    vault.reopen();
    assert!(vault.ticks(3).iter().all(|receipt| !receipt.verb.as_str().starts_with("import.")), "no act of the pack fires by itself");
    check(&mut vault);
    // The same rescan again lands nothing.
    let again = run(&mut vault, source, &later, None);
    assert_eq!(again.counts, Counts { seen: 2, known: 1, left_out: 1, ..Counts::default() });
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

/// Sentence 3, into the pack's own document (`talk` has no names yet: the turns are not rows of `talk`).
#[test]
fn a_history_with_two_speakers_and_old_dates_lands_as_a_document_whose_turns_carry_the_stated_speaker_and_time_while_the_stamp_names_the_importer() {
    let mut vault = installed();
    let source = attach(&mut vault, Adapter::Shipped(Format::ChatgptExport), false);
    let handed = upload(&mut vault, chatgpt_export().as_bytes());
    let (bytes, receipt) = done(vault.owner_answer(verbs::RUN, &Run { source, upload: Some(handed), file_stem: None, lose_unlanded: false }, home()), &verbs::RUN);
    let ran: Ran = decode(&bytes);
    assert_eq!(ran.counts, Counts { seen: 1, landed: 1, ..Counts::default() });
    let thread = documents_of(&mut vault, ran.batch)[0];
    let seen = turns(&mut vault, thread);
    let said: Vec<(&str, Option<i64>, &str)> = seen.turns.iter().map(|turn: &Turn| (turn.speaker.as_str(), turn.at_ms, turn.text.as_str())).collect();
    assert_eq!(
        said,
        [("user", Some(1_757_840_010_000), "Is the coast a good day trip?"), ("assistant", Some(1_757_840_015_000), "Yes, fifteen minutes by train.")],
        "each turn carries the speaker and the time the source stated"
    );
    // The stamp is the import's: the importer, at the moment of the run on the vault's own clock (which this
    // test's machine starts near zero), not a time the source stated.
    assert_eq!(seen.imported_by, vault.owner_person().0);
    assert_eq!(seen.imported_at, receipt.at, "the stamp's moment is the moment of the run's own receipt, not a time the source stated");
    let whole = document(&mut vault, thread);
    assert!(whole.of_turns && whole.title == "A trip" && whole.text.contains("assistant [1757840015000]: Yes, fifteen minutes by train."));
    // The same export again lands nothing.
    assert_eq!(run(&mut vault, source, chatgpt_export().as_bytes(), None).counts.known, 1);
}

/// A dry run says what would land and writes nothing (the old plan of an import).
#[test]
fn a_dry_run_says_what_a_run_would_land_supersede_and_retract_and_writes_nothing() {
    let mut vault = installed();
    let source = folder(&mut vault, true);
    let handed = upload(&mut vault, &zip_of(&THREE_FILES, &[]));
    let asked = Run { source, upload: Some(handed), file_stem: None, lose_unlanded: false };
    let planned: Planned = vault.owner(verbs::PLAN, &asked, home());
    assert_eq!(planned.counts, Counts { seen: 3, landed: 3, ..Counts::default() });
    assert!(stored_documents(&mut vault).is_empty(), "a dry run writes nothing");
    // The run of the same upload does what the plan said; the upload was still there for it.
    let ran: Ran = vault.owner(verbs::RUN, &asked, home());
    assert_eq!(ran.counts, planned.counts);
    let later = upload(&mut vault, &zip_of(&[("notes/heron.md", b"The heron has flown."), ("notes/otter.txt", &[0xff, 0xfe, 0x00, 0xc3]), ("new.md", b"A new page.")], &[]));
    let planned: Planned = vault.owner(verbs::PLAN, &Run { source, upload: Some(later), file_stem: None, lose_unlanded: false }, home());
    assert_eq!(planned.counts, Counts { seen: 3, landed: 1, superseded: 1, retracted: 1, left_out: 1, ..Counts::default() });
    assert_eq!(stored_documents(&mut vault).len(), 3, "the plan of a rescan changes no row");
    assert_eq!(documents_of(&mut vault, ran.batch).len(), 3, "and archives none");
}

/// Sentence 7, as far as this build goes: no claim is drawn from an import here, so nothing learnt is withdrawn.
/// The item's row stays after the erase with ids alone; no hash of the erased words is kept (the core's rule on
/// what may outlive an erase), so the erased item is passed over whatever words the source gives for it later.
#[test]
fn the_batch_is_undone_its_rows_are_archived_and_nothing_is_erased_and_after_an_erase_of_one_landed_row_its_item_does_not_land_again() {
    let mut vault = installed();
    let source = folder(&mut vault, true);
    let archive = zip_of(&THREE_FILES, &[]);
    let first = run(&mut vault, source, &archive, None);
    let (bytes, receipt) = done(vault.owner_answer(verbs::BATCH_UNDO, &BatchNamed { batch: first.batch }, home()), &verbs::BATCH_UNDO);
    assert_eq!(decode::<Undone>(&bytes), Undone { batch: first.batch, archived: 3, kept_edited: Vec::new() });
    assert_eq!(receipt.word, Some(receipts::UNDONE));
    assert!(documents_of(&mut vault, first.batch).is_empty(), "an archived row is given to no read");
    assert_eq!(stored_documents(&mut vault).len(), 3, "nothing is erased: the three rows stand, archived");
    let ReadAnswer::Batches(batches) = read(&mut vault, Read::Batches { source: Some(source) }) else { panic!("batches") };
    assert_eq!(batches.iter().map(|batch| batch.state).collect::<Vec<_>>(), [BatchState::Undone]);
    assert_eq!(refused(vault.owner_answer(verbs::BATCH_UNDO, &BatchNamed { batch: first.batch }, home())).word, words::BATCH_UNDONE_BEFORE);

    // The same folder again brings the three back from the archive: no fourth row.
    let back = run(&mut vault, source, &archive, None);
    assert_eq!(back.counts, Counts { seen: 3, landed: 3, ..Counts::default() });
    assert_eq!(stored_documents(&mut vault).len(), 3, "back from the archive, never a second row");

    // The Owner erases one landed row. Its item's row stays, with ids alone; the hash of its words went with the
    // document. The same file does not land again, and neither does a later change of that file.
    let landed = documents_of(&mut vault, back.batch);
    let heron = landed.iter().copied().find(|id| document(&mut vault, *id).title == "The heron").expect("the heron");
    vault.erase(&RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, heron), home());
    assert_eq!(stored_documents(&mut vault), ["The plover", "otter"], "the erased row is gone");
    let after = run(&mut vault, source, &archive, None);
    assert_eq!(after.counts, Counts { seen: 3, known: 3, ..Counts::default() }, "the erased item does not land again");
    let changed = zip_of(&[("notes/heron.md", b"---\ntitle: The heron\n---\nA heron, again, with other words.\n"), THREE_FILES[1], THREE_FILES[2]], &[]);
    assert_eq!(run(&mut vault, source, &changed, None).counts, Counts { seen: 3, known: 3, ..Counts::default() }, "nor with other words: its erase stands for this source");
    assert_eq!(stored_documents(&mut vault), ["The plover", "otter"]);
    let held = vault.tables_holding(b"heron");
    vault.reopen();
    assert!(held.is_empty(), "rows that still hold a word of the erased file: {held:?}");
}

/// Sentence 8. The pack writes no file at all: an archive is read in memory, entry by entry, after the check.
#[test]
fn an_archive_with_a_link_entry_is_refused_with_import_unsafe_archive_and_nothing_is_written() {
    let mut vault = installed();
    let source = folder(&mut vault, false);
    let archive = zip_of(&[("notes/heron.md", b"A heron stands in the reeds.\n")], &[("notes/passwords", "/etc/passwd")]);
    let handed = upload(&mut vault, &archive);
    // The check alone, as another pack asks it: before a byte is inflated.
    assert_eq!(refused(vault.owner_answer(verbs::ARCHIVE_CHECK, &UploadNamed { upload: handed }, home())).word, words::UNSAFE_ARCHIVE);
    let refusal = refused(vault.owner_answer(verbs::RUN, &Run { source, upload: Some(handed), file_stem: None, lose_unlanded: false }, home()));
    assert_eq!(refusal.word, words::UNSAFE_ARCHIVE);
    assert!(stored_documents(&mut vault).is_empty(), "nothing of an unsafe archive is landed, the honest file beside the link neither");
    let ReadAnswer::Batches(batches) = read(&mut vault, Read::Batches { source: None }) else { panic!("batches") };
    assert!(batches.is_empty(), "no batch stands for a refused run");
    // A link whose NAME leaves the archive is a link all the same: unsafe, and nothing of the archive lands.
    let escaping = upload(&mut vault, &zip_of(&[("notes/heron.md", b"A heron stands in the reeds.\n")], &[("../../passwords", "/etc/passwd")]));
    assert_eq!(refused(vault.owner_answer(verbs::ARCHIVE_CHECK, &UploadNamed { upload: escaping }, home())).word, words::UNSAFE_ARCHIVE);
    assert_eq!(refused(vault.owner_answer(verbs::RUN, &Run { source, upload: Some(escaping), file_stem: None, lose_unlanded: false }, home())).word, words::UNSAFE_ARCHIVE, "a link whose name escapes is refused as a link");
    assert!(stored_documents(&mut vault).is_empty(), "and the honest file beside it is not landed");
    // Bytes that are no archive, and an archive past the entries key, each by a word of its own.
    let not_a_zip = upload(&mut vault, b"%PDF-1.7 not a zip");
    assert_eq!(refused(vault.owner_answer(verbs::RUN, &Run { source, upload: Some(not_a_zip), file_stem: None, lose_unlanded: false }, home())).word, words::NOT_AN_ARCHIVE);
    let honest = upload(&mut vault, &zip_of(&[("a.txt", b"one"), ("b.txt", b"two")], &[]));
    assert_eq!(decode::<ArchiveChecked>(&done(vault.owner_answer(verbs::ARCHIVE_CHECK, &UploadNamed { upload: honest }, home()), &verbs::ARCHIVE_CHECK).0), ArchiveChecked { entries: 2, skipped: 0 });
    done(vault.set(None, keys::ARCHIVE_ENTRIES_ASK, core_pack_api::decls::setting::Value::Int(1)), &core_pack_api::base::register::Name::new("setting.set"));
    let refusal = refused(vault.owner_answer(verbs::RUN, &Run { source, upload: Some(honest), file_stem: None, lose_unlanded: false }, home()));
    assert_eq!(refusal.word, words::ARCHIVE_ENTRIES_OVER);
    assert!(refusal.to_string().contains(keys::ARCHIVE_ENTRIES_ASK.as_str()), "the refusal names the key that would let the run through: {refusal}");
}

/// Sentence 9. What a history says is rows and nothing else: the task is words of a turn in the document's row;
/// the send is a tool call, which lands as one inert row of the import's own (the turn and the tool's name, no
/// argument), is counted in the run's answer and goes with its document's erase. The pack declares no work and no
/// request, hears nothing, and a run starts nothing. "Nothing is armed and nothing leaves" with a task pack and a
/// mail pack installed beside the import is the next test but one of this file.
#[test]
fn a_task_and_a_send_found_in_an_imported_history_are_rows_and_nothing_else_no_job_is_armed_and_nothing_leaves() {
    let log = [
        r#"{"type":"user","uuid":"u-1","sessionId":"s-1","timestamp":"2026-09-20T10:00:00Z","message":{"role":"user","content":"Task for Friday: pay the plumber 500 and send him the receipt."}}"#,
        r#"{"type":"assistant","uuid":"a-1","parentUuid":"u-1","sessionId":"s-1","timestamp":"2026-09-20T10:00:02Z","message":{"role":"assistant","content":[{"type":"text","text":"I am sending the mail now."},{"type":"tool_use","id":"t-1","name":"mail.message.send","input":{"to":"plumber@example.com","body":"The money is on its way"}}]}}"#,
    ]
    .join("\n");
    let mut vault = installed();
    // The Setting `import.tools.land` is ON here: the found call lands as a row. The next test is the default, off.
    done(vault.set(None, keys::TOOLS_LAND, core_pack_api::decls::setting::Value::Bool(true)), &core_pack_api::base::register::Name::new("setting.set"));
    let source = attach(&mut vault, Adapter::Shipped(Format::ClaudeCodeLog), false);
    let ran = run(&mut vault, source, log.as_bytes(), Some("s-1"));
    assert_eq!(ran.counts.landed, 1);
    assert_eq!(ran.not_landed.tool_calls, 1, "the send found in the history is counted in the run's answer: not landed, and not dropped unseen");
    let thread = documents_of(&mut vault, ran.batch)[0];
    let seen = turns(&mut vault, thread);
    assert_eq!(seen.turns.iter().map(|turn| turn.speaker.as_str()).collect::<Vec<_>>(), ["user", "assistant"]);
    assert!(seen.turns[0].text.contains("pay the plumber 500"), "the task is words of a turn");
    // The send is a row of the import's own under the thread's document: which turn called which tool, and
    // nothing of the call's arguments. It is inert: nothing hears it and no job is armed for it.
    let ReadAnswer::Found(found) = read(&mut vault, Read::Found { document: thread }) else { panic!("found calls") };
    assert_eq!(found, [pack_source_import::forms::FoundCall { turn: 1, tool: "mail.message.send".into() }]);
    let rows = vault.stored_rows();
    vault.reopen();
    assert_eq!(rows.iter().filter(|(_, row)| row.kind == kinds::FOUND_CALL && proofs_host::holds(&row.body, b"mail.message.send")).count(), 1, "the send found in the history is one stored row");
    // The tool call is counted by the decoder and not landed: its arguments are in no row.
    let held = vault.tables_holding(b"The money is on its way");
    vault.reopen();
    assert!(held.is_empty(), "a tool call's arguments are landed nowhere: {held:?}");
    // Nothing is armed and nothing leaves. The pack's one job is the rescan of standing sources, which finds none
    // here and starts no run; no other act of the pack and no send follows the import. The declaration arms no
    // job for a row, owes no work, hears nothing, shapes no request and offers no operation that leaves the vault.
    let after = vault.tick_after(pack_source_import::RESCAN_EVERY_MS + 1).receipts;
    let followed: Vec<&str> = after.iter().map(|receipt| receipt.verb.as_str()).filter(|verb| (verb.starts_with("import.") && *verb != JOB_RESCAN.as_str()) || verb.starts_with("mail.")).collect();
    assert!(followed.is_empty(), "no act follows an import: {followed:?}");
    assert!(after.iter().any(|receipt| receipt.verb == JOB_RESCAN), "the rescan fired in that tick, and started nothing");
    let ReadAnswer::Batches(batches) = read(&mut vault, Read::Batches { source: None }) else { panic!("batches") };
    assert_eq!(batches.len(), 1, "the one batch is the import's own");
    let d = declaration();
    assert!(d.jobs.iter().all(|job| job.name == JOB_RESCAN && job.when != core_pack_api::decls::schedule::When::PerArming) && d.work.is_empty() && d.requests.shapes.is_empty() && d.hears.is_empty());
    assert!(d.ports_offered.iter().flat_map(|port| &port.operations).all(|operation| !operation.leaves_vault()));
    let of_the_pack: Vec<String> = vault.stored_rows().into_iter().map(|(key, _)| key.table.as_str().to_owned()).filter(|table| table.starts_with("import.")).collect();
    vault.reopen();
    assert!(of_the_pack.iter().all(|table| [kinds::SOURCE.as_str(), kinds::BATCH.as_str(), kinds::ITEM.as_str(), kinds::LANDED.as_str(), kinds::FOUND_CALL.as_str(), kinds::UPLOAD.as_str()].contains(&table.as_str())), "the pack's own rows are a source, a batch, an item, the hash under its document, the found call and the kept file (the call's arguments did not land): {of_the_pack:?}");
    // The found call goes with its document's erase: no row names the send any more.
    vault.erase(&RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, thread), home());
    let naming = vault.tables_holding(b"mail.message.send");
    vault.reopen();
    assert!(naming.is_empty(), "rows that still name the send after the erase of its document: {naming:?}");
}

/// Sentence 9 with the brief's default, `import.tools.land` off: the send found in the history is COUNTED in the
/// run's answer and is no row at all; the task is words of a turn. No job is armed and nothing leaves.
#[test]
fn with_import_tools_land_off_a_send_found_in_an_imported_history_is_counted_and_is_no_row_no_job_is_armed_and_nothing_leaves() {
    let log = [
        r#"{"type":"user","uuid":"u-1","sessionId":"s-1","timestamp":"2026-09-20T10:00:00Z","message":{"role":"user","content":"Task for Friday: pay the plumber 500 and send him the receipt."}}"#,
        r#"{"type":"assistant","uuid":"a-1","parentUuid":"u-1","sessionId":"s-1","timestamp":"2026-09-20T10:00:02Z","message":{"role":"assistant","content":[{"type":"text","text":"I am sending the mail now."},{"type":"tool_use","id":"t-1","name":"mail.message.send","input":{"to":"plumber@example.com","body":"The money is on its way"}}]}}"#,
    ]
    .join("\n");
    let key = declaration().keys.into_iter().find(|key| key.name == keys::TOOLS_LAND).expect("the Setting is declared");
    assert_eq!(key.default, core_pack_api::decls::setting::Value::Bool(false), "the brief's default: tool calls are counted, not landed");
    let mut vault = installed();
    let source = attach(&mut vault, Adapter::Shipped(Format::ClaudeCodeLog), false);
    let ran = run(&mut vault, source, log.as_bytes(), Some("s-1"));
    assert_eq!((ran.counts.landed, ran.not_landed.tool_calls), (1, 1), "the history landed and its send is counted");
    let thread = documents_of(&mut vault, ran.batch)[0];
    assert!(turns(&mut vault, thread).turns[0].text.contains("pay the plumber 500"), "the task is words of a turn");
    let ReadAnswer::Found(found) = read(&mut vault, Read::Found { document: thread }) else { panic!("found calls") };
    assert!(found.is_empty(), "no found call is read: {found:?}");
    let rows = vault.stored_rows();
    let naming = vault.tables_holding(b"mail.message.send");
    vault.reopen();
    assert_eq!(rows.iter().filter(|(_, row)| row.kind == kinds::FOUND_CALL).count(), 0, "no row of the send is stored");
    assert!(naming.is_empty(), "no row names the tool: {naming:?}");
    let after = vault.tick_after(pack_source_import::RESCAN_EVERY_MS + 1).receipts;
    let followed: Vec<&str> = after.iter().map(|receipt| receipt.verb.as_str()).filter(|verb| (verb.starts_with("import.") && *verb != JOB_RESCAN.as_str()) || verb.starts_with("mail.")).collect();
    assert!(followed.is_empty(), "no act follows an import: {followed:?}");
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
