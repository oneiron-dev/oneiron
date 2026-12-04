//! `fold.compact` and the owed work `fold.write`, through the base host: one fold in flight for a run, every source
//! checked at the version read, nothing landed without a writer.

use crate::set_up::{home, log, run, vault};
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
    assert_eq!(crate::set_up::asks_left(&mut vault), 2, "the ask in flight and the ask that waits");
    assert_eq!(fold_write_tries(&mut vault), 2, "one work for each fold, one after the other, one try each");
    assert!(work_ended_with(&mut vault, "fold.writer_unreachable"), "the try gave up by name where the writer's call would be");
    assert_eq!(crate::set_up::asks_and_notes_left(&mut vault), 0, "each ended fold answered its ask");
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

/// (the outside reading's HIGH 1) The work's order travels in the core's queued work with keys and versions only: the asker's note
/// stands in its own row, written from the turns the ask was made on, and in no queued work. With the pack switched
/// off, before any tick of the work, an erase of a turn the ask was made on leaves the note in NO stored row.
#[test]
fn with_the_body_switched_off_an_erase_of_an_asked_on_turn_leaves_the_note_in_no_row_and_in_no_queued_work() {
    use crate::set_up::{holding, switch_the_pack_off};
    use crate::writer::{NOTE, TEXTS};
    let mut vault = vault();
    let turns = log(&mut vault, &TEXTS, home());
    let _: CompactAsked = vault.owner(verbs::COMPACT, &CompactArgs { run: run(), turns: turns.clone(), note: Some(NOTE.into()) }, home());
    assert_eq!(holding(&mut vault, NOTE.as_bytes()), vec![format!("{0} ({0})", kinds::PENDING)], "the note stands in the ask's note row only, in no queued work");
    switch_the_pack_off(&mut vault);
    vault.erase(&turns[4], home());
    assert!(holding(&mut vault, NOTE.as_bytes()).is_empty(), "the erase took the note: {:?}", holding(&mut vault, NOTE.as_bytes()));
}
