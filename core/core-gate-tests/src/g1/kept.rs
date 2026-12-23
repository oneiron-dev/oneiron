//! Card T12, "How the answer comes back", and card T21's "keep what was sent", through the real Gate: what an
//! intent and the act's kept answer hold once the outcome's mark has ended, and what an erase of the outgoing row
//! leaves of a send. The pack, the far side and the host are the G1 cases' own.

use super::*;
use crate::effect::{IntentKey, IntentRow, IntentOutcome};

/// The message the test pack sends: the request of its send, and the words of its outgoing row.
const MESSAGE: &[u8] = b"the draft as it was approved";

/// Every row of the store that holds the message, by key.
fn rows_that_hold_the_message(gate: &Gate) -> Vec<RowKey> {
    gate.store.snapshot().raw_rows().into_iter().filter(|(_, row)| holds(&row.body, MESSAGE)).map(|(key, _)| key.clone()).collect()
}

pub(crate) fn holds(bytes: &[u8], value: &[u8]) -> bool {
    bytes.windows(value.len()).any(|w| w == value)
}

fn intent(gate: &Gate, key: &IntentKey) -> IntentRow {
    crate::effect::rows::read_intent(&gate.store.snapshot(), key).expect("the intent reads").expect("the intent is stored")
}

fn ticks(gate: &mut Gate, from: u64, count: u64) {
    for n in 0..count {
        let _ = gate.tick(at(from + n * 100), TickBudget::default());
    }
}

/// A draft, and its send admitted at the draft's revision: the intent's key.
fn sent_draft(gate: &mut Gate) -> IntentKey {
    done(call(gate, "draft", DRAFT.as_str(), &"hello bob".to_string(), home(), at(2_000)));
    let approved = gate.store.snapshot().get(&mark_key("draft")).expect("the draft is stored").version();
    let frame = ActInput { args: postcard::to_allocvec(&approved).expect("a test value encodes"), recipients: vec![core_pack_api::Recipient { role: core_pack_api::RecipientRole::To, address: "bob@far.example".into() }], ..ActInput::default() };
    let (_, receipt) = done(call_framed(gate, "send", &SEND_DRAFT, frame, home(), at(2_100)));
    IntentKey { call: receipt.call, number: 0 }
}

/// The Owner's erase of the outgoing row: held for his own confirm, answered by hand, then ticked until the sweep
/// has run.
fn erase_the_outgoing_row(gate: &mut Gate, from: u64) {
    use crate::core_body::part_b::checkin::AnswerArgs;
    let CallAnswer::Held { receipt, .. } = call(gate, "erase", "memory.erase", &mark_key("draft"), home(), at(from)) else { panic!("an erase waits for the Owner's own confirm") };
    let (held, _) = crate::call::read_held(&gate.store.snapshot(), &judge::held_of(receipt.call)).expect("the held erase is a row");
    let go = AnswerArgs { ask: held.ask, reply: core_checkin::Reply::ApproveOnce, proof: core_checkin::ProofKind::ConfirmByHand, effect: held.effect };
    done(call(gate, "go erase", "checkin.answer", &go, crate::open::vault_place(), at(from + 100)));
    ticks(gate, from + 200, 8);
    assert!(gate.store.snapshot().get(&mark_key("draft")).is_none(), "the outgoing row is erased");
}

// Loss: the sweep compacts the log but the intent still holds the request and the far side's answer bytes.
#[test]
fn t12_an_erase_of_the_outgoing_row_reaches_what_keep_what_was_sent_kept() {
    use crate::core_body::part_a::setting::SlotValue;
    let dir = tempfile::tempdir().expect("a temporary folder");
    let wire = Arc::new(Wire { far_answer: true, ..Wire::default() });
    let mut gate = installed_with(&dir, ports_with(&wire));
    let on = SlotValue { key: crate::tables::keys::KEEP_WHAT_WAS_SENT, place: core_setting::SettingPlace::Vault, value: core_decls::setting::Value::Bool(true) };
    done(call(&mut gate, "keep what was sent", "setting.set", &on, crate::open::vault_place(), at(1_900)));
    let key = sent_draft(&mut gate);
    ticks(&mut gate, 2_200, 4);
    assert_eq!(receipts(&gate).iter().filter(|r| r.verb == OUTCOME).count(), 1, "the pack heard the outcome");
    let kept = intent(&gate, &key);
    assert!(kept.request == MESSAGE && matches!(&kept.outcome, Some(IntentOutcome::Sent { answer }) if holds(answer, b"you sent")), "with the Setting on both are kept");
    erase_the_outgoing_row(&mut gate, 3_000);
    assert_eq!(rows_that_hold_the_message(&gate), Vec::<RowKey>::new(), "after the erase no row holds the message");
    let left = intent(&gate, &key);
    assert!(!left.holds_content() && left.request_digest == kept.request_digest, "the intent still proves the send");
    let call_row = gate.store.snapshot().get(&RowKey::by_id(crate::kinds::TABLE_CALL, key.call.0)).expect("the act's kept call");
    assert!(!holds(&call_row.body, b"you sent"), "the act's kept answer holds no byte of the far side's answer");
}
