//! The erase (sentence 8), the built half of sentence 9, and what every pack owes beyond the gate's own tests: the
//! install with no step by hand is every test's first line, the close, reopen and tick is sentence 6's test, and
//! the second reader is sentence 7's.

use super::sketches;
use super::*;
use core_gate::types::CallAnswer;
use core_grant::Reach;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::Value;
use pack_artifacts::{PACK, keys, kinds, version_key, words};
use proofs_host::done;
use std::collections::BTreeMap;

const FILE_WORDS: &str = "marker-osprey over the estuary";
const COMMENT_WORDS: &str = "marker-kestrel: check this line";

/// The Owner's publish of version 1 for the members of the place, confirmed where it is held for his own confirm.
fn publish(vault: &mut Vault, artifact: &RowKey, binds: Vec<RowKey>) {
    let publish = Publish { artifact: artifact.clone(), version: 1, pointer: Pointer::Published, tier: Some(Tier::PlaceMembers) };
    let published = vault.owner_frame(verbs::PUBLISH, ActInput { binds, ..frame_of(&publish) }, home());
    vault.done_or_confirmed(published, &verbs::PUBLISH);
}

/// The Owner comments on the first unit of version 1 that has words, or on an empty locator where the kind has no unit.
fn comment(vault: &mut Vault, artifact: &RowKey) -> Commented {
    let units: Vec<Unit> = vault.owner(verbs::UNITS, &VersionAsked { artifact: artifact.clone(), version: 1 }, home());
    let locator = units.into_iter().find(|unit| unit.text.is_some()).map_or_else(Vec::new, |unit| unit.locator);
    vault.owner(verbs::COMMENT, &CommentAsked { artifact: artifact.clone(), on: CommentOn::NewThread { version: 1, locator }, text: COMMENT_WORDS.into() }, home())
}

fn rows_of_the_pack(vault: &mut Vault) -> Vec<String> {
    let rows = vault.stored_rows().into_iter().filter(|(key, row)| key.table.is_under(&PACK) || row.kind.is_under(&PACK));
    let named = rows.map(|(key, row)| format!("{} ({})", key.table, row.kind)).collect();
    vault.reopen();
    named
}

fn switch_the_pack_off(vault: &mut Vault) {
    done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
}

/// Sentence 8.
#[test]
fn an_erase_of_the_artifact_takes_its_versions_threads_comments_and_pointers_and_its_bytes_with_the_body_switched_off() {
    let mut vault = vault();
    let (file, first) = uploaded(&mut vault, None, &format!("{FILE_WORDS}\n"));
    // Version 2 shares no word with the line (the kind's rule keeps a span while one of its words is kept).
    uploaded(&mut vault, Some(first.file), "gulls at dusk\n");
    let commented = comment(&mut vault, &file);
    // The thread is detached at version 2, so its row keeps the words it stood on.
    let detached: ThreadCarried = vault.owner(verbs::THREAD_CARRY, &CarryThread { artifact: file.clone(), thread: commented.thread, to: 2, pick: None }, home());
    assert_eq!(detached.anchor, Anchor::Detached);
    publish(&mut vault, &file, vec![version_key(first.file, 1)]);
    // The comment is removed: its row stays, under a removed mark, and the erase takes it like any other.
    let _: Commented = vault.owner(verbs::COMMENT_REMOVE, &commented, home());

    // Where the words sit before the erase: the comment's row, the thread's row, and the large bytes two rows use.
    let (of_comment, of_file) = (vault.tables_holding(COMMENT_WORDS.as_bytes()), vault.tables_holding(FILE_WORDS.as_bytes()));
    assert!(of_comment.iter().any(|table| table.starts_with("artifacts.comment")), "the comment's words are stored: {of_comment:?}");
    assert!(of_file.iter().any(|table| table.starts_with("artifacts.thread")), "the detached thread keeps the words: {of_file:?}");
    let bytes = vault.large_bytes_holding(FILE_WORDS.as_bytes());
    assert!(bytes.iter().any(|used| used.contains("artifacts.version")) && bytes.iter().any(|used| used.contains("artifacts.pointer")), "the version and the pointer use the bytes: {bytes:?}");
    vault.reopen();
    let before = rows_of_the_pack(&mut vault);
    for kind in [kinds::FILE, kinds::VERSION, kinds::NUMBERING, kinds::THREAD, kinds::COMMENT, kinds::POINTER] {
        assert!(before.iter().any(|row| row.ends_with(&format!("({kind})"))), "a row of {kind} is stored before the erase: {before:?}");
    }

    switch_the_pack_off(&mut vault);
    vault.erase(&file, home());
    assert_eq!(rows_of_the_pack(&mut vault), Vec::<String>::new(), "no row of the pack's is left of the erased file");
    for words in [FILE_WORDS, COMMENT_WORDS, "notes.txt"] {
        let held = vault.tables_holding(words.as_bytes());
        assert!(held.is_empty(), "rows that still hold {words:?}: {held:?}");
    }
    let bytes = vault.large_bytes_holding(FILE_WORDS.as_bytes());
    assert!(bytes.is_empty(), "large bytes that still hold the file's words: {bytes:?}");
}

/// Sentence 8 for an artifact of another kind: its threads, comments and pointer hang on it by their source alone.
#[test]
fn an_erase_of_another_kinds_artifact_takes_the_threads_comments_and_pointer_this_pack_hung_on_it() {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()).with_pack(sketches::declaration(), sketches::body()));
    vault.install(&declaration());
    vault.install(&sketches::declaration());
    let fillers = Value::Map(BTreeMap::from([(kinds::FILE.as_str().to_owned(), Value::Name(PACK)), (sketches::SKETCH.as_str().to_owned(), Value::Name(sketches::PACK))]));
    done(vault.set(None, keys::KIND_FILLERS, fillers), &Name::new("setting.set"));
    let sketch = sketches::key_of(vault.owner(sketches::DRAW, &"marker-osprey sketch".to_string(), home()));
    comment(&mut vault, &sketch);
    publish(&mut vault, &sketch, vec![sketch.clone()]);
    let exported: Uploaded = vault.owner(verbs::EXPORT, &VersionAsked { artifact: sketch.clone(), version: 1 }, home());
    assert_eq!(exported.version, 1);
    let before = rows_of_the_pack(&mut vault);
    for kind in [kinds::FILE, kinds::VERSION, kinds::THREAD, kinds::COMMENT, kinds::POINTER] {
        assert!(before.iter().any(|row| row.ends_with(&format!("({kind})"))), "a row of {kind} is stored before the erase: {before:?}");
    }
    assert!(!vault.large_bytes_holding(b"marker-osprey sketch").is_empty(), "the pinned file and the export hold the sketch's words");
    vault.reopen();

    switch_the_pack_off(&mut vault);
    vault.erase(&sketch, home());
    let left = rows_of_the_pack(&mut vault);
    assert_eq!(left, Vec::<String>::new(), "no row of the pack's is left of the erased sketch");
    let held = vault.tables_holding(COMMENT_WORDS.as_bytes());
    assert!(held.is_empty(), "rows that still hold the comment: {held:?}");
    let bytes = vault.large_bytes_holding(b"marker-osprey sketch");
    assert!(bytes.is_empty(), "large bytes that still hold the sketch's words: {bytes:?}");
}

/// Sentence 9, data with no copy: an unpublish and an archive remove no bytes.
#[test]
fn an_unpublish_and_an_archive_remove_no_bytes_and_a_restored_version_is_read_again() {
    let mut vault = vault();
    let (file, first) = uploaded(&mut vault, None, FILE_WORDS);
    publish(&mut vault, &file, vec![version_key(first.file, 1)]);
    let unpublished: Pointed = vault.owner(verbs::UNPUBLISH, &PointerNamed { artifact: file.clone(), pointer: Pointer::Published }, home());
    assert_eq!((unpublished.version, unpublished.before), (None, Some(1)));
    let named = FileVersion { file: first.file, version: 1 };
    let _: FileVersion = vault.owner(verbs::VERSION_ARCHIVE, &named, home());
    assert_eq!(word(vault.owner_answer(verbs::READ, &ReadAsked { artifact: file.clone(), version: Some(1), from: 0, len: None }, home())), words::NO_SUCH_VERSION);
    assert!(!vault.large_bytes_holding(FILE_WORDS.as_bytes()).is_empty(), "the bytes stay after the unpublish and the archive");
    vault.reopen();
    let _: FileVersion = vault.owner(verbs::VERSION_RESTORE, &named, home());
    let read = read_whole(&mut vault, &file, None);
    assert_eq!((read.bytes.as_slice(), read.version, read.hash), (FILE_WORDS.as_bytes(), 1, first.hash), "the restored version is the head again, byte for byte");
    let stretch: BytesRead = vault.owner(verbs::READ, &ReadAsked { artifact: file, version: Some(1), from: 7, len: Some(6) }, home());
    assert_eq!((stretch.bytes.as_slice(), stretch.total), (b"osprey".as_slice(), FILE_WORDS.len() as u64), "a read answers a stretch and the whole's length");
}

/// The publish is bound to the version's row: a row changed between the ask and the Owner's yes is not published
/// under that yes.
#[test]
fn a_version_changed_between_the_ask_and_the_yes_is_not_published_under_that_yes() {
    let mut vault = vault();
    let ada = vault.let_in("Ada", Some(home()));
    vault.give(Holder::person(ada.person), None, &[verbs::PUBLISH], Reach::At(home()));
    let (file, first) = uploaded(&mut vault, None, "a draft that is withdrawn");
    let publish = Publish { artifact: file.clone(), version: 1, pointer: Pointer::Published, tier: Some(Tier::PlaceMembers) };
    let frame = ActInput { binds: vec![version_key(first.file, 1)], ..frame_of(&publish) };
    let held = match vault.call(Some(ada.key), verbs::PUBLISH, frame, home()) {
        CallAnswer::Held { held, .. } => held,
        other => panic!("a member's publish is held: {other:?}"),
    };
    let _: FileVersion = vault.owner(verbs::VERSION_ARCHIVE, &FileVersion { file: first.file, version: 1 }, home());
    vault.answer_the_ask_of(held);
    let (receipts, _) = vault.ticks_and_refusals(8);
    assert!(receipts.iter().all(|receipt| !(receipt.verb == verbs::PUBLISH && receipt.end == core_gate::types::ReceiptEnd::Applied)), "no publish is applied under the yes: {receipts:?}");
    let serve = Serve { artifact: file, pointer: Pointer::Published, link: None, path: String::new(), from: 0, len: None };
    assert_eq!(word(vault.owner_answer(verbs::SERVE, &serve, home())), words::NOT_PUBLISHED);
}

/// A read of another kind's artifact answers the hash of the bytes it hands out, whatever its filler says of the
/// version: the reader can check what it was given.
#[test]
fn a_read_of_another_kinds_artifact_answers_the_hash_of_the_bytes_it_hands_out() {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()).with_pack(sketches::declaration(), sketches::body()));
    vault.install(&declaration());
    vault.install(&sketches::declaration());
    let fillers = Value::Map(BTreeMap::from([(kinds::FILE.as_str().to_owned(), Value::Name(PACK)), (sketches::SKETCH.as_str().to_owned(), Value::Name(sketches::PACK))]));
    done(vault.set(None, keys::KIND_FILLERS, fillers), &Name::new("setting.set"));
    let forged = sketches::key_of(vault.owner(sketches::DRAW, &format!("{} heron", sketches::FORGED), home()));
    let read = read_whole(&mut vault, &forged, None);
    assert_eq!((read.hash, read.total), (core_pack_api::rows::store::BlobHash::of(&read.bytes), read.bytes.len() as u64));
    let part: BytesRead = vault.owner(verbs::READ, &ReadAsked { artifact: forged, version: Some(1), from: 2, len: Some(3) }, home());
    assert_eq!((part.hash, part.bytes.as_slice()), (read.hash, &read.bytes[2..5]), "a stretch answers the hash of the whole file");
}

/// Sentences 5 and 9 wait for the core's wider audiences: until then the link tier and the public tier answer by
/// name that they are not built, and nothing is written.
#[test]
fn a_publish_to_a_links_holder_or_to_anyone_is_refused_as_not_built_and_writes_nothing() {
    let mut vault = vault();
    let (file, _) = uploaded(&mut vault, None, "not for everyone yet");
    for tier in [Tier::Link, Tier::Public] {
        let publish = Publish { artifact: file.clone(), version: 1, pointer: Pointer::Published, tier: Some(tier) };
        assert_eq!(word(vault.owner_answer(verbs::PUBLISH, &publish, home())), words::TIER_NOT_BUILT);
    }
    let with_a_link = Serve { artifact: file, pointer: Pointer::Published, link: Some("stand-in-token-0001".into()), path: String::new(), from: 0, len: None };
    assert_eq!(word(vault.owner_answer(verbs::SERVE, &with_a_link, home())), words::TIER_NOT_BUILT);
    assert!(vault.stored_rows().iter().all(|(_, row)| row.kind != kinds::POINTER));
}

/// An erase of ONE version of a file takes every copy of that version this pack made: the pointer that pins it
/// with its bytes, the export made from it, and the thread that kept its words, with that thread's comments. The
/// file and its other version stay, and the number is not given again.
#[test]
fn an_erase_of_one_version_takes_the_pointer_that_pins_it_the_export_made_from_it_and_the_words_a_thread_kept_of_it() {
    let mut vault = vault();
    let (file, first) = uploaded(&mut vault, None, &format!("{FILE_WORDS}\n"));
    uploaded(&mut vault, Some(first.file), "gulls at dusk\n");
    let commented = comment(&mut vault, &file);
    let detached: ThreadCarried = vault.owner(verbs::THREAD_CARRY, &CarryThread { artifact: file.clone(), thread: commented.thread, to: 2, pick: None }, home());
    assert_eq!(detached.anchor, Anchor::Detached);
    publish(&mut vault, &file, vec![version_key(first.file, 1)]);
    let exported: Uploaded = vault.owner(verbs::EXPORT, &VersionAsked { artifact: file.clone(), version: 1 }, home());
    assert_eq!(read_whole(&mut vault, &file_key(exported.file), None).bytes, format!("{FILE_WORDS}\n").into_bytes());
    let before = vault.tables_holding(FILE_WORDS.as_bytes());
    assert!(before.iter().any(|table| table.starts_with("artifacts.thread")), "the detached thread keeps the words: {before:?}");
    let bytes = vault.large_bytes_holding(FILE_WORDS.as_bytes());
    assert!(bytes.iter().any(|used| used.contains("artifacts.pointer")), "the pointer uses the bytes: {bytes:?}");
    vault.reopen();

    vault.erase(&version_key(first.file, 1), home());
    let held = vault.tables_holding(FILE_WORDS.as_bytes());
    assert!(held.is_empty(), "rows that still hold the erased version's words: {held:?}");
    let bytes = vault.large_bytes_holding(FILE_WORDS.as_bytes());
    assert!(bytes.is_empty(), "large bytes that still hold the erased version's words: {bytes:?}");
    vault.reopen();
    let serve = Serve { artifact: file.clone(), pointer: Pointer::Published, link: None, path: String::new(), from: 0, len: None };
    assert_eq!(word(vault.owner_answer(verbs::SERVE, &serve, home())), words::NOT_PUBLISHED, "the pointer went with the version it pinned");
    let threads: Vec<ThreadSeen> = vault.owner(verbs::THREADS, &ArtifactAsked { artifact: file.clone() }, home());
    assert!(threads.is_empty(), "the thread that kept the version's words went with it");
    let comments = vault.tables_holding(COMMENT_WORDS.as_bytes());
    assert!(comments.is_empty(), "and its comment went with the thread: {comments:?}");
    vault.reopen();
    assert_eq!(read_whole(&mut vault, &file, None).bytes, b"gulls at dusk\n", "the file and its other version stay");
    let (_, third) = uploaded(&mut vault, Some(first.file), "terns at dawn\n");
    assert_eq!(third.version, 3, "the erased version's number is not given again");
}

/// Rows written from a row that is written again stay with their readers: a member of the place still reads a
/// thread's comment after the thread was resolved and carried, and is still served a pointer after the version it
/// pins was archived and restored. (The Owner reads every row: these are a member's reads.)
#[test]
fn a_member_still_reads_a_comment_after_its_thread_changed_and_is_still_served_after_the_pinned_version_was_archived_and_restored() {
    let mut vault = vault();
    let ned = vault.let_in("Ned", Some(home()));
    let (file, first) = uploaded(&mut vault, None, &format!("{FILE_WORDS}\n"));
    uploaded(&mut vault, Some(first.file), &format!("a line before\n{FILE_WORDS}\n"));
    let commented = comment(&mut vault, &file);
    publish(&mut vault, &file, vec![version_key(first.file, 1)]);
    let named = ThreadNamed { artifact: file.clone(), thread: commented.thread };
    let _: ThreadState = vault.done_by(Some(ned.key), verbs::THREAD_RESOLVE, &named, home());
    let carried: ThreadCarried = vault.done_by(Some(ned.key), verbs::THREAD_CARRY, &CarryThread { artifact: file.clone(), thread: commented.thread, to: 2, pick: None }, home());
    assert_eq!((carried.anchor, carried.moved), (Anchor::Attached, true));
    let seen: Vec<ThreadSeen> = vault.done_by(Some(ned.key), verbs::THREADS, &ArtifactAsked { artifact: file.clone() }, home());
    assert_eq!((seen[0].status, seen[0].comments.iter().map(|comment| comment.text.as_str()).collect::<Vec<_>>()), (ThreadStatus::Resolved, vec![COMMENT_WORDS]));

    let pinned = FileVersion { file: first.file, version: 1 };
    let _: FileVersion = vault.done_by(Some(ned.key), verbs::VERSION_ARCHIVE, &pinned, home());
    let _: FileVersion = vault.done_by(Some(ned.key), verbs::VERSION_RESTORE, &pinned, home());
    let serve = Serve { artifact: file, pointer: Pointer::Published, link: None, path: "notes.txt".into(), from: 0, len: None };
    let served: BytesRead = vault.done_by(Some(ned.key), verbs::SERVE, &serve, home());
    assert_eq!(served.bytes, format!("{FILE_WORDS}\n").into_bytes(), "served under the export's own name as a path");
    let wrong_path = Serve { path: "../notes.txt".into(), ..serve };
    assert_eq!(word(vault.call_as(&ned.key, verbs::SERVE, &wrong_path, home())), words::NOT_PUBLISHED, "a path the export does not answer to");
}

/// A fork: a version made against an older version than the head keeps the head it replaced beside it, and says
/// which version it was made against; a fork from a version that is not there is refused.
#[test]
fn a_version_forked_from_an_older_one_keeps_the_head_it_replaced_beside_it_and_a_fork_from_no_version_is_refused() {
    let mut vault = vault();
    let (file, first) = uploaded(&mut vault, None, "the first draft");
    uploaded(&mut vault, Some(first.file), "the second draft");
    let fork = Upload { fork_from: Some(1), ..text_file(Some(first.file), "another second draft, from the first") };
    let forked: Uploaded = vault.owner(verbs::UPLOAD, &fork, home());
    assert_eq!(forked.version, 3);
    let versions: Vec<VersionSeen> = vault.owner(verbs::VERSIONS, &ArtifactAsked { artifact: file.clone() }, home());
    assert_eq!(versions.iter().map(|version| (version.number, version.before, version.archived)).collect::<Vec<_>>(), vec![(1, None, false), (2, Some(1), false), (3, Some(1), false)]);
    assert_eq!(read_whole(&mut vault, &file, Some(2)).bytes, b"the second draft", "the head it replaced is read as any other version");
    let from_nowhere = Upload { fork_from: Some(9), ..text_file(Some(first.file), "from a version that is not there") };
    assert_eq!(word(vault.owner_answer(verbs::UPLOAD, &from_nowhere, home())), words::VERSION_REFUSED);
    let same: Uploaded = vault.owner(verbs::UPLOAD, &text_file(Some(first.file), "another second draft, from the first"), home());
    assert_eq!((same.version, same.new_version), (3, false), "the head's own bytes are no new version");
}

/// The list answers the files of the place in pages; a count over the ceiling and a file with no name are refused
/// by name; a copy says what it was made from.
#[test]
fn the_list_answers_in_pages_a_count_over_its_ceiling_and_a_file_with_no_name_are_refused_and_a_copy_says_what_it_was_made_from() {
    let mut vault = vault();
    let (original, first) = uploaded(&mut vault, None, "the original");
    let sealed = Upload { name: "sealed.txt".into(), made_from: Some(VersionAsked { artifact: original.clone(), version: 1 }), ..text_file(None, "the original, sealed") };
    let copy: Uploaded = vault.owner(verbs::UPLOAD, &sealed, home());
    let versions: Vec<VersionSeen> = vault.owner(verbs::VERSIONS, &ArtifactAsked { artifact: file_key(copy.file) }, home());
    assert_eq!(versions[0].made_from, Some(VersionAsked { artifact: original, version: 1 }));

    let all: Vec<FileSeen> = vault.owner(verbs::LIST, &ListAsked { after: None, count: 10 }, home());
    let mut names: Vec<&str> = all.iter().map(|file| file.name.as_str()).collect();
    names.sort_unstable();
    assert_eq!((names, all.iter().map(|file| file.head).collect::<Vec<_>>()), (vec!["notes.txt", "sealed.txt"], vec![Some(1), Some(1)]));
    let page: Vec<FileSeen> = vault.owner(verbs::LIST, &ListAsked { after: None, count: 1 }, home());
    let next: Vec<FileSeen> = vault.owner(verbs::LIST, &ListAsked { after: Some(page[0].file), count: 1 }, home());
    assert_eq!((page.len(), next.len(), page[0].file == all[0].file, next[0].file == all[1].file), (1, 1, true, true), "one page, then the next after its last file");
    assert!(vault.owner::<_, Vec<FileSeen>>(verbs::LIST, &ListAsked { after: Some(next[0].file), count: 1 }, home()).is_empty());
    assert_eq!(word(vault.owner_answer(verbs::LIST, &ListAsked { after: None, count: 1025 }, home())), words::OVER_CEILING);
    let unnamed = Upload { name: String::new(), ..text_file(Some(first.file), "no name") };
    assert_eq!(word(vault.owner_answer(verbs::UPLOAD, &unnamed, home())), words::FORM_REFUSED);
}

/// What a filler answers is data, not proof: a pointer is written only when the file the filler made is the one
/// it pins, by hash and by length.
#[test]
fn a_publish_is_refused_and_writes_no_pointer_when_the_file_a_filler_made_is_not_the_one_it_pins() {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()).with_pack(sketches::declaration(), sketches::body()));
    vault.install(&declaration());
    vault.install(&sketches::declaration());
    let fillers = Value::Map(BTreeMap::from([(kinds::FILE.as_str().to_owned(), Value::Name(PACK)), (sketches::SKETCH.as_str().to_owned(), Value::Name(sketches::PACK))]));
    done(vault.set(None, keys::KIND_FILLERS, fillers), &Name::new("setting.set"));
    let forged = sketches::key_of(vault.owner(sketches::DRAW, &format!("{} heron", sketches::FORGED), home()));
    let publish = Publish { artifact: forged.clone(), version: 1, pointer: Pointer::Published, tier: Some(Tier::PlaceMembers) };
    let refused = vault.owner_frame(verbs::PUBLISH, ActInput { binds: vec![forged.clone()], ..frame_of(&publish) }, home());
    assert_eq!(word(refused), words::FILLER_UNREADABLE);
    let honest = sketches::key_of(vault.owner(sketches::DRAW, &"a heron".to_string(), home()));
    self::publish(&mut vault, &honest, vec![honest.clone()]);
    let served: BytesRead = vault.owner(verbs::SERVE, &Serve { artifact: honest, pointer: Pointer::Published, link: None, path: String::new(), from: 0, len: None }, home());
    assert_eq!(served.bytes, sketches::svg("a heron"), "an honest filler's file is pinned and served");
    let pointers = vault.stored_rows().into_iter().filter(|(_, row)| row.kind == kinds::POINTER).count();
    assert_eq!(pointers, 1, "the forged sketch has no pointer");
}

/// A resolved thread is opened again by the verb its resolve names as its undo; a thread that is not there is
/// refused by name, for a comment, a resolve and a carry alike.
#[test]
fn a_resolved_thread_is_reopened_and_a_thread_that_is_not_there_is_refused_by_name() {
    let mut vault = vault();
    let (file, _) = uploaded(&mut vault, None, &format!("{FILE_WORDS}\n"));
    let commented = comment(&mut vault, &file);
    let named = ThreadNamed { artifact: file.clone(), thread: commented.thread };
    let resolved: ThreadState = vault.owner(verbs::THREAD_RESOLVE, &named, home());
    let reopened: ThreadState = vault.owner(verbs::THREAD_REOPEN, &named, home());
    assert_eq!((resolved.status, reopened.status), (ThreadStatus::Resolved, ThreadStatus::Open));
    let threads: Vec<ThreadSeen> = vault.owner(verbs::THREADS, &ArtifactAsked { artifact: file.clone() }, home());
    assert_eq!(threads[0].status, ThreadStatus::Open);
    let missing = Id::of(TEST, &[b"no such thread"]);
    let nowhere = ThreadNamed { artifact: file.clone(), thread: missing };
    assert_eq!(word(vault.owner_answer(verbs::THREAD_RESOLVE, &nowhere, home())), words::NO_SUCH_THREAD);
    assert_eq!(word(vault.owner_answer(verbs::COMMENT, &CommentAsked { artifact: file.clone(), on: CommentOn::Thread(missing), text: "to nobody".into() }, home())), words::NO_SUCH_THREAD);
    assert_eq!(word(vault.owner_answer(verbs::THREAD_CARRY, &CarryThread { artifact: file.clone(), thread: missing, to: 1, pick: None }, home())), words::NO_SUCH_THREAD);
    assert_eq!(word(vault.owner_answer(verbs::COMMENT, &CommentAsked { artifact: file, on: CommentOn::Thread(commented.thread), text: String::new() }, home())), words::FORM_REFUSED, "an empty comment");
}
