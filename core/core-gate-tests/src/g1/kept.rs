//! Card T12, "How the answer comes back", and card T21's "keep what was sent", through the real Gate: what an
//! intent and the act's kept answer hold once the outcome's mark has ended, and what an erase of the outgoing row
//! leaves of a send. The pack, the far side and the host are the G1 cases' own.

use super::*;
use crate::effect::{IntentKey, IntentOutcome, IntentRow};

/// The message the test pack sends: the request of its send, and the words of its outgoing row.
const MESSAGE: &[u8] = b"the draft as it was approved";

pub(crate) fn holds(bytes: &[u8], value: &[u8]) -> bool {
    bytes.windows(value.len()).any(|w| w == value)
}

/// Every row of the store that holds the message, by key.
fn rows_that_hold_the_message(gate: &Gate) -> Vec<RowKey> {
    gate.store.snapshot().raw_rows().into_iter().filter(|(_, row)| holds(&row.body, MESSAGE)).map(|(key, _)| key.clone()).collect()
}

fn intent(gate: &Gate, key: &IntentKey) -> IntentRow {
    crate::effect::rows::read_intent(&gate.store.snapshot(), key).expect("the intent reads").expect("the intent is stored")
}

/// A draft, and its send admitted at the draft's revision: the intent's key.
fn sent_draft(gate: &mut Gate) -> IntentKey {
    done(call(gate, "draft", DRAFT.as_str(), &"hello bob".to_string(), home(), at(2_000)));
    let approved = gate.store.snapshot().get(&mark_key("draft")).expect("the draft is stored").version();
    let (_, receipt) = done(call_framed(gate, "send", &SEND_DRAFT, super::ports::send_frame(&approved), home(), at(2_100)));
    IntentKey { call: receipt.call, number: 0 }
}

fn ticks(gate: &mut Gate, from: u64, count: u64) {
    for n in 0..count {
        let _ = gate.tick(at(from + n * 100), TickBudget::default());
    }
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

/// Card T12: "The intent keeps the payload and the answer until the mark has ended". Before the outcome the request
/// is on the intent (a look-up of an unknown send is handed it); once the pack's entry has landed, the intent holds
/// what proves the send and no byte of the message or of the answer, and neither does the act's kept answer: the
/// one row that still holds the message is the pack's own outgoing row.
#[test]
fn t12_after_the_outcome_is_told_the_intent_and_the_kept_answer_hold_no_byte_of_the_message() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let wire = Arc::new(Wire { far_answer: true, ..Wire::default() });
    let mut gate = installed_with(&dir, ports_with(&wire));
    let key = sent_draft(&mut gate);
    let journalled = intent(&gate, &key);
    assert_eq!(journalled.request, MESSAGE, "before the outcome the request is there");
    assert_eq!(journalled.sent_by, Some(declaration().pin()), "the intent records the sending pack's pin in force: its version and its content hash");
    ticks(&mut gate, 2_200, 1);
    let recorded = intent(&gate, &key);
    assert!(recorded.outcome.is_some() && recorded.request == MESSAGE, "the outcome is recorded and its mark is open: the entry has not heard it yet");
    ticks(&mut gate, 2_300, 3);
    assert_eq!(receipts(&gate).iter().filter(|r| r.verb == OUTCOME).count(), 1, "the pack heard the outcome");
    let heard: (u32, Vec<u8>) = gate.store.snapshot().get(&mark_key("outcome")).and_then(|r| r.read()).expect("the pack heard the outcome");
    assert!(holds(&heard.1, b"you sent"), "the entry was handed the whole answer");

    let left = intent(&gate, &key);
    assert!(left.request.is_empty(), "the request left the intent with the mark");
    assert_eq!((left.request_digest, &left.port, &left.operation, &left.bound, &left.sent_by), (journalled.request_digest, &journalled.port, &journalled.operation, &journalled.bound, &journalled.sent_by), "what proves the send stays");
    let Some(IntentOutcome::Sent { answer }) = &left.outcome else { panic!("the outcome's kind stays: {:?}", left.outcome) };
    assert_eq!(core_pack_api::FarAnswer::read(answer), Some(core_pack_api::FarAnswer { status: 200, body: Vec::new(), ..Default::default() }), "the far side's status stays, its body does not");
    assert_eq!(rows_that_hold_the_message(&gate), vec![mark_key("draft")], "only the pack's own outgoing row holds the message");
    let pack_rows = [mark_key("draft"), mark_key("outcome")];
    for (at, row) in gate.store.snapshot().raw_rows() {
        assert!(pack_rows.contains(at) || !holds(&row.body, b"you sent"), "the row {at:?} holds the far side's answer");
    }
}

/// Card T21's "keep what was sent" is a normal Setting of the Gate's: on, the intent keeps the request and the
/// answer after the pack has heard the outcome. An erase of the outgoing row reaches what was kept: after its sweep
/// no row of the store holds the message.
#[test]
fn t12_an_erase_of_the_outgoing_row_reaches_what_keep_what_was_sent_kept() {
    use crate::core_body::part_a::setting::SlotValue;
    let dir = tempfile::tempdir().expect("a temporary folder");
    let wire = Arc::new(Wire { far_answer: true, ..Wire::default() });
    let mut gate = installed_with(&dir, ports_with(&wire));
    let key_decl = gate.tables.keys.get(&crate::tables::keys::KEEP_WHAT_WAS_SENT).expect("the Gate declares the key");
    assert!(key_decl.clone().risky() != *key_decl && key_decl.default == core_decls::setting::Value::Bool(false), "a normal Setting, off by default");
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

/// The mark is still open (the pack was switched off before it heard the outcome, so the outcome stands and waits):
/// the intent keeps the request and the answer for the entry. An erase of the outgoing row reaches them all the same.
#[test]
fn t12_an_erase_of_the_outgoing_row_reaches_an_intent_whose_mark_is_still_open() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let wire = Arc::new(Wire { far_answer: true, ..Wire::default() });
    let mut gate = installed_with(&dir, ports_with(&wire));
    let key = sent_draft(&mut gate);
    ticks(&mut gate, 2_200, 1);
    done(call(&mut gate, "off", "pack.switch_off", &PACK, crate::open::vault_place(), at(2_250)));
    ticks(&mut gate, 2_300, 3);
    assert_eq!(receipts(&gate).iter().filter(|r| r.verb == OUTCOME).count(), 0, "the pack is off: it has not heard the outcome");
    let waiting = intent(&gate, &key);
    assert!(waiting.request == MESSAGE && waiting.holds_content(), "while the mark is open the intent keeps both");

    erase_the_outgoing_row(&mut gate, 3_000);
    assert_eq!(rows_that_hold_the_message(&gate), Vec::<RowKey>::new(), "after the erase no row holds the message");
    assert!(!intent(&gate, &key).holds_content(), "the open mark kept nothing back");
    for (at, row) in gate.store.snapshot().raw_rows() {
        assert!(!holds(&row.body, b"you sent"), "the row {at:?} holds the far side's answer");
    }
}
