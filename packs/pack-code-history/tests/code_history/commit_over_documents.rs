//! The commit over documents (since 0.2.0): a tree path names a file's document (`code.file`) by its entity;
//! `code.commit.record` reads each named file at its head and pins the version it read; `code.read` at the commit
//! reads the file back at that version, and `ReadWhat::Live` as it stands. The editor is the REAL pack `documents`.

use core_gate::core_body::part_a::memory as memory_verbs;
use core_gate::types::ReceiptEnd;
use core_pack_api::document::DocumentId;
use core_pack_api::rows::memory::{EntityBody, TABLE_ENTITY};
use core_pack_api::rows::store::RowKey;
use pack_code_history::{PACK, kinds, words};
use pack_document_editing::forms::{ForkArgs, Forked};

use super::document_door::{edit, file, vault_with_documents};
use super::*;

const MODE: u32 = 0o100_644;

/// A commit whose every path is a file document of the repository.
pub fn commit_documents(vault: &mut Vault, repository: Id, parent: Option<Id>, message: &str, of: &[(&str, DocumentId)]) -> Id {
    let named = of.iter().map(|(path, document)| FileNamed { path: (*path).to_owned(), file: document.entity.0, mode: MODE }).collect();
    let recorded: CommitRecorded = call(vault, verbs::COMMIT_RECORD, &CommitRecordArgs { repository, parent, message: message.into(), tree: TreeHanded::Documents { files: named, bytes: Vec::new() }, evidence: Vec::new() });
    recorded.commit
}

/// The text of the file document a commit's tree names for `path`, as it stands now.
fn live(vault: &mut Vault, repository: Id, at: Id, path: &str) -> String {
    match call(vault, verbs::READ, &ReadArgs { repository, at: At::Commit(at), what: ReadWhat::Live { path: path.into() } }) {
        ReadAnswer::File { bytes, total, .. } => {
            assert_eq!(bytes.len() as u64, total, "a live read is whole");
            String::from_utf8(bytes).expect("a document's text")
        }
        other => panic!("a file was asked for: {other:?}"),
    }
}

fn text_at(vault: &mut Vault, repository: Id, commit: Id, path: &str) -> String {
    String::from_utf8(file_at(vault, repository, commit, path)).expect("a document's text")
}

/// SENTENCE 1. Three files edited with the real `documents.edit`, a commit over them, edited again: `code.read` at
/// the commit gives EXACTLY the three committed versions, and a live read the later text; the commit's fold
/// verifies, and a later commit pins the later text while the first still reads its own.
#[test]
fn a_commit_over_three_edited_file_documents_pins_their_versions_so_a_read_at_the_commit_gives_exactly_the_committed_texts_and_a_live_read_the_later_ones() {
    let mut vault = vault_with_documents();
    let repository = repository(&mut vault);
    let paths = ["src/a.rs", "src/b.rs", "README.md"];
    let documents: Vec<DocumentId> = paths.iter().map(|path| file(&mut vault, repository, path, &format!("one {path}\n"))).collect();
    for document in &documents {
        edit(&mut vault, *document, 0, 3, "two");
    }
    let of: Vec<(&str, DocumentId)> = paths.iter().copied().zip(documents.iter().copied()).collect();
    let committed = commit_documents(&mut vault, repository, None, "three files", &of);
    for document in &documents {
        edit(&mut vault, *document, 0, 3, "three");
    }

    for path in paths {
        assert_eq!(text_at(&mut vault, repository, committed, path), format!("two {path}\n"), "the commit reads {path} at the version it pinned");
        assert_eq!(live(&mut vault, repository, committed, path), format!("three {path}\n"), "a live read of {path} gives the later text");
    }
    let (_, tree) = tree_at(&mut vault, repository, At::Commit(committed));
    let named: Vec<(String, Id)> = tree.iter().map(|(path, entry)| match entry {
        TreePath::Document { file, mode, .. } => {
            assert_eq!(*mode, MODE);
            (path.clone(), *file)
        }
        bytes => panic!("every path is a document: {bytes:?}"),
    }).collect();
    let mut expected: Vec<(String, Id)> = of.iter().map(|(path, document)| ((*path).to_owned(), document.entity.0)).collect();
    expected.sort();
    assert_eq!(named, expected, "the tree names each path's document by its entity");
    let verified: Verified = call(&mut vault, verbs::VERIFY, &VerifyArgs { repository, head: committed });
    assert_eq!(verified.commits, 1, "the tree of documents hashes again to its stored hash");

    let later = commit_documents(&mut vault, repository, Some(committed), "later", &of);
    for path in paths {
        assert_eq!(text_at(&mut vault, repository, later, path), format!("three {path}\n"), "a later commit pins the later text");
        assert_eq!(text_at(&mut vault, repository, committed, path), format!("two {path}\n"), "and the first still reads its own");
    }
    let diffs: Vec<PathDiff> = call(&mut vault, verbs::DIFF, &DiffArgs { repository, from: committed, to: later, path: Some("src/a.rs".into()) });
    assert_eq!(diffs.iter().map(|diff| diff.change).collect::<Vec<_>>(), vec![PathChange::Changed], "a diff reads both pins: {diffs:?}");
    // Edited and edited back: pinned at another version, the same text; a diff names no change.
    edit(&mut vault, documents[0], 0, 5, "four");
    edit(&mut vault, documents[0], 0, 4, "three");
    let again = commit_documents(&mut vault, repository, Some(later), "edited back", &of);
    let (_, pinned_later) = tree_at(&mut vault, repository, At::Commit(later));
    let (_, pinned_again) = tree_at(&mut vault, repository, At::Commit(again));
    assert_ne!(pinned_later.get("src/a.rs"), pinned_again.get("src/a.rs"), "the file was pinned at another version");
    let diffs: Vec<PathDiff> = call(&mut vault, verbs::DIFF, &DiffArgs { repository, from: later, to: again, path: None });
    assert_eq!(diffs, Vec::new(), "the same text at another pin is no change");
}

/// The doors around sentence 1: a version is pinned by the pack's own read, never named by a caller (a tree by
/// hashes that names a document is refused `code.invalid`), and a file of another repository is not there.
#[test]
fn a_tree_by_hashes_that_names_a_document_is_refused_a_file_of_another_repository_is_not_there_and_bytes_stand_beside_documents() {
    let mut vault = vault_with_documents();
    let repository = repository(&mut vault);
    let other = super::repository(&mut vault);
    let mine = file(&mut vault, repository, "src/a.rs", "mine\n");
    let theirs = file(&mut vault, other, "src/b.rs", "theirs\n");
    let committed = commit_documents(&mut vault, repository, None, "mine", &[("src/a.rs", mine)]);
    let (_, tree) = tree_at(&mut vault, repository, At::Commit(committed));
    let handed = CommitRecordArgs { repository, parent: Some(committed), message: "by hand".into(), tree: TreeHanded::Hashes(tree), evidence: Vec::new() };
    assert_eq!(word(asked(&mut vault, verbs::COMMIT_RECORD, &handed)), words::INVALID, "a pin named by a caller is refused");
    let named = FileNamed { path: "src/b.rs".into(), file: theirs.entity.0, mode: MODE };
    let foreign = CommitRecordArgs { repository, parent: Some(committed), message: "theirs".into(), tree: TreeHanded::Documents { files: vec![named], bytes: Vec::new() }, evidence: Vec::new() };
    assert_eq!(word(asked(&mut vault, verbs::COMMIT_RECORD, &foreign)), words::NOT_THERE, "another repository's file is not this one's");
    // Bytes beside a document in one tree: both are read back; a path named in both is refused.
    let named = FileNamed { path: "src/a.rs".into(), file: mine.entity.0, mode: MODE };
    let mixed = |bytes: &[(&str, &str)]| CommitRecordArgs { repository, parent: Some(committed), message: "mixed".into(), tree: TreeHanded::Documents { files: vec![named.clone()], bytes: files(bytes) }, evidence: Vec::new() };
    let recorded: CommitRecorded = call(&mut vault, verbs::COMMIT_RECORD, &mixed(&[("logo.bin", "\u{0}\u{1}bytes")]));
    assert_eq!(file_at(&mut vault, repository, recorded.commit, "logo.bin"), b"\x00\x01bytes", "the bytes beside the document");
    assert_eq!(text_at(&mut vault, repository, recorded.commit, "src/a.rs"), "mine\n", "the document beside the bytes");
    assert_eq!(word(asked(&mut vault, verbs::COMMIT_RECORD, &mixed(&[("src/a.rs", "twice")]))), words::INVALID, "a path is named once across both");
    let bytes_path = commit(&mut vault, repository, Some(committed), "bytes", &[("src/c.rs", "bytes\n")]);
    let live = ReadArgs { repository, at: At::Commit(bytes_path), what: ReadWhat::Live { path: "src/c.rs".into() } };
    assert_eq!(word(asked(&mut vault, verbs::READ, &live)), words::INVALID, "a path of bytes has no live text");
}

/// Every row of the pack's kinds, by kind, as stored.
fn kinds_stored(rows: &[(RowKey, core_pack_api::rows::store::Row)]) -> Vec<String> {
    rows.iter().filter(|(key, row)| key.table.is_under(&PACK) || row.kind.is_under(&PACK)).map(|(_, row)| row.kind.as_str().to_owned()).collect()
}

/// SENTENCE 7. The erase of ONE file: its document, its fork, the symbols read from it and their edges are gone IN
/// THE ERASE'S OWN COMMIT, with the body switched off: the store is scanned (every table and the
/// large bytes) right after the tick whose receipt is the erase's, before any reopen, for a marker in the file's
/// text, in its fork's text and in a symbol's name. Then `code.read` at the older commit answers
/// `code.version_missing` for that path and serves the rest. The older commit's tree row keeps the file's entity id
/// and the ids of the version's operations: no word of the text and no path (the scan proves it). The file's two
/// paths (it is renamed by a second commit) hold markers too: after the erase no stored row holds them and no answer
/// of `code.read`, `code.blame` or `code.diff` at either commit names them.
#[test]
fn an_erase_of_one_file_takes_its_document_its_fork_its_symbols_and_their_edges_in_the_erases_own_commit_and_an_older_commit_answers_version_missing_for_that_path_and_serves_the_rest() {
    let mut vault = vault_with_documents();
    let repository = repository(&mut vault);
    let (erased_path, renamed_path) = ("src/marker_godwit.rs", "src/marker_dunlin.rs");
    let erased = file(&mut vault, repository, erased_path, "pub fn marker_whimbrel() { marker_turnstone(); kept(); }\npub fn marker_turnstone() {}\n");
    let kept = file(&mut vault, repository, "src/kept.rs", "pub fn kept() {}\n");
    let forked: Forked = vault.owner(pack_document_editing::verbs::FORK, &ForkArgs { entity: erased.entity, at: None, proposal: None, reason: Some("a fork".into()) }, home());
    edit(&mut vault, forked.fork, 0, 0, "// marker_sandpiper\n");
    let first = commit_documents(&mut vault, repository, None, "first", &[(erased_path, erased), ("src/kept.rs", kept)]);
    advance(&mut vault, repository, POINTER_GREEN, None, first);
    let second = commit_documents(&mut vault, repository, Some(first), "second", &[(renamed_path, erased), ("src/kept.rs", kept)]);
    // A conflict and its resolution copy the file's paths (in hex, in a claim's value): each is written from the file.
    let trees = ["1111111111111111111111111111111111111111", "2222222222222222222222222222222222222222", "3333333333333333333333333333333333333333"].map(String::from);
    let open: ConflictNamed = call(&mut vault, verbs::CONFLICT_RECORD, &ConflictRecordArgs { repository, branch: "feature/a".into(), trees, paths: vec![renamed_path.into(), "src/kept.rs".into()], proposals: Vec::new(), evidence: Vec::new() });
    let _: ConflictNamed = call(&mut vault, verbs::CONFLICT_RESOLVE, &ConflictResolveArgs { repository, conflict: open.conflict, resolved_tree: "2222222222222222222222222222222222222222".into(), paths: vec![erased_path.into()] });
    vault.ticks(3);
    let (symbols, edges) = super::gate::symbols_and_edges(&mut vault);
    assert_eq!((symbols.len(), edges.len()), (3, 4), "three symbols read from the documents, two neighbours and two mentions: {symbols:?} {edges:?}");
    let markers = ["marker_whimbrel", "marker_turnstone", "marker_sandpiper", "marker_godwit", "marker_dunlin"];
    for marker in markers {
        assert!(!vault.tables_holding(marker.as_bytes()).is_empty(), "{marker} is stored before the erase");
    }
    let before = vault.stored_rows();
    let files_before = kinds_stored(&before).iter().filter(|kind| *kind == kinds::FILE.as_str()).count();
    assert_eq!(files_before, 2, "two file documents before the erase");
    // The ids that must leave Memory's index with the file: the file's entity and the symbols read from it.
    let read_from_erased = |row: &core_pack_api::rows::store::Row| row.kind == kinds::SYMBOL && row.read::<EntityBody>().is_some_and(|body| body.fields.get("path").is_some_and(|path| path == erased_path));
    let symbol_ids = before.iter().filter(|(_, row)| read_from_erased(row)).filter_map(|(key, _)| Id::from_stored(&key.key));
    let gone_ids: Vec<Vec<u8>> = std::iter::once(erased.entity.0).chain(symbol_ids).map(|id| id.as_bytes().to_vec()).collect();
    assert_eq!(gone_ids.len(), 3, "the file and its two symbols");
    let indexed = |rows: &[(RowKey, core_pack_api::rows::store::Row)]| -> Vec<String> {
        let under_index = rows.iter().filter(|(key, _)| key.table.as_str().starts_with("memory.index"));
        under_index.filter(|(key, row)| gone_ids.iter().any(|id| holds(&key.key, id) || holds(&row.body, id))).map(|(key, row)| format!("{} ({})", key.table, row.kind)).collect()
    };
    // Memory's index holds no entry of a code file or a symbol in this vault (its one row is another entity's): the
    // clause "their index entries" has nothing to take here, and the check below only says none appears.
    vault.reopen();

    proofs_host::done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    vault.erase_confirmed(&RowKey::by_id(TABLE_ENTITY, erased.entity.0), home());
    let mut ticked = Vec::new();
    for _ in 0..8 {
        let receipts = vault.ticks(1);
        let done = receipts.iter().any(|receipt| receipt.verb == memory_verbs::ERASE && receipt.end != ReceiptEnd::Held);
        ticked.extend(receipts.into_iter().map(|receipt| (receipt.verb, receipt.end)));
        if done {
            break;
        }
    }
    assert!(ticked.iter().any(|(verb, end)| *verb == memory_verbs::ERASE && *end != ReceiptEnd::Held), "a tick made the erase's receipt: {ticked:?}");
    // At the erase's own commit, before any reopen: every table, then the large bytes.
    let rows = vault.stored_rows();
    for marker in markers {
        let hexed: String = marker.bytes().map(|byte| format!("{byte:02x}")).collect();
        let held_in = |bytes: &[u8]| holds(bytes, marker.as_bytes()) || holds(bytes, hexed.as_bytes());
        let held: Vec<String> = rows.iter().filter(|(key, row)| held_in(&row.body) || held_in(&key.key)).map(|(key, row)| format!("{} ({})", key.table, row.kind)).collect();
        assert!(held.is_empty(), "rows that still hold {marker:?} at the erase's commit: {held:?}");
    }
    assert_eq!(indexed(&rows), Vec::<String>::new(), "no index row names the file or its symbols at the erase's commit");
    let files_after: Vec<String> = rows.iter().filter(|(_, row)| row.kind == kinds::FILE).filter_map(|(_, row)| row.read::<EntityBody>()).map(|body| body.label).collect();
    assert_eq!(files_after, vec!["src/kept.rs".to_owned()], "the erased file's document row is gone, the other stands");
    let symbols_after: Vec<String> = rows.iter().filter(|(_, row)| row.kind == kinds::SYMBOL).filter_map(|(_, row)| row.read::<EntityBody>()).map(|body| body.label).collect();
    assert_eq!(symbols_after, vec!["kept".to_owned()], "the symbols read from the erased file are gone at the erase's commit");
    assert!(rows.iter().all(|(_, row)| row.kind != kinds::EDGE), "every edge of those symbols is gone at the erase's commit");
    for marker in markers {
        let bytes = vault.large_bytes_holding(marker.as_bytes());
        assert!(bytes.is_empty(), "large bytes that still hold {marker:?}: {bytes:?}");
    }
    vault.reopen();
    proofs_host::done(vault.owner_answer(core_pack::verbs::SWITCH_ON, &PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_ON);

    for (commit, path) in [(first, erased_path), (second, renamed_path)] {
        let read = ReadArgs { repository, at: At::Commit(commit), what: ReadWhat::File { path: path.into(), from: 0, len: u64::MAX } };
        assert_eq!(word(asked(&mut vault, verbs::READ, &read)), words::VERSION_MISSING, "the erased file's path the caller names at a commit that pinned it is a missing version");
        assert_eq!(text_at(&mut vault, repository, commit, "src/kept.rs"), "pub fn kept() {}\n", "the rest is served");
    }
    let verified: Verified = call(&mut vault, verbs::VERIFY, &VerifyArgs { repository, head: second });
    assert_eq!(verified.commits, 2, "the older commits still fold: a tree row keeps the pin and the id of its name row, never the text or the path");
    // What a tree row keeps of the erased file: its entity's id and its version's ids. Its name went with it.
    let mut answers = Vec::new();
    for commit in [first, second] {
        let (_, tree) = tree_at(&mut vault, repository, At::Commit(commit));
        assert_eq!(tree.keys().collect::<Vec<_>>(), vec!["src/kept.rs"], "a tree serves the paths whose names stand: {tree:?}");
        let blames: Vec<UnitBlame> = call(&mut vault, verbs::BLAME, &BlameArgs { repository, at: commit, path: None });
        answers.push(format!("{tree:?} {blames:?}"));
    }
    let conflicts = call::<_, ReadAnswer>(&mut vault, verbs::READ, &ReadArgs { repository, at: At::Commit(second), what: ReadWhat::Conflicts });
    assert_eq!(conflicts, ReadAnswer::Conflicts(Vec::new()), "the conflict and its resolution went with the file whose paths they copied");
    for (from, to) in [(first, second), (second, first)] {
        let diffs: Vec<PathDiff> = call(&mut vault, verbs::DIFF, &DiffArgs { repository, from, to, path: None });
        answers.push(format!("{diffs:?}"));
    }
    for marker in markers {
        assert!(answers.iter().all(|answer| !answer.contains(marker)), "an answer of code.read, code.blame or code.diff names {marker:?}: {answers:?}");
    }
}

fn holds(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|window| window == needle)
}

/// SENTENCE 5, the clauses the door carries. A file is renamed (a commit names its ONE document at a new path) while
/// a fork of it is open, and the fork is accepted by the real `documents.accept`: the edit is in the renamed file,
/// the commits before keep their own text, and `code.blame` follows the document across the rename: the unit the
/// fork left alone is the first commit's, not the rename's. Who wrote each operation is not given by the door
/// (`read_at` reaches no writer): blame names the commit's recorder, and the clause "each actor for its own unit"
/// stays NOT PASSED with DOCED-WRITER.
#[test]
fn a_file_renamed_while_a_fork_of_it_is_open_takes_the_accepted_fork_and_its_blame_follows_the_document_across_the_rename() {
    use pack_document_editing::forms::{AcceptArgs, AcceptHow};
    let mut vault = vault_with_documents();
    let repository = repository(&mut vault);
    let original = "pub fn one() {}\n\npub fn two() {}\n";
    let document = file(&mut vault, repository, "src/old.rs", original);
    let first = commit_documents(&mut vault, repository, None, "first", &[("src/old.rs", document)]);
    let forked: Forked = vault.owner(pack_document_editing::verbs::FORK, &ForkArgs { entity: document.entity, at: None, proposal: None, reason: Some("an answer for two".into()) }, home());
    edit(&mut vault, forked.fork, 30, 32, "{ 2; }");
    let renamed = commit_documents(&mut vault, repository, Some(first), "rename", &[("src/new.rs", document)]);
    let accept = pack_document_editing::verbs::ACCEPT;
    proofs_host::done(vault.owner_answer(accept.clone(), &AcceptArgs::Fork { fork: forked.fork, how: AcceptHow::Merge }, home()), &accept);
    let accepted = commit_documents(&mut vault, repository, Some(renamed), "the fork accepted", &[("src/new.rs", document)]);

    let edited = "pub fn one() {}\n\npub fn two() { 2; }\n";
    assert_eq!(text_at(&mut vault, repository, accepted, "src/new.rs"), edited, "the fork's edit is in the renamed file");
    assert_eq!(text_at(&mut vault, repository, renamed, "src/new.rs"), original, "the rename pinned the text before the accept");
    assert_eq!(text_at(&mut vault, repository, first, "src/old.rs"), original, "the first commit reads the old path");
    let blames: Vec<UnitBlame> = call(&mut vault, verbs::BLAME, &BlameArgs { repository, at: accepted, path: None });
    let commit_of = |name: &str| blames.iter().find(|blame| blame.unit.contains(name)).map(|blame| (blame.path.clone(), blame.commit));
    assert_eq!(commit_of("one"), Some(("src/new.rs".to_owned(), first)), "the unit the fork left alone keeps its history across the rename: {blames:?}");
    assert_eq!(commit_of("two"), Some(("src/new.rs".to_owned(), accepted)), "the unit the fork changed is the accepting commit's: {blames:?}");
}

/// The predecessor's two lines. `code.file.open` twice on one path: the standing file is found among the project's
/// files (the read by kind and place, CODEH-N1) and answered again for the same text; another text is refused. A
/// text past the Setting `code.file.document_bytes` is not made a document, and the refusal names the Setting.
#[test]
fn code_file_open_twice_on_one_path_answers_the_one_standing_document_and_a_text_past_the_document_bytes_setting_is_refused_naming_it() {
    use core_pack_api::decls::setting::Value;
    use core_pack_api::base::register::Name;
    let mut vault = vault_with_documents();
    let repository = repository(&mut vault);
    let opened = file(&mut vault, repository, "src/a.rs", "same\n");
    assert_eq!(file(&mut vault, repository, "src/a.rs", "same\n"), opened, "one document for each file");
    let other = FileOpenArgs { repository, path: "src/a.rs".into(), text: "other\n".into() };
    assert_eq!(word(asked(&mut vault, verbs::FILE_OPEN, &other)), words::INVALID, "a standing file's text is edited, not opened again");
    assert_ne!(file(&mut vault, repository, "src/b.rs", "same\n"), opened, "another path is another file");

    proofs_host::done(vault.set(None, pack_code_history::keys::FILE_DOCUMENT_BYTES, Value::Int(8)), &Name::new("setting.set"));
    let long = FileOpenArgs { repository, path: "src/c.rs".into(), text: "nine byte".into() };
    let refused = proofs_host::refused(asked(&mut vault, verbs::FILE_OPEN, &long));
    assert_eq!(refused.word, words::INVALID);
    assert!(refused.why.contains(pack_code_history::keys::FILE_DOCUMENT_BYTES.as_str()), "the refusal names the Setting: {refused:?}");
    file(&mut vault, repository, "src/d.rs", "eight b!");
}

/// Sentence 6's twin over a file document: a member of the project reads the pinned text and the live text; a member
/// of another place gets nothing from either, in the project (refused by the Gate) or in his own place (`code.not_there`).
#[test]
fn a_reader_who_may_not_read_the_repositorys_project_gets_no_word_of_a_file_document_at_a_commit_or_as_it_stands() {
    use core_pack_api::ActInput;
    let mut vault = vault_with_documents();
    let repository = repository(&mut vault);
    let document = file(&mut vault, repository, "src/a.rs", "pub fn marker_redshank() {}\n");
    let first = commit_documents(&mut vault, repository, None, "first", &[("src/a.rs", document)]);
    edit(&mut vault, document, 7, 22, "marker_greenshank");
    let pinned = ReadArgs { repository, at: At::Commit(first), what: ReadWhat::File { path: "src/a.rs".into(), from: 0, len: 64 } };
    let live = ReadArgs { repository, at: At::Commit(first), what: ReadWhat::Live { path: "src/a.rs".into() } };
    let reads = [(postcard::to_allocvec(&pinned).unwrap(), "marker_redshank"), (postcard::to_allocvec(&live).unwrap(), "marker_greenshank")];
    let frame = |args: &[u8], place: Place| ActInput { place: Some(place), args: args.to_vec(), ..ActInput::default() };
    let holds_a_marker = |bytes: &[u8]| ["marker_redshank", "marker_greenshank", "src/a.rs"].iter().any(|marker| holds(bytes, marker.as_bytes()));
    let ada = vault.let_in("Ada", Some(home()));
    for (args, marker) in &reads {
        let (output, _) = proofs_host::done(vault.call(Some(ada.key.clone()), verbs::READ, frame(args, home()), home()), &verbs::READ);
        assert!(holds(&output, marker.as_bytes()), "a member reads {marker}");
    }
    let bo = vault.let_in("Bo", Some(elsewhere()));
    for (args, _) in &reads {
        let in_the_project = proofs_host::refused(vault.call(Some(bo.key.clone()), verbs::READ, frame(args, home()), home()));
        assert!(!holds_a_marker(format!("{in_the_project:?}").as_bytes()), "a refusal says nothing of the file: {in_the_project:?}");
        let elsewhere_refused = proofs_host::refused(vault.call(Some(bo.key.clone()), verbs::READ, frame(args, elsewhere()), elsewhere()));
        assert_eq!(elsewhere_refused.word, words::NOT_THERE);
        assert!(!holds_a_marker(format!("{elsewhere_refused:?}").as_bytes()));
    }
}

/// The symbols of a file document, as `code.read` gives them.
fn symbols_seen(vault: &mut Vault, repository: Id, at: Id) -> Vec<SymbolSeen> {
    match call(vault, verbs::READ, &ReadArgs { repository, at: At::Commit(at), what: ReadWhat::Symbols { path: None } }) {
        ReadAnswer::Symbols(seen) => seen,
        other => panic!("symbols were asked for: {other:?}"),
    }
}

/// FIX 7809 (old `code_symbol/keys.rs`): a symbol read from a file document takes its id from the file's entity and
/// not from its path, so a rename keeps every symbol and its edges across the next ingest.
#[test]
fn a_rename_of_a_file_document_keeps_its_symbols_ids_and_their_edges_across_the_next_ingest() {
    let mut vault = vault_with_documents();
    let repository = repository(&mut vault);
    let document = file(&mut vault, repository, "src/old.rs", "pub fn one() { two(); }\npub fn two() {}\n");
    let first = commit_documents(&mut vault, repository, None, "first", &[("src/old.rs", document)]);
    advance(&mut vault, repository, POINTER_GREEN, None, first);
    vault.ticks(3);
    let before = symbols_seen(&mut vault, repository, first);
    assert_eq!(before.len(), 2, "two symbols read from the document: {before:?}");
    assert!(before.iter().any(|symbol| !symbol.neighbours.is_empty()), "an edge between them: {before:?}");
    let renamed = commit_documents(&mut vault, repository, Some(first), "rename", &[("src/new.rs", document)]);
    advance(&mut vault, repository, POINTER_GREEN, Some(first), renamed);
    vault.ticks(3);
    let after = symbols_seen(&mut vault, repository, renamed);
    let kept = |seen: &[SymbolSeen]| seen.iter().map(|symbol| (symbol.symbol, symbol.name.clone(), symbol.neighbours.clone())).collect::<Vec<_>>();
    assert_eq!(kept(&after), kept(&before), "the rename kept each symbol's id and its edges");
    assert!(after.iter().all(|symbol| symbol.path == "src/new.rs"), "each symbol stands at the new path: {after:?}");
}

/// `code.diff` leaves out a path only when its pin names the same file at the same mode with the same text: another
/// file or another mode under one path is a change, even with the same text. One file named under two paths of one
/// tree is refused.
#[test]
fn code_diff_names_a_path_whose_pin_changed_its_file_or_its_mode_with_the_same_text_and_a_tree_names_one_file_once() {
    fn record(vault: &mut Vault, repository: Id, parent: Option<Id>, pins: &[(&str, DocumentId, u32)]) -> CallAnswer {
        let files = pins.iter().map(|(path, document, mode)| FileNamed { path: (*path).to_owned(), file: document.entity.0, mode: *mode }).collect();
        asked(vault, verbs::COMMIT_RECORD, &CommitRecordArgs { repository, parent, message: "pins".into(), tree: TreeHanded::Documents { files, bytes: Vec::new() }, evidence: Vec::new() })
    }
    fn committed(vault: &mut Vault, repository: Id, parent: Option<Id>, pins: &[(&str, DocumentId, u32)]) -> Id {
        let (output, _) = proofs_host::done(record(vault, repository, parent, pins), &verbs::COMMIT_RECORD);
        proofs_host::decode::<CommitRecorded>(&output).commit
    }
    let mut vault = vault_with_documents();
    let repository = repository(&mut vault);
    let text = "pub fn same() {}\n";
    let (one, other) = (file(&mut vault, repository, "src/one.rs", text), file(&mut vault, repository, "src/other.rs", text));
    let first = committed(&mut vault, repository, None, &[("src/x.rs", one, MODE)]);
    let other_file = committed(&mut vault, repository, Some(first), &[("src/x.rs", other, MODE)]);
    let other_mode = committed(&mut vault, repository, Some(other_file), &[("src/x.rs", other, 0o100_755)]);
    let again = committed(&mut vault, repository, Some(other_mode), &[("src/x.rs", other, 0o100_755)]);
    let changed = |vault: &mut Vault, from: Id, to: Id| -> Vec<(String, PathChange)> {
        let diffs: Vec<PathDiff> = call(vault, verbs::DIFF, &DiffArgs { repository, from, to, path: None });
        diffs.into_iter().map(|diff| (diff.path, diff.change)).collect()
    };
    assert_eq!(changed(&mut vault, first, other_file), [("src/x.rs".to_owned(), PathChange::Changed)], "another file under one path is a change");
    assert_eq!(changed(&mut vault, other_file, other_mode), [("src/x.rs".to_owned(), PathChange::Changed)], "another mode is a change");
    assert_eq!(changed(&mut vault, other_mode, again), [], "the same pin again is no change");
    let twice = record(&mut vault, repository, Some(again), &[("src/a.rs", one, MODE), ("src/b.rs", one, MODE)]);
    assert_eq!(word(twice), words::INVALID, "one file under two paths of one tree is refused");
}
