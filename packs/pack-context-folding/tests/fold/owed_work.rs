//! `fold.compact` and the owed work `fold.write`, through the base host: one fold in flight for a run, every source
//! checked at the version read, nothing landed without a writer.

use crate::set_up::{home, log, rows_in, run, vault};
use core_pack_api::rows::memory::TABLE_ENTITY;
use pack_context_folding::forms::{CompactArgs, CompactAsked};
use pack_context_folding::{kinds, verbs};
use core_pack_api::decls::grant::HolderKind;
use proofs_host::Vault;

/// How many tries of `fold.write` the ticks ran.
fn fold_write_tries(vault: &mut Vault) -> usize {
    vault.ticks(6).into_iter().filter(|receipt| receipt.verb == verbs::WRITE && receipt.actor.kind == HolderKind::Pack).count()
}

/// Whether the core's row of the owed work holds the word its try gave up with.
fn work_ended_with(vault: &mut Vault, word: &str) -> bool {
    let tables = vault.tables_holding(word.as_bytes());
    vault.reopen();
    tables.iter().any(|table| table == "run.work (run.work)")
}

fn epochs(vault: &mut Vault) -> usize {
    let rows = vault.stored_rows().into_iter().filter(|(key, row)| key.table == TABLE_ENTITY && row.kind == kinds::EPOCH).count();
    vault.reopen();
    rows
}

#[test]
fn two_asks_to_fold_one_run_owe_one_work_whose_note_joins_both_and_with_no_writer_reachable_no_epoch_lands_and_the_raw_window_stays() {
    let mut vault = vault();
    let turns = log(&mut vault, &["one", "two", "three", "four", "five"], home());
    let ask = |note: &str| CompactArgs { run: run(), turns: turns.clone(), note: Some(note.to_string()) };
    let _: CompactAsked = vault.owner(verbs::COMPACT, &ask("keep the seed list"), home());
    let _: CompactAsked = vault.owner(verbs::COMPACT, &ask("and the bed plan"), home());
    assert_eq!(rows_in(&mut vault, &kinds::PENDING), 1, "one ask stands for the run");
    assert!(!vault.tables_holding(b"keep the seed list\nand the bed plan").is_empty(), "the second ask joined its note to the first");
    vault.reopen();
    assert_eq!(fold_write_tries(&mut vault), 1, "one work for the run, one try");
    assert!(work_ended_with(&mut vault, "fold.writer_unreachable"), "the try gave up by name where the writer's call would be");
    assert_eq!(epochs(&mut vault), 0, "no epoch landed");
}

#[test]
fn a_turn_of_the_span_erased_before_the_work_runs_ends_it_with_fold_source_gone_and_nothing_lands() {
    let mut vault = vault();
    let turns = log(&mut vault, &["one", "two", "three", "four", "five"], home());
    let _: CompactAsked = vault.owner(verbs::COMPACT, &CompactArgs { run: run(), turns: turns.clone(), note: None }, home());
    // The erase is confirmed by the Owner and taken on by ticks: the work's first try runs in those ticks.
    let tries = vault.erase(&turns[1], home()).into_iter().filter(|receipt| receipt.verb == verbs::WRITE && receipt.actor.kind == HolderKind::Pack).count() + fold_write_tries(&mut vault);
    assert_eq!(tries, 1, "the work ran once");
    assert!(work_ended_with(&mut vault, "fold.source_gone"), "it ended on the erased source");
    assert!(!work_ended_with(&mut vault, "fold.writer_unreachable"), "before the writer");
    assert_eq!(epochs(&mut vault), 0, "no epoch landed");
}
