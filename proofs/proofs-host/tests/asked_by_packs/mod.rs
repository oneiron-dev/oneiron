use core_gate::core_body::part_b::line::{self as line_verbs, LineArgs, LineSeen};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::{RecordId, record_key};
use core_pack_api::rows::scope::Place;
use proofs_host::{Build, Unit, UnitClass, Vault};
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

#[test]
fn a_line_opened_with_a_cap_holds_nothing_and_its_cap_stands_at_the_lines_item() {
    let mut vault = Vault::open(Build::default());
    let owner = vault.owner_person();
    let line = vault.open_line_with_cap(owner, Unit::new(UnitClass::Credit, Name::new("proofs.credit")), home(), 100);
    let seen: LineSeen = vault.owner(line_verbs::READ, &LineArgs { line }, core_vault::log::log_place());
    assert_eq!((seen.held, seen.spent), (0, 0), "{seen:?}");
    let cap_row = core_setting::value_row_key(&core_line::KEY_CAP, &core_line::cap_place(&line));
    assert!(vault.stored_rows().iter().any(|(key, _)| *key == cap_row), "the cap's row at the line's item");
}
