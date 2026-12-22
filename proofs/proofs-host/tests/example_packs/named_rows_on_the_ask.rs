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

fn word_of(answer: &CallAnswer) -> String {
    match answer {
        CallAnswer::Refused { refusal, .. } => refusal.word.to_string(),
        other => panic!("refused at the ask: {other:?}"),
    }
}
