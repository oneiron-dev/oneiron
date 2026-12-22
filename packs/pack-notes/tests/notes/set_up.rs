//! The set-up of the notes pack's tests: a rooted vault with the pack installed by the core's own verb.

use core_gate::core_body::part_a::setting::SET;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{Source, TABLE_ENTITY};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use pack_notes::forms::{CreateArgs, Created, KindArgs, KindNamed, Overrides};
use pack_notes::note_kinds::{Extraction, Level, Retention};
use pack_notes::{body, declaration, keys, verbs};
use proofs_host::{Build, Vault};

const TEST: Purpose = Purpose::new("notes.real_vault_test");

/// A world of the vault for content.
pub fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home world"]))
}

/// A second world, which a member of the first is not let into.
pub fn elsewhere() -> Place {
    Place::whole_world(Id::of(TEST, &[b"another world"]))
}

pub fn an_id(of: &str) -> Id {
    Id::of(TEST, &[of.as_bytes()])
}

/// A rooted vault with the notes pack installed: the core's verb and one tick, nothing by hand.
pub fn vault() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    vault.install(&declaration());
    vault
}

/// The same vault with the context board installed beside the pack: the offerer of the port `board.section`.
pub fn vault_with_the_board() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()).with_pack(pack_context_board::declaration(), pack_context_board::body()));
    vault.install(&declaration());
    vault.install(&pack_context_board::declaration());
    vault
}

/// A call of a person on the device that is done: its output, read as its form.
pub fn done_as<T: serde::Serialize, O: serde::de::DeserializeOwned>(vault: &mut Vault, who: &proofs_host::LetIn, verb: Name, args: &T, place: Place) -> O {
    vault.done_by(Some(who.key), verb, args, place)
}

/// The arguments of a plain note of `kind`.
pub fn a_note(kind: &str, title: &str, text: &str) -> CreateArgs {
    CreateArgs { kind: kind.into(), title: title.into(), text: text.into(), tags: Vec::new(), about: Vec::new(), overrides: Overrides::default(), source: Source::UserStated, written_from: Vec::new(), origin: None }
}

/// The same note, locked by whoever writes it: its level overridden, so that it is put for its writer alone.
pub fn locked(note: CreateArgs) -> CreateArgs {
    CreateArgs { overrides: Overrides { level: Some(Level::WriterOnly), ..note.overrides }, ..note }
}

/// The Owner sets `notes.locked_access_log` for the whole vault: whether an open of another's locked note is recorded.
pub fn log_the_vault(vault: &mut Vault, on: bool) {
    let set = vault.set(None, keys::LOCKED_ACCESS_LOG, Value::Bool(on));
    proofs_host::done(set, &SET);
}

/// The Owner writes a note at `place`: its id.
pub fn create(vault: &mut Vault, kind: &str, title: &str, text: &str, place: Place) -> Id {
    let created: Created = vault.owner(verbs::CREATE, &a_note(kind, title, text), place);
    created.note
}

/// The Owner writes the same note and locks it: its id.
pub fn create_locked(vault: &mut Vault, kind: &str, title: &str, text: &str, place: Place) -> Id {
    let args = locked(a_note(kind, title, text));
    let created: Created = vault.owner(verbs::CREATE, &args, place);
    created.note
}

pub fn note_key(note: Id) -> RowKey {
    RowKey::by_id(TABLE_ENTITY, note)
}

/// The Owner registers the kind `brief` at `place`, as NAMES.md tells a pack that plans from a brief.
pub fn register_brief(vault: &mut Vault, place: Place) {
    let brief = KindArgs { kind: "brief".into(), name: "Brief".into(), extraction: Extraction::AfterSeal, level: Level::Vault, retention: Retention::Durable, archive_after_days: None };
    let named: KindNamed = vault.owner(verbs::KIND_REGISTER, &brief, place);
    assert_eq!(named.kind, "brief");
}

/// The stored rows of one table, counted; the vault is opened again.
pub fn rows_in(vault: &mut Vault, table: &Name) -> usize {
    let rows = vault.stored_rows().into_iter().filter(|(key, _)| &key.table == table).count();
    vault.reopen();
    rows
}

/// The tables, each with its kind, whose stored rows hold `value` in a body or a key; the vault is opened again.
pub fn holding(vault: &mut Vault, value: &[u8]) -> Vec<String> {
    let tables = vault.tables_holding(value);
    vault.reopen();
    tables
}

/// The Owner switches the notes pack's body off with the core's own verb.
pub fn switch_notes_off(vault: &mut Vault) {
    let off = vault.owner_answer(core_pack::verbs::SWITCH_OFF, &pack_notes::PACK, core_vault::log::log_place());
    proofs_host::done(off, &core_pack::verbs::SWITCH_OFF);
}
