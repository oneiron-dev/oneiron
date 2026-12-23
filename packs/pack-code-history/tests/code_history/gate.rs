//! The sentences of the gate that the core carries today (the brief's section 6: 2, 3, 4, 6, 8 and 9), each one
//! test named as its sentence. Sentences 1, 5 and 7 wait for the core's document handles and are not here.

use super::*;
use core_gate::types::{CallId, Receipt, ReceiptEnd};
use core_pack_api::decls::grant::HolderKind;
use core_pack_api::rows::memory::{EntityBody, RecordBody, RecordId, record_key};
use core_pack_api::rows::store::{Batch, Change, Draft, View};
use pack_code_history::conflict_claim::OpenConflict;
use pack_code_history::{kinds, words};

const BASE: &str = "1111111111111111111111111111111111111111";
const OURS: &str = "2222222222222222222222222222222222222222";
const THEIRS: &str = "3333333333333333333333333333333333333333";

/// One telling of the Owner's call under an id the test holds: told again under that id, it is the same call.
fn told(vault: &mut Vault, id: &[u8], args: &PointerAdvanceArgs) -> CallAnswer {
    vault.host().call_with_this_machines_key(CallId::of(&[id]), verbs::POINTER_ADVANCE, framed(args, home()).encode(), home()).expect("this machine keeps the Owner's key")
}

/// One commit row changed below the Gate: its message, with every stored hash left as it was.
pub fn change_a_commits_message_below_the_gate(vault: &mut Vault, commit: Id) {
    change_a_commit_below_the_gate(vault, commit, |changed| changed.text.push_str(", rewritten"));
}

/// One commit row changed below the Gate, as `change` says.
pub fn change_a_commit_below_the_gate(vault: &mut Vault, commit: Id, change: impl FnOnce(&mut RecordBody)) {
    vault.close();
    {
        // The Store's folder opened with the machine's own keystore, as the host opens it: no verb is in the way.
        let mut keystore = core_secret::Keystore::open(&vault.machine.keys()).expect("the keystore opens again");
        let (_, file_key) = keystore.file_key_for_folder(&vault.machine.data()).expect("the Store's file key");
        let (store, mut write) = core_store::Store::open(&vault.machine.data(), file_key, core_gate::open::FORMAT_STAMP).expect("the Store opens again");
        let key = record_key(RecordId(commit));
        let row = store.snapshot().get(&key).expect("the commit's row is stored");
        let mut changed: RecordBody = row.read().expect("a record");
        change(&mut changed);
        let draft = Draft::new(key, row.kind.clone(), row.place, postcard::to_allocvec(&changed).expect("plain data"));
        write.apply(Change::from_batch(Batch::new().put(draft), &row.stamp)).expect("the row is written below the Gate");
    }
    vault.reopen();
}

/// Sentence 3.
#[test]
fn after_a_revert_the_heads_tree_is_the_old_tree_every_commit_is_still_there_verify_folds_the_chain_and_a_commit_row_changed_below_the_gate_answers_fold_differs() {
    let mut vault = vault();
    let repository = repository(&mut vault);
    let first = commit(&mut vault, repository, None, "first", &[("a.txt", "one")]);
    let second = commit(&mut vault, repository, Some(first), "second", &[("a.txt", "two"), ("b.txt", "new")]);
    advance(&mut vault, repository, POINTER_HEAD, None, first);
    advance(&mut vault, repository, POINTER_HEAD, Some(first), second);

    let reverted: CommitRecorded = call(&mut vault, verbs::REVERT, &RevertArgs { repository, parent: second, to: first });
    advance(&mut vault, repository, POINTER_HEAD, Some(second), reverted.commit);
    let (head, tree) = tree_at(&mut vault, repository, At::Pointer(POINTER_HEAD.into()));
    assert_eq!((head.commit, head.kind, head.parent, head.reverted_to), (reverted.commit, CommitKind::Revert, Some(second), Some(first)));
    assert_eq!(tree, hashes(&[("a.txt", "one")]), "the head's tree is the old tree");
    assert_eq!(file_at(&mut vault, repository, reverted.commit, "a.txt"), b"one");
    // Every commit is still there, with its own tree.
    assert_eq!(tree_at(&mut vault, repository, At::Commit(first)).1, hashes(&[("a.txt", "one")]));
    assert_eq!(tree_at(&mut vault, repository, At::Commit(second)).1, hashes(&[("a.txt", "two"), ("b.txt", "new")]));
    // A revert to a commit that is no ancestor is refused.
    let aside = commit(&mut vault, repository, None, "aside", &[("c.txt", "aside")]);
    assert_eq!(word(asked(&mut vault, verbs::REVERT, &RevertArgs { repository, parent: second, to: aside })), words::INVALID);

    let verify = VerifyArgs { repository, head: reverted.commit };
    let verified: Verified = call(&mut vault, verbs::VERIFY, &verify);
    assert_eq!((verified.commits, verified.fold), (3, head.fold), "the chain folds again to the stored fold");

    // One commit row changed below the Gate: its message, with every stored hash left as it was.
    change_a_commits_message_below_the_gate(&mut vault, second);
    assert_eq!(word(asked(&mut vault, verbs::VERIFY, &verify)), words::FOLD_DIFFERS);
    // A pointer is not advanced to a commit whose link does not fold.
    assert_eq!(word(asked(&mut vault, verbs::POINTER_ADVANCE, &advance_args(repository, "kept", None, second))), words::FOLD_DIFFERS);
}

/// The applied runs of the ingest that are the pack's own act (one run leaves three receipts under its name).
fn ingests(receipts: &[Receipt]) -> usize {
    receipts.iter().filter(|receipt| receipt.verb == verbs::SYMBOLS_INGEST && receipt.end == ReceiptEnd::Applied && receipt.actor.kind == HolderKind::Pack).count()
}

pub fn ingested(vault: &mut Vault) -> Option<Ingested> {
    let rows = vault.stored_rows();
    vault.reopen();
    rows.into_iter().find(|(key, row)| row.kind == kinds::INGEST && key.key.ends_with(b"/ingest")).map(|(_, row)| row.read_in_form().expect("the ingest's row reads"))
}

/// Sentence 6, and the second reader every pack owes: in the same place without the power, in another place with it.
#[test]
fn a_reader_who_may_not_read_the_repositorys_project_gets_nothing_from_read_diff_blame_and_verify_no_path_no_symbol_no_commits_receipt() {
    let mut vault = vault();
    let repository = repository(&mut vault);
    let first = commit(&mut vault, repository, None, "marker-plover first", &[("src/marker_curlew.rs", "pub fn marker_dunlin() {}\n")]);
    let second = commit(&mut vault, repository, Some(first), "marker-plover second", &[("src/marker_curlew.rs", "pub fn marker_dunlin() { }\n")]);
    advance(&mut vault, repository, POINTER_HEAD, None, second);
    advance(&mut vault, repository, POINTER_GREEN, None, second);
    vault.ticks(3);

    let symbols = ReadArgs { repository, at: At::Commit(second), what: ReadWhat::Symbols { path: None } };
    let tree = ReadArgs { repository, at: At::Commit(second), what: ReadWhat::Tree };
    let at_head = ReadArgs { repository, at: At::Pointer(POINTER_HEAD.into()), what: ReadWhat::Tree };
    let file = ReadArgs { repository, at: At::Commit(second), what: ReadWhat::File { path: "src/marker_curlew.rs".into(), from: 0, len: 64 } };
    let conflicts = ReadArgs { repository, at: At::Commit(second), what: ReadWhat::Conflicts };
    let diff = DiffArgs { repository, from: first, to: second, path: None };
    let blame = BlameArgs { repository, at: second, path: None };
    let verify = VerifyArgs { repository, head: second };
    let seen = PointerReadArgs { repository, pointer: POINTER_HEAD.into() };
    let reads: Vec<(Name, Vec<u8>)> = vec![
        (verbs::READ, postcard::to_allocvec(&tree).unwrap()),
        (verbs::READ, postcard::to_allocvec(&at_head).unwrap()),
        (verbs::READ, postcard::to_allocvec(&file).unwrap()),
        (verbs::READ, postcard::to_allocvec(&conflicts).unwrap()),
        (verbs::READ, postcard::to_allocvec(&symbols).unwrap()),
        (verbs::DIFF, postcard::to_allocvec(&diff).unwrap()),
        (verbs::BLAME, postcard::to_allocvec(&blame).unwrap()),
        (verbs::VERIFY, postcard::to_allocvec(&verify).unwrap()),
        (verbs::POINTER_READ, postcard::to_allocvec(&seen).unwrap()),
    ];
    let frame = |args: &[u8], place: Place| ActInput { place: Some(place), args: args.to_vec(), ..ActInput::default() };
    let holds_a_marker = |bytes: &[u8]| ["marker-plover", "marker_curlew", "marker_dunlin"].iter().any(|marker| bytes.windows(marker.len()).any(|window| window == marker.as_bytes()));

    // What is there to see: a member of the project reads every one of them, and the answers hold the markers.
    let ada = vault.let_in("Ada", Some(home()));
    let mut shown = 0;
    for (verb, args) in &reads {
        let (output, _) = done(vault.call(Some(ada.key.clone()), verb.clone(), frame(args, home()), home()), verb);
        shown += usize::from(holds_a_marker(&output));
    }
    assert_eq!(shown, 6, "the tree twice, the file, the symbols, the diff and the blame hold a path, a symbol or a message");
    let ReadAnswer::Symbols(seen) = call(&mut vault, verbs::READ, &symbols) else { panic!("the symbols were asked for") };
    assert_eq!(seen.iter().map(|symbol| (symbol.name.as_str(), symbol.kind.as_str(), symbol.path.as_str(), symbol.lines.as_str())).collect::<Vec<_>>(), [("marker_dunlin", "function", "src/marker_curlew.rs", "1-1")]);
    let blamed: Vec<UnitBlame> = call(&mut vault, verbs::BLAME, &blame);
    assert!(blamed.iter().all(|blame| blame.path == "src/marker_curlew.rs") && blamed.iter().any(|blame| blame.unit.ends_with("marker_dunlin") && blame.commit == second), "the unit that changed names the second commit: {blamed:?}");

    // Bo is a member of another place. In the repository's project he holds no power: the Gate refuses him.
    // In his own place he holds the power, and the repository is not there for him.
    let bo = vault.let_in("Bo", Some(elsewhere()));
    for (verb, args) in &reads {
        let in_the_project = proofs_host::refused(vault.call(Some(bo.key.clone()), verb.clone(), frame(args, home()), home()));
        assert!(!holds_a_marker(format!("{in_the_project:?}").as_bytes()), "a refusal says nothing of the code: {in_the_project:?}");
        match vault.call(Some(bo.key.clone()), verb.clone(), frame(args, elsewhere()), elsewhere()) {
            answer if verb == &verbs::POINTER_READ => assert_eq!(decode::<Option<PointerSeen>>(&done(answer, verb).0), None),
            answer => {
                let refused = proofs_host::refused(answer);
                assert_eq!(refused.word, words::NOT_THERE, "{verb} from another place");
                assert!(!holds_a_marker(format!("{refused:?}").as_bytes()));
            }
        }
    }
}

/// Sentence 9.
#[test]
fn a_conflict_is_recorded_over_evidence_the_act_is_shown_an_edit_of_a_conflicted_path_still_lands_and_resolve_writes_a_newer_claim_while_the_first_stays_readable() {
    let mut vault = vault();
    let repository = repository(&mut vault);
    let first = commit(&mut vault, repository, None, "first", &[("a.txt", "one")]);
    let record = |evidence| ConflictRecordArgs { repository, branch: "feature/a".into(), trees: [BASE.into(), OURS.into(), THEIRS.into()], paths: vec!["a.txt".into()], proposals: Vec::new(), evidence };

    // A row the caller is not shown is no evidence: Ada, a member of the project, names a commit of another place.
    let ada = vault.let_in("Ada", Some(home()));
    let far = vault.owner_frame(verbs::REPO_REGISTER, framed(&RegisterArgs { name: "far".into(), kept: Kept::InVault, came_from: String::new() }, elsewhere()), elsewhere());
    let far: RepositoryNamed = decode(&done(far, &verbs::REPO_REGISTER).0);
    let far_commit = vault.owner_frame(verbs::COMMIT_RECORD, framed(&CommitRecordArgs { repository: far.repository, parent: None, message: "far".into(), tree: TreeHanded::Files(files(&[("f.txt", "far")])), evidence: Vec::new() }, elsewhere()), elsewhere());
    let far_commit: CommitRecorded = decode(&done(far_commit, &verbs::COMMIT_RECORD).0);
    let not_shown = vault.call(Some(ada.key.clone()), verbs::CONFLICT_RECORD, framed(&record(vec![record_key(RecordId(far_commit.commit))]), home()), home());
    proofs_host::refused(not_shown);
    // Over a row she is shown, the same call of hers lands.
    let recorded = vault.call(Some(ada.key.clone()), verbs::CONFLICT_RECORD, framed(&record(vec![record_key(RecordId(first))]), home()), home());
    let open: ConflictNamed = decode(&done(recorded, &verbs::CONFLICT_RECORD).0);

    // An edit of the conflicted path still lands.
    let second = commit(&mut vault, repository, Some(first), "second", &[("a.txt", "two")]);
    assert_eq!(file_at(&mut vault, repository, second, "a.txt"), b"two");

    let resolved: ConflictNamed = call(&mut vault, verbs::CONFLICT_RESOLVE, &ConflictResolveArgs { repository, conflict: open.conflict, resolved_tree: OURS.into(), paths: vec!["a.txt".into()] });
    assert_ne!(resolved.conflict, open.conflict, "a resolution is a newer claim");
    let ReadAnswer::Conflicts(seen) = call(&mut vault, verbs::READ, &ReadArgs { repository, at: At::Commit(second), what: ReadWhat::Conflicts }) else { panic!("the conflicts were asked for") };
    assert_eq!(seen.len(), 2, "the first stays readable beside the newer one: {seen:?}");
    let (first_claim, newer) = (seen.iter().find(|seen| seen.conflict == open.conflict).expect("the open claim"), seen.iter().find(|seen| seen.conflict == resolved.conflict).expect("the newer claim"));
    let ConflictClaim::Open(read) = &first_claim.claim else { panic!("the first claim is the open conflict") };
    assert_eq!((read.trees(), read.conflicted_paths(), first_claim.believed), ([BASE, OURS, THEIRS], ["a.txt".to_owned()].as_slice(), false));
    assert_eq!(OpenConflict::from_bytes(&read.to_bytes()).as_ref(), Ok(read));
    let ConflictClaim::Resolved(resolution) = &newer.claim else { panic!("the newer claim is the resolution") };
    assert_eq!((resolution.open_conflict(), resolution.resolved_tree(), newer.believed), (open.conflict, OURS, true));
}

/// The labels of the stored symbols, and the stored edges as (from's label, relation, to's label), each sorted.
pub fn symbols_and_edges(vault: &mut Vault) -> (Vec<String>, Vec<(String, String, String)>) {
    use core_pack_api::rows::memory::EdgeBody;
    let rows = vault.stored_rows();
    vault.reopen();
    let label = |id: Id| rows.iter().find(|(key, row)| row.kind == kinds::SYMBOL && key.key == id.to_stored()).and_then(|(_, row)| row.read::<EntityBody>()).map_or_else(|| "a symbol that is gone".to_owned(), |body| body.label);
    let mut symbols: Vec<String> = rows.iter().filter(|(_, row)| row.kind == kinds::SYMBOL).filter_map(|(_, row)| row.read::<EntityBody>()).map(|body| body.label).collect();
    let mut edges: Vec<_> = rows.iter().filter(|(_, row)| row.kind == kinds::EDGE).filter_map(|(_, row)| row.read::<EdgeBody>()).map(|edge| (label(edge.from.0), edge.relation.as_str().to_owned(), label(edge.to.0))).collect();
    symbols.sort();
    edges.sort();
    (symbols, edges)
}

/// The second grammar the old code read: a CommonJS file's declarations are symbols, and a file that requires
/// another captured file imports that file's module.
#[test]
fn the_ingest_reads_commonjs_files_too_and_relates_a_file_to_the_file_it_requires() {
    let mut vault = vault();
    let repository = repository(&mut vault);
    let of = [("web/a.cjs", "const b = require('./b.cjs');\nfunction run() { return help(); }\nfunction help() { return b; }\nmodule.exports = { run };\n"), ("web/b.cjs", "function assist() { return 1; }\nmodule.exports = { assist };\n")];
    let first = commit(&mut vault, repository, None, "first", &of);
    advance(&mut vault, repository, POINTER_GREEN, None, first);
    assert_eq!(ingests(&vault.ticks(3)), 1);
    let (symbols, edges) = symbols_and_edges(&mut vault);
    for name in ["run", "help", "assist"] {
        assert!(symbols.iter().any(|symbol| symbol == name), "{name} is a symbol: {symbols:?}");
    }
    assert!(edges.iter().any(|(from, relation, to)| from == "run" && relation == "code.calls" && to == "help"), "run calls help: {edges:?}");
    assert!(edges.iter().any(|(_, relation, _)| relation == "code.imports"), "a.cjs imports the module of b.cjs: {edges:?}");
}

// Guards against bytes that do not hash to the tree's named hash being counted as captured while the true bytes stay outside.
#[test]
fn a_capture_handing_bytes_the_tree_does_not_name_for_the_path_is_refused() {
    let mut vault = vault();
    let named: RepositoryNamed = call(&mut vault, verbs::REPO_REGISTER, &RegisterArgs { name: "engine".into(), kept: Kept::ByPointer { folder: "/outside/engine".into() }, came_from: String::new() });
    let repository = named.repository;
    let of = [("src/a.rs", "fn a() {}\n"), ("README.md", "hello\n")];
    let recorded: CommitRecorded = call(&mut vault, verbs::COMMIT_RECORD, &CommitRecordArgs { repository, parent: None, message: "imported".into(), tree: TreeHanded::Hashes(hashes(&of)), evidence: Vec::new() });
    let capture = |files: Vec<FileBytes>| CaptureArgs { repository, commit: recorded.commit, files };
    assert_eq!(word(asked(&mut vault, verbs::REPO_CAPTURE, &capture(files(&[("src/a.rs", "fn b() {}\n")])))), words::INVALID, "bytes that are not the tree's for their path are refused");
    assert_eq!(word(asked(&mut vault, verbs::REPO_CAPTURE, &capture(files(&[("other.rs", "fn a() {}\n")])))), words::INVALID, "a path the tree does not name is refused");
    let part: Captured = call(&mut vault, verbs::REPO_CAPTURE, &capture(files(&of[..1])));
    assert_eq!(part, Captured { commit: recorded.commit, files: 1, left_outside: 1 });
    let whole: Captured = call(&mut vault, verbs::REPO_CAPTURE, &capture(files(&of[1..])));
    assert_eq!(whole, Captured { commit: recorded.commit, files: 1, left_outside: 0 });
    vault.reopen();
    for (path, text) in of {
        assert_eq!(file_at(&mut vault, repository, recorded.commit, path), text.as_bytes(), "{path} is read from the vault");
    }
}

// Loss: a second advance from the same old commit overwrites the first, and the ingest follows the wrong head.
#[test]
fn a_pointer_advance_with_a_stale_expected_commit_is_refused_and_writes_nothing() {
    let mut vault = vault();
    let repository = repository(&mut vault);
    let first = commit(&mut vault, repository, None, "first", &[("a.txt", "one")]);
    advance(&mut vault, repository, POINTER_HEAD, None, first);
    let second = commit(&mut vault, repository, Some(first), "second", &[("a.txt", "two")]);
    let third = commit(&mut vault, repository, Some(first), "third", &[("a.txt", "three")]);
    advance(&mut vault, repository, POINTER_HEAD, Some(first), second);
    assert_eq!(word(asked(&mut vault, verbs::POINTER_ADVANCE, &advance_args(repository, POINTER_HEAD, Some(first), third))), words::POINTER_MOVED);
    assert_eq!(pointer(&mut vault, repository, POINTER_HEAD), Some(PointerSeen { to: second, from: Some(first), moves: 2 }));
}
