//! The door of a step flagged for the receipt of another act: the Owner is shown it where the seat's asks are
//! shown, and an Owner's release of the guest closes it as not known, seen.

use crate::harness::*;
use pack_browser_automation::forms::{ReleaseArgs, SeatRef, SeatSeen, StepStateRow};
use pack_browser_automation::{kinds, verbs, words};

#[test]
fn a_step_flagged_for_another_acts_receipt_is_shown_to_the_owner_and_only_an_owners_release_closes_it() {
    let mut vault = Vault::installed();
    let member = vault.let_in("member-a", Some(home())).key;
    let seat = vault.open_seat(Some(member)).seat;
    started(vault.press(None, verbs::PRESS_SEND, seat, "e5"), &verbs::PRESS_SEND);
    vault.guest.lock().expect("the guest").receipt_of_another_act = true;
    vault.service.set_for_next(proofs_host::Mode::AnswerTooLate);
    vault.ticks_and_refusals(6);
    vault.reopen();
    vault.ticks_and_refusals(4);
    let (step, state, flagged) = vault.steps(None, seat).into_iter().map(|step| (step.step, step.state, step.flagged)).next().expect("the press's step");
    assert_eq!((state, flagged), (words::UNKNOWN, Some(words::RECEIPT_OF_ANOTHER_ACT)));
    // The flag is shown by a piece of the pack's own work, as a takeover's ask is: one item of the activity that
    // names the step and the word (a pack's own call of another pack's verb is asked about once: the Owner's yes).
    vault.confirm_the_one_open_ask();
    vault.ticks_and_refusals(6);
    let line = format!("step {}: {}", step.to_hex(), words::RECEIPT_OF_ANOTHER_ACT.as_str());
    let holding = vault.tables_holding(line.as_bytes());
    assert!(holding.iter().any(|table| table.starts_with("views.activity_item")), "one item of the activity names the step and the word: {holding:?}");
    vault.reopen();
    // A member's take and release close nothing.
    let _: SeatSeen = vault.done_by(Some(member), verbs::TAKEOVER_TAKE, &SeatRef { seat }, home());
    let _: SeatSeen = vault.done_by(Some(member), verbs::TAKEOVER_RELEASE, &ReleaseArgs { seat, signed_in: None }, home());
    assert_eq!(vault.steps(None, seat)[0].state, words::UNKNOWN, "a member's release closes no flagged step");
    // The Owner takes the guest, sees the page and hands it back: the step is closed as not known, seen.
    let _: SeatSeen = vault.done_by(None, verbs::TAKEOVER_TAKE, &SeatRef { seat }, home());
    let _: SeatSeen = vault.done_by(None, verbs::TAKEOVER_RELEASE, &ReleaseArgs { seat, signed_in: None }, home());
    let closed = vault.steps(None, seat).into_iter().map(|step| (step.state.as_str().to_string(), step.flagged)).next().expect("the step");
    assert_eq!(closed, ("browser.unknown_seen".to_string(), Some(words::RECEIPT_OF_ANOTHER_ACT)));
    let states: Vec<StepStateRow> = vault.stored_rows().into_iter().filter(|(key, _)| key.table == kinds::TABLE_STEP_STATE).filter_map(|(_, row)| row.read_in_form().ok()).collect();
    assert!(states.len() == 1 && states[0].sent_under.is_none() && states[0].settled_at.is_some(), "the step waits for no answer any more: {states:?}");
    assert_eq!(vault.presses_seen(), 1, "nothing was sent again");
}
