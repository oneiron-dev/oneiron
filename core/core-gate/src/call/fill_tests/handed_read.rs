//! The one hand-over of an answer that is not kept (the packs' needs SUM-HELD-UNKEPT and MR-6) records what the
//! answer was made from, exactly as an inner act of the same run does: the act that is handed it names those rows
//! in its measurement row, so an erase at any later time finds its kept answer; and an answer made from a row that
//! was erased before its hand-over is handed to no body. Through the Gate's door: the second person's relay waits
//! on `board.press_quiet`, whose verb keeps no answer and which reads the note `earlier`; the relay itself reads
//! no row.

use super::*;
use crate::call::{read_held, read_measurement, read_waiting};
use crate::core_body::part_b::checkin::AnswerArgs;

fn note() -> RowKey {
    RowKey::new(NOTE, b"earlier".to_vec())
}

fn relay(gate: &mut Gate, by: &(Keystore, core_secret::KeyHandle), ms: u64) -> CallAnswer {
    let args = postcard::to_allocvec(&(String::new(), "quietly, the bell".to_string())).expect("a test value encodes");
    crate::g1::call_signed_at(gate, &by.0, &by.1, "a quiet relay", &RELAY, ActInput { args, ..ActInput::default() }, home(), at(ms))
}

/// The note stands, and the second person's relay waits on its held inner act. The answer: who relays, the
/// receipt of the relay, and the call of the held inner act.
fn a_quiet_relay_that_waits(gate: &mut Gate) -> ((Keystore, core_secret::KeyHandle), Receipt, CallId) {
    done(ask(gate, "a note first", &SEND, "alpha", "earlier", 1_200));
    assert!(gate.store.snapshot().get(&note()).is_some(), "the note the inner act will read");
    let (second, device, key) = second_person_whose_send_asks(gate);
    give(gate, second, "the second person may relay", &[&RELAY, &PRESS_QUIET], 1_500);
    let by = (device, key);
    let CallAnswer::Held { receipt: outer, .. } = relay(gate, &by, 2_000) else { panic!("the outer act is kept waiting") };
    let held: Vec<Receipt> = receipts_of(gate, &PRESS_QUIET).into_iter().filter(|r| r.outer == Some(outer.call)).collect();
    (by, outer, held[0].call)
}

/// The Owner's yes to the one held act `call`, with no tick.
fn yes(gate: &mut Gate, name: &str, call_of: CallId, ms: u64) {
    let (row, _) = read_held(&gate.store.snapshot(), &judge::held_of(call_of)).expect("the held act is a row");
    let go = AnswerArgs { ask: row.ask, reply: core_checkin::Reply::ApproveOnce, proof: core_checkin::ProofKind::ConfirmByHand, effect: row.effect };
    done(call(gate, name, "checkin.answer", &go, vault_place(), at(ms)));
}

/// The Owner's erase of the note, confirmed, with no tick: the call of the held erase.
fn erase_confirmed(gate: &mut Gate, ms: u64) -> CallId {
    let CallAnswer::Held { receipt, .. } = call(gate, "erase the note", "memory.erase", &note(), home(), at(ms)) else { panic!("an erase waits for the Owner's own confirm") };
    yes(gate, "go erase", receipt.call, ms + 100);
    receipt.call
}

fn kept_answer_of(gate: &Gate, call: &CallId) -> Option<Vec<u8>> {
    crate::commit::find_call(&gate.store.snapshot(), call).expect("the key of the call stands").answer
}

/// The second reading of the sixth run, its HIGH line: the act that was handed the answer keeps an answer made
/// from it, and names the row the inner act read. An erase of that row, long after the hand-over, takes the kept
/// answer out of `gate.call`; the key of the call stays.
#[test]
fn an_erase_after_the_hand_over_takes_the_kept_answer_of_the_act_that_was_handed_it() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir, &["alpha"]);
    let (_, outer, inner) = a_quiet_relay_that_waits(&mut gate);
    go_and_tick(&mut gate, inner, 2_100);
    let kept = String::from_utf8(kept_answer_of(&gate, &outer.call).expect("the act that waited ran and keeps its answer for a repeat")).expect("text");
    assert!(kept.ends_with("read 1 notes of its own"), "the act that waited was handed an answer made from the note: {kept}");
    let named = read_measurement(&gate.store.snapshot(), &outer.call).map(|measured| measured.served).unwrap_or_default();
    assert!(named.contains(&note()), "the act that was handed the answer names the row it was made from: {named:?}");

    erase_confirmed(&mut gate, 3_000);
    for tick in 0..8 {
        gate.tick(at(3_200 + tick), TickBudget::default());
    }
    assert!(gate.store.snapshot().get(&note()).is_none(), "the note is erased");
    assert_eq!(kept_answer_of(&gate, &outer.call), None, "the erase took the kept answer that was made from the erased row");
}

/// The same reading's MED line, where only a cut tick reaches: the Owner's yes lands and the inner act runs, and
/// the act that waits has not run yet. Its row carries the answer with the rows the INNER act read. The note is
/// erased; the act's next run is handed nothing: it ends with the word of a changed envelope, and no row of the
/// Gate's keeps the answer.
#[test]
fn an_answer_made_from_a_row_erased_before_its_hand_over_is_handed_to_no_body() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir, &["alpha"]);
    let (_, outer, inner) = a_quiet_relay_that_waits(&mut gate);
    yes(&mut gate, "go", inner, 2_100);
    let held = judge::held_of(inner);
    done(crate::call::resume_held(&mut gate, held, at(2_200)));
    let (waiting, _) = read_waiting(&gate.store.snapshot(), &held).expect("the act still waits");
    let handed = waiting.handed.expect("the answer was written for its one hand-over");
    assert!(handed.read.iter().any(|(row, _)| *row == note()), "the hand-over names the row the inner act read itself: {:?}", handed.read);

    let erase = erase_confirmed(&mut gate, 3_000);
    done(crate::call::resume_held(&mut gate, judge::held_of(erase), at(3_200)));
    let (answer, _) = crate::call::run_again(&mut gate, held, Vec::new(), at(3_300));
    let CallAnswer::Refused { refusal, .. } = answer else { panic!("the body was handed an answer made from an erased row: {answer:?}") };
    assert_eq!(refusal.word, crate::effect::words::ENVELOPE_CHANGED, "{refusal}");
    for tick in 0..8 {
        gate.tick(at(3_400 + tick), TickBudget::default());
    }
    let view = gate.store.snapshot();
    assert!(view.scan(&crate::kinds::TABLE_WAITING, &[]).is_empty(), "the row that carried the answer left");
    assert!(crate::commit::find_call(&view, &outer.call).is_none_or(|kept| kept.answer.is_none()), "and the act that waited keeps no answer");
    assert!(receipts_of(&gate, &RELAY).iter().all(|receipt| receipt.end != ReceiptEnd::Applied), "the relay was not applied");
}
