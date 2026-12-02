//! What every pack owes (the guide, part 6), proved on the run's ledger rows.

use crate::set_up::{elsewhere, holding, home, list, log, mark, marked, rows_in, run, switch_the_pack_off, vault};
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
    let guest = vault.let_in("Gil", None);
    // A person without the power is not served: the act is held for a yes, or refused; nothing is written.
    let no_power = vault.call_as(&guest.key, verbs::MARK, &mark(&turns, 2, 2, None, NOTE, 2), home());
    assert!(matches!(no_power, CallAnswer::Held { .. } | CallAnswer::Refused { .. }), "{no_power:?}");
    let no_read = vault.call_as(&guest.key, verbs::LIST, &pack_context_folding::forms::ListArgs { run: run() }, home());
    assert!(matches!(no_read, CallAnswer::Held { .. } | CallAnswer::Refused { .. }), "a read without the power is not answered: {no_read:?}");
    let away = vault.let_in("Ada", Some(elsewhere()));
    let listed: pack_context_folding::forms::FoldList = postcard::from_bytes(&proofs_host::done(vault.call_as(&away.key, verbs::LIST, &pack_context_folding::forms::ListArgs { run: run() }, elsewhere()), &verbs::LIST).0).expect("a list");
    assert!(listed.folds.is_empty(), "a member of another place is shown no fold of this run");
    let not_shown = refused(vault.call_as(&away.key, verbs::MARK, &mark(&turns, 2, 2, None, NOTE, 2), elsewhere()));
    assert!(not_shown.word.as_str().starts_with("memory."), "a mark naming turns its act is not shown: {not_shown}");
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
/// and `fold.write` the undo OneWay. Both stay out, each for the reason this test pins (the lead's piece H):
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
    let agent = vault.let_in_agent("Scout", Some(home()));
    let args = pack_context_folding::forms::OutputReadArgs { run: run(), handle: "output:stand-in-0001".into(), from: 0, len: 8 };
    let refusal = refused(vault.call_as(&agent.key, verbs::OUTPUT_READ, &args, home()));
    assert_eq!(refusal.word.as_str(), "grant.missing_power", "the Gate refuses it for its power, before the body: {refusal}");
}
