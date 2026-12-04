//! The scan of a held act's input (need SKILL-N4; the reading of c-gate-18b): the input a PACK wrote for an act that
//! is held for the Owner's yes is read as a put's body is before the held row keeps it, through the base host in a
//! rooted vault with the packs of [`super::model_hub`]: the caller's body calls the hub's one-way verb.

use super::home;
use super::library;
use super::model_hub::{Ask, asker, hub, serving};
use core_gate::types::CallAnswer;
use core_pack_api::base::register::Name;
use proofs_host::{Build, Vault};

/// A key-shaped value made at run time, so that no literal of one stands in the repository.
fn key_shaped() -> String {
    format!("AKIA{}", "Q".repeat(16))
}

/// The caller's body hands the hub's one-way verb an input that holds a key-shaped value: the inner act, which would
/// be held for its ask, is refused with Secret's word before a held row keeps that input, no ask is open, and the
/// caller's act ends with the same word. The same call with a clean text is held for its ask.
#[test]
fn a_held_acts_input_a_pack_wrote_is_scanned_before_the_held_row_keeps_it() {
    let (filler, body) = serving::filler("server", false);
    let build = Build::default().with_pack(asker::declaration(), asker::body()).with_pack(hub::declaration(), hub::body()).with_pack(filler.clone(), body).with_pack(library::declaration(), library::body());
    let mut vault = Vault::open(build);
    for declaration in [hub::declaration(), filler, asker::declaration(), library::declaration()] {
        vault.install(&declaration);
    }
    let bea = vault.let_in("Bea", Some(home()));
    let ask = |text: String| Ask { verb: hub::NOTE, filler: Name::new("server"), text };
    let answer = vault.call_as(&bea.key, asker::ASK, &ask(format!("a note with {}", key_shaped())), home());
    let CallAnswer::Refused { refusal, .. } = answer else { panic!("the act is refused: {answer:?}") };
    assert_eq!(refusal.word, core_secret::words::CONTENT_HOLDS_A_SECRET, "{refusal:?}");
    assert!(vault.open_asks().is_empty(), "no held act, no ask");
    let clean = vault.call_as(&bea.key, asker::ASK, &ask("a heron".into()), home());
    assert!(matches!(clean, CallAnswer::Held { .. }), "a clean input is held for its ask: {clean:?}");
    assert_eq!(vault.open_asks().len(), 1);
}
