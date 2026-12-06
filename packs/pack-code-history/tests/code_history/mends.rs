//! The doors a second reading asked for: the advance folds its chain, a file past the ceiling is not read, a
//! hearer of `code.blob` is told nothing, a walk past its ceiling says so, a restore checks its row.
//! After the erase of an actor `code.blame` and `code.read` name them no more; the versions entry (its form is the
//! pack `artifacts`' and holds an id) and the row's stamp still do (need CODEH-N2).

use super::*;
use core_pack_api::decls::setting::Value;
use pack_code_history::body::reads;
use pack_code_history::{keys, kinds, words};

fn set(vault: &mut Vault, key: Name, value: i64) {
    proofs_host::done(vault.set(None, key, Value::Int(value)), &Name::new("setting.set"));
}

/// The old rule "only a commit whose chain folds is advanced to": every link from the target back to the nearest
/// commit a pointer of the repository stands on (the moved pointer or another), and back to the root where none does.
#[test]
fn an_advance_folds_every_link_back_to_the_nearest_commit_a_pointer_of_the_repository_stands_on_and_a_parent_row_changed_below_the_gate_stops_it_with_fold_differs() {
    let mut vault = vault();
    let repository = repository(&mut vault);
    let first = commit(&mut vault, repository, None, "first", &[("a.txt", "one")]);
    let second = commit(&mut vault, repository, Some(first), "second", &[("a.txt", "two")]);
    let third = commit(&mut vault, repository, Some(second), "third", &[("a.txt", "three")]);
    let fourth = commit(&mut vault, repository, Some(third), "fourth", &[("a.txt", "four")]);
    let fifth = commit(&mut vault, repository, Some(fourth), "fifth", &[("a.txt", "five")]);
    advance(&mut vault, repository, POINTER_HEAD, None, first);
    advance(&mut vault, repository, "release", None, third);

    // The row of `fourth` is changed below the Gate: a PARENT between the commits the pointers stand on and the target.
    gate::change_a_commits_message_below_the_gate(&mut vault, fourth);
    assert_eq!(word(asked(&mut vault, verbs::POINTER_ADVANCE, &advance_args(repository, POINTER_HEAD, Some(first), fifth))), words::FOLD_DIFFERS);
    assert_eq!(pointer(&mut vault, repository, POINTER_HEAD).map(|seen| seen.to), Some(first), "the pointer stands where it stood");
    // A first advance of a new pointer meets the same row.
    assert_eq!(word(asked(&mut vault, verbs::POINTER_ADVANCE, &advance_args(repository, "kept", None, fifth))), words::FOLD_DIFFERS);

    // The fold stops at a commit ANOTHER pointer stands on: `release` was advanced to `third` under this same rule,
    // so a first advance of a new pointer to `third` folds nothing again and does not walk back to the root.
    // What an advance does not see: a row changed below a commit a pointer stands on. `code.verify` finds it.
    gate::change_a_commits_message_below_the_gate(&mut vault, second);
    assert_eq!(advance(&mut vault, repository, "kept", None, third), PointerAdvanced { to: third, from: None });
    assert_eq!(word(asked(&mut vault, verbs::VERIFY, &VerifyArgs { repository, head: third })), words::FOLD_DIFFERS);
    // The declared undo of an advance (the same verb, back to the old value) stops at once where a pointer stands.
    assert_eq!(advance(&mut vault, repository, "kept", Some(third), first), PointerAdvanced { to: first, from: Some(third) });
}

/// The key `code.file.document_bytes`: a file past it stays bytes. Its length is compared before any read.
#[test]
fn a_file_past_the_keys_ceiling_or_whose_tree_names_a_huge_length_is_one_unit_with_no_symbol_and_a_file_within_it_is_read() {
    let mut vault = vault();
    set(&mut vault, keys::FILE_DOCUMENT_BYTES, 24);
    let repository = repository(&mut vault);
    let (short, long) = ("pub fn short() {}\n", "pub fn marker_long() {}\npub fn marker_longer() {}\n");
    let first = commit(&mut vault, repository, None, "first", &[("src/short.rs", short), ("src/long.rs", long)]);
    advance(&mut vault, repository, POINTER_GREEN, None, first);
    vault.ticks(3);
    assert_eq!(gate::ingested(&mut vault).map(|kept| (kept.files, kept.symbols)), Some((2, 1)), "the file past the ceiling gave no symbol");
    let units = |vault: &mut Vault, at: Id, path: &str| {
        let blamed: Vec<UnitBlame> = call(vault, verbs::BLAME, &BlameArgs { repository, at, path: Some(path.into()) });
        blamed.into_iter().map(|blame| blame.unit).collect::<Vec<_>>()
    };
    assert_eq!(units(&mut vault, first, "src/long.rs"), ["file"], "past the ceiling: one unit, named by its bytes");
    assert!(units(&mut vault, first, "src/short.rs").iter().any(|unit| unit.ends_with("short")), "within the ceiling: read by unit");
    // The whole file is still read by `code.read`: the key refuses nothing.
    assert_eq!(file_at(&mut vault, repository, first, "src/long.rs"), long.as_bytes());

    // A tree row that names a huge length for bytes the vault holds: not one byte is asked for.
    let huge: TreeMap = [("src/huge.rs".to_owned(), TreePath::Bytes { hash: BlobHash::of(short.as_bytes()).0, bytes: 1 << 40, mode: 0o100_644 })].into();
    let second: CommitRecorded = call(&mut vault, verbs::COMMIT_RECORD, &CommitRecordArgs { repository, parent: Some(first), message: "second".into(), tree: TreeHanded::Hashes(huge), evidence: Vec::new() });
    assert_eq!(units(&mut vault, second.commit, "src/huge.rs"), ["file"]);
}

/// `code.blob` and `code.ingest` declare no reader rule: a pack that lists them in `hears` is told nothing of a
/// file and nothing of what the ingest made.
#[test]
fn a_pack_that_lists_code_blob_and_code_ingest_in_its_hears_is_told_nothing_of_a_file_or_of_the_ingests_row_while_a_pointers_move_is_heard() {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()).with_pack(hearer::declaration(), hearer::body()));
    vault.install(&declaration());
    vault.install(&hearer::declaration());
    let repository = repository(&mut vault);
    let first = commit(&mut vault, repository, None, "first", &[("src/lib.rs", "pub fn one() {}\n"), ("notes.txt", "marker-godwit")]);
    advance(&mut vault, repository, POINTER_HEAD, None, first);
    advance(&mut vault, repository, POINTER_GREEN, None, first);
    vault.ticks(6);
    let rows = vault.stored_rows();
    vault.reopen();
    let stored = rows.clone();
    let rows_of = |kind: &Name| stored.iter().filter(|(_, row)| &row.kind == kind).count();
    assert_eq!(rows_of(&kinds::BLOB), 2, "the two files' bytes are kept");
    let told: Vec<(Vec<u8>, hearer::Told)> = rows.into_iter().filter(|(key, _)| key.table == hearer::TOLD).map(|(key, row)| (key.key, row.read_in_form().expect("the hearer's row reads"))).collect();
    let of = |kind: &Name| told.iter().filter(|(key, _)| key.starts_with(kind.as_str().as_bytes())).collect::<Vec<_>>();
    assert!(of(&kinds::POINTER).iter().any(|(_, told)| told.given), "the hearer hears a pointer's move and is given its row: {told:?}");
    assert!(of(&kinds::BLOB).is_empty(), "it is told nothing of a file, not even the key that holds its hash: {told:?}");
    assert_eq!(rows_of(&kinds::INGEST), 1, "the ingest ran and kept its row");
    assert!(of(&kinds::INGEST).is_empty(), "it is told nothing of the ingest's row, which it lists in `hears`: {told:?}");
}

/// The old rule: a walk of a chain is never refused past a step count. The key `code.chain.commits` is 0, no
/// ceiling, until the Owner sets one; past the Owner's ceiling the answer is the ceiling's own word.
#[test]
fn a_walk_is_refused_only_past_a_ceiling_the_owner_set_with_a_word_of_its_own_that_names_its_key_and_the_value_0_is_no_ceiling() {
    let mut vault = vault();
    let repository = repository(&mut vault);
    let first = commit(&mut vault, repository, None, "first", &[("a.txt", "one")]);
    let second = commit(&mut vault, repository, Some(first), "second", &[("a.txt", "one"), ("b.txt", "two")]);
    let third = commit(&mut vault, repository, Some(second), "third", &[("a.txt", "one"), ("b.txt", "three")]);
    let verified: Verified = call(&mut vault, verbs::VERIFY, &VerifyArgs { repository, head: third });
    assert_eq!(verified.commits, 3, "the chain folds");

    set(&mut vault, keys::CHAIN_COMMITS, 2);
    let refused = proofs_host::refused(asked(&mut vault, verbs::VERIFY, &VerifyArgs { repository, head: third }));
    assert_eq!(refused.word, words::CHAIN_TOO_LONG);
    assert!(refused.why.contains(keys::CHAIN_COMMITS.as_str()), "the refusal names the key that would let it through: {}", refused.why);
    let within: Verified = call(&mut vault, verbs::VERIFY, &VerifyArgs { repository, head: second });
    assert_eq!(within.commits, 2);
    // The other walks say the same: an advance's fold, and a blame whose unit is older than the walk reaches.
    assert_eq!(word(asked(&mut vault, verbs::POINTER_ADVANCE, &advance_args(repository, POINTER_HEAD, None, third))), words::CHAIN_TOO_LONG);
    assert_eq!(word(asked(&mut vault, verbs::BLAME, &BlameArgs { repository, at: third, path: Some("a.txt".into()) })), words::CHAIN_TOO_LONG);
    let newest: Vec<UnitBlame> = call(&mut vault, verbs::BLAME, &BlameArgs { repository, at: third, path: Some("b.txt".into()) });
    assert_eq!(newest.iter().map(|blame| blame.commit).collect::<Vec<_>>(), [third], "a blame that ends within the ceiling is answered");

    // 0 is no ceiling, as the sibling key reads it: the default, and the value the Owner sets to take a ceiling away.
    set(&mut vault, keys::CHAIN_COMMITS, 0);
    let unbounded: Verified = call(&mut vault, verbs::VERIFY, &VerifyArgs { repository, head: third });
    assert_eq!(unbounded.commits, 3);
    assert_eq!(advance(&mut vault, repository, POINTER_HEAD, None, third), PointerAdvanced { to: third, from: None });
}

/// The restore checks the archived repository's row as the archive checks the live one.
#[test]
fn a_restore_of_a_repository_that_is_not_archived_or_not_there_answers_not_there() {
    let mut vault = vault();
    let repository = repository(&mut vault);
    let named = RepositoryNamed { repository };
    assert_eq!(word(asked(&mut vault, verbs::REPO_RESTORE, &named)), words::NOT_THERE, "a live repository is no archived one");
    assert_eq!(word(asked(&mut vault, verbs::REPO_RESTORE, &RepositoryNamed { repository: Id::of(TEST, &[b"no repository"]) })), words::NOT_THERE);
    let _: RepositoryNamed = call(&mut vault, verbs::REPO_ARCHIVE, &named);
    // From another place the archived repository is not there either.
    assert_eq!(word(vault.owner_frame(verbs::REPO_RESTORE, framed(&named, elsewhere()), elsewhere())), words::NOT_THERE);
    let _: RepositoryNamed = call(&mut vault, verbs::REPO_RESTORE, &named);
}

/// The old cases FIX 6258, 6868, 7348 and 7390: an erased author is not kept. As far as a read can keep the rule:
/// `code.blame`, `code.read` and the versions entry name an actor only while the act is still shown that person's
/// row. The versions entry's form is the pack `artifacts`' and holds an id, not an optional one: it names the id of
/// no one (`writer_withheld`). The stored stamp is the core's and still names them (need CODEH-N2): "no ROW names
/// them" is not passed.
#[test]
fn after_the_erase_of_an_actor_blame_a_commits_read_and_the_versions_entry_name_them_no_more() {
    let mut vault = owed::vault_with_artifacts();
    let repository = repository(&mut vault);
    let ada = vault.let_in("Ada", Some(home()));
    let hers = CommitRecordArgs { repository, parent: None, message: "hers".into(), tree: TreeHanded::Files(files(&[("a.txt", "one")])), evidence: Vec::new() };
    let first: CommitRecorded = decode(&proofs_host::done(vault.call(Some(ada.key.clone()), verbs::COMMIT_RECORD, framed(&hers, home()), home()), &verbs::COMMIT_RECORD).0);
    let blame = BlameArgs { repository, at: first.commit, path: None };
    let tree = ReadArgs { repository, at: At::Commit(first.commit), what: ReadWhat::Tree };
    let before: Vec<UnitBlame> = call(&mut vault, verbs::BLAME, &blame);
    let her = before[0].writer.expect("while she is there, the Owner is told who recorded the commit");
    assert_eq!(tree_at(&mut vault, repository, At::Commit(first.commit)).0.writer, Some(her));

    vault.erase(&core_pack_api::rows::store::RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, ada.person.id()), core_vault::log::log_place());
    let holds_her = |output: &[u8]| output.windows(32).any(|window| her.to_stored().windows(32).any(|part| part == window));
    for (verb, args) in [(verbs::BLAME, postcard::to_allocvec(&blame).unwrap()), (verbs::READ, postcard::to_allocvec(&tree).unwrap())] {
        let frame = ActInput { place: Some(home()), args, ..ActInput::default() };
        let (output, _) = proofs_host::done(vault.owner_frame(verb.clone(), frame, home()), &verb);
        assert!(!holds_her(&output), "the erased actor's id is in no answer of {verb}");
    }
    let after: Vec<UnitBlame> = call(&mut vault, verbs::BLAME, &blame);
    assert_eq!(after.iter().map(|blame| (blame.commit, blame.writer)).collect::<Vec<_>>(), [(first.commit, None)], "the unit is still blamed on its commit, with no actor");
    assert_eq!(tree_at(&mut vault, repository, At::Commit(first.commit)).0.writer, None);

    // A version of the port's published form holds a writer's id and cannot be left out (its number is its place in
    // the chain): it holds the id of no one, and her id is in no byte of the answer.
    advance(&mut vault, repository, POINTER_HEAD, None, first.commit);
    let asked_for = reads::ArtifactAsked { artifact: core_pack_api::rows::store::RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, repository) };
    let versions: Vec<reads::VersionSeen> = vault.owner(pack_artifacts::verbs::VERSIONS, &asked_for, home());
    assert_eq!(versions.iter().map(|version| version.writer).collect::<Vec<_>>(), [reads::writer_withheld()], "the versions entry names no one");
    assert!(!holds_her(&postcard::to_allocvec(&versions).unwrap()), "the erased actor's id is in no byte of the versions entry");
}

/// What a project member who may read the repository is told of a commit's writer. The id is answered only to a
/// caller whose view shows that person's row (a body cannot tell "erased" from "not shown": need CODEH-N2), and
/// today a member's view shows no person's row, not even their own: until CODEH-N2 the writer is answered to the
/// Owner alone. The commit and its message are answered to every reader of the repository.
#[test]
fn a_project_member_who_reads_the_repository_is_told_the_commit_and_its_message_and_no_writer_which_only_the_owner_is_told_until_the_core_marks_an_erased_actor() {
    let mut vault = vault();
    let repository = repository(&mut vault);
    let (ada, bea) = (vault.let_in("Ada", Some(home())), vault.let_in("Bea", Some(home())));
    let hers = CommitRecordArgs { repository, parent: None, message: "hers".into(), tree: TreeHanded::Files(files(&[("a.txt", "one")])), evidence: Vec::new() };
    let first: CommitRecorded = decode(&proofs_host::done(vault.call(Some(ada.key), verbs::COMMIT_RECORD, framed(&hers, home()), home()), &verbs::COMMIT_RECORD).0);
    let blame = BlameArgs { repository, at: first.commit, path: None };
    let mut told = |who| {
        let blamed: Vec<UnitBlame> = decode(&proofs_host::done(vault.call(who, verbs::BLAME, framed(&blame, home()), home()), &verbs::BLAME).0);
        assert_eq!(blamed.iter().map(|blame| (blame.commit, blame.message.as_str())).collect::<Vec<_>>(), [(first.commit, "hers")], "the commit and its message are answered");
        blamed[0].writer
    };
    let her = ada.person.id();
    assert_eq!((told(None), told(Some(bea.key)), told(Some(ada.key))), (Some(her), None, None), "the Owner; another member; the writer herself");
}

/// The chain's ceiling is none by default, and a walk still ends: two commit rows changed below the Gate to name
/// each other as parents (what another machine's rows could say too) end every walk with an answer.
#[test]
fn with_no_ceiling_a_chain_whose_rows_name_a_cycle_ends_the_walk_of_a_revert_of_the_versions_of_a_verify_and_of_a_blame() {
    let mut vault = owed::vault_with_artifacts();
    let repository = repository(&mut vault);
    let first = commit(&mut vault, repository, None, "first", &[("a.txt", "one")]);
    let second = commit(&mut vault, repository, Some(first), "second", &[("a.txt", "two")]);
    let other = commit(&mut vault, repository, None, "other", &[("b.txt", "other")]);
    advance(&mut vault, repository, POINTER_HEAD, None, second);
    gate::change_a_commit_below_the_gate(&mut vault, first, |changed| drop(changed.fields.insert("parent".to_owned(), pack_code_history::rows::id_text(second))));

    // `other` is no ancestor of `second`: the walk meets `second` again and ends.
    assert_eq!(word(asked(&mut vault, verbs::REVERT, &RevertArgs { repository, parent: second, to: other })), words::INVALID);
    assert_eq!(word(asked(&mut vault, verbs::VERIFY, &VerifyArgs { repository, head: second })), words::FOLD_DIFFERS);
    let asked_for = reads::ArtifactAsked { artifact: core_pack_api::rows::store::RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, repository) };
    assert_eq!(word(vault.owner_answer(pack_artifacts::verbs::VERSIONS, &asked_for, home())), words::FOLD_DIFFERS);
    let blamed: Vec<UnitBlame> = call(&mut vault, verbs::BLAME, &BlameArgs { repository, at: second, path: None });
    assert_eq!(blamed.iter().map(|blame| blame.commit).collect::<Vec<_>>(), [second], "the blame ends where it meets a commit again");
}
