//! What every pack owes beyond the gate's own tests. The install with no step by hand is every test's first line;
//! the close, reopen and tick is sentence 4's test; the second reader is sentence 6's. Here: the erase, and the
//! one call of the port this pack fills.

use super::*;
use core_pack_api::rows::memory::{TABLE_ENTITY};
use core_pack_api::rows::store::RowKey;
use pack_code_history::{PACK, kinds, leaned};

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
