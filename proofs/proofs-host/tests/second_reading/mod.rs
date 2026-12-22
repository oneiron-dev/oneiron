//! The helpers every pack's tests stand on, held to what a second reading of them asked: the Owner's confirm
//! answers the ask of the act it was handed, and the Owner is who his own call proves.

use core_gate::core_body::part_a::memory::ERASE;
use core_gate::types::CallAnswer;
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::{RecordId, record_key};
use core_pack_api::rows::scope::Place;
use core_people::{PersonId, PersonKind};
use proofs_test_client::forms::{ListArgs, NoteSeen, PutArgs, PutOutput};
use proofs_host::{Build, Vault};

fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("proofs.host_test"), &[b"home"]))
}

fn vault_with_notes() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(proofs_test_client::declaration(), proofs_test_client::body()));
    vault.install(&proofs_test_client::declaration());
    vault
}

/// The Owner's erase of a new note, held for his own confirm: the Gate's answer as it is.
fn held_erase(vault: &mut Vault, text: &str) -> CallAnswer {
    let put: PutOutput = vault.owner(proofs_test_client::verbs::PUT, &PutArgs { text: text.to_string() }, home());
    let args = postcard::to_allocvec(&record_key(RecordId(put.note))).expect("plain data");
    let held = vault.owner_frame(ERASE, ActInput { place: Some(home()), args, ..ActInput::default() }, home());
    assert!(matches!(held, CallAnswer::Held { .. }), "an Owner's erase is held for his own confirm: {held:?}");
    held
}

fn notes(vault: &mut Vault) -> Vec<String> {
    let seen: Vec<NoteSeen> = vault.owner(proofs_test_client::verbs::LIST, &ListArgs::default(), home());
    seen.into_iter().map(|note| note.text).collect()
}
