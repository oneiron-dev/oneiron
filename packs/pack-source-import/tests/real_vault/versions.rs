//! A live session imported again as it grows (TURN-AFTER-SUPERSEDE): a history whose turns only grew keeps ONE
//! document, which gains a version at each import, so a reference to one of its turns reads the same words after
//! the next import. A history rewritten inside (a turn changed or taken out) lands a new document, and says so.

use crate::fixtures::{attach, documents_of, home, installed, read, run, stored_documents, turns};
use crate::models::session_log;
use core_pack_api::base::fingerprint::Id;
use pack_source_import::forms::{Adapter, BatchNamed, Counts, Format, Ran, Read, ReadAnswer, Undone, VersionSeen};
use pack_source_import::verbs;
use proofs_host::Vault;

const LIVE: [(&str, &str, Option<&str>); 6] = [
    ("user", "Write the harbour note", None),
    ("assistant", "Here is the harbour note with every berth named.", Some("stand-in-model-a")),
    ("user", "Now the tide table", None),
    ("assistant", "High water at six.", Some("stand-in-model-a")),
    ("user", "And the pilot's hours", None),
    ("assistant", "The pilot boards from seven.", Some("stand-in-model-b")),
];

/// One import of the first `turns` lines of the live session.
fn import(vault: &mut Vault, source: Id, turns: usize) -> Ran {
    run(vault, source, session_log(&LIVE[..turns]).as_bytes(), Some("s-1"))
}

fn versions(vault: &mut Vault, document: Id) -> Vec<(u32, Option<Id>, u32)> {
    let ReadAnswer::Versions(seen) = read(vault, Read::Versions { document }) else { panic!("versions") };
    assert_eq!(seen.document, document);
    seen.versions.into_iter().map(|VersionSeen { version, batch, turns }| (version, batch, turns)).collect()
}

/// A live session imported three times as it grows keeps one document: each later import counts it superseded AND
/// grown, names the same document, and adds a version; the store holds one document.
#[test]
fn a_live_session_imported_three_times_keeps_one_document_and_gains_a_version_at_each_import() {
    let mut vault = installed();
    let source = attach(&mut vault, Adapter::Shipped(Format::ClaudeCodeLog), false);
    let first = import(&mut vault, source, 2);
    let document = documents_of(&mut vault, first.batch)[0];
    assert_eq!(first.grown, 0);
    let second = import(&mut vault, source, 4);
    let third = import(&mut vault, source, 6);
    for later in [&second, &third] {
        assert_eq!(later.counts, Counts { seen: 1, superseded: 1, ..Counts::default() });
        assert_eq!(later.grown, 1, "the turns only grew: the one document gained a version");
        assert_eq!(documents_of(&mut vault, later.batch), [document], "the same document, not a new one");
    }
    assert_eq!(stored_documents(&mut vault).len(), 1, "one document in the store");
    assert_eq!(versions(&mut vault, document), [(1, Some(first.batch), 2), (2, Some(second.batch), 4), (3, Some(third.batch), 6)]);
    assert_eq!(turns(&mut vault, document).turns.len(), 6);
}

/// A reference to a turn of version 1 (its segment id) reads the same turn, byte for byte, at version 3: the same
/// speaker, time, words and model, under the same segment id of the same document.
#[test]
fn a_reference_to_a_turn_of_version_1_reads_the_same_bytes_at_version_3() {
    let mut vault = installed();
    let source = attach(&mut vault, Adapter::Shipped(Format::ClaudeCodeLog), false);
    let first = import(&mut vault, source, 2);
    let document = documents_of(&mut vault, first.batch)[0];
    let at_first = turns(&mut vault, document).turns;
    let referenced = at_first[1].clone();
    import(&mut vault, source, 4);
    import(&mut vault, source, 6);
    let at_third = turns(&mut vault, document).turns;
    let found = at_third.iter().find(|turn| turn.segment == referenced.segment).expect("the referenced turn reads at version 3");
    assert_eq!(postcard::to_allocvec(found).unwrap(), postcard::to_allocvec(&referenced).unwrap(), "the same bytes");
    assert_eq!(at_third[..2], at_first[..], "every turn of version 1 reads on");
}

/// A history rewritten inside still lands a new document beside the archived one, and says so: superseded and not
/// grown. Both a turn whose words changed and a turn taken out are a rewrite, even when more turns follow.
#[test]
fn a_rewritten_history_still_lands_as_a_new_document_and_says_so() {
    let mut vault = installed();
    let source = attach(&mut vault, Adapter::Shipped(Format::ClaudeCodeLog), false);
    let first = import(&mut vault, source, 4);
    let document = documents_of(&mut vault, first.batch)[0];
    let mut rewritten = LIVE;
    rewritten[1].1 = "Here is a shorter harbour note.";
    let changed = run(&mut vault, source, session_log(&rewritten).as_bytes(), Some("s-1"));
    assert_eq!((changed.counts, changed.grown), (Counts { seen: 1, superseded: 1, ..Counts::default() }, 0), "a turn rewritten: not grown");
    let second = documents_of(&mut vault, changed.batch)[0];
    assert_ne!(second, document, "a new document");
    let shorter = run(&mut vault, source, session_log(&rewritten[..4]).as_bytes(), Some("s-1"));
    assert_eq!((shorter.counts.superseded, shorter.grown), (1, 0), "turns taken out: not grown");
    assert_ne!(documents_of(&mut vault, shorter.batch)[0], second);
    assert_eq!(stored_documents(&mut vault).len(), 3, "three documents, the earlier two archived");
}

/// The undo of the batch that grew a document cuts it back to the version before: the same document, its turns
/// and versions as they were. The same history imported again grows it again.
#[test]
fn undoing_the_batch_that_grew_a_document_cuts_it_back_to_the_version_before() {
    let mut vault = installed();
    let source = attach(&mut vault, Adapter::Shipped(Format::ClaudeCodeLog), false);
    let first = import(&mut vault, source, 2);
    let document = documents_of(&mut vault, first.batch)[0];
    let at_first = turns(&mut vault, document).turns;
    let second = import(&mut vault, source, 4);
    let _: Undone = vault.owner(verbs::BATCH_UNDO, &BatchNamed { batch: second.batch }, home());
    assert_eq!(turns(&mut vault, document).turns, at_first, "version 1's turns, on the same document");
    assert_eq!(versions(&mut vault, document), [(1, Some(first.batch), 2)]);
    let again = import(&mut vault, source, 4);
    assert_eq!((again.grown, documents_of(&mut vault, again.batch)), (1, vec![document]), "grown again");
}

/// The erase of a document that grew takes the words of every version: no row holds a word of its first version or
/// of its last after the erase, with the body switched off.
#[test]
fn the_erase_of_a_grown_document_takes_the_words_of_every_version() {
    let mut vault = installed();
    let source = attach(&mut vault, Adapter::Shipped(Format::ClaudeCodeLog), false);
    let first = import(&mut vault, source, 2);
    let document = documents_of(&mut vault, first.batch)[0];
    import(&mut vault, source, 6);
    let holding = |vault: &mut Vault, words: &[u8]| {
        let tables = vault.tables_holding(words);
        vault.reopen();
        tables
    };
    assert!(!holding(&mut vault, b"every berth named").is_empty() && !holding(&mut vault, b"The pilot boards").is_empty(), "both versions' words stand before the erase");
    proofs_host::done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &pack_source_import::PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    vault.erase(&core_pack_api::rows::store::RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, document), home());
    assert_eq!((holding(&mut vault, b"every berth named"), holding(&mut vault, b"The pilot boards")), (Vec::<String>::new(), Vec::<String>::new()), "no row holds a word of either version");
}

/// One run of a standing source that gives only another session: the live session's document is retracted.
fn import_other(vault: &mut Vault, source: Id) -> Ran {
    run(vault, source, session_log(&LIVE[..2]).replace("\"s-1\"", "\"s-2\"").as_bytes(), Some("s-2"))
}

/// The undo of a batch that only brought a grown document back from the archive grows nothing back: after a
/// retraction undone, the row names that batch with the grow's version before it, and the undo still archives the
/// document whole (its versions and turns stand), never cuts it. The fact "this batch grew it" is the row's.
#[test]
fn undoing_a_batch_that_brought_a_grown_document_back_archives_it_and_cuts_nothing() {
    let mut vault = installed();
    let source = attach(&mut vault, Adapter::Shipped(Format::ClaudeCodeLog), true);
    let first = import(&mut vault, source, 2);
    let document = documents_of(&mut vault, first.batch)[0];
    let grown = import(&mut vault, source, 4);
    assert_eq!(grown.grown, 1);
    import_other(&mut vault, source);
    let back = import(&mut vault, source, 4);
    assert_eq!((back.counts.landed, back.grown, documents_of(&mut vault, back.batch)), (1, 0, vec![document]), "back from the archive");
    let retracted = import_other(&mut vault, source);
    let _: Undone = vault.owner(verbs::BATCH_UNDO, &BatchNamed { batch: retracted.batch }, home());
    assert_eq!(turns(&mut vault, document).turns.len(), 4, "the retraction undone: the grown document stands");
    let undone: Undone = vault.owner(verbs::BATCH_UNDO, &BatchNamed { batch: back.batch }, home());
    assert_eq!(undone.archived, 1, "the batch that brought it back: archived, not cut");
    let again = import(&mut vault, source, 4);
    assert_eq!((again.counts.landed, again.grown), (1, 0), "the four turns come back from the archive: nothing was cut");
    assert_eq!(turns(&mut vault, document).turns.len(), 4);
    assert_eq!(versions(&mut vault, document), [(1, Some(first.batch), 2), (2, Some(grown.batch), 4)]);
}

/// The undo of a grow never overwrites a person's later edit: the document a person edited after the batch grew it
/// stays as he left it, and the undo says so (`Undone::kept_edited`), as a run that finds an edit grows nothing.
#[test]
fn undoing_a_grow_leaves_a_document_a_person_edited_since_and_says_so() {
    use core_gate::core_body::part_a::memory::{EDIT_DOCUMENT, EditDocumentInput};
    use core_pack_api::rows::memory::{EntityId, Source};
    let mut vault = installed();
    let source = attach(&mut vault, Adapter::Shipped(Format::ClaudeCodeLog), false);
    let first = import(&mut vault, source, 2);
    let document = documents_of(&mut vault, first.batch)[0];
    let grown = import(&mut vault, source, 4);
    let edit = EditDocumentInput { entity: EntityId(document), offset: 0, remove: 0, insert: "Checked by hand. ".into(), source: Source::UserStated, written_from: Vec::new() };
    let frame = core_pack_api::ActInput { place: Some(home()), args: postcard::to_allocvec(&edit).expect("plain data"), ..core_pack_api::ActInput::default() };
    proofs_host::done(vault.owner_frame(EDIT_DOCUMENT, frame, home()), &EDIT_DOCUMENT);
    let undone: Undone = vault.owner(verbs::BATCH_UNDO, &BatchNamed { batch: grown.batch }, home());
    assert!(crate::fixtures::document(&mut vault, document).text.starts_with("Checked by hand."), "the person's edit stands");
    assert_eq!(turns(&mut vault, document).turns.len(), 4, "the grown turns stand");
    assert_eq!(undone.kept_edited, [document], "the undo says which document it left");
}
