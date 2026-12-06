//! What every pack owes (the guide, part 6), proved on the run's ledger rows.

use crate::set_up::{elsewhere, holding, home, lineage_rows, list, log, mark, marked, rows_in, run, switch_the_pack_off, vault};
use pack_context_folding::forms::{FoldRef, Unmarked};
use pack_context_folding::{kinds, verbs};
use core_gate::types::CallAnswer;
use proofs_host::refused;

const NOTE: &str = "fold the heirloom tomato planning";

#[test]
fn the_pack_is_installed_and_a_mark_is_put_listed_and_taken_back_with_no_step_by_hand() {
    let mut vault = vault();
    let turns = log(&mut vault, &["one", "two", "three"], home());
    let m = marked(&mut vault, &mark(&turns, 0, 1, None, NOTE, 2), home());
    let listed = list(&mut vault, home());
    assert_eq!(listed.folds.iter().map(|line| (line.fold, line.from, line.through, line.pending)).collect::<Vec<_>>(), vec![(m.fold, 0, 1, true)]);
    assert_eq!(rows_in(&mut vault, &kinds::PENDING), 1);
    let unmarked: Unmarked = vault.owner(verbs::UNMARK, &FoldRef { run: run(), fold: m.fold }, home());
    assert_eq!((unmarked.from, unmarked.through), (0, 1));
    assert_eq!(rows_in(&mut vault, &kinds::PENDING), 0, "the unmark took the row");
    assert!(holding(&mut vault, NOTE.as_bytes()).is_empty(), "and the note with it");
}

/// The unmark takes the mark's row through Memory's delete of the pack's own row (`MemoryCalls::delete_own_kind`):
/// the Gate lets the delete through, and the mark's lineage row (the turns it was made on, keys only) goes with it.
#[test]
fn an_unmark_takes_the_marks_row_and_its_lineage_row_through_memorys_delete() {
    let mut vault = vault();
    let turns = log(&mut vault, &["one", "two", "three"], home());
    let before = lineage_rows(&mut vault);
    let m = marked(&mut vault, &mark(&turns, 0, 1, None, NOTE, 2), home());
    assert!(lineage_rows(&mut vault) > before, "the mark is written from its turns");
    let _: Unmarked = vault.owner(verbs::UNMARK, &FoldRef { run: run(), fold: m.fold }, home());
    assert_eq!(rows_in(&mut vault, &kinds::PENDING), 0, "the unmark took the row");
    assert_eq!(lineage_rows(&mut vault), before, "the mark's lineage row went with it");
}

#[test]
fn after_a_close_a_reopen_and_a_tick_the_mark_stands_once_and_an_overlapping_mark_is_refused() {
    let mut vault = vault();
    let turns = log(&mut vault, &["one", "two", "three"], home());
    let _ = marked(&mut vault, &mark(&turns, 0, 1, None, NOTE, 2), home());
    vault.reopen();
    vault.ticks(1);
    assert_eq!(list(&mut vault, home()).folds.len(), 1);
    let overlap = refused(vault.owner_answer(verbs::MARK, &mark(&turns, 1, 2, None, NOTE, 2), home()));
    assert_eq!(overlap.word.as_str(), "fold.overlap", "{overlap}");
    assert_eq!(rows_in(&mut vault, &kinds::PENDING), 1);
}

#[test]
fn a_reader_without_the_power_and_a_member_of_another_place_neither_mark_nor_see_the_run() {
    let mut vault = vault();
    let turns = log(&mut vault, &["one", "two", "three"], home());
    let _ = marked(&mut vault, &mark(&turns, 0, 1, None, NOTE, 2), home());
    let guest = vault.let_in("guest-no-place", None);
    // A person without the power is not served: the act is held for a yes, or refused; nothing is written.
    let no_power = vault.call_as(&guest.key, verbs::MARK, &mark(&turns, 2, 2, None, NOTE, 2), home());
    assert!(matches!(no_power, CallAnswer::Held { .. } | CallAnswer::Refused { .. }), "{no_power:?}");
    let no_read = vault.call_as(&guest.key, verbs::LIST, &pack_context_folding::forms::ListArgs { run: run() }, home());
    assert!(matches!(no_read, CallAnswer::Held { .. } | CallAnswer::Refused { .. }), "a read without the power is not answered: {no_read:?}");
    let away = vault.let_in("member-away", Some(elsewhere()));
    let listed: pack_context_folding::forms::FoldList = postcard::from_bytes(&proofs_host::done(vault.call_as(&away.key, verbs::LIST, &pack_context_folding::forms::ListArgs { run: run() }, elsewhere()), &verbs::LIST).0).expect("a list");
    assert!(listed.folds.is_empty(), "a member of another place is shown no fold of this run");
    let not_shown = refused(vault.call_as(&away.key, verbs::MARK, &mark(&turns, 2, 2, None, NOTE, 2), elsewhere()));
    // Refused before any row is read: a member's write over a run is refused until the core proves the run is theirs
    // (G82); the turns its act is not shown would be refused by Memory after it.
    assert_eq!(not_shown.word, pack_context_folding::words::NOT_YOUR_RUN, "a member of another place marks no run: {not_shown}");
    assert_eq!(rows_in(&mut vault, &kinds::PENDING), 1);
}

#[test]
fn with_the_body_switched_off_an_erase_of_a_turn_takes_the_mark_and_its_note_from_every_stored_row() {
    let mut vault = vault();
    let turns = log(&mut vault, &["one", "two", "three"], home());
    let _ = marked(&mut vault, &mark(&turns, 0, 1, None, NOTE, 2), home());
    assert_eq!(holding(&mut vault, NOTE.as_bytes()), vec![format!("{0} ({0})", kinds::PENDING)], "the note sits in the mark's row");
    switch_the_pack_off(&mut vault);
    vault.erase(&turns[1], home());
    assert!(holding(&mut vault, NOTE.as_bytes()).is_empty(), "the erase took the note with the pack switched off");
    assert_eq!(rows_in(&mut vault, &kinds::PENDING), 0);
}

/// The brief's rows give `fold.write` and `fold.compact` the loss "money leaving" (the writer's nested model call)
/// and `fold.write` the undo OneWay. Both stay out, each for the reason this test pins (the order's piece H):
/// a money loss needs a quote and a payer, and the nested call's money is the hub's (the chief, 02:28); and a work
/// entry that declares itself one-way is never tried with no ask (measured: every try ends gate.work_entry_guarded).
#[test]
fn the_writers_money_is_the_hubs_so_no_loss_is_declared_and_fold_write_stays_undo_unstated() {
    use core_pack_api::decls::setting::Loss;
    use core_pack_api::{Access, Undo};
    let declared = pack_context_folding::declaration();
    let verb = |name: &core_pack_api::base::register::Name| declared.verbs.iter().find(|verb| &verb.name == name).expect("declared").clone();
    for name in [verbs::WRITE, verbs::COMPACT] {
        assert!(verb(&name).losses.is_empty(), "{name} declares no loss");
        let mut with_money = declared.clone();
        with_money.verbs.iter_mut().filter(|verb| verb.name == name).for_each(|verb| verb.losses = vec![Loss::MoneyLeaving]);
        let refused = core_pack::validate::validate(&with_money).expect_err("a money loss with no quote and no payer");
        assert_eq!(refused.word.as_str(), "pack.money_without_quote", "{refused}");
    }
    assert!(matches!(verb(&verbs::WRITE).access, Access::Write { undo: Undo::Unstated, .. }), "fold.write stays Unstated while a one-way work is never tried");
}

/// `fold.output.read` is declared and not built: an agent's role preset does not hold it until it is, so a member's
/// call is refused by the Gate for its power, never handed to a body that refuses every call.
#[test]
fn a_members_call_of_fold_output_read_is_refused_for_its_power_while_the_verb_is_not_built() {
    let mut vault = vault();
    let agent = vault.let_in_agent("reader-agent", Some(home()));
    let args = pack_context_folding::forms::OutputReadArgs { run: run(), handle: "output:stand-in-0001".into(), from: 0, len: 8 };
    let refusal = refused(vault.call_as(&agent.key, verbs::OUTPUT_READ, &args, home()));
    assert_eq!(refusal.word.as_str(), "grant.missing_power", "the Gate refuses it for its power, before the body: {refusal}");
}

/// (the outside reading's HIGH 2) A member with the verbs at a shared place names a run that is not proved to be
/// theirs: the Owner's run there. Its unmark of the Owner's mark (by its handle) and its ask to fold the Owner's turns
/// are refused `fold.not_your_run`: the mark stands and no ask is written. The core proves no binding of a caller to
/// a run (G82): until it does, every caller but the Owner's own act is refused (fail closed).
#[test]
fn a_member_with_the_verbs_who_names_the_owners_run_is_refused_and_nothing_is_written_or_deleted() {
    use pack_context_folding::forms::{CompactArgs, FoldRef};
    let mut vault = vault();
    let turns = log(&mut vault, &["one", "two", "three", "four", "five"], elsewhere());
    let marked = marked(&mut vault, &mark(&turns, 0, 1, None, NOTE, 2), elsewhere());
    let member = vault.let_in("member-one", Some(elsewhere()));
    let listed: pack_context_folding::forms::FoldList = postcard::from_bytes(&proofs_host::done(vault.call_as(&member.key, verbs::LIST, &pack_context_folding::forms::ListArgs { run: run() }, elsewhere()), &verbs::LIST).0).expect("a list");
    assert_eq!(listed.folds.len(), 1, "the member is shown the Owner's mark at the shared place");
    let unmark = refused(vault.call_as(&member.key, verbs::UNMARK, &FoldRef { run: run(), fold: marked.fold }, elsewhere()));
    assert_eq!(unmark.word, pack_context_folding::words::NOT_YOUR_RUN, "{unmark}");
    let compact = refused(vault.call_as(&member.key, verbs::COMPACT, &CompactArgs { run: run(), turns: turns.clone(), note: None }, elsewhere()));
    assert_eq!(compact.word, pack_context_folding::words::NOT_YOUR_RUN, "{compact}");
    assert_eq!(rows_in(&mut vault, &kinds::PENDING), 1, "the Owner's mark stands");
    assert_eq!(crate::set_up::asks_left(&mut vault), 0, "no ask was written");
}

/// (the second reading's MED, the half of the outside reading's HIGH 2) `fold.idle.note` and `fold.packet.put` take a
/// run id from the caller and are in the member's preset: a member at a shared place names the Owner's parked run. Its
/// note that the run came back (which would disarm the Owner's idle check) and its second park (which would move the
/// deadline) are refused `fold.not_your_run`, and the Owner's wait row is the same, byte for byte; its packet for the
/// Owner's run is refused and no packet is written. Run red: both notes were taken and the packet stored.
#[test]
fn a_member_who_names_the_owners_run_in_an_idle_note_or_a_packet_is_refused_and_the_owners_wait_row_is_unchanged() {
    use pack_context_folding::forms::{IdleNoteArgs, IdleNoted, PacketArgs};
    let mut vault = vault();
    let turns = log(&mut vault, &["read the seed catalogue", "console of the soil test"], elsewhere());
    let expires = vault.now() + 300_000;
    let idle = |parked: bool, cache_expires_ms: u64| IdleNoteArgs { run: run(), parked, class: "user".into(), session: "connected".into(), cache_expires_ms };
    let parked: IdleNoted = vault.owner(verbs::IDLE_NOTE, &idle(true, expires), elsewhere());
    assert!(parked.armed_for_ms.is_some(), "the Owner's run parked with a deadline");
    let wait_rows = |vault: &mut proofs_host::Vault| {
        let rows: Vec<_> = vault.stored_rows().into_iter().filter(|(key, _)| key.table == kinds::WAIT && key.key != b"estimates").map(|(key, row)| (key, row.to_stored())).collect();
        vault.reopen();
        rows
    };
    let before = wait_rows(&mut vault);
    assert_eq!(before.len(), 1, "the Owner's one wait row");
    let member = vault.let_in("member-one", Some(elsewhere()));
    let came_back = refused(vault.call_as(&member.key, verbs::IDLE_NOTE, &idle(false, expires), elsewhere()));
    assert_eq!(came_back.word, pack_context_folding::words::NOT_YOUR_RUN, "{came_back}");
    let moved = refused(vault.call_as(&member.key, verbs::IDLE_NOTE, &idle(true, expires + 600_000), elsewhere()));
    assert_eq!(moved.word, pack_context_folding::words::NOT_YOUR_RUN, "{moved}");
    assert_eq!(wait_rows(&mut vault), before, "the Owner's wait row is unchanged: not returned, its deadline not moved");
    let text = "keep the order of the heirloom seed trays";
    let packet = refused(vault.call_as(&member.key, verbs::PACKET_PUT, &PacketArgs { run: run(), text: text.into(), read: turns }, elsewhere()));
    assert_eq!(packet.word, pack_context_folding::words::NOT_YOUR_RUN, "{packet}");
    assert!(holding(&mut vault, text.as_bytes()).is_empty(), "no packet was written");
}
