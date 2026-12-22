//! Need MR-8 of the fan-out, through the base host in a rooted vault: `CoreCalls::fill_outcome` tells a body, when
//! its act runs again, the outcome of the fill that act already started, and starts nothing where it started none.
//! The hub's `hub.attempt_read` is ordinary work whose fill (the filler's one-way entry) is held for its own ask.

use super::home;
use super::model_hub::{Ask, Reply, hub, serving};
use core_gate::types::CallAnswer;
use core_pack_api::base::register::Name;
use proofs_host::{Build, LetIn, Vault};

fn vault() -> (Vault, LetIn) {
    let (filler, body) = serving::filler("server", false);
    let mut vault = Vault::open(Build::default().with_pack(hub::declaration(), hub::body()).with_pack(filler.clone(), body));
    for declaration in [hub::declaration(), filler] {
        vault.install(&declaration);
    }
    let bea = vault.let_in("Bea", Some(home()));
    (vault, bea)
}

fn ask(text: &str) -> Ask {
    Ask { verb: hub::ATTEMPT_READ, filler: Name::new("server"), text: text.into() }
}
