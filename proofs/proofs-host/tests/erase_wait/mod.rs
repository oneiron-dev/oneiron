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
