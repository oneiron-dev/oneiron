//! The idle rule's rows through the base host: one deadline for each parked run, `fold.idle.lead_ms` before its
//! cache ends, moved by a second park, dropped when the run comes back first (old `idle_fold/tables.rs`).

use crate::set_up::{home, holding, rows_in, run, vault};
use pack_context_folding::forms::{IdleNoteArgs, IdleNoted};
use pack_context_folding::{kinds, verbs};
use core_pack_api::decls::grant::HolderKind;
use proofs_host::Vault;

const LEAD_MS: u64 = 60_000;

/// The wait rows stored (the estimates' row beside them apart: the rebuild puts it at the install's first tick).
fn waits_in(vault: &mut Vault) -> usize {
    let rows = vault.stored_rows().into_iter().filter(|(key, _)| key.table == kinds::WAIT && key.key != b"estimates").count();
    vault.reopen();
    rows
}

fn note(vault: &mut Vault, parked: bool, cache_expires_ms: u64) -> IdleNoted {
    vault.owner(verbs::IDLE_NOTE, &IdleNoteArgs { run: run(), parked, class: "user".into(), session: "connected".into(), cache_expires_ms }, home())
}

/// The idle checks the clock moved `ms` on fired: the pack's own receipts (one run leaves three).
fn checks_after(vault: &mut Vault, ms: u64) -> usize {
    vault.tick_after(ms).receipts.into_iter().filter(|receipt| receipt.verb == verbs::IDLE_CHECK && receipt.actor.kind == HolderKind::Pack).count()
}

#[test]
fn a_parked_run_has_one_deadline_lead_ms_before_its_cache_ends_a_second_park_moves_it_and_it_fires_once() {
    let mut vault = vault();
    let expires = vault.now() + 300_000;
    assert_eq!(note(&mut vault, true, expires).armed_for_ms, Some(expires - LEAD_MS));
    assert_eq!(note(&mut vault, true, expires + 100_000).armed_for_ms, Some(expires + 100_000 - LEAD_MS), "a second park moves the one deadline");
    assert_eq!(waits_in(&mut vault), 1, "one wait row for the run");
    assert_eq!(checks_after(&mut vault, 250_000), 0, "not before the moved deadline");
    assert_eq!(checks_after(&mut vault, 100_000), 1, "the check fires once at its deadline");
    assert_eq!(checks_after(&mut vault, 400_000), 0, "and not again");
    assert!(holding(&mut vault, b"user").is_empty(), "a wait row holds no word of content");
}

#[test]
fn a_run_that_comes_back_before_its_deadline_drops_it_and_no_idle_check_fires() {
    let mut vault = vault();
    let expires = vault.now() + 300_000;
    let _ = note(&mut vault, true, expires);
    assert_eq!(note(&mut vault, false, expires).armed_for_ms, None);
    assert_eq!(checks_after(&mut vault, 400_000), 0, "the deadline was dropped");
    assert_eq!(waits_in(&mut vault), 1, "the wait stays, with its return, for the weekly estimates");
}

/// Sentence 4, its last clause (the epoch's clauses need a landed `fold.write`: NOT PASSED, G4 and MW-1).
#[test]
fn fold_idle_rebuild_at_its_cadence_writes_only_return_estimates() {
    let mut vault = vault();
    let expires = vault.now() + 300_000;
    let _ = note(&mut vault, true, expires);
    vault.tick_after(5_000);
    let _ = note(&mut vault, false, expires);
    let week = 7 * 86_400_000;
    let rebuilt: Vec<_> = vault.tick_after(week).receipts.into_iter().filter(|receipt| receipt.verb == verbs::IDLE_REBUILD && receipt.actor.kind == HolderKind::Pack).collect();
    let [rebuilt] = rebuilt.as_slice() else { panic!("the rebuild fired once at its cadence: {rebuilt:?}") };
    let written: Vec<_> = rebuilt.changed.iter().filter(|key| key.table.as_str().starts_with("fold.")).collect();
    assert!(!written.is_empty() && written.iter().all(|key| key.table == kinds::WAIT), "it wrote rows of fold.wait and no other row of the pack: {written:?}");
    assert_eq!((waits_in(&mut vault), rows_in(&mut vault, &kinds::WAIT)), (1, 2), "the wait, and the estimates beside it");
    assert_eq!(rows_in(&mut vault, &kinds::EPOCH), 0, "and no epoch");
}
