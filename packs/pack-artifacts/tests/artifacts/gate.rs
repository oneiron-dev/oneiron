//! The sentences of the pack's gate, one test each, named as the sentence.

use super::sketches;
use super::*;
use core_gate::types::{CallAnswer, ReceiptEnd};
use core_grant::Reach;
use core_pack_api::Audience;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::Value;
use pack_artifacts::{PACK, keys, kinds, tables, version_key, words};
use std::collections::BTreeMap;

/// Sentence 1.
#[test]
fn an_upload_writes_one_file_and_version_1_a_second_upload_is_version_2_and_after_an_archive_of_2_a_third_gives_3_not_2_again() {
    let mut vault = vault();
    let (file, first) = uploaded(&mut vault, None, "one");
    assert_eq!((first.version, first.new_version), (1, true));
    let (_, second) = uploaded(&mut vault, Some(first.file), "two");
    assert_eq!((second.file, second.version), (first.file, 2));
    let archived: FileVersion = vault.owner(verbs::VERSION_ARCHIVE, &FileVersion { file: first.file, version: 2 }, home());
    assert_eq!(archived, FileVersion { file: first.file, version: 2 });
    let (_, third) = uploaded(&mut vault, Some(first.file), "three");
    assert_eq!(third.version, 3, "a number is never used twice");
    let versions: Vec<VersionSeen> = vault.owner(verbs::VERSIONS, &ArtifactAsked { artifact: file.clone() }, home());
    assert_eq!(versions.iter().map(|version| (version.number, version.archived, version.before)).collect::<Vec<_>>(), vec![(1, false, None), (2, true, Some(1)), (3, false, Some(1))]);
    assert_eq!(read_whole(&mut vault, &file, None).bytes, b"three", "the head is version 3");
    assert_eq!(word(vault.owner_answer(verbs::READ, &ReadAsked { artifact: file.clone(), version: Some(2), from: 0, len: None }, home())), words::NO_SUCH_VERSION, "an archived version is read by nobody");
    let rows = vault.stored_rows();
    assert_eq!(rows.iter().filter(|(_, row)| row.kind == kinds::FILE).count(), 1, "one file");
    assert_eq!(rows.iter().filter(|(_, row)| row.kind == kinds::VERSION).count(), 3, "three versions, the archived one kept");
}

/// Sentence 2.
#[test]
fn an_export_of_a_plain_file_and_of_a_test_kind_each_reach_their_own_filler_and_a_third_kind_answers_no_filler() {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()).with_pack(sketches::declaration(), sketches::body()));
    vault.install(&declaration());
    vault.install(&sketches::declaration());
    let fillers = Value::Map(BTreeMap::from([(kinds::FILE.as_str().to_owned(), Value::Name(PACK)), (sketches::SKETCH.as_str().to_owned(), Value::Name(sketches::PACK))]));
    proofs_host::done(vault.set(None, keys::KIND_FILLERS, fillers), &Name::new("setting.set"));
    let (file, _) = uploaded(&mut vault, None, "a plain file");
    let sketch = sketches::key_of(vault.owner(sketches::DRAW, &"a heron".to_string(), home()));
    let doodle = sketches::key_of(vault.owner(sketches::DOODLE_ONE, &"a scribble".to_string(), home()));

    let of_file: Uploaded = vault.owner(verbs::EXPORT, &VersionAsked { artifact: file.clone(), version: 1 }, home());
    let exported = read_whole(&mut vault, &file_key(of_file.file), None);
    assert_eq!((exported.bytes.as_slice(), exported.name.as_str()), (b"a plain file".as_slice(), "notes.txt"), "this pack's own entry made the file");

    let of_sketch: Uploaded = vault.owner(verbs::EXPORT, &VersionAsked { artifact: sketch.clone(), version: 1 }, home());
    let exported = read_whole(&mut vault, &file_key(of_sketch.file), None);
    assert_eq!((exported.bytes, exported.name.as_str()), (sketches::svg("a heron"), "sketch.svg"), "the sketches pack's entry made the file");
    let versions: Vec<VersionSeen> = vault.owner(verbs::VERSIONS, &ArtifactAsked { artifact: file_key(of_sketch.file) }, home());
    assert_eq!(versions[0].made_from, Some(VersionAsked { artifact: sketch, version: 1 }), "an export says what it was made from");

    assert_eq!(word(vault.owner_answer(verbs::EXPORT, &VersionAsked { artifact: doodle, version: 1 }, home())), words::NO_FILLER);
}

const HERON: &str = "the heron stands in the reeds";

/// The threads of an artifact, as the Owner reads them.
fn threads(vault: &mut Vault, artifact: &RowKey) -> Vec<ThreadSeen> {
    vault.owner(verbs::THREADS, &ArtifactAsked { artifact: artifact.clone() }, home())
}

/// The locator of the line that holds exactly `words` at one version, as `artifacts.units` answers it.
fn locator_of(vault: &mut Vault, artifact: &RowKey, version: u64, words: &str) -> Vec<u8> {
    let units: Vec<Unit> = vault.owner(verbs::UNITS, &VersionAsked { artifact: artifact.clone(), version }, home());
    units.into_iter().find(|unit| unit.text.as_deref() == Some(words)).expect("the line is a unit of that version").locator
}

/// Sentence 3.
#[test]
fn a_comment_on_a_unit_at_version_1_is_carried_at_2_where_the_unit_moved_and_detached_at_3_where_it_is_gone_with_its_text_and_its_task() {
    let mut vault = vault();
    let (file, first) = uploaded(&mut vault, None, &format!("alpha\n{HERON}\nomega\n"));
    uploaded(&mut vault, Some(first.file), &format!("zero\nalpha\n{HERON}\nomega\n"));
    // At version 3 the line is gone, and a line that only looks like it stands at another place. (A line edited
    // where it stands is another case: the kind's rule carries a span while most of its words are kept.)
    uploaded(&mut vault, Some(first.file), "zero\nthe heron stood in the weeds\nalpha\nomega\n");
    let at_1 = locator_of(&mut vault, &file, 1, HERON);
    let commented: Commented = vault.owner(verbs::COMMENT, &CommentAsked { artifact: file.clone(), on: CommentOn::NewThread { version: 1, locator: at_1.clone() }, text: "is it a heron or an egret?".into() }, home());
    let task = Id::of(TEST, &[b"a task the caller made"]);
    let assigned: Assigned = vault.owner(verbs::THREAD_ASSIGN, &Assign { artifact: file.clone(), thread: commented.thread, task: Some(task) }, home());
    assert_eq!(assigned, Assigned { thread: commented.thread, task: Some(task), before: None });

    let carry = |to| CarryThread { artifact: file.clone(), thread: commented.thread, to, pick: None };
    let at_two: ThreadCarried = vault.owner(verbs::THREAD_CARRY, &carry(2), home());
    assert_eq!(at_two, ThreadCarried { thread: commented.thread, version: 2, anchor: Anchor::Attached, moved: true, offers: 0 });
    let moved_to = locator_of(&mut vault, &file, 2, HERON);
    assert_ne!(moved_to, at_1, "the unit moved between the two versions");
    assert_eq!(threads(&mut vault, &file)[0].locator, moved_to, "the thread stands on the same words at version 2");

    let at_three: ThreadCarried = vault.owner(verbs::THREAD_CARRY, &carry(3), home());
    assert_eq!(at_three, ThreadCarried { thread: commented.thread, version: 3, anchor: Anchor::Detached, moved: false, offers: 0 }, "nothing is moved by a guess: the look-alike line is no offer");
    let [thread] = threads(&mut vault, &file).try_into().expect("one thread");
    assert_eq!((thread.anchor, thread.detached_text.as_deref(), thread.task, thread.version), (Anchor::Detached, Some(HERON), Some(task), 3), "detached with its text and its task");
    assert_eq!((thread.locator, thread.comments.len(), thread.comments[0].text.as_str()), (moved_to, 1, "is it a heron or an egret?"), "it keeps its last locator and its comment");

    // The carry back is the undo: at version 2 the words stand where they stood.
    let back: ThreadCarried = vault.owner(verbs::THREAD_CARRY, &carry(2), home());
    assert_eq!((back.anchor, back.version), (Anchor::Attached, 2));
}

/// Sentence 3, the other half of "a person is offered the places where the exact words stand": a detached thread is
/// put back only at a place it was offered.
#[test]
fn a_detached_thread_is_offered_the_places_where_its_exact_words_stand_and_is_put_back_only_at_one_of_them() {
    let mut vault = vault();
    let (file, first) = uploaded(&mut vault, None, &format!("alpha\n{HERON}\nomega\n"));
    // The line is rewritten, and its exact words stand again inside another line, further down.
    uploaded(&mut vault, Some(first.file), &format!("alpha\na bird was here\nomega\nshe wrote: {HERON}\n"));
    let at_1 = locator_of(&mut vault, &file, 1, HERON);
    let commented: Commented = vault.owner(verbs::COMMENT, &CommentAsked { artifact: file.clone(), on: CommentOn::NewThread { version: 1, locator: at_1 }, text: "keep this line".into() }, home());
    let carried: ThreadCarried = vault.owner(verbs::THREAD_CARRY, &CarryThread { artifact: file.clone(), thread: commented.thread, to: 2, pick: None }, home());
    assert_eq!((carried.anchor, carried.offers), (Anchor::Detached, 1));
    let offered = threads(&mut vault, &file)[0].offers[0].clone();
    let elsewhere = postcard::to_allocvec(&TextSpan { start: 0, end: 5 }).expect("plain data");
    let pick = |pick: Vec<u8>| CarryThread { artifact: file.clone(), thread: commented.thread, to: 2, pick: Some(pick) };
    assert_eq!(word(vault.owner_answer(verbs::THREAD_CARRY, &pick(elsewhere), home())), words::CARRY_REFUSED, "a place that was not offered is refused");
    let put_back: ThreadCarried = vault.owner(verbs::THREAD_CARRY, &pick(offered.clone()), home());
    assert_eq!((put_back.anchor, put_back.version, put_back.moved), (Anchor::Attached, 2, true));
    let [thread] = threads(&mut vault, &file).try_into().expect("one thread");
    assert_eq!((thread.locator, thread.detached_text, thread.offers.len()), (offered, None, 0));
}

fn serve_of(artifact: &RowKey) -> Serve {
    Serve { artifact: artifact.clone(), pointer: Pointer::Published, link: None, path: String::new(), from: 0, len: None }
}

/// Sentence 4.
#[test]
fn a_publish_to_one_named_person_is_held_as_an_outbound_send_until_admitted_that_reader_is_served_and_after_an_unpublish_the_next_serve_finds_no_pointer() {
    let mut vault = vault();
    let (ada, ben, cy) = (vault.let_in("Ada", Some(home())), vault.let_in("Ben", Some(home())), vault.let_in("Cy", Some(home())));
    vault.give(Holder::person(ada.person), None, &[verbs::PUBLISH, verbs::UNPUBLISH], Reach::At(home()));
    let up: Uploaded = vault.done_by(Some(ada.key), verbs::UPLOAD, &text_file(None, "the plan, as published"), home());
    let file = file_key(up.file);
    let publish = Publish { artifact: file.clone(), version: 1, pointer: Pointer::Published, tier: Some(Tier::Named) };
    // The call names the one reader in its frame, and the row its request is made from.
    let frame = ActInput { audience: vec![Audience::Person(ben.person.0)], binds: vec![version_key(up.file, 1)], ..frame_of(&publish) };
    let held = match vault.call(Some(ada.key), verbs::PUBLISH, frame, home()) {
        CallAnswer::Held { held, .. } => held,
        other => panic!("a member's publish is held as an outbound send: {other:?}"),
    };
    assert_eq!(word(vault.call_as(&ben.key, verbs::SERVE, &serve_of(&file), home())), words::NOT_PUBLISHED, "nothing is published before the Owner admits it");

    vault.answer_the_ask_of(held);
    let receipts = vault.ticks(8);
    assert_eq!(receipts.iter().filter(|receipt| receipt.verb == verbs::PUBLISH && receipt.end == ReceiptEnd::Applied).count(), 1, "one publish for one approval: {receipts:?}");
    let served: BytesRead = vault.done_by(Some(ben.key), verbs::SERVE, &serve_of(&file), home());
    assert_eq!((served.bytes.as_slice(), served.name.as_str(), served.media_type.as_str(), served.version, served.hash), (b"the plan, as published".as_slice(), "notes.txt", "text/plain", 1, up.hash));
    assert_eq!(word(vault.call_as(&cy.key, verbs::SERVE, &serve_of(&file), home())), words::NOT_PUBLISHED, "a reader the publish did not name is not served");
    // A reader whose scope does not admit the artifact cannot be named: the Gate narrows a publish to what its
    // audience may see, and refuses the ask.
    let dee = vault.let_in("Dee", Some(elsewhere()));
    let to_dee = ActInput { audience: vec![Audience::Person(dee.person.0)], binds: vec![version_key(up.file, 1)], ..frame_of(&Publish { pointer: Pointer::Preview, ..publish.clone() }) };
    assert_eq!(word(vault.call(Some(ada.key), verbs::PUBLISH, to_dee, home())), Name::new("gate.named_row_not_seen"), "a reader is shown only what their scope allows");
    assert_eq!(word(vault.call_as(&dee.key, verbs::SERVE, &serve_of(&file), elsewhere())), words::NOT_PUBLISHED, "and a pointer is not served outside its place");

    // Ada holds the unpublish by a Grant that names it, under no role: the default policy asks the Owner for it too.
    let unpublished = vault.call_as(&ada.key, verbs::UNPUBLISH, &PointerNamed { artifact: file.clone(), pointer: Pointer::Published }, home());
    vault.done_or_confirmed(unpublished, &verbs::UNPUBLISH);
    assert_eq!(word(vault.call_as(&ben.key, verbs::SERVE, &serve_of(&file), home())), words::NOT_PUBLISHED, "after the unpublish the next serve finds no pointer");
    assert_eq!(read_whole(&mut vault, &file, Some(1)).bytes, b"the plan, as published", "an unpublish removes the pointer and no bytes");
    assert!(vault.stored_rows().iter().all(|(key, _)| key.table != tables::POINTER), "no pointer row stays");
}
