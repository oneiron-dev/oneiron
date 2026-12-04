//! An erase in a vault with two Owners (the owner's ruling ERASE-WAIT of 2 Dec 2026), through the Gate's door on a
//! rooted vault: it goes at once after the erasing Owner's own confirm, the other Owner is asked nothing, and the
//! act's receipt (who, what, when) is the entry of the vault's activity that every Owner reads. The 7-day wait is
//! the Setting `checkin.veto_window_ms`, off (0) by default; a vault that gives it a length waits it out again.

use crate::example_packs::library;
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
use core_gate::CallAnswer;
use core_gate::core_body::part_b::vault as vault_verbs;
use proofs_test_client::forms::{PutArgs, PutOutput};
use proofs_host::{Build, LetIn, Vault};

const TEXT: &str = "a note both Owners hold";

fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("proofs.erase_wait"), &[b"home"]))
}

/// The example library pack with its drop of a shelf declared of the class `checkin.class.erase`: a pack's verb of
/// the class, whose body writes no entry of its own.
fn library_that_erases() -> core_pack_api::Declaration {
    let mut declaration = library::declaration();
    for verb in declaration.verbs.iter_mut().filter(|v| v.name == library::verbs::DROP_SHELF) {
        verb.access = core_pack_api::Access::Write { class: core_checkin::classes::ERASE, undo: core_pack_api::Undo::OneWay };
    }
    declaration
}

/// The library's body under the pin of [`library_that_erases`]: the same answers.
struct LibraryThatErases(library::LibraryBody);

impl core_pack_api::CompiledBody for LibraryThatErases {
    fn pin(&self) -> core_pack_api::Pin {
        library_that_erases().pin()
    }
    fn call(&self, name: &Name, cx: &core_pack_api::ActContext, view: &dyn core_pack_api::rows::store::View, input: &[u8], core: &dyn core_pack_api::CoreCalls) -> Result<core_pack_api::Answer, core_pack_api::base::register::Refusal> {
        self.0.call(name, cx, view, input, core)
    }
    fn hook(&self, hook: &Name, cx: &core_pack_api::ActContext, view: &dyn core_pack_api::rows::store::View, point: &core_pack_api::HookPoint) -> Result<Vec<core_pack_api::HookOutcome>, core_pack_api::base::register::Refusal> {
        self.0.hook(hook, cx, view, point)
    }
}

/// The build of these doors: the core, the notes pack, and the library pack whose drop of a shelf erases (installed
/// only by the walk).
fn erase_build() -> Build {
    Build::default().with_pack(proofs_test_client::declaration(), proofs_test_client::body()).with_pack(library_that_erases(), LibraryThatErases(library::body()))
}

/// A rooted vault with the notes pack, a second Owner made with the core's own verb, and one note of the first
/// Owner's: the key of its row, and the second Owner.
fn two_owners_and_a_note() -> (Vault, RowKey, LetIn) {
    let mut vault = Vault::open(erase_build());
    vault.install(&proofs_test_client::declaration());
    let second = vault.let_in("Bea", None);
    let made = vault.owner_answer(Name::new("grant.make_owner"), &Holder::person(second.person), vault_place());
    vault.done_or_confirmed(made, &Name::new("grant.make_owner"));
    let put: PutOutput = vault.done_by(None, proofs_test_client::verbs::PUT, &PutArgs { text: TEXT.to_string() }, home());
    (vault, record_key(RecordId(put.note)), second)
}

/// The Gate's read of the erase entries (the ruling ERASE-WAIT).
const ERASE_ENTRIES: Name = Name::new("checkin.erase_entries");

/// The erase entries as a person of the vault reads them through the Gate's door.
fn erase_entries_as(vault: &mut Vault, who: &LetIn) -> Result<Vec<core_checkin::EraseEntry>, Name> {
    match vault.call_as(&who.key, ERASE_ENTRIES, &(), core_vault::log::log_place()) {
        CallAnswer::Done { output, .. } => Ok(proofs_host::decode(&output)),
        CallAnswer::Refused { refusal, .. } => Err(refusal.word),
        held => panic!("a read is never held: {held:?}"),
    }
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
    let (mut vault, note, _) = two_owners_and_a_note();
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
    let (mut vault, note, _) = two_owners_and_a_note();
    let seven_days = 7 * core_checkin::DAY_MS;
    let set = vault.set(None, core_checkin::keys::VETO_WINDOW_MS, Value::Int(seven_days));
    vault.done_or_confirmed(set, &setting_verbs::SET);
    let receipts = vault.erase(&note, home());
    assert!(!receipts.iter().any(|r| r.verb == memory_verbs::ERASE && r.end == ReceiptEnd::Applied), "the erase waits out the window: {receipts:?}");
    assert!(stored_receipts(&mut vault).1, "the note is still stored while the window runs");
}

/// The door of the ruling's "where any owner sees it": after the first Owner's erase, the OTHER Owner reads its
/// entry through the Gate's read, and the stored entry (not the tick's report) names who, the verb, when and the
/// erased row's key; a member of the whole vault who is no Owner reads none, as a read answers a row its reader may
/// not see.
#[test]
fn the_other_owner_reads_the_erases_entry_through_the_door_and_a_member_reads_none() {
    let (mut vault, note, second) = two_owners_and_a_note();
    let owner = vault.owner_person();
    let member = vault.let_in("Cai", Some(vault_place()));
    let receipts = vault.erase(&note, home());
    let at = receipts.iter().find(|r| r.verb == memory_verbs::ERASE && r.end == ReceiptEnd::Applied).expect("the erase lands").at;
    let entries = erase_entries_as(&mut vault, &second).expect("an Owner reads the entries");
    let seen: Vec<_> = entries.iter().map(|e| (e.by.person_id(), e.verb.clone(), e.at, e.what.clone())).collect();
    assert_eq!(seen, vec![(Some(owner.0), memory_verbs::ERASE, at, core_checkin::Erased::Row(note.clone()))], "who, verb, when, what");
    assert_eq!(erase_entries_as(&mut vault, &member), Ok(Vec::new()), "a member is no Owner: no entry is shown");
    let stored = vault.stored_rows().into_iter().filter(|(key, _)| key.table == core_checkin::TABLE_ACTIVITY).filter_map(|(_, row)| row.read::<core_checkin::EraseEntry>()).collect::<Vec<_>>();
    assert_eq!(stored, entries, "the stored entry is what the Owner reads, after the erased row is gone");
}

/// The whole vault's erase with two Owners: on the erasing Owner's confirm the act writes its entry in its own
/// commit, and the other Owner reads it while the vault stands. The entry ends with the vault.
#[test]
fn the_whole_vaults_erase_writes_its_entry_that_the_other_owner_reads_while_the_vault_stands() {
    let (mut vault, _, second) = two_owners_and_a_note();
    let owner = vault.owner_person();
    let asked = vault.owner_answer(vault_verbs::ERASE, &(), vault_place());
    assert!(matches!(asked, CallAnswer::Held { .. }), "the vault's erase is held for the Owner's own confirm: {asked:?}");
    vault.answer_the_one_open_ask();
    let receipts = vault.ticks(1);
    assert!(receipts.iter().any(|r| r.verb == vault_verbs::ERASE && r.end == ReceiptEnd::Applied), "{receipts:?}");
    assert!(vault.open_asks().is_empty(), "no ask waits on the other Owner");
    let entries = erase_entries_as(&mut vault, &second).expect("the other Owner reads the entries");
    let seen: Vec<_> = entries.iter().map(|e| (e.by.person_id(), e.verb.clone(), e.what.clone())).collect();
    assert_eq!(seen, vec![(Some(owner.0), vault_verbs::ERASE, core_checkin::Erased::WholeVault)]);
}

/// The Owner puts a made-up value into custody with the core's own verb: its id.
fn a_secret(vault: &mut Vault) -> core_secret::SecretId {
    use core_gate::core_body::part_b::secret as secret_verbs;
    let binding = core_secret::broker::Binding {
        account: Id::of(Purpose::new("test.account"), &[b"stand-in account"]),
        destination: core_secret::broker::Destination { host: "api.example.com".into(), subdomains: false },
        purpose: secret_verbs::USE,
    };
    let args = secret_verbs::PutArgs { bindings: vec![binding], placement: core_secret::broker::Placement::BearerHeader, paid: false, value: b"stand-in-token-0001".to_vec() };
    match vault.owner_answer(secret_verbs::PUT, &args, vault_place()) {
        CallAnswer::Done { output, .. } => proofs_host::decode::<secret_verbs::PutDone>(&output).secret,
        other => panic!("the Owner's put of a value is done: {other:?}"),
    }
}

/// Through the door: EVERY verb of the build's register whose class
/// is `checkin.class.erase` (the core's and each installed pack's) writes its entry in the act's own commit, and the
/// other Owner reads it. A verb of that class this walk does not drive fails it: its case is written here.
#[test]
fn every_erase_class_verb_of_the_register_writes_its_entry_that_the_other_owner_reads() {
    use core_gate::core_body::part_b::secret as secret_verbs;
    let (mut vault, note, second) = two_owners_and_a_note();
    let of_the_class = |access: &core_pack_api::Access| matches!(access, core_pack_api::Access::Write { class, .. } if *class == core_checkin::classes::ERASE);
    let core = core_gate::core_body::all().into_iter().filter(|v| of_the_class(&v.decl.access)).map(|v| v.decl.name);
    let packs = erase_build().compiled.into_iter().flat_map(|d| d.verbs).filter(|v| of_the_class(&v.access)).map(|v| v.name);
    let mut verbs: Vec<Name> = core.chain(packs).collect();
    verbs.sort_by(|a, b| a.as_str().cmp(b.as_str()));
    assert!(verbs.len() >= 3, "memory.erase, secret.erase and vault.erase at the least: {verbs:?}");
    for verb in &verbs {
        match verb.as_str() {
            "memory.erase" => drop(vault.erase(&note, home())),
            "memory.erase_picked" => {
                let put: PutOutput = vault.done_by(None, proofs_test_client::verbs::PUT, &PutArgs { text: TEXT.to_string() }, home());
                let args = postcard::to_allocvec(&(record_key(RecordId(put.note)), None::<core_pack_api::ChildPick>)).expect("plain data");
                let asked = vault.owner_frame(memory_verbs::ERASE_PICKED, core_pack_api::ActInput { place: Some(home()), args, ..Default::default() }, home());
                vault.done_or_confirmed(asked, &memory_verbs::ERASE_PICKED);
            }
            "secret.erase" => {
                let secret = a_secret(&mut vault);
                let asked = vault.owner_answer(secret_verbs::ERASE, &secret_verbs::SecretArgs { secret }, vault_place());
                vault.done_or_confirmed(asked, &secret_verbs::ERASE);
            }
            "vault.erase" => {
                let asked = vault.owner_answer(vault_verbs::ERASE, &(), vault_place());
                vault.done_or_confirmed(asked, &vault_verbs::ERASE);
            }
            "library.shelf.drop" => {
                vault.install(&library_that_erases());
                let shelf = library::BareArgs { key: b"old".to_vec(), note: "books".into() };
                let () = vault.owner(library::verbs::PUT_SHELF, &shelf, home());
                let asked = vault.owner_answer(library::verbs::DROP_SHELF, &shelf, home());
                vault.done_or_confirmed(asked, &library::verbs::DROP_SHELF);
            }
            other => panic!("the verb {other} is of the class erase: drive it in this walk"),
        }
        let entries = erase_entries_as(&mut vault, &second).expect("the other Owner reads the entries");
        assert!(entries.iter().any(|e| e.verb == *verb), "{verb} wrote its entry: {entries:?}");
    }
}
