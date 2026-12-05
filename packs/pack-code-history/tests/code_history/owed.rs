//! What every pack owes beyond the gate's own tests. The install with no step by hand is every test's first line;
//! the close, reopen and tick is sentence 4's test; the second reader is sentence 6's. Here: the erase, and the
//! one call of the port this pack fills.

use super::*;
use core_pack_api::rows::memory::{RecordId, TABLE_ENTITY, record_key};
use core_pack_api::rows::store::RowKey;
use pack_code_history::{PACK, kinds, leaned};

fn rows_of_the_pack(vault: &mut Vault) -> Vec<String> {
    let rows = vault.stored_rows().into_iter().filter(|(key, row)| key.table.is_under(&PACK) || row.kind.is_under(&PACK));
    let named = rows.map(|(key, row)| format!("{} ({})", key.table, row.kind)).collect();
    vault.reopen();
    named
}

/// An erase of the repository takes everything: its commits, trees, pointers, changes, conflicts, the ingest's
/// row and the bytes of its files, with the body switched off.
#[test]
fn an_erase_of_the_repository_takes_its_commits_trees_pointers_changes_conflicts_and_bytes_with_the_body_switched_off() {
    let mut vault = vault();
    let named: RepositoryNamed = call(&mut vault, verbs::REPO_REGISTER, &RegisterArgs { name: "marker-avocet".into(), kept: Kept::ByPointer { folder: "/outside/marker-godwit".into() }, came_from: String::new() });
    let repository = named.repository;
    let first = commit(&mut vault, repository, None, "marker-plover first", &[("src/marker_curlew.rs", "pub fn marker_dunlin() { marker_sanderling(); }\npub fn marker_sanderling() {}\n")]);
    let second = commit(&mut vault, repository, Some(first), "second", &[("src/marker_curlew.rs", "pub fn marker_dunlin() { }\n")]);
    advance(&mut vault, repository, POINTER_GREEN, None, first);
    advance(&mut vault, repository, POINTER_HEAD, None, second);
    let reverted: CommitRecorded = call(&mut vault, verbs::REVERT, &RevertArgs { repository, parent: second, to: first });
    let _: ChangeNamed = call(&mut vault, verbs::CHANGE_OPEN, &ChangeOpenArgs { repository, base: reverted.commit, intent: "marker-knot intent".into() });
    let trees = ["1111111111111111111111111111111111111111", "2222222222222222222222222222222222222222", "3333333333333333333333333333333333333333"].map(String::from);
    let open: ConflictNamed = call(&mut vault, verbs::CONFLICT_RECORD, &ConflictRecordArgs { repository, branch: "feature/a".into(), trees, paths: vec!["src/marker_curlew.rs".into()], proposals: Vec::new(), evidence: vec![record_key(RecordId(first))] });
    let _: ConflictNamed = call(&mut vault, verbs::CONFLICT_RESOLVE, &ConflictResolveArgs { repository, conflict: open.conflict, resolved_tree: "2222222222222222222222222222222222222222".into(), paths: vec!["src/marker_curlew.rs".into()] });
    vault.ticks(3);

    // Where the words sit before the erase.
    // Since 0.2.0: a file of the repository as a document; its path and its text go with the repository.
    let opened: FileOpened = call(&mut vault, verbs::FILE_OPEN, &FileOpenArgs { repository, path: "src/marker_whimbrel.rs".into(), text: "pub fn marker_turnstone() {}\n".into() });
    // A commit over it at another path: its name row goes with the repository too.
    let renamed = vec![FileNamed { path: "src/marker_stint.rs".into(), file: opened.file, mode: 0o100_644 }];
    let _: CommitRecorded = call(&mut vault, verbs::COMMIT_RECORD, &CommitRecordArgs { repository, parent: Some(second), message: "documents".into(), tree: TreeHanded::Documents { files: renamed, bytes: Vec::new() }, evidence: Vec::new() });
    let markers = ["marker-avocet", "marker-godwit", "marker-plover", "marker_curlew", "marker-knot", "marker_sanderling", "marker_whimbrel", "marker_turnstone", "marker_stint"];
    for marker in markers {
        assert!(!vault.tables_holding(marker.as_bytes()).is_empty(), "{marker} is stored before the erase");
    }
    let before = rows_of_the_pack(&mut vault);
    for kind in [kinds::REPOSITORY, kinds::SNAPSHOT, kinds::COMMIT, kinds::CHANGE, kinds::CONFLICT, kinds::POINTER, kinds::INGEST, kinds::BLOB, kinds::SYMBOL, kinds::EDGE, kinds::FILE, kinds::PATH_NAME] {
        assert!(before.iter().any(|row| row.ends_with(&format!("({kind})"))), "a row of {kind} is stored before the erase: {before:?}");
    }
    assert!(!vault.large_bytes_holding(b"marker_dunlin").is_empty(), "the files' bytes are stored before the erase");
    vault.reopen();

    proofs_host::done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    vault.erase(&RowKey::by_id(TABLE_ENTITY, repository), home());
    assert_eq!(rows_of_the_pack(&mut vault), Vec::<String>::new(), "no row of the pack's is left of the erased repository");
    for marker in markers {
        // A conflict claim keeps its value in hex: the scan looks for the word as written and in hex.
        let hexed: String = marker.bytes().map(|byte| format!("{byte:02x}")).collect();
        let held = [vault.tables_holding(marker.as_bytes()), vault.tables_holding(hexed.as_bytes())].concat();
        assert!(held.is_empty(), "rows that still hold {marker:?}: {held:?}");
    }
    let bytes = vault.large_bytes_holding(b"marker_dunlin");
    assert!(bytes.is_empty(), "large bytes that still hold a file's words: {bytes:?}");
}

/// A rooted vault with this pack and the pack `artifacts`, where the Owner has named this pack the filler of the
/// kind `code.repository`: one entry more in the map of the artifacts pack's risky key.
pub fn vault_with_artifacts() -> Vault {
    use core_pack_api::decls::setting::Value;
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()).with_pack(pack_artifacts::declaration(), pack_artifacts::body()));
    vault.install(&declaration());
    vault.install(&pack_artifacts::declaration());
    let fillers = Value::Map([(pack_artifacts::kinds::FILE, pack_artifacts::PACK), (kinds::REPOSITORY, PACK)].into_iter().map(|(kind, pack)| (kind.as_str().to_owned(), Value::Name(pack))).collect());
    proofs_host::done(vault.set(None, pack_artifacts::keys::KIND_FILLERS, fillers), &Name::new("setting.set"));
    vault
}

/// The port `artifacts.kind`, one call: the pack `artifacts` asks this pack, the filler the Owner named for the
/// kind `code.repository`, for a repository's versions, and is answered its commits under head, oldest first.
#[test]
fn the_pack_artifacts_is_answered_a_repositorys_commits_under_head_as_its_versions_in_the_ports_published_forms() {
    use core_pack_api::rows::store::BlobHash;
    use pack_artifacts::forms as published;
    use pack_code_history::body::reads as mine;
    let mut vault = vault_with_artifacts();

    let repository = repository(&mut vault);
    let first = commit(&mut vault, repository, None, "first", &[("a.txt", "one")]);
    let second = commit(&mut vault, repository, Some(first), "second", &[("a.txt", "two"), ("b.txt", "new")]);
    advance(&mut vault, repository, POINTER_HEAD, None, second);
    let trees = [first, second].map(|commit| tree_at(&mut vault, repository, At::Commit(commit)).0);

    let artifact = RowKey::by_id(TABLE_ENTITY, repository);
    let versions: Vec<published::VersionSeen> = vault.owner(pack_artifacts::verbs::VERSIONS, &published::ArtifactAsked { artifact: artifact.clone() }, home());
    let seen: Vec<_> = versions.iter().map(|version| (version.number, version.hash, version.bytes, version.before, version.name.as_str(), version.media_type.as_str(), version.archived)).collect();
    assert_eq!(seen, [(1, BlobHash(trees[0].tree_hash), 3, None, "engine", mine::TREE_MEDIA_TYPE, false), (2, BlobHash(trees[1].tree_hash), 6, Some(1), "engine", mine::TREE_MEDIA_TYPE, false)]);
    assert_eq!(versions.iter().map(|version| (Some(version.writer), version.written)).collect::<Vec<_>>(), trees.iter().map(|commit| (commit.writer, commit.written)).collect::<Vec<_>>());

    // This crate spells the port's forms a second time (it cannot name that crate): one request and one answer,
    // byte for byte.
    assert_eq!(postcard::to_allocvec(&mine::ArtifactAsked { artifact: artifact.clone() }).unwrap(), postcard::to_allocvec(&published::ArtifactAsked { artifact }).unwrap());
    let spelt: Vec<mine::VersionSeen> = versions.iter().map(|v| mine::VersionSeen { number: v.number, hash: v.hash, bytes: v.bytes, before: v.before, made_from: None, name: v.name.clone(), media_type: v.media_type.clone(), archived: v.archived, writer: v.writer, written: v.written }).collect();
    assert_eq!(postcard::to_allocvec(&spelt).unwrap(), postcard::to_allocvec(&versions).unwrap());
    assert_eq!((leaned::ARTIFACTS_KIND, leaned::ARTIFACTS_KIND_VERSIONS), (pack_artifacts::port::KIND, pack_artifacts::port::VERSIONS));
}

/// `code.blame` over recorded trees: each unit names the commit that last changed it, with who recorded that
/// commit and why; a unit nobody touched since stays with its older commit and its own actor.
#[test]
fn a_blame_names_for_each_unit_the_commit_that_last_changed_it_and_who_recorded_it() {
    let mut vault = vault();
    let repository = repository(&mut vault);
    let ada = vault.let_in("Ada", Some(home()));
    let first = commit(&mut vault, repository, None, "the first two", &[("src/lib.rs", "pub fn one() {}\n\npub fn two() {}\n"), ("notes.txt", "plain\n")]);
    // Ada changes `two` alone, and adds a line above `one` that is no part of it.
    let hers = CommitRecordArgs { repository, parent: Some(first), message: "two answers".into(), tree: TreeHanded::Files(files(&[("src/lib.rs", "\n\npub fn one() {}\n\npub fn two() { 2; }\n"), ("notes.txt", "plain\n")])), evidence: Vec::new() };
    let second: CommitRecorded = decode(&proofs_host::done(vault.call(Some(ada.key.clone()), verbs::COMMIT_RECORD, framed(&hers, home()), home()), &verbs::COMMIT_RECORD).0);
    let (owner, member) = (tree_at(&mut vault, repository, At::Commit(first)).0.writer, tree_at(&mut vault, repository, At::Commit(second.commit)).0.writer);
    assert_ne!(owner, member, "two actors recorded the two commits");

    let blamed: Vec<UnitBlame> = call(&mut vault, verbs::BLAME, &BlameArgs { repository, at: second.commit, path: None });
    let of = |path: &str, unit_ends: &str| blamed.iter().find(|blame| blame.path == path && blame.unit.ends_with(unit_ends)).unwrap_or_else(|| panic!("a unit {unit_ends} of {path}: {blamed:?}"));
    assert_eq!(blamed.len(), 4, "two definitions, the text between them and one plain file: {blamed:?}");
    assert_eq!((of("src/lib.rs", "file-residual").commit, of("src/lib.rs", "file-residual").writer), (second.commit, member), "the lines she added above are hers");
    assert_eq!((of("src/lib.rs", "one").commit, of("src/lib.rs", "one").writer, of("src/lib.rs", "one").message.as_str()), (first, owner, "the first two"));
    assert_eq!((of("src/lib.rs", "two").commit, of("src/lib.rs", "two").writer, of("src/lib.rs", "two").message.as_str()), (second.commit, member, "two answers"));
    assert_eq!((of("notes.txt", "file").commit, of("notes.txt", "file").writer), (first, owner));
    let one_path: Vec<UnitBlame> = call(&mut vault, verbs::BLAME, &BlameArgs { repository, at: second.commit, path: Some("notes.txt".into()) });
    assert_eq!(one_path.iter().map(|blame| blame.path.as_str()).collect::<Vec<_>>(), ["notes.txt"]);
}

/// The key `code.snapshot.files` refuses nothing: a tree with more paths is kept in parts of that size, read
/// whole, and its chain folds.
#[test]
fn a_tree_with_more_paths_than_the_snapshot_keys_value_is_kept_in_parts_and_read_whole() {
    use core_pack_api::decls::setting::Value;
    let mut vault = vault();
    proofs_host::done(vault.set(None, pack_code_history::keys::SNAPSHOT_FILES, Value::Int(2)), &Name::new("setting.set"));
    let repository = repository(&mut vault);
    let of = [("a.txt", "a"), ("b.txt", "b"), ("c/d.txt", "d"), ("c/e.txt", "e"), ("f.txt", "f")];
    let recorded = commit(&mut vault, repository, None, "five paths", &of);
    assert_eq!(tree_at(&mut vault, repository, At::Commit(recorded)).1, hashes(&of));
    let verified: Verified = call(&mut vault, verbs::VERIFY, &VerifyArgs { repository, head: recorded });
    assert_eq!(verified.commits, 1);
    let parts = rows_of_the_pack(&mut vault).into_iter().filter(|row| row.ends_with(&format!("({})", kinds::SNAPSHOT))).count();
    assert_eq!(parts, 3, "five paths in parts of two");
}

/// The undo verbs: an archived repository is out of reach and comes back whole with the restore; a withdrawn
/// change is archived, and nothing of either is deleted.
#[test]
fn an_archived_repository_is_out_of_reach_until_its_restore_and_a_withdrawn_change_is_archived_not_deleted() {
    let mut vault = vault();
    let repository = repository(&mut vault);
    let first = commit(&mut vault, repository, None, "first", &[("a.txt", "one")]);
    let change: ChangeNamed = call(&mut vault, verbs::CHANGE_OPEN, &ChangeOpenArgs { repository, base: first, intent: "marker-knot intent".into() });
    assert_eq!(word(asked(&mut vault, verbs::CHANGE_OPEN, &ChangeOpenArgs { repository, base: repository, intent: "no such base".into() })), pack_code_history::words::NOT_THERE);
    let _: ChangeNamed = call(&mut vault, verbs::CHANGE_WITHDRAW, &change);
    assert_eq!(word(asked(&mut vault, verbs::CHANGE_WITHDRAW, &change)), pack_code_history::words::NOT_THERE, "a withdrawn change is withdrawn once");
    assert!(!vault.tables_holding(b"marker-knot intent").is_empty(), "the withdrawn change's intent is kept");
    vault.reopen();

    let named = RepositoryNamed { repository };
    let _: RepositoryNamed = call(&mut vault, verbs::REPO_ARCHIVE, &named);
    let read = ReadArgs { repository, at: At::Commit(first), what: ReadWhat::Tree };
    assert_eq!(word(asked(&mut vault, verbs::READ, &read)), pack_code_history::words::NOT_THERE);
    let _: RepositoryNamed = call(&mut vault, verbs::REPO_RESTORE, &named);
    assert_eq!(file_at(&mut vault, repository, first, "a.txt"), b"one", "nothing was deleted");
}

/// A verb called at a wider place keeps the repository's rows at the repository's own project: a member of the
/// project alone reads what the Owner recorded from the whole world.
#[test]
fn a_commit_recorded_from_a_wider_place_is_kept_at_the_repositorys_project_and_read_by_its_members() {
    let mut vault = vault();
    // A real project, started with the core's verbs, whose rows sit in the world `home`.
    let project = vault.start_project("engine", home().world);
    assert!(project.is_inside(&home()) && project != home());
    let registered = vault.owner_frame(verbs::REPO_REGISTER, framed(&RegisterArgs { name: "engine".into(), kept: Kept::InVault, came_from: String::new() }, project), project);
    let repository = decode::<RepositoryNamed>(&proofs_host::done(registered, &verbs::REPO_REGISTER).0).repository;
    // The Owner acts at the whole world, which holds the project.
    let recorded = commit(&mut vault, repository, None, "from the whole world", &[("a.txt", "one")]);
    advance(&mut vault, repository, POINTER_HEAD, None, recorded);
    let _: ChangeNamed = call(&mut vault, verbs::CHANGE_OPEN, &ChangeOpenArgs { repository, base: recorded, intent: "an intent".into() });

    let cy = vault.let_in("Cy", Some(project));
    let read = ReadArgs { repository, at: At::Pointer(POINTER_HEAD.into()), what: ReadWhat::File { path: "a.txt".into(), from: 0, len: 8 } };
    let answer = vault.call(Some(cy.key.clone()), verbs::READ, framed(&read, project), project);
    let ReadAnswer::File { bytes, .. } = decode(&proofs_host::done(answer, &verbs::READ).0) else { panic!("a file was asked for") };
    assert_eq!(bytes, b"one");
    let elsewhere_in_the_world: Vec<String> = vault.stored_rows().into_iter().filter(|(key, row)| (key.table.is_under(&PACK) || row.kind.is_under(&PACK)) && row.place != project).map(|(key, row)| format!("{} ({})", key.table, row.kind)).collect();
    assert_eq!(elsewhere_in_the_world, Vec::<String>::new(), "every row of the repository sits at its project");
}

/// The doors of the tree and of the two reads no sentence names: `code.diff` answers the paths that came, went and
/// changed, with the unit that changed; `code.read` answers a stretch of a file and its whole length; a tree that
/// breaks a rule of its form, and a parent of another repository, are refused and nothing is written.
#[test]
fn a_diff_names_the_paths_and_the_unit_that_changed_a_read_answers_a_stretch_and_a_tree_that_breaks_a_rule_is_refused() {
    use pack_code_history::words;
    let mut vault = vault();
    let repository = repository(&mut vault);
    let first = commit(&mut vault, repository, None, "first", &[("src/lib.rs", "pub fn one() {}\n\npub fn two() {}\n"), ("gone.txt", "going"), ("same.txt", "same")]);
    let second = commit(&mut vault, repository, Some(first), "second", &[("src/lib.rs", "pub fn one() {}\n\npub fn two() { 2; }\n"), ("came.txt", "coming"), ("same.txt", "same")]);

    let diffs: Vec<PathDiff> = call(&mut vault, verbs::DIFF, &DiffArgs { repository, from: first, to: second, path: None });
    assert_eq!(diffs.iter().map(|diff| (diff.path.as_str(), diff.change)).collect::<Vec<_>>(), [("came.txt", PathChange::Added), ("gone.txt", PathChange::Removed), ("src/lib.rs", PathChange::Changed)]);
    let units = &diffs[2].units;
    assert!(units.contains("two") && units.contains("2;") && !units.contains("fn one"), "the unit that changed, and not the one that did not: {units}");
    let one: Vec<PathDiff> = call(&mut vault, verbs::DIFF, &DiffArgs { repository, from: first, to: second, path: Some("gone.txt".into()) });
    assert_eq!(one.iter().map(|diff| diff.path.as_str()).collect::<Vec<_>>(), ["gone.txt"]);
    let back: Vec<PathDiff> = call(&mut vault, verbs::DIFF, &DiffArgs { repository, from: second, to: first, path: Some("gone.txt".into()) });
    assert_eq!(back.iter().map(|diff| diff.change).collect::<Vec<_>>(), [PathChange::Added], "the other way round it came");

    let stretch = ReadArgs { repository, at: At::Commit(second), what: ReadWhat::File { path: "came.txt".into(), from: 2, len: 3 } };
    let ReadAnswer::File { bytes, total, mode, .. } = call(&mut vault, verbs::READ, &stretch) else { panic!("a file was asked for") };
    assert_eq!((bytes.as_slice(), total, mode), (b"min".as_slice(), 6, 0o100_644));
    // A file with no bytes is a file: kept, named by the tree and read as nothing.
    let third = commit(&mut vault, repository, Some(second), "an empty file", &[("empty/.keep", ""), ("same.txt", "same")]);
    assert_eq!(file_at(&mut vault, repository, third, "empty/.keep"), b"");
    assert_eq!(tree_at(&mut vault, repository, At::Commit(third)).1, hashes(&[("empty/.keep", ""), ("same.txt", "same")]));
    let no_path = ReadArgs { repository, at: At::Commit(second), what: ReadWhat::File { path: "gone.txt".into(), from: 0, len: 1 } };
    assert_eq!(word(asked(&mut vault, verbs::READ, &no_path)), words::NOT_THERE);

    // A tree that breaks a rule of its form is refused: a path that climbs out, a path named twice, a mode no tree keeps.
    let record = |tree: Vec<FileBytes>, parent: Option<Id>| CommitRecordArgs { repository, parent, message: "refused".into(), tree: TreeHanded::Files(tree), evidence: Vec::new() };
    let file = |path: &str, mode: u32| FileBytes { path: path.into(), mode, bytes: b"x".to_vec() };
    for tree in [vec![file("../outside.txt", 0o100_644)], vec![file("a.txt", 0o100_644), file("a.txt", 0o100_755)], vec![file("a.txt", 0o777)], vec![file("a//b.txt", 0o100_644)]] {
        assert_eq!(word(asked(&mut vault, verbs::COMMIT_RECORD, &record(tree, Some(second)))), words::INVALID);
    }
    // A parent of another repository is no parent here.
    let other: RepositoryNamed = call(&mut vault, verbs::REPO_REGISTER, &RegisterArgs { name: "another".into(), kept: Kept::InVault, came_from: String::new() });
    let theirs = commit(&mut vault, other.repository, None, "theirs", &[("t.txt", "t")]);
    assert_eq!(word(asked(&mut vault, verbs::COMMIT_RECORD, &record(vec![file("a.txt", 0o100_644)], Some(theirs)))), words::NOT_THERE);
    assert_eq!(word(asked(&mut vault, verbs::POINTER_ADVANCE, &advance_args(repository, POINTER_HEAD, None, theirs))), words::NOT_THERE);
    assert_eq!(word(asked(&mut vault, verbs::POINTER_ADVANCE, &advance_args(repository, "-not-a-label", None, second))), words::INVALID);
}

/// The erase of ONE file content's bytes. (Not sentence 7 of the gate, which erases a file with its document and
/// forks: this is its half over bytes.) A path is a name a person chose, whatever the file holds (the lead's ruling):
/// at the erase's own commit the bytes, the symbols read from them, their edges, both paths that named them (it is
/// renamed by a second commit) and a conflict that names only such a path are gone from every table, plain and in
/// hex, and from the large bytes. No answer of `code.read`, `code.blame` or `code.diff` at either commit names them;
/// a read of that path answers `code.version_missing`, and every other path is served.
#[test]
fn an_erase_of_one_files_bytes_takes_its_symbols_their_edges_every_path_that_named_them_and_a_conflict_on_that_path_while_the_rest_is_served() {
    use core_pack_api::rows::store::BlobHash;
    let mut vault = vault();
    let repository = repository(&mut vault);
    let erased = "pub fn marker_whimbrel() { marker_turnstone(); kept(); }\npub fn marker_turnstone() {}\n";
    let (erased_path, renamed_path) = ("src/marker_redshank.rs", "src/marker_greenshank.rs");
    let kept = ("src/kept.rs", "pub fn kept() {}\n");
    let first = commit(&mut vault, repository, None, "first", &[(erased_path, erased), kept]);
    let second = commit(&mut vault, repository, Some(first), "second", &[(renamed_path, erased), kept]);
    advance(&mut vault, repository, POINTER_GREEN, None, second);
    // A conflict that names only a path of bytes copies it (in hex, in the claim's value): it is written from them.
    let trees = ["1111111111111111111111111111111111111111", "2222222222222222222222222222222222222222", "3333333333333333333333333333333333333333"].map(String::from);
    let _: ConflictNamed = call(&mut vault, verbs::CONFLICT_RECORD, &ConflictRecordArgs { repository, branch: "feature/a".into(), trees, paths: vec![renamed_path.into()], proposals: Vec::new(), evidence: Vec::new() });
    vault.ticks(3);
    let (symbols, edges) = super::gate::symbols_and_edges(&mut vault);
    assert_eq!((symbols.len(), edges.len()), (3, 4), "three symbols, two neighbours and two mentions before the erase: {symbols:?} {edges:?}");
    let markers = ["marker_whimbrel", "marker_turnstone", "marker_redshank", "marker_greenshank"];
    for marker in markers {
        assert!(!vault.tables_holding(marker.as_bytes()).is_empty(), "{marker} is stored before the erase");
    }
    assert!(!vault.large_bytes_holding(b"marker_whimbrel").is_empty(), "the file's bytes are stored before the erase");
    vault.reopen();

    let bytes_row = RowKey::new(kinds::BLOB, [&repository.to_stored()[..], b"/", &BlobHash::of(erased.as_bytes()).0[..]].concat());
    vault.erase(&bytes_row, home());
    // At the erase's own commit, before any reopen: every table, plain and in hex, then the large bytes.
    let rows = vault.stored_rows();
    for marker in markers {
        let hexed: String = marker.bytes().map(|byte| format!("{byte:02x}")).collect();
        let held_in = |bytes: &[u8]| [marker.as_bytes(), hexed.as_bytes()].iter().any(|needle| bytes.windows(needle.len()).any(|window| window == *needle));
        let held: Vec<String> = rows.iter().filter(|(key, row)| held_in(&row.body) || held_in(&key.key)).map(|(key, row)| format!("{} ({})", key.table, row.kind)).collect();
        assert!(held.is_empty(), "rows that still hold {marker:?} at the erase's commit: {held:?}");
        let bytes = vault.large_bytes_holding(marker.as_bytes());
        assert!(bytes.is_empty(), "large bytes that still hold {marker:?}: {bytes:?}");
    }
    vault.reopen();
    assert_eq!(super::gate::symbols_and_edges(&mut vault), (vec!["kept".to_owned()], Vec::new()), "the symbols read from the erased bytes and their edges are gone");

    for (commit, path) in [(first, erased_path), (second, renamed_path)] {
        let read = ReadArgs { repository, at: At::Commit(commit), what: ReadWhat::File { path: path.into(), from: 0, len: u64::MAX } };
        assert_eq!(word(asked(&mut vault, verbs::READ, &read)), pack_code_history::words::VERSION_MISSING, "the erased path at a commit that named it");
        assert_eq!(file_at(&mut vault, repository, commit, kept.0), kept.1.as_bytes(), "the rest is served");
        assert_eq!(tree_at(&mut vault, repository, At::Commit(commit)).1, hashes(&[kept]), "a tree serves the paths whose names stand");
    }
    // The erased path and a path no commit ever named get one refusal, word and why alike, and its why says nothing
    // of an erase: a probe learns no name and no erase from it.
    let refusal = |vault: &mut Vault, path: &str| proofs_host::refused(asked(vault, verbs::READ, &ReadArgs { repository, at: At::Commit(first), what: ReadWhat::File { path: path.into(), from: 0, len: u64::MAX } }));
    let (erased_answer, never_answer) = (refusal(&mut vault, erased_path), refusal(&mut vault, "src/never_named.rs"));
    assert_eq!((&erased_answer.word, &erased_answer.why), (&never_answer.word, &never_answer.why), "the erased path and a path never named answer alike");
    assert!(!never_answer.why.contains("erase"), "the why of a path never named says nothing of an erase: {}", never_answer.why);
    let verified: Verified = call(&mut vault, verbs::VERIFY, &VerifyArgs { repository, head: second });
    assert_eq!(verified.commits, 2, "the commits still fold: a tree row keeps the bytes' hash and the id of its name row, never the path");
    let mut answers = Vec::new();
    for commit in [first, second] {
        let blames: Vec<UnitBlame> = call(&mut vault, verbs::BLAME, &BlameArgs { repository, at: commit, path: None });
        answers.push(format!("{:?} {blames:?}", tree_at(&mut vault, repository, At::Commit(commit))));
    }
    for (from, to) in [(first, second), (second, first)] {
        let diffs: Vec<PathDiff> = call(&mut vault, verbs::DIFF, &DiffArgs { repository, from, to, path: None });
        answers.push(format!("{diffs:?}"));
    }
    answers.push(format!("{:?}", call::<_, ReadAnswer>(&mut vault, verbs::READ, &ReadArgs { repository, at: At::Commit(second), what: ReadWhat::Conflicts })));
    for marker in markers {
        assert!(answers.iter().all(|answer| !answer.contains(marker)), "an answer of code.read, code.blame or code.diff names {marker:?}: {answers:?}");
    }
}
