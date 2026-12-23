//! The commit over documents (since 0.2.0): a tree path names a file's document (`code.file`) by its entity;
//! `code.commit.record` reads each named file at its head and pins the version it read; `code.read` at the commit
//! reads the file back at that version, and `ReadWhat::Live` as it stands. The editor is the REAL pack `documents`.

use core_pack_api::document::DocumentId;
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

// Guards against a caller pinning a file document's version as history without handing or checking its bytes in this act.
#[test]
fn a_tree_handed_by_hashes_never_names_a_file_document_it_names_bytes_only() {
    let mut vault = vault_with_documents();
    let repository = repository(&mut vault);
    let mine = file(&mut vault, repository, "src/a.rs", "mine\n");
    let committed = commit_documents(&mut vault, repository, None, "mine", &[("src/a.rs", mine)]);
    let (_, tree) = tree_at(&mut vault, repository, At::Commit(committed));
    let handed = CommitRecordArgs { repository, parent: Some(committed), message: "by hand".into(), tree: TreeHanded::Hashes(tree), evidence: Vec::new() };
    let refusal = proofs_host::refused(asked(&mut vault, verbs::COMMIT_RECORD, &handed));
    assert_eq!(refusal.word, pack_code_history::words::INVALID, "a pin named by a caller is refused: {}", refusal.why);
    assert!(refusal.why.contains("names bytes only"), "{}", refusal.why);
}
