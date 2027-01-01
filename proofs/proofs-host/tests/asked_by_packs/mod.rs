use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::memory::{RecordId, record_key};
use core_pack_api::rows::scope::Place;
use proofs_host::{Build, Vault};
use proofs_test_client::forms::{PutArgs, PutOutput};
use std::collections::BTreeMap;

fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("proofs.host_test"), &[b"home"]))
}

#[test]
fn a_packs_row_in_the_owners_archive_comes_back_on_a_new_machine_and_a_later_one_does_not() {
    let pack = proofs_test_client::declaration();
    let mut vault = Vault::open(Build::default().with_pack(pack.clone(), proofs_test_client::body()));
    vault.install(&pack);
    let write = |vault: &mut Vault, text: &str| {
        let note: PutOutput = vault.owner(proofs_test_client::verbs::PUT, &PutArgs { text: text.into() }, home());
        record_key(RecordId(note.note))
    };
    let kept = write(&mut vault, "kept in the archive");
    let archive = vault.archive();
    assert!(archive.contains_key("manifest.json"));
    let later = write(&mut vault, "written after the archive");
    let mut restored = vault.restore_on_a_new_machine(archive);
    let here: BTreeMap<_, _> = vault.stored_rows().into_iter().collect();
    let there: BTreeMap<_, _> = restored.stored_rows().into_iter().collect();
    assert!(here.contains_key(&later));
    assert_eq!(there[&kept], here[&kept]);
    assert!(!there.contains_key(&later));
}
