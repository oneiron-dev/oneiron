//! The sentences of the pack's gate, one test each, named as the sentence.

use super::sketches;
use super::*;
use core_gate::types::{CallAnswer, CallId, CallReq, ReceiptEnd};
use core_grant::Reach;
use core_pack_api::Audience;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::Value;
use pack_artifacts::{PACK, keys, kinds, pointer_key, tables, version_key, words};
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

    let again: Uploaded = vault.owner(verbs::EXPORT, &VersionAsked { artifact: file, version: 1 }, home());
    assert_eq!((again.file, again.version, again.new_version), (of_file.file, 1, false), "the same version exported again is the same file and no new version");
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

/// The rows whose content goes into a publish of a file's version: the version's, the artifact's and the pointer's.
fn rows_of_the_publish(publish: &Publish, file: Id) -> Vec<RowKey> {
    vec![version_key(file, publish.version), publish.artifact.clone(), pointer_key(&publish.artifact, publish.pointer)]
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
    // The call names the one reader in its frame, and every row its request is made from.
    let frame = ActInput { audience: vec![Audience::Person(ben.person.0)], binds: rows_of_the_publish(&publish, up.file), ..frame_of(&publish) };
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
    // audience may see. The ask is held and shows each named row as a row not there, so it tells nothing of them;
    // after the yes the narrowed act is not shown the artifact and ends refused: no pointer is written.
    let dee = vault.let_in("Dee", Some(elsewhere()));
    let preview = Publish { pointer: Pointer::Preview, ..publish.clone() };
    let to_dee = ActInput { audience: vec![Audience::Person(dee.person.0)], binds: rows_of_the_publish(&preview, up.file), ..frame_of(&preview) };
    let held_for_dee = match vault.call(Some(ada.key), verbs::PUBLISH, to_dee, home()) {
        CallAnswer::Held { held, .. } => held,
        other => panic!("a publish to a reader outside the artifact's scope is held as an outbound send: {other:?}"),
    };
    assert!(vault.open_asks().iter().all(|ask| ask.named.iter().all(|row| row.shown.is_none())), "the ask tells nothing of a row the audience may not see");
    vault.answer_the_ask_of(held_for_dee);
    let (receipts, _) = vault.ticks_and_refusals(8);
    let ended = |end: ReceiptEnd| receipts.iter().filter(|receipt| receipt.verb == verbs::PUBLISH && receipt.end == end).count();
    assert_eq!((ended(ReceiptEnd::Applied), ended(ReceiptEnd::Refused)), (0, 1), "after the yes the publish is not shown the artifact: {receipts:?}");
    assert!(receipts.iter().any(|receipt| receipt.verb == verbs::PUBLISH && receipt.word == Some(words::NO_SUCH_ARTIFACT)), "{receipts:?}");
    assert!(vault.open_asks().is_empty(), "the yes closed the ask");
    assert_eq!(word(vault.call_as(&ada.key, verbs::SERVE, &Serve { pointer: Pointer::Preview, ..serve_of(&file) }, home())), words::NOT_PUBLISHED, "no preview pointer stands");
    assert_eq!(word(vault.call_as(&dee.key, verbs::SERVE, &serve_of(&file), elsewhere())), words::NOT_PUBLISHED, "and a pointer is not served outside its place");

    // A repoint of a pointer that names people names the same people in its frame, or it is refused.
    let unnamed = Repoint { artifact: file.clone(), pointer: Pointer::Published, expected: 1, version: 1 };
    assert_eq!(word(vault.owner_answer(verbs::REPOINT, &unnamed, home())), words::FORM_REFUSED);

    // Ada holds the unpublish by a Grant that names it, under no role: the default policy asks the Owner for it too.
    let unpublished = vault.call_as(&ada.key, verbs::UNPUBLISH, &PointerNamed { artifact: file.clone(), pointer: Pointer::Published }, home());
    vault.done_or_confirmed(unpublished, &verbs::UNPUBLISH);
    assert_eq!(word(vault.call_as(&ben.key, verbs::SERVE, &serve_of(&file), home())), words::NOT_PUBLISHED, "after the unpublish the next serve finds no pointer");
    assert_eq!(read_whole(&mut vault, &file, Some(1)).bytes, b"the plan, as published", "an unpublish removes the pointer and no bytes");
    assert!(vault.stored_rows().iter().all(|(key, _)| key.table != tables::POINTER), "no pointer row stays");
}

/// The Owner's own publish of one version at the tier of the place's members: by the shipped table it goes with no
/// ask, and where it is held for his own confirm he confirms it.
fn publish_for_the_place(vault: &mut Vault, file: Id, version: u64) {
    let publish = Publish { artifact: file_key(file), version, pointer: Pointer::Published, tier: Some(Tier::PlaceMembers) };
    let published = vault.owner_frame(verbs::PUBLISH, ActInput { binds: rows_of_the_publish(&publish, file), ..frame_of(&publish) }, home());
    vault.done_or_confirmed(published, &verbs::PUBLISH);
}

/// Sentence 6.
#[test]
fn after_a_close_a_reopen_and_a_tick_the_pointer_names_the_same_version_and_a_repoint_that_expects_the_old_value_lands_once() {
    let mut vault = vault();
    let (file, first) = uploaded(&mut vault, None, "first draft");
    uploaded(&mut vault, Some(first.file), "second draft");
    publish_for_the_place(&mut vault, first.file, 1);
    vault.close();
    vault.reopen();
    vault.ticks(2);
    let served: BytesRead = vault.owner(verbs::SERVE, &serve_of(&file), home());
    assert_eq!((served.version, served.bytes.as_slice()), (1, b"first draft".as_slice()), "the pointer names the same version after the reopen");

    let repoint = Repoint { artifact: file.clone(), pointer: Pointer::Published, expected: 1, version: 2 };
    let moved = vault.owner_frame(verbs::REPOINT, ActInput { binds: vec![version_key(first.file, 2), pointer_key(&file, Pointer::Published)], ..frame_of(&repoint) }, home());
    vault.done_or_confirmed(moved, &verbs::REPOINT);
    // A second caller who read the pointer at version 1 and asks for the same move: it does not land again.
    let late = vault.let_in("Late", Some(home()));
    vault.give(Holder::person(late.person), None, &[verbs::REPOINT], Reach::At(home()));
    let again = vault.call(Some(late.key), verbs::REPOINT, ActInput { binds: vec![version_key(first.file, 2), pointer_key(&file, Pointer::Published)], ..frame_of(&repoint) }, home());
    let refused_or_held = match again {
        CallAnswer::Held { held, .. } => {
            vault.answer_the_ask_of(held);
            let (receipts, _) = vault.ticks_and_refusals(8);
            receipts.into_iter().find(|receipt| receipt.verb == verbs::REPOINT && receipt.actor.person_id() == Some(late.person.0)).and_then(|receipt| receipt.word)
        }
        other => Some(word(other)),
    };
    assert_eq!(refused_or_held, Some(words::POINTER_MOVED), "the pointer no longer names the version expected");
    let served: BytesRead = vault.owner(verbs::SERVE, &serve_of(&file), home());
    assert_eq!((served.version, served.bytes.as_slice()), (2, b"second draft".as_slice()));
    let pointers = vault.stored_rows().into_iter().filter(|(key, _)| key.table == tables::POINTER).count();
    assert_eq!(pointers, 1, "one pointer, moved once");
}

/// Sentence 7.
#[test]
fn a_reader_who_may_not_read_the_artifacts_place_gets_nothing_from_the_list_the_versions_the_read_and_the_threads_and_a_private_pointer_is_served_to_its_owner_alone() {
    let mut vault = vault();
    let (file, up) = uploaded(&mut vault, None, &format!("{HERON}\n"));
    let at = locator_of(&mut vault, &file, 1, HERON);
    let _: Commented = vault.owner(verbs::COMMENT, &CommentAsked { artifact: file.clone(), on: CommentOn::NewThread { version: 1, locator: at }, text: "a comment for the place".into() }, home());
    let private = Publish { artifact: file.clone(), version: 1, pointer: Pointer::Published, tier: Some(Tier::Private) };
    let published = vault.owner_frame(verbs::PUBLISH, ActInput { binds: rows_of_the_publish(&private, up.file), ..frame_of(&private) }, home());
    vault.done_or_confirmed(published, &verbs::PUBLISH);

    let (asked, version, read, list) = (ArtifactAsked { artifact: file.clone() }, VersionAsked { artifact: file.clone(), version: 1 }, ReadAsked { artifact: file.clone(), version: None, from: 0, len: None }, ListAsked { after: None, count: 10 });
    // The things are there for a reader of the place: Ned, a member at the artifact's place.
    let ned = vault.let_in("Ned", Some(home()));
    assert_eq!(vault.done_by::<_, Vec<FileSeen>>(Some(ned.key), verbs::LIST, &list, home()).len(), 1);
    assert_eq!(vault.done_by::<_, Vec<VersionSeen>>(Some(ned.key), verbs::VERSIONS, &asked, home()).len(), 1);
    assert_eq!(vault.done_by::<_, Vec<ThreadSeen>>(Some(ned.key), verbs::THREADS, &asked, home())[0].comments[0].text, "a comment for the place");
    assert_eq!(vault.done_by::<_, BytesRead>(Some(ned.key), verbs::READ, &read, home()).bytes, format!("{HERON}\n").into_bytes());

    // Gus holds no Grant; Mia holds the pack's powers at another place.
    let (gus, mia) = (vault.let_in("Gus", None), vault.let_in("Mia", Some(elsewhere())));
    let missing_power = Name::new("grant.missing_power");
    for key in [&gus.key, &mia.key] {
        assert_eq!(word(vault.call_as(key, verbs::LIST, &list, home())), missing_power);
        assert_eq!(word(vault.call_as(key, verbs::VERSIONS, &asked, home())), missing_power);
        assert_eq!(word(vault.call_as(key, verbs::READ, &read, home())), missing_power);
        assert_eq!(word(vault.call_as(key, verbs::UNITS, &version, home())), missing_power);
        assert_eq!(word(vault.call_as(key, verbs::THREADS, &asked, home())), missing_power);
        assert_eq!(word(vault.call_as(key, verbs::SERVE, &serve_of(&file), home())), missing_power);
    }
    assert_eq!(vault.done_by::<_, Vec<FileSeen>>(Some(mia.key), verbs::LIST, &list, elsewhere()), Vec::new(), "with the power at her own place she lists no file of this one");
    assert_eq!(word(vault.call_as(&mia.key, verbs::VERSIONS, &asked, elsewhere())), words::NO_SUCH_ARTIFACT);
    assert_eq!(word(vault.call_as(&mia.key, verbs::READ, &read, elsewhere())), words::NO_SUCH_ARTIFACT);
    assert_eq!(word(vault.call_as(&mia.key, verbs::UNITS, &version, elsewhere())), words::NO_SUCH_ARTIFACT);
    assert_eq!(word(vault.call_as(&mia.key, verbs::THREADS, &asked, elsewhere())), words::NO_SUCH_ARTIFACT);
    assert_eq!(word(vault.call_as(&mia.key, verbs::SERVE, &serve_of(&file), elsewhere())), words::NOT_PUBLISHED);

    // The private pointer: its owner is served; a reader of the place who is not its owner is not.
    assert_eq!(vault.owner::<_, BytesRead>(verbs::SERVE, &serve_of(&file), home()).bytes, format!("{HERON}\n").into_bytes());
    assert_eq!(word(vault.call_as(&ned.key, verbs::SERVE, &serve_of(&file), home())), words::NOT_PUBLISHED, "a private pointer is served to its owner alone");
}

/// Sentence 7, the owner-alone half against a name the caller hands in: who a call says it is for is the caller's
/// word. The Gate asks that holder's power too and proves nothing more of it, so the serve reads the proved actor.
#[test]
fn a_member_who_names_the_publisher_as_the_one_the_act_is_for_is_not_served_the_private_pointer() {
    let mut vault = Vault::open_hosted(Build::default().with_pack(declaration(), body()));
    vault.install(&declaration());
    let (file, up) = uploaded(&mut vault, None, "for the publisher alone");
    let private = Publish { artifact: file.clone(), version: 1, pointer: Pointer::Published, tier: Some(Tier::Private) };
    let published = vault.owner_frame(verbs::PUBLISH, ActInput { binds: rows_of_the_publish(&private, up.file), ..frame_of(&private) }, home());
    vault.done_or_confirmed(published, &verbs::PUBLISH);
    let owner = vault.host().gate().first_person().expect("a hosted vault has its first person");
    let ned = vault.let_in_by_account("Ned", Some(home()));
    let account = proofs_host::host_account("Ned");
    assert_eq!(word(vault.signed_in_to(account, ned, verbs::SERVE, &serve_of(&file), home())), words::NOT_PUBLISHED, "a member of the place is not the pointer's owner");

    // The same member, proved as himself, says the act is for the publisher.
    let call = CallId::of(&[b"artifacts gate tests: a serve said to be for the publisher"]);
    let challenge = vault.host().challenge(call);
    let presented = vault.host().gate().vouch_for_sign_in(&challenge, ned, account).expect("the hosted machine keeps its host's key");
    let for_another = CallReq { call, verb: verbs::SERVE, input: frame_of(&serve_of(&file)).encode(), presented, for_whom: Some(Holder::person(owner)), place: home() };
    assert_eq!(word(vault.host().call(for_another)), words::NOT_PUBLISHED, "a name the caller hands in proves no owner");
    assert_eq!(vault.owner::<_, BytesRead>(verbs::SERVE, &serve_of(&file), home()).bytes, b"for the publisher alone", "the proved owner is served");
}

/// The old comments were append-only: no act but an erase destroyed a person's words. A removed comment keeps its
/// row under a removed mark: no read and no briefing shows its words, and the restore, its declared undo, brings
/// them back.
#[test]
fn a_removed_comment_is_shown_to_no_read_keeps_its_row_and_is_brought_back_by_its_declared_undo() {
    const WORDS: &str = "the words a person wrote";
    let mut vault = vault();
    let (file, _) = uploaded(&mut vault, None, &format!("{HERON}\n"));
    let at = locator_of(&mut vault, &file, 1, HERON);
    let first: Commented = vault.owner(verbs::COMMENT, &CommentAsked { artifact: file.clone(), on: CommentOn::NewThread { version: 1, locator: at }, text: WORDS.into() }, home());
    let _: Commented = vault.owner(verbs::COMMENT_REMOVE, &first, home());
    assert!(threads(&mut vault, &file)[0].comments.is_empty(), "a removed comment is shown to no read");
    let kept = vault.tables_holding(WORDS.as_bytes());
    assert!(kept.iter().any(|table| table.starts_with("artifacts.comment")), "the words stay in the comment's row: {kept:?}");
    vault.reopen();
    let _: Commented = vault.owner(verbs::COMMENT_RESTORE, &first, home());
    assert_eq!(threads(&mut vault, &file)[0].comments.iter().map(|comment| (comment.comment, comment.text.as_str())).collect::<Vec<_>>(), [(first.comment, WORDS)], "the restore brings the same comment back");
    let declared = declaration();
    let undo_of = |verb: &Name| declared.verbs.iter().find(|decl| &decl.name == verb).and_then(|decl| match &decl.access {
        core_pack_api::Access::Write { undo, .. } => Some(undo.clone()),
        _ => None,
    });
    assert_eq!(undo_of(&verbs::COMMENT_REMOVE), Some(core_pack_api::Undo::ByVerb { verb: verbs::COMMENT_RESTORE }));
    assert_eq!(undo_of(&verbs::COMMENT_RESTORE), Some(core_pack_api::Undo::ByVerb { verb: verbs::COMMENT_REMOVE }));
}

/// What an upload says it was made from is checked: the artifact is shown to the act at its place and the version
/// stands, or the upload is refused and nothing is written. A version's lineage names no row its writer cannot read.
#[test]
fn an_upload_made_from_an_artifact_its_writer_may_not_read_or_from_a_version_that_does_not_stand_is_refused_and_writes_nothing() {
    let mut vault = vault();
    let other: Uploaded = vault.owner(verbs::UPLOAD, &text_file(None, "kept at another place"), elsewhere());
    let (file, _) = uploaded(&mut vault, None, "the original");
    let ned = vault.let_in("Ned", Some(home()));
    let copy_of = |artifact: RowKey, version| Upload { made_from: Some(VersionAsked { artifact, version }), ..text_file(None, "a copy that names its origin") };
    assert_eq!(word(vault.call_as(&ned.key, verbs::UPLOAD, &copy_of(file_key(other.file), 1), home())), words::NO_SUCH_ARTIFACT, "an artifact at a place the writer may not read");
    assert_eq!(word(vault.call_as(&ned.key, verbs::UPLOAD, &copy_of(file.clone(), 7), home())), words::NO_SUCH_VERSION, "a version that does not stand");
    let rows = vault.stored_rows();
    assert_eq!((rows.iter().filter(|(_, row)| row.kind == kinds::FILE).count(), rows.iter().filter(|(_, row)| row.kind == kinds::VERSION).count()), (2, 2), "nothing is written by a refused upload");
    vault.reopen();
    let copied: Uploaded = vault.done_by(Some(ned.key), verbs::UPLOAD, &copy_of(file.clone(), 1), home());
    let versions: Vec<VersionSeen> = vault.owner(verbs::VERSIONS, &ArtifactAsked { artifact: file_key(copied.file) }, home());
    assert_eq!(versions[0].made_from, Some(VersionAsked { artifact: file, version: 1 }), "a copy of a version its writer reads says so");
}

/// The Setting that names the filler of a kind decides which pack answers `pin` and `file`, so which bytes a publish
/// sends out: it is a risky key. The Owner changes it (sentence 2's test); a member of the place does not.
#[test]
fn the_setting_that_names_a_kinds_filler_is_risky_and_a_member_does_not_change_it() {
    let mut vault = vault();
    let ned = vault.let_in("Ned", Some(home()));
    // Ned holds the core's power to set a Setting, by a Grant that names no key.
    vault.give(Holder::person(ned.person), None, &[Name::new("setting.set")], Reach::At(core_vault::log::log_place()));
    let another = Value::Map(BTreeMap::from([(kinds::FILE.as_str().to_owned(), Value::Name(sketches::PACK))]));
    assert_eq!(word(vault.set(Some(ned.key), keys::KIND_FILLERS, another)), Name::new("setting.risky_needs_owner"));
}

/// A held repoint is made from two rows: the new version's, and the pointer's (its tier and its readers go on to
/// the new version). The call names both, so a pointer published again between the ask and the yes, here to more
/// readers, is not moved under that yes.
#[test]
fn a_pointer_published_again_between_the_ask_and_the_yes_is_not_moved_under_that_yes() {
    let mut vault = vault();
    let ada = vault.let_in("Ada", Some(home()));
    vault.give(Holder::person(ada.person), None, &[verbs::REPOINT], Reach::At(home()));
    let (file, first) = uploaded(&mut vault, None, "first draft");
    uploaded(&mut vault, Some(first.file), "second draft");
    let private = Publish { artifact: file.clone(), version: 1, pointer: Pointer::Published, tier: Some(Tier::Private) };
    let published = vault.owner_frame(verbs::PUBLISH, ActInput { binds: rows_of_the_publish(&private, first.file), ..frame_of(&private) }, home());
    vault.done_or_confirmed(published, &verbs::PUBLISH);

    let repoint = Repoint { artifact: file.clone(), pointer: Pointer::Published, expected: 1, version: 2 };
    let frame = ActInput { binds: vec![version_key(first.file, 2), pointer_key(&file, Pointer::Published)], ..frame_of(&repoint) };
    let held = match vault.call(Some(ada.key), verbs::REPOINT, frame, home()) {
        CallAnswer::Held { held, .. } => held,
        other => panic!("a member's repoint is held: {other:?}"),
    };
    // The Owner asked about a private pointer. Before the yes it is published to the place's members.
    publish_for_the_place(&mut vault, first.file, 1);
    vault.answer_the_ask_of(held);
    let (receipts, refusals) = vault.ticks_and_refusals(8);
    assert!(receipts.iter().all(|receipt| !(receipt.verb == verbs::REPOINT && receipt.end == ReceiptEnd::Applied)), "no repoint is applied under the yes: {receipts:?} {refusals:?}");
    let served: BytesRead = vault.owner(verbs::SERVE, &serve_of(&file), home());
    assert_eq!((served.version, served.bytes.as_slice()), (1, b"first draft".as_slice()), "the wider pointer still names version 1");
}

/// A restore carries a thread back by its exact stored address, never by a diff: the span shrank at version 2, and
/// at version 3, which holds version 1's bytes again, the thread stands on the whole line as it did at version 1.
#[test]
fn a_restore_of_an_earlier_versions_bytes_puts_a_thread_back_at_the_exact_address_it_held_there() {
    let mut vault = vault();
    let original = format!("alpha\n{HERON}\nomega\n");
    let (file, first) = uploaded(&mut vault, None, &original);
    uploaded(&mut vault, Some(first.file), "alpha\nthe heron stands\nomega\n");
    let (_, restored) = uploaded(&mut vault, Some(first.file), &original);
    assert_eq!((restored.version, restored.hash), (3, first.hash), "version 3 holds version 1's bytes");
    let at_1 = locator_of(&mut vault, &file, 1, HERON);
    let commented: Commented = vault.owner(verbs::COMMENT, &CommentAsked { artifact: file.clone(), on: CommentOn::NewThread { version: 1, locator: at_1.clone() }, text: "the whole line".into() }, home());
    let carry = |to| CarryThread { artifact: file.clone(), thread: commented.thread, to, pick: None };
    let shrunk: ThreadCarried = vault.owner(verbs::THREAD_CARRY, &carry(2), home());
    assert_eq!((shrunk.anchor, shrunk.moved), (Anchor::Attached, true), "a partial delete shrinks the span");
    let at_2 = threads(&mut vault, &file)[0].locator.clone();
    assert_eq!(at_2, locator_of(&mut vault, &file, 2, "the heron stands"));
    let back: ThreadCarried = vault.owner(verbs::THREAD_CARRY, &carry(3), home());
    assert_eq!((back.anchor, back.version, back.moved), (Anchor::Attached, 3, true));
    assert_eq!(threads(&mut vault, &file)[0].locator, at_1, "the address it held at version 1, not the shrunk span carried by a diff");
}

/// The briefing of a task made for a thread: one line that names the thread, then its comments in order, cut at
/// the Setting `artifacts.briefing.max_bytes`; a thread with no task has none.
#[test]
fn a_threads_briefing_names_the_thread_and_carries_its_comments_in_order_within_the_bound() {
    let mut vault = vault();
    let (file, _) = uploaded(&mut vault, None, &format!("{HERON}\n"));
    let at = locator_of(&mut vault, &file, 1, HERON);
    let first: Commented = vault.owner(verbs::COMMENT, &CommentAsked { artifact: file.clone(), on: CommentOn::NewThread { version: 1, locator: at }, text: "first: is it a heron?".into() }, home());
    let named = ThreadNamed { artifact: file.clone(), thread: first.thread };
    assert_eq!(word(vault.owner_answer(verbs::THREAD_BRIEF, &named, home())), words::FORM_REFUSED, "no task, no briefing");
    let _: Commented = vault.owner(verbs::COMMENT, &CommentAsked { artifact: file.clone(), on: CommentOn::Thread(first.thread), text: "second: an egret, I think".into() }, home());
    let task = Id::of(TEST, &[b"a task the caller made"]);
    let _: Assigned = vault.owner(verbs::THREAD_ASSIGN, &Assign { artifact: file.clone(), thread: first.thread, task: Some(task) }, home());
    let briefing: String = vault.owner(verbs::THREAD_BRIEF, &named, home());
    let (head, comments) = briefing.split_once('\n').expect("a head line, then the thread");
    assert!(head.contains(&first.thread.to_hex()) && head.contains(&task.to_hex()) && head.contains("@1 "), "{head}");
    assert_eq!(comments, "first: is it a heron?\nsecond: an egret, I think");
    proofs_host::done(vault.set(None, keys::BRIEFING_MAX_BYTES, Value::Int(head.len() as i64 + 1 + 5)), &Name::new("setting.set"));
    let cut: String = vault.owner(verbs::THREAD_BRIEF, &named, home());
    assert_eq!(cut, format!("{head}\nfirst"), "the briefing is cut at the bound");
    let _: Commented = vault.owner(verbs::COMMENT_REMOVE, &Commented { artifact: file.clone(), thread: first.thread, comment: first.comment }, home());
    assert_eq!(threads(&mut vault, &file)[0].comments.iter().map(|comment| comment.text.as_str()).collect::<Vec<_>>(), ["second: an egret, I think"], "a removed comment is gone");
}
