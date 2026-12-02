//! The rows a held call names (`ActInput::binds`, need BOUND-KEYS), through the base host in a rooted vault with the
//! packs of [`super::model_hub`] and [`super::relay`]: the ask shows the person the rows the held call names, each as
//! its CALLER was shown it; naming reads the caller's view, not the held verb's; and a row the caller cannot read is
//! answered at the ask and at the yes as a row not there.

use super::home;
use super::model_hub::{Ask, Reply, hub, serving};
use super::relay;
use core_gate::types::CallAnswer;
use core_pack_api::base::register::Name;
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

#[test]
fn a_row_named_by_a_pack_that_cannot_read_it_is_held_as_not_there_and_its_change_tells_nothing_at_the_yes() {
    let (mut vault, bea) = vault();
    let _: Reply = vault.done_by(Some(bea.key), hub::DRAFT, &ask("a gannet"), home());
    let answer = vault.call_as(&bea.key, relay::SEND_HUBS_DRAFT, &ask("a gannet"), home());
    assert!(matches!(answer, CallAnswer::Held { .. }), "held, not refused: {answer:?}");
    let named: Vec<_> = vault.open_asks().iter().flat_map(|a| a.named.iter().map(|n| (n.key.clone(), n.shown))).collect();
    assert_eq!(named, vec![(hub::draft_key(), None)], "not there for the relay, whose view the call is read through");
    let _: Reply = vault.done_by(Some(bea.key), hub::DRAFT, &ask("a skua"), home());
    vault.answer_the_one_open_ask();
    let words: Vec<String> = vault.ticks_and_refusals(8).1.into_iter().map(|refusal| refusal.word.to_string()).collect();
    assert!(!words.contains(&"gate.envelope_changed".to_string()), "the change of a row the caller cannot read tells nothing: {words:?}");
    assert_eq!(vault.open_asks().len(), 1, "the fill bound to a row not there for the caller is not under the yes: it asks again");
}
