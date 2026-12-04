//! The helpers packs asked of the set-up while they were built (needs TASK-RESTORE, PROOFS-SIGNED-SET,
//! CRIT-LINE-ROOM), each used once on the core alone or with the notes pack.

mod large_bytes_scan;
mod signed_set_at_a_place;
mod started_project;

use core_gate::core_body::part_a::setting as setting_verbs;
use core_gate::core_body::part_b::line::{self as line_verbs, LineArgs, LineSeen};
use core_gate::tables::keys::RECOVERY_WAIT_MS;
use core_gate::types::CallAnswer;
use core_grant::Reach;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{RecordId, record_key};
use core_pack_api::rows::scope::Place;
use proofs_test_client::forms::{PutArgs, PutOutput};
use proofs_host::{Build, Unit, UnitClass, Vault, refused, setting_key_power};

fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("proofs.host_test"), &[b"home"]))
}

/// The door of the archive and the restore (need TASK-RESTORE): a pack's row as it stood when the Owner took his
/// archive comes back, the same row, in the empty copy of a new machine; a row written after the archive does not.
#[test]
fn a_packs_row_in_the_owners_archive_comes_back_on_a_new_machine_and_a_later_one_does_not() {
    let mut vault = Vault::open(Build::default().with_pack(proofs_test_client::declaration(), proofs_test_client::body()));
    vault.install(&proofs_test_client::declaration());
    let kept: PutOutput = vault.owner(proofs_test_client::verbs::PUT, &PutArgs { text: "kept in the archive".into() }, home());
    let archive = vault.archive();
    assert!(archive.contains_key("manifest.json"), "the archive's files: {:?}", archive.keys());
    let later: PutOutput = vault.owner(proofs_test_client::verbs::PUT, &PutArgs { text: "written after the archive".into() }, home());
    let mut restored = vault.restore_on_a_new_machine(archive);
    let (here, there) = (vault.stored_rows(), restored.stored_rows());
    let row_of = |rows: &[(core_pack_api::rows::store::RowKey, core_pack_api::rows::store::Row)], note: Id| rows.iter().find(|(key, _)| *key == record_key(RecordId(note))).map(|(_, row)| row.clone());
    assert!(row_of(&here, kept.note).is_some() && row_of(&here, later.note).is_some(), "both notes stand on the first machine");
    assert_eq!(row_of(&there, kept.note), row_of(&here, kept.note), "the note in the archive comes back as it stood");
    assert_eq!(row_of(&there, later.note), None, "the note written after the archive does not");
}

/// The door of the signed set (need PROOFS-SIGNED-SET): the Owner's set of a risky key lands; a member's own set
/// of it, signed on their device, is handed back refused while no Grant of the Owner's names the key, and lands
/// once one does (and the Owner's row lets her reversible work go unasked).
#[test]
fn a_members_own_signed_set_of_a_risky_key_is_refused_until_a_grant_of_the_owners_names_it() {
    let mut vault = Vault::open(Build::default());
    let owners = vault.set_signed(None, RECOVERY_WAIT_MS, Value::Int(3_600_000));
    vault.done_or_confirmed(owners, &setting_verbs::SET);
    let mia = vault.let_in("Mia", None);
    vault.give(Holder::person(mia.person), None, &[setting_verbs::SET], Reach::Vault);
    let refusal = refused(vault.set_signed(Some(mia.key), RECOVERY_WAIT_MS, Value::Int(86_400_000)));
    assert_eq!(refusal.word, Name::new("setting.risky_needs_owner"), "{refusal:?}");
    vault.give(Holder::person(mia.person), None, &[setting_key_power(&RECOVERY_WAIT_MS).expect("a key's power")], Reach::Vault);
    // She holds no role: without the Owner's row her reversible work is held for an ask, as the Gate answers.
    vault.never_ask_for_reversible_work();
    let unsigned = refused(vault.set(Some(mia.key), RECOVERY_WAIT_MS, Value::Int(86_400_000)));
    assert_eq!(unsigned.word, Name::new("gate.sign_this_first"), "the call alone asks her device to sign: {unsigned:?}");
    let set = vault.set_signed(Some(mia.key), RECOVERY_WAIT_MS, Value::Int(86_400_000));
    assert!(matches!(set, CallAnswer::Done { .. }), "her own signed set lands under the Grant that names the key: {set:?}");
}

/// The door of the line with a cap (need CRIT-LINE-ROOM): the line the Owner opened is there with nothing held or
/// spent, and its cap stands as a Setting row at the line's own item.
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
