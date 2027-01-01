//! The erase (sentence 8), the built half of sentence 9, and what every pack owes beyond the gate's own tests: the
//! install with no step by hand is every test's first line, the close, reopen and tick is sentence 6's test, and
//! the second reader is sentence 7's.

use super::*;
use pack_artifacts::{PACK, kinds, version_key, words};
use proofs_host::done;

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
    let serve = Serve {
        artifact: file,
        pointer: Pointer::Published,
        link: None,
        path: "notes.txt".into(),
        from: 0,
        len: None,
        encoding: None,
        if_none_match: None,
    };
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
