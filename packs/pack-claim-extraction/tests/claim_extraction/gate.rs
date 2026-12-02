//! The sentences of the gate, through the base host with the set-up of `proofs-host`.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::scope::Place;
use pack_claim_extraction::declaration;
use proofs_host::{Build, Vault};

pub fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("extract.test"), &[b"home"]))
}

/// A rooted vault with the notes pack and this pack, each installed with the core's verb and one tick.
pub fn vault() -> Vault {
    let notes = pack_notes::declaration();
    let build = Build::default().with_pack(notes.clone(), pack_notes::body()).with_pack(declaration(), pack_claim_extraction::body());
    let mut vault = Vault::open(build);
    vault.install(&notes);
    vault.install(&declaration());
    vault
}

#[test]
fn installed_and_used_with_no_step_by_hand() {
    let _vault = vault();
}
