//! An erase in a vault with two Owners (the owner's ruling ERASE-WAIT of 2 Dec 2026), through the Gate's door on a
//! rooted vault: it goes at once after the erasing Owner's own confirm, the other Owner is asked nothing, and the
//! act's receipt (who, what, when) is the entry of the vault's activity that every Owner reads. The 7-day wait is
//! the Setting `checkin.veto_window_ms`, off (0) by default; a vault that gives it a length waits it out again.

use crate::vault_place;
use core_gate::core_body::part_a::memory as memory_verbs;
use core_gate::core_body::part_a::setting as setting_verbs;
use core_gate::types::{Receipt, ReceiptEnd};
use core_grant::HolderPerson;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{RecordId, record_key};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use pack_notes::forms::{PutArgs, PutOutput};
use proofs_host::{Build, Vault};

const TEXT: &str = "a note both Owners hold";

fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("proofs.erase_wait"), &[b"home"]))
}

/// A rooted vault with the notes pack, a second Owner made with the core's own verb, and one note of the first
/// Owner's: the key of its row.
fn two_owners_and_a_note() -> (Vault, RowKey) {
    let mut vault = Vault::open(Build::default().with_pack(pack_notes::declaration(), pack_notes::body()));
    vault.install(&pack_notes::declaration());
    let second = vault.let_in("Bea", None);
    let made = vault.owner_answer(Name::new("grant.make_owner"), &Holder::person(second.person), vault_place());
    vault.done_or_confirmed(made, &Name::new("grant.make_owner"));
    let put: PutOutput = vault.done_by(None, pack_notes::verbs::PUT, &PutArgs { text: TEXT.to_string() }, home());
    (vault, record_key(RecordId(put.note)))
}

/// The receipts stored on this machine, each read as its form, and whether a stored row still holds the note's
/// text. The vault is closed for the scan and opened again.
fn stored_receipts(vault: &mut Vault) -> (Vec<Receipt>, bool) {
    let receipts = vault.stored_rows().into_iter().filter(|(key, _)| key.table == Name::new("gate.receipt")).filter_map(|(_, row)| row.read_in_form::<Receipt>().ok()).collect();
    let holds = vault.machine.a_stored_row_holds(TEXT.as_bytes());
    vault.reopen();
    (receipts, holds)
}

/// The promise of the ruling: with two Owners the erase lands in the ticks right after the erasing Owner's own
/// confirm, no ask is left open (the other Owner is notified of nothing), the note's bytes are gone, and the
/// stored receipt of the erase names who erased, the verb and the row, and when.
/// What it does NOT prove: that a surface shows the receipt; the activity page is a view of the receipts.
#[test]
fn with_two_owners_an_erase_goes_at_once_after_its_confirm_and_its_receipt_says_who_what_when() {
    let (mut vault, note) = two_owners_and_a_note();
    let owner = vault.owner_person();
    let receipts = vault.erase(&note, home());
    let applied: Vec<&Receipt> = receipts.iter().filter(|r| r.verb == memory_verbs::ERASE && r.end == ReceiptEnd::Applied).collect();
    assert_eq!(applied.len(), 1, "the erase lands once in the ticks after the confirm, with no wait: {receipts:?}");
    assert!(vault.open_asks().is_empty(), "no ask waits on the other Owner: {:?}", vault.open_asks());
    let at = applied[0].at;
    let erase_call = applied[0].call.clone();
    let (stored, holds) = stored_receipts(&mut vault);
    assert!(!holds, "the erased note's bytes are gone");
    let entry = stored.iter().find(|r| r.call == erase_call && r.end == ReceiptEnd::Applied).expect("the erase's receipt is stored, and it travels with the vault");
    assert_eq!((entry.verb.clone(), entry.actor.as_person(), entry.at), (memory_verbs::ERASE, Some(owner), at), "who, what, when");
    assert!(applied[0].changed.contains(&note), "the receipt names the erased row (its lines are stored beside the head): {:?}", applied[0]);
}

/// The Setting that keeps the 7-day wait: a vault that gives `checkin.veto_window_ms` a length holds the erase of a
/// vault with two Owners after the confirm, until the window ends. The note is still stored after the ticks.
#[test]
fn with_two_owners_and_the_wait_switched_on_an_erase_waits_out_the_window_after_its_confirm() {
    let (mut vault, note) = two_owners_and_a_note();
    let seven_days = 7 * core_checkin::DAY_MS;
    let set = vault.set(None, core_checkin::keys::VETO_WINDOW_MS, Value::Int(seven_days));
    vault.done_or_confirmed(set, &setting_verbs::SET);
    let receipts = vault.erase(&note, home());
    assert!(!receipts.iter().any(|r| r.verb == memory_verbs::ERASE && r.end == ReceiptEnd::Applied), "the erase waits out the window: {receipts:?}");
    assert!(stored_receipts(&mut vault).1, "the note is still stored while the window runs");
}
