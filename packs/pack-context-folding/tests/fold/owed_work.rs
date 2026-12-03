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

/// One fold in flight: the first ask owes the work with its own note in the order; a second ask made while it is
/// in flight waits beside it and is owed next when the first ends (here unlanded: no writer is reachable). Under
/// the Owner's row "reversible work never asks": under the default policy the work's act `fold.land` is asked first
/// (tests/fold/writer.rs proves that policy).
#[test]
fn a_second_ask_while_a_fold_is_in_flight_waits_and_is_owed_next_and_with_no_writer_reachable_no_epoch_lands() {
    let mut vault = vault();
    vault.never_ask_for_reversible_work();
    let turns = log(&mut vault, &["one", "two", "three", "four", "five"], home());
    let ask = |note: &str| CompactArgs { run: run(), turns: turns.clone(), note: Some(note.to_string()) };
    let _: CompactAsked = vault.owner(verbs::COMPACT, &ask("keep the seed list"), home());
    let _: CompactAsked = vault.owner(verbs::COMPACT, &ask("and the bed plan"), home());
    assert_eq!(rows_in(&mut vault, &kinds::PENDING), 2, "the ask in flight and the ask that waits");
    assert_eq!(fold_write_tries(&mut vault), 2, "one work for each fold, one after the other, one try each");
    assert!(work_ended_with(&mut vault, "fold.writer_unreachable"), "the try gave up by name where the writer's call would be");
    assert_eq!(rows_in(&mut vault, &kinds::PENDING), 0, "each ended fold answered its ask");
    assert_eq!(epochs(&mut vault), 0, "no epoch landed");
}

/// Under the Owner's row "reversible work never asks" (under the default policy the land act is asked first and an
/// erase before its yes ends the fold the same way: tests/fold/writer.rs).
#[test]
fn a_turn_of_the_span_erased_before_the_work_runs_ends_it_with_fold_source_gone_and_nothing_lands() {
    let mut vault = vault();
    vault.never_ask_for_reversible_work();
    let turns = log(&mut vault, &["one", "two", "three", "four", "five"], home());
    let _: CompactAsked = vault.owner(verbs::COMPACT, &CompactArgs { run: run(), turns: turns.clone(), note: None }, home());
    // The erase is confirmed by the Owner and taken on by ticks: the work's first try runs in those ticks.
    let tries = vault.erase(&turns[1], home()).into_iter().filter(|receipt| receipt.verb == verbs::WRITE && receipt.actor.kind == HolderKind::Pack).count() + fold_write_tries(&mut vault);
    assert_eq!(tries, 1, "the work ran once");
    assert!(work_ended_with(&mut vault, "fold.source_gone"), "it ended on the erased source");
    assert!(!work_ended_with(&mut vault, "fold.writer_unreachable"), "before the writer");
    assert_eq!(epochs(&mut vault), 0, "no epoch landed");
}
