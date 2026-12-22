//! Need BOUND-KEYS and need MQ-N9, through the base host in a rooted vault with the packs of [`super::model_hub`]:
//! a held act's call names the rows its run will bind (`ActInput::binds`), and its ask freezes them. A fill bound to
//! a row the ask did not carry asks again, however long that row stood; a held act whose named row changed between
//! the ask and the yes runs nothing at the yes (merge-queue's case: a held inner act its caller bound to its evidence).

use super::home;
use super::model_hub::{Ask, Reply, hub, serving};
use core_gate::types::CallAnswer;
use core_pack_api::ActInput;
use core_pack_api::base::register::Name;
use proofs_host::{Build, LetIn, Vault};

fn vault() -> (Vault, LetIn) {
    let (filler, body) = serving::filler("server", false);
    let build = Build::default().with_pack(hub::declaration(), hub::body()).with_pack(filler.clone(), body);
    let mut vault = Vault::open(build);
    for declaration in [hub::declaration(), filler] {
        vault.install(&declaration);
    }
    let bea = vault.let_in("Bea", Some(home()));
    (vault, bea)
}

fn ask(text: &str) -> Ask {
    Ask { verb: hub::SERVE, filler: Name::new("server"), text: text.into() }
}

fn served(vault: &mut Vault) -> u64 {
    let count = vault.rows_of::<u64>(&serving::served("server")).into_iter().sum();
    vault.reopen();
    count
}

/// A held act's own call names the draft (`ActInput::binds`): the frame as a caller writes it.
pub(super) fn naming_the_draft(text: &str) -> ActInput {
    ActInput { args: postcard::to_allocvec(&ask(text)).expect("plain data"), binds: vec![hub::draft_key()], ..ActInput::default() }
}
