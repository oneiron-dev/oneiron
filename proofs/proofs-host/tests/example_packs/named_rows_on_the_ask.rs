//! The rows a held call names (`ActInput::binds`, need BOUND-KEYS), through the base host in a rooted vault with the
//! packs of [`super::model_hub`] and [`super::relay`]: the ask shows the person the rows the held call names, each as
//! its CALLER was shown it. A row of the CALLED pack's own kind named by a body of another pack (need MR-11) is read
//! through the called verb's view when that pack marks the kind nameable by its callers (the hub's drafts), and the
//! ask shows its key and the hub's name only; a row of a kind not so marked is refused at the ask (a marked row that
//! view does not give is refused too: `core-gate`'s own test, since a pack's body is given its own rows of a kind
//! with no reader rule unnarrowed).

use super::home;
use super::model_hub::{Ask, Reply, hub, serving};
use super::relay;
use core_gate::types::CallAnswer;
use core_pack_api::ActInput;
use core_pack_api::base::register::Name;
use core_pack_api::rows::store::RowKey;
use proofs_host::{Build, LetIn, Vault};

fn vault() -> (Vault, LetIn) {
    let (filler, body) = serving::filler("server", false);
    let build = Build::default().with_pack(hub::declaration(), hub::body()).with_pack(filler.clone(), body).with_pack(relay::declaration(), relay::body());
    let mut vault = Vault::open(build);
    for declaration in [hub::declaration(), filler, relay::declaration()] {
        vault.install(&declaration);
    }
    let bea = vault.let_in("Bea", Some(home()));
    (vault, bea)
}

fn ask(text: &str) -> Ask {
    Ask { verb: hub::SERVE, filler: Name::new("server"), text: text.into() }
}

#[test]
fn the_ask_shows_the_person_the_rows_the_held_call_names_as_its_caller_was_shown_them() {
    let (mut vault, bea) = vault();
    let _: Reply = vault.done_by(Some(bea.key), hub::DRAFT, &ask("a gannet"), home());
    let answer = vault.call_as(&bea.key, hub::SEND_NAMED, &ask("a gannet"), home());
    assert!(matches!(answer, CallAnswer::Held { .. }), "the inner send is held: {answer:?}");
    let asks = vault.open_asks();
    let named: Vec<_> = asks.iter().flat_map(|a| a.named.iter().map(|n| (n.key.clone(), n.shown.is_some()))).collect();
    assert_eq!(named, vec![(hub::draft_key(), true)], "the draft, as the hub's body was shown it");
}

fn word_of(answer: &CallAnswer) -> String {
    match answer {
        CallAnswer::Refused { refusal, .. } => refusal.word.to_string(),
        other => panic!("refused at the ask: {other:?}"),
    }
}

#[test]
fn a_row_of_a_kind_its_pack_marks_nameable_named_by_another_pack_shows_its_key_and_that_pack_and_one_yes_carries_the_fill_bound_to_it() {
    let (mut vault, bea) = vault();
    let _: Reply = vault.done_by(Some(bea.key), hub::DRAFT, &ask("a gannet"), home());
    let answer = vault.call_as(&bea.key, relay::SEND_HUBS_DRAFT, &ask("a gannet"), home());
    assert!(matches!(answer, CallAnswer::Held { .. }), "held: {answer:?}");
    let named: Vec<_> = vault.open_asks().iter().flat_map(|a| a.named.iter().map(|n| (n.key.clone(), n.shown, n.through.clone()))).collect();
    assert_eq!(named, vec![(hub::draft_key(), None, Some(hub::PACK))], "the key and the hub's name: no version the relay may not read");
    vault.answer_the_one_open_ask();
    let refusals = vault.ticks_and_refusals(8).1;
    assert!(refusals.is_empty(), "nothing is refused: {refusals:?}");
    assert!(vault.open_asks().is_empty(), "the fill bound to the draft goes under the one yes: no second ask");
}

#[test]
fn a_marked_row_another_pack_named_that_changes_before_the_yes_ends_the_held_call_and_nothing_more_is_asked() {
    let (mut vault, bea) = vault();
    let _: Reply = vault.done_by(Some(bea.key), hub::DRAFT, &ask("a gannet"), home());
    let answer = vault.call_as(&bea.key, relay::SEND_HUBS_DRAFT, &ask("a gannet"), home());
    assert!(matches!(answer, CallAnswer::Held { .. }), "held: {answer:?}");
    let _: Reply = vault.done_by(Some(bea.key), hub::DRAFT, &ask("a skua"), home());
    vault.answer_the_one_open_ask();
    let words: Vec<String> = vault.ticks_and_refusals(8).1.into_iter().map(|refusal| refusal.word.to_string()).collect();
    assert!(words.contains(&"gate.envelope_changed".to_string()), "the draft, read through the hub's view, changed since the ask: {words:?}");
    assert!(vault.open_asks().is_empty(), "the yes ran nothing, and nothing more is asked");
}

#[test]
fn a_row_of_a_kind_its_pack_does_not_mark_named_by_another_pack_is_refused_at_the_ask() {
    let (mut vault, bea) = vault();
    let frame = ActInput { args: postcard::to_allocvec(&ask("a gannet")).expect("plain data"), binds: vec![RowKey::new(hub::ORDERS, b"an order".to_vec())], ..ActInput::default() };
    let answer = vault.call(Some(bea.key), relay::SEND_HUBS_DRAFT, frame, home());
    assert_eq!(word_of(&answer), "gate.named_row_not_nameable", "the hub does not mark its orders nameable by its callers");
    assert!(vault.open_asks().is_empty(), "no ask is opened for it");
}
