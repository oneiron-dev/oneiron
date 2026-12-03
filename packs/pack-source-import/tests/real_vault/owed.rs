//! The tests every pack owes (the guide, part 6) that no sentence of the gate carries, and the pack's other doors.

use crate::fixtures::{document, documents_of, elsewhere, folder, home, installed, read, run, stored_documents, upload, zip_of};
use core_gate::core_body::part_a::memory::{EDIT_DOCUMENT, EditDocumentInput};
use core_pack_api::rows::memory::{EntityId, Source, TABLE_ENTITY};
use core_pack_api::rows::store::RowKey;
use pack_source_import::forms::{Counts, Read, ReadAnswer, Run, SourceNamed, SourceState, SourceStated, UploadNamed, Uploaded};
use pack_source_import::{PACK, kinds, verbs, words};
use proofs_host::{decode, done, holds, refused};

const LEDGER: [(&str, &[u8]); 1] = [("ledgers/curlew.md", b"---\ntitle: Godwit ledger\n---\nThe sandpiper count was forty.\n")];

/// A second reader who must not see does not see: with no Grant every verb is refused; a member of another place
/// is refused at the import's place and is given nothing of it from the other place; a member of the place reads it.
#[test]
fn a_reader_with_no_grant_is_refused_a_member_of_another_place_is_given_nothing_of_the_import_and_a_member_of_its_place_reads_it() {
    let mut vault = installed();
    let source = folder(&mut vault, true);
    let ran = run(&mut vault, source, &zip_of(&LEDGER, &[]), None);
    let ledger = documents_of(&mut vault, ran.batch)[0];
    let reads = [Read::Sources, Read::Batches { source: None }, Read::Items { batch: ran.batch }, Read::Document { document: ledger }];

    let stranger = vault.let_in("a person with no Grant", None).key;
    for what in &reads {
        assert_eq!(refused(vault.call_as(&stranger, verbs::READ, what, home())).word, core_grant::words::MISSING_POWER);
    }
    let neighbour = vault.let_in("a member of another place", Some(elsewhere())).key;
    assert_eq!(refused(vault.call_as(&neighbour, verbs::READ, &Read::Document { document: ledger }, home())).word, core_grant::words::MISSING_POWER, "the reach of that member is not the import's place");
    let from_their_place = |vault: &mut proofs_host::Vault, what: &Read| vault.call_as(&neighbour, verbs::READ, what, elsewhere());
    assert_eq!(decode::<ReadAnswer>(&done(from_their_place(&mut vault, &Read::Sources), &verbs::READ).0), ReadAnswer::Sources(Vec::new()));
    assert_eq!(decode::<ReadAnswer>(&done(from_their_place(&mut vault, &Read::Batches { source: None }), &verbs::READ).0), ReadAnswer::Batches(Vec::new()));
    assert_eq!(refused(from_their_place(&mut vault, &Read::Items { batch: ran.batch })).word, words::NO_SUCH_BATCH, "a batch out of that member's reach is one that is not there");
    assert_eq!(refused(from_their_place(&mut vault, &Read::Document { document: ledger })).word, words::NO_SUCH_DOCUMENT);
    // A run of that member's own, from the other place, cannot name the source, and the undo is not a member's.
    vault.never_ask_for_reversible_work();
    assert_eq!(refused(vault.call_signed(&neighbour, verbs::RUN, &Run { source, upload: None, file_stem: None, lose_unlanded: false }, elsewhere())).word, words::NO_SUCH_SOURCE);
    assert_eq!(refused(vault.call_signed(&neighbour, verbs::BATCH_UNDO, &pack_source_import::forms::BatchNamed { batch: ran.batch }, elsewhere())).word, core_grant::words::MISSING_POWER, "a member holds no undo");
    assert_eq!(stored_documents(&mut vault), ["Godwit ledger"], "nothing of the import changed");

    let member = vault.let_in("a member of the place", Some(home())).key;
    let ReadAnswer::Document(seen) = decode(&done(vault.call_as(&member, verbs::READ, &Read::Document { document: ledger }, home()), &verbs::READ).0) else { panic!("a document") };
    assert!(seen.text.contains("sandpiper"), "a member of the place reads it, by the role preset");
}

/// An erase reaches everything, with the body switched off: the text, the title, the original bytes, the index and
/// the hash of the landed words. What stays is the item's row: ids and a state, no word and nothing made of one.
#[test]
fn an_erase_of_a_landed_document_reaches_its_text_its_title_its_original_bytes_and_the_hash_of_its_words_with_the_body_switched_off_and_its_item_keeps_ids_alone() {
    let mut vault = installed();
    let source = folder(&mut vault, true);
    let ran = run(&mut vault, source, &zip_of(&LEDGER, &[]), None);
    let ledger = documents_of(&mut vault, ran.batch)[0];
    // A read of it, whose answer the Gate must not keep.
    assert!(document(&mut vault, ledger).text.contains("sandpiper"));
    let holding = |vault: &mut proofs_host::Vault, value: &[u8]| -> Vec<String> {
        let tables = vault.tables_holding(value);
        vault.reopen();
        tables
    };
    let in_large_bytes = |vault: &mut proofs_host::Vault, value: &[u8]| -> Vec<String> {
        let found = vault.large_bytes_holding(value);
        vault.reopen();
        found
    };
    assert!(!holding(&mut vault, b"sandpiper").is_empty() && !holding(&mut vault, b"Godwit ledger").is_empty(), "the text and the title are stored");
    assert!(!in_large_bytes(&mut vault, b"sandpiper").is_empty(), "the original is stored as large bytes");
    assert!(holding(&mut vault, b"curlew.md").is_empty(), "the file's path is kept in no row: an item is keyed by its fingerprint");
    let uploads = in_large_bytes(&mut vault, b"ledgers/curlew.md");
    assert!(uploads.is_empty(), "the run took the upload: the archive's bytes are gone: {uploads:?}");

    // The hash of the landed words stands in one row, keyed under the document.
    let hash = core_pack_api::ContentHash::of(LEDGER[0].1).0;
    let holding_the_hash = |vault: &mut proofs_host::Vault| -> Vec<String> {
        let rows = vault.stored_rows().into_iter().filter(|(_, row)| holds(&row.body, &hash)).map(|(key, _)| key.table.as_str().to_owned()).collect();
        vault.reopen();
        rows
    };
    assert_eq!(holding_the_hash(&mut vault), [kinds::LANDED.as_str()], "the hash of the landed words is in the row under its document and nowhere else");

    done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    vault.erase(&RowKey::by_id(TABLE_ENTITY, ledger), home());
    for words in [b"sandpiper".as_slice(), b"Godwit ledger", b"forty"] {
        let held = holding(&mut vault, words);
        assert!(held.is_empty(), "rows that still hold {:?} of the erased document: {held:?}", String::from_utf8_lossy(words));
        let bytes = in_large_bytes(&mut vault, words);
        assert!(bytes.is_empty(), "large bytes that still hold {:?}: {bytes:?}", String::from_utf8_lossy(words));
    }
    let id = ledger.to_stored();
    let rows = vault.stored_rows();
    vault.reopen();
    let naming: Vec<String> = rows.iter().filter(|(key, row)| key.table.as_str().starts_with("memory.") && row.kind.as_str() != "memory.erase_mark" && (holds(&key.key, &id) || holds(&row.body, &id))).map(|(key, row)| format!("{} ({})", key.table, row.kind)).collect();
    assert!(naming.is_empty(), "rows of Memory left of the erased document: {naming:?}");
    assert_eq!(holding_the_hash(&mut vault), Vec::<String>::new(), "the hash of the erased words went with the document");
    let of_the_pack: Vec<&str> = rows.iter().map(|(key, _)| key.table.as_str()).filter(|table| table.starts_with("import.")).collect();
    assert_eq!(of_the_pack.iter().filter(|table| **table == kinds::ITEM.as_str()).count(), 1, "the item's row stays: by it the erased file does not land again");
    assert!(!of_the_pack.contains(&kinds::LANDED.as_str()) && !of_the_pack.contains(&kinds::UPLOAD.as_str()), "no row under the erased document and no upload is left: {of_the_pack:?}");
}

/// A person's edit stands: when the source's file changes after a person edited the landed document, the edited
/// document is not archived and the source's change is a version beside it.
#[test]
fn a_persons_edit_of_a_landed_document_stands_and_the_sources_change_becomes_a_version_beside_it() {
    let mut vault = installed();
    let source = folder(&mut vault, true);
    let first = run(&mut vault, source, &zip_of(&LEDGER, &[]), None);
    let ledger = documents_of(&mut vault, first.batch)[0];
    let edit = EditDocumentInput { entity: EntityId(ledger), offset: 0, remove: 0, insert: "Checked by hand. ".into(), source: Source::UserStated, written_from: Vec::new() };
    let frame = core_pack_api::ActInput { place: Some(home()), args: postcard::to_allocvec(&edit).expect("plain data"), ..core_pack_api::ActInput::default() };
    done(vault.owner_frame(EDIT_DOCUMENT, frame, home()), &EDIT_DOCUMENT);
    let changed = zip_of(&[("ledgers/curlew.md", b"---\ntitle: Godwit ledger\n---\nThe sandpiper count was forty-two.\n")], &[]);
    let second = run(&mut vault, source, &changed, None);
    assert_eq!(second.counts, Counts { seen: 1, superseded: 1, ..Counts::default() });
    assert!(document(&mut vault, ledger).text.starts_with("Checked by hand."), "the edited document still stands, unarchived");
    let beside = documents_of(&mut vault, second.batch)[0];
    assert!(beside != ledger && document(&mut vault, beside).text.contains("forty-two"), "the source's change is a version beside it");
}

/// A document its owner archived himself stays as he left it (the old folder import's rule): a rescan in which its
/// file is missing does not retract it, and when the file comes back no run restores it.
#[test]
fn a_document_its_owner_archived_himself_stays_as_he_left_it_when_its_file_goes_and_comes_back() {
    use core_gate::core_body::part_a::memory::ARCHIVE;
    let two: [(&str, &[u8]); 2] = [LEDGER[0], ("ledgers/dunlin.md", b"The dunlin count was nine.\n")];
    let mut vault = installed();
    let source = folder(&mut vault, true);
    let first = run(&mut vault, source, &zip_of(&two, &[]), None);
    let ledger = documents_of(&mut vault, first.batch).into_iter().find(|id| document(&mut vault, *id).title == "Godwit ledger").expect("the ledger");
    let frame = core_pack_api::ActInput { place: Some(home()), args: postcard::to_allocvec(&RowKey::by_id(TABLE_ENTITY, ledger)).expect("plain data"), ..core_pack_api::ActInput::default() };
    done(vault.owner_frame(ARCHIVE, frame, home()), &ARCHIVE);
    let gone = |vault: &mut proofs_host::Vault| refused(vault.owner_answer(verbs::READ, &Read::Document { document: ledger }, home())).word == words::NO_SUCH_DOCUMENT;
    assert!(gone(&mut vault), "he archived it");
    // Its file is missing from the folder: nothing is retracted for it.
    assert_eq!(run(&mut vault, source, &zip_of(&two[1..], &[]), None).counts, Counts { seen: 1, known: 1, ..Counts::default() });
    // Its file is back, unchanged: known, and still in the archive where he put it.
    assert_eq!(run(&mut vault, source, &zip_of(&two, &[]), None).counts, Counts { seen: 2, known: 2, ..Counts::default() });
    assert!(gone(&mut vault), "no run restores what he archived himself");
    assert_eq!(stored_documents(&mut vault), ["Godwit ledger", "dunlin"], "and no second row stands for it");
}

/// A source is run by the person who attached it or by an Owner, whoever else holds the run and the handing in of a
/// file. A second member with both cannot run the Owner's standing source with a one-file archive: a complete read
/// of that archive would retract every other document of the source, and a Member holds no undo. The run is
/// refused, nothing is archived, and the member's run of a source of their own lands under the member's stamp.
#[test]
fn a_second_member_who_holds_the_run_and_the_handing_in_cannot_run_another_importers_standing_source_and_nothing_is_archived() {
    let mut vault = installed();
    let source = folder(&mut vault, true);
    let first = run(&mut vault, source, &zip_of(&LEDGER, &[]), None);
    let old = documents_of(&mut vault, first.batch)[0];
    let member = vault.let_in("a member of the place", Some(home()));
    // A member holds the run and the read; the Owner gives that member the handing in of a file by a Grant that names it.
    vault.give(core_pack_api::decls::grant::Holder::person(member.person), None, &[verbs::UPLOAD_PUT, verbs::SOURCE_ATTACH], core_grant::Reach::At(home()));
    vault.never_ask_for_reversible_work();
    let other = zip_of(&[("dunlin.txt", b"a dunlin on the mud")], &[]);
    let handed: Uploaded = decode(&done(vault.call_signed(&member.key, verbs::UPLOAD_PUT, &pack_source_import::forms::UploadPut { bytes: other }, home()), &verbs::UPLOAD_PUT).0);
    let run_of_the_member = |vault: &mut proofs_host::Vault, source| vault.call_signed(&member.key, verbs::RUN, &Run { source, upload: Some(handed.upload), file_stem: None, lose_unlanded: false }, home());
    assert_eq!(refused(run_of_the_member(&mut vault, source)).word, words::NOT_THE_IMPORTERS, "the Owner's source is not the member's to run");
    assert!(document(&mut vault, old).text.contains("sandpiper"), "the Owner's document still stands: nothing was retracted");
    assert_eq!(stored_documents(&mut vault), ["Godwit ledger"], "and nothing of the member's file landed");
    let ReadAnswer::Batches(batches) = read(&mut vault, Read::Batches { source: None }) else { panic!("batches") };
    assert_eq!(batches.len(), 1, "no batch stands for the refused run");
    // A source the member attached is the member's to run: what lands names the member by its stamp.
    let own: SourceStated = decode(&done(vault.call_signed(&member.key, verbs::SOURCE_ATTACH, &pack_source_import::forms::Attach { adapter: pack_source_import::forms::Adapter::Shipped(pack_source_import::forms::Format::TextFolder), standing: false }, home()), &verbs::SOURCE_ATTACH).0);
    let ran: pack_source_import::forms::Ran = decode(&done(run_of_the_member(&mut vault, own.source), &verbs::RUN).0);
    assert_eq!(ran.counts, Counts { seen: 1, landed: 1, ..Counts::default() });
    let new = documents_of(&mut vault, ran.batch)[0];
    assert_eq!(document(&mut vault, new).imported_by, member.person.0, "the document is the member's by the stamp");
    // The Owner runs the member's source: an Owner runs any.
    let again = run(&mut vault, own.source, &zip_of(&[("dunlin.txt", b"a dunlin on the mud")], &[]), None);
    assert_eq!(again.counts, Counts { seen: 1, known: 1, ..Counts::default() });
}

/// The OKF file: what the caller's view gives at the call's place is one zip of concepts with the form's indexes;
/// from another place the bundle holds none of it.
#[test]
fn the_callers_own_view_is_written_as_an_okf_bundle_with_one_concept_for_each_row_it_is_given_and_none_from_another_place() {
    use pack_source_import::forms::{OkfAsked, OkfWritten};
    use std::io::Read as _;
    let mut vault = installed();
    let source = folder(&mut vault, false);
    let ran = run(&mut vault, source, &zip_of(&LEDGER, &[]), None);
    let ledger = documents_of(&mut vault, ran.batch)[0];
    let written: OkfWritten = vault.owner(verbs::OKF_WRITE, &OkfAsked {}, home());
    assert_eq!(written.concepts, 1, "the one row the view gives at this place");
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(written.bundle)).expect("the bundle is a zip");
    let names: Vec<String> = (0..archive.len()).map(|at| archive.by_index(at).expect("an entry").name().to_owned()).collect();
    let concept = format!("import.document/{}.md", ledger.to_hex());
    assert_eq!(names, ["import.document/index.md".to_owned(), concept.clone(), "index.md".to_owned()].iter().cloned().collect::<std::collections::BTreeSet<_>>().into_iter().collect::<Vec<_>>());
    let mut text = String::new();
    archive.by_name(&concept).expect("the concept").read_to_string(&mut text).expect("text");
    assert!(text.starts_with("---\ntype: \"Oneiron Import.document\"\ntitle: \"Godwit ledger\"") && text.contains("The sandpiper count was forty."), "the concept holds the document: {text}");
    let mut root = String::new();
    archive.by_name("index.md").expect("the root").read_to_string(&mut root).expect("text");
    assert!(root.contains(pack_source_import::okf_form::LOSS_DECLARATION) && root.contains("- [Import.document](/import.document/index.md) 1 records"));
    let there: OkfWritten = vault.owner(verbs::OKF_WRITE, &OkfAsked {}, elsewhere());
    assert_eq!(there.concepts, 0, "another place's bundle holds nothing of the import");

    // A claim about the document, written from it (the core's own verb, by the Owner): one more concept, which
    // links to what it is about and cites what it was written from.
    use core_gate::core_body::part_a::memory::{STATE_CLAIM, StateClaimInput};
    use core_pack_api::rows::memory::Stake;
    use core_pack_api::rows::scope::{Window, level};
    let claim = StateClaimInput { kind: core_pack_api::base::register::Name::new("memory.claim"), subject: EntityId(ledger), predicate: core_pack_api::base::register::Name::new("ledger.counted"), value: "forty sandpipers".into(), holds: Window::ALWAYS, source: Source::UserStated, stake: Stake::Ordinary, level: level::PRIVATE, written_from: vec![RowKey::by_id(TABLE_ENTITY, ledger)], origin: b"claim-1".to_vec() };
    let frame = core_pack_api::ActInput { place: Some(home()), args: postcard::to_allocvec(&claim).expect("plain data"), ..core_pack_api::ActInput::default() };
    done(vault.owner_frame(STATE_CLAIM, frame, home()), &STATE_CLAIM);
    let written: OkfWritten = vault.owner(verbs::OKF_WRITE, &OkfAsked {}, home());
    assert_eq!(written.concepts, 2);
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(written.bundle)).expect("the bundle is a zip");
    let stated = (0..archive.len()).map(|at| archive.by_index(at).expect("an entry").name().to_owned()).find(|name| name.starts_with("memory.claim/") && !name.ends_with("index.md")).expect("the claim's concept");
    let mut text = String::new();
    archive.by_name(&stated).expect("the claim").read_to_string(&mut text).expect("text");
    let link = format!("[Godwit ledger](/{concept})");
    assert!(text.contains("title: \"ledger.counted\"") && text.contains("forty sandpipers"), "the claim's predicate and value: {text}");
    assert!(text.contains(&format!("# Links\n\n- about: {link}")) && text.contains(&format!("# Citations\n\n[1] {link}")), "it links to its subject and cites its source: {text}");
}

/// The pack's other doors: a discarded upload is gone, a detached source runs no more and keeps what it brought.
#[test]
fn a_discarded_upload_is_gone_and_a_detached_source_runs_no_more_and_keeps_what_it_brought() {
    let mut vault = installed();
    let source = folder(&mut vault, false);
    let ran = run(&mut vault, source, &zip_of(&LEDGER, &[]), None);
    let handed = upload(&mut vault, &zip_of(&[("b.txt", b"a dunlin on the mud")], &[]));
    let _: Uploaded = vault.owner(verbs::UPLOAD_DISCARD, &UploadNamed { upload: handed }, home());
    let found = vault.large_bytes_holding(b"a dunlin on the mud");
    vault.reopen();
    assert!(found.is_empty(), "a discarded upload leaves no byte: {found:?}");
    assert_eq!(refused(vault.owner_answer(verbs::RUN, &Run { source, upload: Some(handed), file_stem: None, lose_unlanded: false }, home())).word, words::NO_SUCH_UPLOAD);
    assert_eq!(refused(vault.owner_answer(verbs::RUN, &Run { source, upload: None, file_stem: None, lose_unlanded: false }, home())).word, words::NO_ADAPTER, "a shipped adapter reads an upload");

    // A source attached for one run is not a standing one: a later archive without the ledger's file retracts
    // nothing of what the first brought.
    assert_eq!(run(&mut vault, source, &zip_of(&[("other.md", b"another page")], &[]), None).counts, Counts { seen: 1, landed: 1, ..Counts::default() });
    assert_eq!(documents_of(&mut vault, ran.batch).len(), 1, "the first archive's document stands");

    let stated: SourceStated = vault.owner(verbs::SOURCE_DETACH, &SourceNamed { source }, home());
    assert_eq!(stated.state, SourceState::Detached);
    let again = upload(&mut vault, &zip_of(&LEDGER, &[]));
    assert_eq!(refused(vault.owner_answer(verbs::RUN, &Run { source, upload: Some(again), file_stem: None, lose_unlanded: false }, home())).word, words::SOURCE_DETACHED);
    assert_eq!(documents_of(&mut vault, ran.batch).len(), 1, "a detach keeps what the source brought");
    let ReadAnswer::Sources(sources) = read(&mut vault, Read::Sources) else { panic!("sources") };
    assert_eq!(sources.iter().map(|seen| seen.state).collect::<Vec<_>>(), [SourceState::Detached]);
}
