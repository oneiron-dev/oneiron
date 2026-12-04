//! What every pack owes beyond the gate's own tests. The install with no step by hand is every test's first line;
//! the close, reopen and tick is sentence 4's test; the second reader is sentence 6's. Here: the erase, and the
//! one call of the port this pack fills.

use super::*;
use core_pack_api::rows::memory::{RecordId, TABLE_ENTITY, record_key};
use core_pack_api::rows::store::RowKey;
use pack_code_history::{PACK, kinds, leaned};

fn rows_of_the_pack(vault: &mut Vault) -> Vec<String> {
    let rows = vault.stored_rows().into_iter().filter(|(key, row)| key.table.is_under(&PACK) || row.kind.is_under(&PACK));
    rows.map(|(key, row)| format!("{} ({})", key.table, row.kind)).collect()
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
    let markers = ["marker-avocet", "marker-godwit", "marker-plover", "marker_curlew", "marker-knot", "marker_sanderling"];
    for marker in markers {
        assert!(!vault.tables_holding(marker.as_bytes()).is_empty(), "{marker} is stored before the erase");
    }
    let before = rows_of_the_pack(&mut vault);
    for kind in [kinds::REPOSITORY, kinds::SNAPSHOT, kinds::COMMIT, kinds::CHANGE, kinds::CONFLICT, kinds::POINTER, kinds::INGEST, kinds::BLOB, kinds::SYMBOL, kinds::EDGE] {
        assert!(before.iter().any(|row| row.ends_with(&format!("({kind})"))), "a row of {kind} is stored before the erase: {before:?}");
    }
    assert!(!vault.large_bytes_holding(b"marker_dunlin").is_empty(), "the files' bytes are stored before the erase");
    vault.reopen();

    proofs_host::done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    vault.erase(&RowKey::by_id(TABLE_ENTITY, repository), home());
    assert_eq!(rows_of_the_pack(&mut vault), Vec::<String>::new(), "no row of the pack's is left of the erased repository");
    for marker in markers {
        let held = vault.tables_holding(marker.as_bytes());
        assert!(held.is_empty(), "rows that still hold {marker:?}: {held:?}");
    }
    let bytes = vault.large_bytes_holding(b"marker_dunlin");
    assert!(bytes.is_empty(), "large bytes that still hold a file's words: {bytes:?}");
}

/// The port `artifacts.kind`, one call: the pack `artifacts` asks this pack, the filler the Owner named for the
/// kind `code.repository`, for a repository's versions, and is answered its commits under head, oldest first.
#[test]
fn the_pack_artifacts_is_answered_a_repositorys_commits_under_head_as_its_versions_in_the_ports_published_forms() {
    use core_pack_api::decls::setting::Value;
    use core_pack_api::rows::store::BlobHash;
    use pack_artifacts::forms as published;
    use pack_code_history::body::reads as mine;
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()).with_pack(pack_artifacts::declaration(), pack_artifacts::body()));
    vault.install(&declaration());
    vault.install(&pack_artifacts::declaration());
    // The Owner names the filler of the kind: one entry more in the map of the artifacts pack's risky key.
    let fillers = Value::Map([(pack_artifacts::kinds::FILE, pack_artifacts::PACK), (kinds::REPOSITORY, PACK)].into_iter().map(|(kind, pack)| (kind.as_str().to_owned(), Value::Name(pack))).collect());
    proofs_host::done(vault.set(None, pack_artifacts::keys::KIND_FILLERS, fillers), &Name::new("setting.set"));

    let repository = repository(&mut vault);
    let first = commit(&mut vault, repository, None, "first", &[("a.txt", "one")]);
    let second = commit(&mut vault, repository, Some(first), "second", &[("a.txt", "two"), ("b.txt", "new")]);
    advance(&mut vault, repository, POINTER_HEAD, None, second);
    let trees = [first, second].map(|commit| tree_at(&mut vault, repository, At::Commit(commit)).0);

    let artifact = RowKey::by_id(TABLE_ENTITY, repository);
    let versions: Vec<published::VersionSeen> = vault.owner(pack_artifacts::verbs::VERSIONS, &published::ArtifactAsked { artifact: artifact.clone() }, home());
    let seen: Vec<_> = versions.iter().map(|version| (version.number, version.hash, version.bytes, version.before, version.name.as_str(), version.media_type.as_str(), version.archived)).collect();
    assert_eq!(seen, [(1, BlobHash(trees[0].tree_hash), 3, None, "engine", mine::TREE_MEDIA_TYPE, false), (2, BlobHash(trees[1].tree_hash), 6, Some(1), "engine", mine::TREE_MEDIA_TYPE, false)]);
    assert_eq!(versions.iter().map(|version| (version.writer, version.written)).collect::<Vec<_>>(), trees.iter().map(|commit| (commit.writer, commit.written)).collect::<Vec<_>>());

    // This crate spells the port's forms a second time (it cannot name that crate): one request and one answer,
    // byte for byte.
    assert_eq!(postcard::to_allocvec(&mine::ArtifactAsked { artifact: artifact.clone() }).unwrap(), postcard::to_allocvec(&published::ArtifactAsked { artifact }).unwrap());
    let spelt: Vec<mine::VersionSeen> = versions.iter().map(|v| mine::VersionSeen { number: v.number, hash: v.hash, bytes: v.bytes, before: v.before, made_from: None, name: v.name.clone(), media_type: v.media_type.clone(), archived: v.archived, writer: v.writer, written: v.written }).collect();
    assert_eq!(postcard::to_allocvec(&spelt).unwrap(), postcard::to_allocvec(&versions).unwrap());
    assert_eq!((leaned::ARTIFACTS_KIND, leaned::ARTIFACTS_KIND_VERSIONS), (pack_artifacts::port::KIND, pack_artifacts::port::VERSIONS));
}
