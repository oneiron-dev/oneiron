//! The one hand-over of an answer that is not kept (the packs' needs SUM-HELD-UNKEPT and MR-6) records what the
//! answer was made from, exactly as an inner act of the same run does: the act that is handed it names those rows
//! in its measurement row, so an erase at any later time finds its kept answer; and an answer made from a row that
//! was erased before its hand-over is handed to no body. Through the Gate's door: the second person's relay waits
//! on `board.press_quiet`, whose verb keeps no answer and which reads the note `earlier`; the relay itself reads
//! no row.

use super::*;
use crate::call::{read_held};
use crate::core_body::part_b::checkin::AnswerArgs;

fn note() -> RowKey {
    RowKey::new(NOTE, b"earlier".to_vec())
}

fn relay(gate: &mut Gate, by: &(Keystore, core_secret::KeyHandle), ms: u64) -> CallAnswer {
    let args = postcard::to_allocvec(&(String::new(), "quietly, the bell".to_string())).expect("a test value encodes");
    crate::g1::call_signed_at(gate, &by.0, &by.1, "a quiet relay", &RELAY, ActInput { args, ..ActInput::default() }, home(), at(ms))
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
