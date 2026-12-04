//! The scan of a WAITING act's input and of the answer HANDED to an act that waits (need SKILL-N4; the reading of
//! c-gate-18b, its MED 3): through the base host in a rooted vault with the packs of [`super::model_hub`].

use super::home;
use super::library;
use super::model_hub::{Ask, Reply, asker, hub, serving};
use core_gate::types::{CallAnswer, ReceiptEnd};
use core_pack_api::base::register::Name;
use proofs_host::{Build, LetIn, Vault};

fn vault() -> (Vault, LetIn) {
    let (filler, body) = serving::filler("server", false);
    let build = Build::default().with_pack(asker::declaration(), asker::body()).with_pack(hub::declaration(), hub::body()).with_pack(filler.clone(), body).with_pack(library::declaration(), library::body());
    let mut vault = Vault::open(build);
    for declaration in [hub::declaration(), filler, asker::declaration(), library::declaration()] {
        vault.install(&declaration);
    }
    let bea = vault.let_in("Bea", Some(home()));
    (vault, bea)
}

fn ask(verb: Name, text: String) -> Ask {
    Ask { verb, filler: Name::new("server"), text }
}

/// The caller's body hands the hub's relay (a verb that goes with no ask) a key-shaped text; the relay calls the
/// hub's one-way note with a clean text of its own, which is held for its ask, and waits on it. The relay's input,
/// which a pack wrote, is scanned before the waiting row keeps it: the act ends with Secret's word, which names that
/// input. The same call with a clean text waits for its ask.
#[test]
fn a_waiting_acts_input_a_pack_wrote_is_scanned_before_the_waiting_row_keeps_it() {
    let (mut vault, bea) = vault();
    let answer = vault.call_as(&bea.key, asker::ASK, &ask(hub::RELAY_CLEAN, format!("a note with {}", hub::key_shaped())), home());
    let CallAnswer::Refused { refusal, .. } = answer else { panic!("the act is refused: {answer:?}") };
    assert_eq!(refusal.word, core_secret::words::CONTENT_HOLDS_A_SECRET, "{refusal:?}");
    assert!(refusal.why.contains("the input a pack wrote"), "the word names the waiting act's input: {refusal:?}");
    let clean = vault.call_as(&bea.key, asker::ASK, &ask(hub::RELAY_CLEAN, "a heron".into()), home());
    assert!(matches!(clean, CallAnswer::Held { .. }), "a clean input waits for its ask: {clean:?}");
    assert_eq!(vault.open_asks().len(), 1, "the note's ask");
}

/// The hub's one-way send answers a key-shaped value and keeps no answer. Called by the caller's body, it is held
/// for its ask and the caller waits on it: after the Owner's yes its answer, handed to the act that waits, is scanned
/// and the send is refused with Secret's word; the caller keeps no reply. Called by the member alone, nobody waits
/// on it and its answer is kept nowhere: after the yes it is applied.
#[test]
fn an_answer_handed_to_a_waiting_act_is_scanned_and_one_handed_to_nobody_is_not() {
    let (mut vault, bea) = vault();
    let answer = vault.call_as(&bea.key, asker::ASK, &ask(hub::HAND_KEY, "a wren".into()), home());
    assert!(matches!(answer, CallAnswer::Held { .. }), "the caller waits on the held send: {answer:?}");
    let (receipts, refusals) = vault.confirm_every_open_ask();
    let secret = Some(core_secret::words::CONTENT_HOLDS_A_SECRET);
    assert!(receipts.iter().any(|r| r.verb == hub::HAND_KEY && r.end == ReceiptEnd::Refused && r.word == secret), "the send whose answer is handed is refused with Secret's word: {receipts:?} {refusals:?}");
    assert!(!receipts.iter().any(|r| r.verb == hub::HAND_KEY && r.end == ReceiptEnd::Applied), "the send is not applied: {receipts:?}");
    assert!(vault.rows_of::<Reply>(&asker::REPLIES).is_empty(), "the caller keeps no reply");
    vault.reopen();

    let alone = vault.call_as(&bea.key, hub::HAND_KEY, &ask(hub::HAND_KEY, "a wren".into()), home());
    assert!(matches!(alone, CallAnswer::Held { .. }), "the send is held for its ask: {alone:?}");
    let (receipts, refusals) = vault.confirm_every_open_ask();
    assert!(receipts.iter().any(|r| r.verb == hub::HAND_KEY && r.end == ReceiptEnd::Applied), "an answer handed to nobody is not scanned: {receipts:?} {refusals:?}");
}
