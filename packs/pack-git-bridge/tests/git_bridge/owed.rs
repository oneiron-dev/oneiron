//! What every pack owes (the guide, part 6) beyond the gate's sentences: installed and used with no step by hand is
//! every test's set-up; the second reader is sentence 5's test. Here: close, reopen and tick; and the erase.

use crate::*;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::store::RowKey;
use pack_git_bridge::PACK;

fn rows_of_the_pack(vault: &mut Vault) -> Vec<String> {
    let rows = vault.stored_rows().into_iter().filter(|(key, row)| key.table.is_under(&PACK) || row.kind.is_under(&PACK));
    let mut named: Vec<String> = rows.map(|(key, row)| format!("{} ({})", key.table, row.kind)).collect();
    named.sort();
    vault.reopen();
    named
}

/// No ref can stand in this build (G3, G32): the origin and the empty refs read the same after a close and ticks.
#[test]
fn close_reopen_and_tick_give_the_same_origin_and_refs_once() {
    let mut vault = vault();
    let repository = repository(&mut vault);
    let before = seen(&mut vault, repository);
    assert!(before.origin.is_some());
    vault.reopen();
    vault.ticks(2);
    assert_eq!(seen(&mut vault, repository), before);
}

/// The origin and the large files are written from the repository's row: its erase takes every one and the large
/// file's bytes, with this pack switched off. Each distinctive value is found first. The refs and the keep rows are
/// written from the same row by the same `put`, but none can stand in this build (G3, G32).
#[test]
fn an_erase_of_the_repository_takes_its_origin_and_large_files_with_the_body_switched_off() {
    let mut vault = vault();
    let repository = repository(&mut vault);
    assert!(lfs_put_true(&mut vault, repository, b"large-file-marker-heron"));
    assert_eq!(rows_of_the_pack(&mut vault), vec!["git.lfs (git.lfs)", "git.origin (git.origin)"]);
    assert!(!vault.large_bytes_holding(b"large-file-marker-heron").is_empty(), "the large file's bytes are stored before the erase");
    vault.reopen();
    let rows_before = vault.tables_holding(b"large-file-marker-heron");

    vault.reopen();
    proofs_host::done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    vault.erase(&RowKey::by_id(TABLE_ENTITY, repository), home());
    assert_eq!(rows_of_the_pack(&mut vault), Vec::<String>::new(), "no row of the pack's is left of the erased repository");
    vault.reopen();
    assert_eq!(vault.large_bytes_holding(b"large-file-marker-heron"), Vec::<String>::new(), "the erase took the large file's bytes");
    vault.reopen();
    assert_eq!(vault.tables_holding(b"large-file-marker-heron"), Vec::<String>::new(), "no row keeps the bytes the put's input carried (before the erase: {rows_before:?})");
}
