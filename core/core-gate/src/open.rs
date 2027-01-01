//! G6-open: `Gate::open` (step 2, 4.4 `open` and 4.5): Secret (the key for the files) -> Store
//! (open, check the format stamp) -> the catalogue rows -> the tables of declarations, handed to
//! each notion -> the fold step over the log -> the table of verbs for the bodies this machine
//! has. On an empty store it writes the first commit, and the rooting commit of the start given.
//!
//! SEAM (keep the names and signatures): [`StoreAt`], [`Start`], [`OpenArgs`], [`Gate::open`],
//! [`Gate::root`], [`rebuild_tables`].
//!
//! The order of `open` (step 2, 4.4 and 4.5; the second design, C.1):
//! 1. the build: the core's own declaration, checked (`tables::core_decl`);
//! 2. Secret gives the key for the files (`Keystore::file_key`), the Store opens (writer lock,
//!    format stamp; a second open of a folder is refused with the Store's word);
//! 3. the catalogue rows -> the tables of declarations (`tables::open_tables_from`: an installed
//!    pack that clashes is left out and the vault still opens) -> the table of verbs;
//! 4. on an empty store only: the first commit ([`first_commit`]), the same in every start;
//! 5. the tables and the table of verbs again from the catalogue as it is now, each notion handed
//!    its table (`commit::set_kinds`): [`rebuild_tables`];
//! 6. the folded state (`Folded::at_open`: from the log when the store holds a vault id, else from
//!    the rows), the copy state (`core_replica::copies::copy_state`), this machine and its key;
//! 7. on a store that was not empty: what Setting and Schedule ask of every later open
//!    (`keys_new_in_build`, `arm_jobs_in_force`), in one commit, only when it writes something;
//! 8. on an empty store with start A or B: the rooting commit ([`Gate::root`]).
//!
//! For the builders of `call`, `tick` and `receive` (all `pub(crate)` unless said):
//! - [`rebuild_tables`]: after the marker `pack.rebuild_verb_table` (an install, a switch, a removal);
//! - [`vault_place`]: the one place of the vault's own rows (TRIAL[gate-g4-10]);
//! - [`fresh_bytes`]: 32 bytes no one can foresee, drawn through Secret;
//! - [`read_local`], [`LocalRow`]: the Gate's own row of this copy (storage id, how it was made,
//!   the account of start B, this machine's id once it has a profile);
//! - [`Gate::open_report`] (`pub`): what the tables of this open left out, and how the vault stands.
//!
//! Beside the seam (J3, `pub`): [`OpenArgs::new`] and its builder methods; what `OpenArgs` lacks
//! (a source of fresh bytes, the first person's kind, our host's key, the recovery root) through
//! [`OpenExtra`] and [`OpenRequest`] (a struct literal of `OpenArgs` keeps building), opened with
//! [`Gate::open_request`]; [`Gate::answer_pairing`]: the joining machine's side of a pairing.
//! Beside it (join B, `pub`): `Gate::bring_in_archive` (`open/bring_in.rs`), the owner's archive
//! brought into an empty copy; and for `receive` (`pub(crate)`): [`arm_jobs_here`].
//! [`Gate::open_existing`] (`pub`): the same open for a vault made and rooted before; it makes
//! nothing (no file key on a miss, no first commit, no rooting) and refuses under the writer lock.
//! A restarted copy loads its reconnect fence before Run may reclaim any earlier worker.

mod bring_in;
mod first_commit;
pub(crate) use core_gate_read::overlay;
mod rooting;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod witness;

use crate::folded::{FoldContext, Folded};
use crate::tables::{CoreRow, core_decl, jobs_for_schedule, kinds_for_store, open_tables_from};
use crate::types::{ActHeader, CommitPlan, Origin, Ports, Receipt, ReceiptEnd, Times};
use crate::verbs::build_verb_table;
use crate::{CallId, Gate, PURPOSE_BOOT, commit};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_decls::grant::Holder;
use core_machine::MachineId;
use core_machine::pairing::{ChallengeBoundPin, PairingAnswer};
use core_pack_api::Pin;
use core_people::PersonKind;
use core_rows::scope::Place;
use core_rows::store::{Batch, Draft, Expected, RowIndex, RowKey, View};
use core_secret::{FileKey, KeyHandle, Keystore};
use core_store::Store;
use core_vault::VaultId;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Where the store of this vault is on this machine.
pub enum StoreAt {
    /// A store that lives as long as the process (tests, the bare host's trial mode).
    InMemory,
    /// A folder on this machine's own disk.
    Folder(PathBuf),
}

/// How a vault starts on an empty store (step 2, 4.5: three starts the accepted pages keep), and
/// the start of a machine that joins later.
// CHOICE[C49]: three starts, one with no root yet; the first commit's rows are written together unsigned, and the rooting is one commit.
pub enum Start {
    /// Start C: no root yet. The first commit alone; one machine by definition.
    NoRootYet,
    /// Start A: the owner's own machine, with the owner's key (made in the keystore here).
    OwnersKey,
    /// Start B: our host, for an Owner who holds no key yet. `account` names the sign-up.
    HostedFor { account: core_base::fingerprint::Id },
    /// A machine that joins a vault made elsewhere: the first commit only as far as its own store
    /// row; it never makes a first signed act. The pairing's pin comes after the open
    /// ([`Gate::answer_pairing`]).
    Joining,
}

/// What a host hands to `open`.
pub struct OpenArgs {
    pub store: StoreAt,
    /// The machine's keystore (outside the Store).
    pub keystore: core_secret::Keystore,
    /// The declarations and the bodies of the packs compiled into this build.
    pub compiled: Vec<core_pack_api::Declaration>,
    pub bodies: Vec<Arc<dyn core_pack_api::CompiledBody + Send + Sync>>,
    pub ports: Ports,
    /// Used only when the store is empty.
    pub start: Start,
    /// The name shown for the first person (used only when the store is empty).
    pub first_person: String,
    pub times: Times,
}

/// A source of bytes no one can foresee, handed in by the host (ARCHITECTURE.md rule 3:
/// "Randomness is handed in too"): a storage id, the first act's nonce (VA-1), the first person's
/// id, the boot number.
pub trait FreshSource: Send + Sync {
    /// 32 bytes no one can foresee, for `usage`.
    fn draw(&self, usage: &[u8]) -> [u8; 32];
}

/// The draw when a host hands no source: through Secret ([`fresh_bytes`], TRIAL[gate-g6-1]).
pub struct SecretFresh;

impl FreshSource for SecretFresh {
    fn draw(&self, usage: &[u8]) -> [u8; 32] {
        fresh_bytes(usage)
    }
}

/// Where the first recovery root's key comes from (start A, "the first way back in").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecoveryRoot {
    /// Made in the keystore handed in, beside the owner's key (TRIAL[gate-g6-10]): a way back on the same disk as the
    /// key it recovers. For a vault that lives in a test; a host that makes a vault in a folder hands in `Held`.
    MadeHere,
    /// The two keys of a printed kit, which the keystore handed in holds for this open (`Keystore::hold_kit`: in
    /// memory, never in its file; or keys it keeps, put there before the open): the authority key and the kit's
    /// second key (card T24). The proof of possession names the vault, so it must be signed here, after the first
    /// act. At the end of the open the keystore lets the kit's keys go (`Keystore::let_kit_go`).
    Held { root: KeyHandle, second: KeyHandle },
}

/// What `open` takes besides [`OpenArgs`] (NOTES-G6-OPEN, "OpenArgs lacks": g6-1, g6-7, g6-9,
/// g6-10). Every field has a default: Secret's draw, a human, a host key made here, a recovery
/// root made here.
// TRIAL[gate-j3-8]: `OpenArgs` is built as a struct literal by the other builders (the walk's bench), so a field added to it breaks their code; the values `OpenArgs` lacks travel beside it in `OpenRequest`.
pub struct OpenExtra {
    pub fresh: Arc<dyn FreshSource>,
    /// The first person's kind (DESIGN.md, "What a bare node can do", item 1: a human or an agent).
    pub first_person_kind: PersonKind,
    /// Our host's key in start B, a key the keystore handed in holds; `None`: made here. Not read
    /// in the other starts.
    pub host_key: Option<KeyHandle>,
    /// The first recovery root in start A; not read in the other starts.
    pub recovery_root: RecoveryRoot,
    /// THE GATE ON THE RAISE (off by default; the switch's join, run 10). On, an act on `vault.crypto_policy` may ask
    /// the next act for a signature line above format 1. Off, every such act counts for nothing in the fold, wherever
    /// it was signed and however it arrives, and the signer refuses it (`secret.policy_line_raise_not_built`).
    ///
    /// What a vault does with it off: states the policy and its lists, signs format 2 by its pinned root, holds a
    /// restored backup's policy until the Owner states it again, ends a fork. What it can NOT do: raise the line, since
    /// a verifier needs a second key's pins through a path an attacker does not control, and those are not built yet.
    pub line_raise_allowed: bool,
}

impl Default for OpenExtra {
    fn default() -> OpenExtra {
        OpenExtra {
            fresh: Arc::new(SecretFresh),
            first_person_kind: PersonKind::Human,
            host_key: None,
            recovery_root: RecoveryRoot::MadeHere,
            line_raise_allowed: false,
        }
    }
}

/// [`OpenArgs`] with the values it lacks.
pub struct OpenRequest {
    pub args: OpenArgs,
    pub extra: OpenExtra,
}

impl From<OpenArgs> for OpenRequest {
    fn from(args: OpenArgs) -> OpenRequest {
        OpenRequest {
            args,
            extra: OpenExtra::default(),
        }
    }
}

impl OpenArgs {
    /// The arguments of an open with every other value at its default: no compiled pack, no body,
    /// the empty ports, start C, no name for the first person.
    pub fn new(store: StoreAt, keystore: core_secret::Keystore, times: Times) -> OpenArgs {
        OpenArgs {
            store,
            keystore,
            compiled: Vec::new(),
            bodies: Vec::new(),
            ports: Ports::default(),
            start: Start::NoRootYet,
            first_person: String::new(),
            times,
        }
    }
    pub fn compiled(mut self, compiled: Vec<core_pack_api::Declaration>) -> OpenArgs {
        self.compiled = compiled;
        self
    }
    pub fn bodies(
        mut self,
        bodies: Vec<Arc<dyn core_pack_api::CompiledBody + Send + Sync>>,
    ) -> OpenArgs {
        self.bodies = bodies;
        self
    }
    pub fn ports(mut self, ports: Ports) -> OpenArgs {
        self.ports = ports;
        self
    }
    pub fn start(mut self, start: Start) -> OpenArgs {
        self.start = start;
        self
    }
    pub fn first_person(mut self, name: impl Into<String>) -> OpenArgs {
        self.first_person = name.into();
        self
    }
    pub fn fresh(self, source: Arc<dyn FreshSource>) -> OpenRequest {
        OpenRequest::from(self).fresh(source)
    }
    pub fn first_person_kind(self, kind: PersonKind) -> OpenRequest {
        OpenRequest::from(self).first_person_kind(kind)
    }
    pub fn host_key(self, key: KeyHandle) -> OpenRequest {
        OpenRequest::from(self).host_key(key)
    }
    pub fn recovery_root(self, root: RecoveryRoot) -> OpenRequest {
        OpenRequest::from(self).recovery_root(root)
    }
    pub fn open(self) -> Result<Gate, Refusal> {
        Gate::open(self)
    }
}

impl OpenRequest {
    pub fn fresh(mut self, source: Arc<dyn FreshSource>) -> OpenRequest {
        self.extra.fresh = source;
        self
    }
    pub fn first_person_kind(mut self, kind: PersonKind) -> OpenRequest {
        self.extra.first_person_kind = kind;
        self
    }
    pub fn host_key(mut self, key: KeyHandle) -> OpenRequest {
        self.extra.host_key = Some(key);
        self
    }
    pub fn recovery_root(mut self, root: RecoveryRoot) -> OpenRequest {
        self.extra.recovery_root = root;
        self
    }
    /// The open with [`OpenExtra::line_raise_allowed`] as given.
    pub fn line_raise_allowed(mut self, allowed: bool) -> OpenRequest {
        self.extra.line_raise_allowed = allowed;
        self
    }
    pub fn open(self) -> Result<Gate, Refusal> {
        Gate::open_request(self)
    }
}

// ---------------------------------------------------------------------------------------------
// Words, purposes, the names receipts of `open` carry, the format stamp
// ---------------------------------------------------------------------------------------------

/// The words a refusal of `open` and `root` can end in.
pub mod words {
    use core_base::register::Name;
    /// The vault has an authority root already: it is rooted once (VA-1).
    pub const ALREADY_ROOTED: Name = Name::new("gate.already_rooted");
    /// `root` was handed a start that roots nothing (start C, a machine that joins later).
    pub const START_ROOTS_NOTHING: Name = Name::new("gate.start_roots_nothing");
    /// The store holds no first person: it is a copy that joins a vault made elsewhere, and a
    /// copy that joins never makes a first signed act (step 2, 4.5).
    pub const NO_FIRST_PERSON: Name = Name::new("gate.no_first_person");
    /// An act of the rooting commit did not count in the fold; nothing of the rooting is written
    /// (step 3, 1.4: "it is one commit, so the vault is rooted or it is not").
    pub const ROOTING_NOT_COUNTED: Name = Name::new("gate.rooting_not_counted");
    /// A pairing is answered only by a copy that joins later, before it holds a vault.
    pub const NOT_A_JOINING_COPY: Name = Name::new("gate.not_a_joining_copy");

    pub fn words() -> Vec<Name> {
        use super::bring_in::words as bring_in;
        vec![
            ALREADY_ROOTED,
            START_ROOTS_NOTHING,
            NO_FIRST_PERSON,
            ROOTING_NOT_COUNTED,
            NOT_A_JOINING_COPY,
            bring_in::NOT_THE_OWNERS_ARCHIVE,
            bring_in::PROOF_NOT_A_KEY,
            bring_in::ARCHIVE_CARRIES_VALUES,
        ]
    }
}

pub use words::words;

/// The verb a receipt of the first commit names.
pub const VERB_FIRST_COMMIT: Name = Name::new("gate.first_commit");
/// The verb a receipt of the rooting commit names.
pub const VERB_ROOTING: Name = Name::new("gate.rooting");
/// The verb a receipt of what a later open writes (new keys of the build, jobs armed) names.
pub const VERB_OPEN: Name = Name::new("gate.open");
/// The verb a receipt of the joining machine's answer to a pairing names.
pub const VERB_PAIRING_ANSWERED: Name = Name::new("gate.pairing_answered");
/// The verb a receipt of this machine's statement of its own keys names.
pub const VERB_MACHINE_KEYS_STATED: Name = Name::new("gate.machine_keys_stated");
/// The verb a receipt of Run's `after_restart` for one try names.
pub const VERB_AFTER_RESTART: Name = Name::new("gate.after_restart");
/// The verb a receipt of the jobs armed on a machine that became the home names.
pub const VERB_HOME_JOBS_ARMED: Name = Name::new("gate.home_jobs_armed");
/// The verb a receipt of non-widening compiled pack upgrades landed automatically at open names.
pub const VERB_PACK_AUTO_LANDED: Name = Name::new("gate.pack_auto_landed");

/// The names the receipts of `open` carry as their verb: none is a verb of the table of verbs.
pub fn receipt_words() -> Vec<Name> {
    vec![
        VERB_FIRST_COMMIT,
        VERB_ROOTING,
        VERB_OPEN,
        VERB_PAIRING_ANSWERED,
        VERB_MACHINE_KEYS_STATED,
        VERB_AFTER_RESTART,
        VERB_HOME_JOBS_ARMED,
        VERB_PACK_AUTO_LANDED,
    ]
}

/// The purpose of the fingerprint that turns a piece sealed under a new file key into fresh bytes.
pub const PURPOSE_FRESH: Purpose = Purpose::new("gate.fresh");
/// The purpose of the id a store's file key is asked under: the store's folder.
pub const PURPOSE_STORE_FOLDER: Purpose = Purpose::new("gate.store_folder");
/// The purpose of a new copy's storage id.
pub const PURPOSE_STORAGE_ID: Purpose = Purpose::new("gate.storage_id");
/// The purpose of the digest of the build's table of default Grants (`FirstGrants::build_table`).
pub const PURPOSE_DEFAULT_GRANTS: Purpose = Purpose::new("gate.default_grants");
/// The purpose of the first person's id, made from fresh bytes.
pub const PURPOSE_FIRST_PERSON: Purpose = Purpose::new("gate.first_person");

/// The purposes `open` makes ids under (joined into the core's purposes by `tables.rs`).
pub fn purposes() -> Vec<Purpose> {
    vec![
        PURPOSE_FRESH,
        PURPOSE_STORE_FOLDER,
        PURPOSE_STORAGE_ID,
        PURPOSE_DEFAULT_GRANTS,
        PURPOSE_FIRST_PERSON,
        overlay::PURPOSE_OVERLAY,
    ]
}

/// This build's format stamp, checked by the Store against the folder's stamp (ST-4).
// TRIAL[gate-g6-3]: the design does not say what a build's format stamp is or when it changes; built one fixed line that names the core's version.
pub const FORMAT_STAMP: &str = "oneiron core trial, core 0.0.1";

// ---------------------------------------------------------------------------------------------
// Values `open` makes and the other entries use
// ---------------------------------------------------------------------------------------------

opened! {
/// The one place of the vault's own rows: the first commit's rows, the rooting's, the views of the
/// fold. No notion makes the first world, and Scope has no place for the whole vault.
// TRIAL[gate-g6-4]: no notion makes the world of the first place (the second design makes it from the nonce); every row of the first commit sits at Vault's log place, the place G4's views and part B's bodies already use (TRIAL[gate-g4-10]).
pub fn vault_place() -> Place {
    core_vault::log::log_place()
}
}

/// 32 bytes no one can foresee, for a storage id, a nonce, a first person's id, a boot number.
/// Rule 3 lets only Secret draw randomness, and Secret's only public draw is a new file key, whose
/// bytes never leave it: a piece sealed under a new file key carries a fresh nonce and a tag no one
/// can foresee, and its fingerprint is the bytes.
// TRIAL[gate-g6-1]: no lower crate hands the Gate random bytes (Secret's draw is crate-private, the design says "randomness is handed in" and OpenArgs holds none); drawn as the fingerprint of a piece sealed under a new file key.
pub(crate) fn fresh_bytes(usage: &[u8]) -> [u8; 32] {
    // Secret's second pass: `Keystore::random`, the one door to the machine's randomness
    // (gate-g6-1 closed); the usage is bound in so two draws for two uses never meet.
    *Id::of(PURPOSE_FRESH, &[&Keystore::random(32), usage]).as_bytes()
}

/// The key for the files of the store in `folder` (step 2, 4.4: "Secret (the key for the files)"):
/// Secret's `file_key_for_folder`, found by the name Secret keeps beside the store before it opens,
/// so a moved store still opens (gate-g6-2 closed; Secret's own mark is TRIAL[secret-19]).
fn file_key_for(keystore: &mut Keystore, folder: &Path) -> Result<FileKey, Refusal> {
    keystore.file_key_for_folder(folder).map(|(_, key)| key)
}

/// The key for the files of the store in `folder` for an open that makes nothing
/// ([`Gate::open_existing`]): found by the name kept beside the store
/// ([`core_secret::FILE_KEY_NAME_FILE`]) with Secret's [`Keystore::file_key_named`] alone, never
/// with `file_key_for_folder`, which makes a key and writes its name when it finds none. A folder
/// that keeps no name holds no vault made here; a name this keystore does not keep is refused by
/// Secret (`secret.file_key_unknown`).
fn existing_file_key(keystore: &Keystore, folder: &Path) -> Result<FileKey, Refusal> {
    let kept = std::fs::read_to_string(folder.join(core_secret::FILE_KEY_NAME_FILE));
    let text = kept.map_err(|e| {
        let why = format!("the folder keeps no file key's name ({e}): no vault was made in it");
        Refusal::new(crate::words::CANNOT_OPEN, why)
    })?;
    let name = core_secret::FileKeyName::from_text(&text).ok_or_else(|| {
        let why = "the file key's name beside the store does not read";
        Refusal::new(core_secret::words::FILE_KEY_NAME_UNREADABLE, why)
    })?;
    keystore.file_key_named(&name)
}

/// How the store of this copy was made.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MadeWith {
    NoRootYet,
    OwnersKey,
    HostedFor,
    /// A copy that joins a vault made elsewhere, from the pairing it answered.
    Joining,
}

/// The Gate's own row of this one copy (`gate.local`, it stays on this machine): its storage id,
/// how it was made, the account of start B (no lower notion keeps it), and this machine's id once
/// the rooting gave it a profile (so that `open` folds the log as this machine).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalRow {
    pub storage: Id,
    pub made_with: MadeWith,
    // TRIAL[gate-g6-17]: no lower notion keeps the account a hosted first person signs in with (People's person row holds a label, the first act's payload a nonce); it is kept here, on this one machine only.
    pub account: Option<Id>,
    pub machine: Option<Id>,
    /// On a copy that joins: the challenge-bound pin it answered, kept until the log arrives, so
    /// that the first act and the act that pairs it are checked against it (Machine's notes, "For
    /// the lead"; no row of a lower notion holds it).
    pub pairing: Option<core_machine::pairing::ChallengeBoundPin>,
}

fn local_key() -> RowKey {
    RowKey::new(crate::kinds::TABLE_LOCAL, b"this_copy")
}

fn machine_key_row() -> RowKey {
    RowKey::new(crate::kinds::TABLE_LOCAL, b"machine_key")
}

/// Local-only key in `gate.local` holding the last Owner-proved `pack.catalogue` row of `pack`
/// before a local non-widening auto-land overwrote it, so outgoing sync continues to send only
/// PK-7-proved catalogue units to peers.
pub(crate) fn proved_catalogue_key(pack: &Name) -> RowKey {
    let mut key = b"proved_catalogue/".to_vec();
    key.extend_from_slice(pack.as_str().as_bytes());
    RowKey::new(crate::kinds::TABLE_LOCAL, key)
}

/// True when `key` is a Gate-local `proved_catalogue/<pack>` slot.
pub(crate) fn is_proved_catalogue_key(key: &RowKey) -> bool {
    key.table == crate::kinds::TABLE_LOCAL && key.key.starts_with(b"proved_catalogue/")
}

/// Builds the local-only `gate.local` draft storing `proved` in `Row`'s canonical stored form
/// (`Row::to_stored`, which preserves `readers: None`; positional `Draft::of` would drop it).
pub(crate) fn proved_catalogue_draft(pack: &Name, proved: &core_rows::store::Row) -> Draft {
    Draft::new(
        proved_catalogue_key(pack),
        crate::kinds::KIND_LOCAL,
        vault_place(),
        proved.to_stored(),
    )
}

/// Decodes stored bytes from a `gate.local` `proved_catalogue/<pack>` entry back to its `Row`.
pub(crate) fn decode_proved_catalogue_bytes(bytes: &[u8]) -> Option<core_rows::store::Row> {
    core_rows::store::Row::from_stored(bytes)
        .ok()
        .or_else(|| postcard::from_bytes(bytes).ok())
}

/// Decodes a `gate.local` `proved_catalogue/<pack>` entry back to its stored `Row`.
pub(crate) fn decode_proved_catalogue(
    entry: &core_rows::store::Row,
) -> Option<core_rows::store::Row> {
    decode_proved_catalogue_bytes(&entry.body)
}

/// Reads the saved Owner-proved `pack.catalogue` row of `pack` kept on this machine, if any.
pub(crate) fn read_proved_catalogue(view: &dyn View, pack: &Name) -> Option<core_rows::store::Row> {
    decode_proved_catalogue(&view.get(&proved_catalogue_key(pack))?)
}

/// Reads the saved Owner-proved `pack.catalogue` entry of `pack`, distinguishing an absent entry
/// from a corrupt/unreadable one so callers fail closed on corrupt local state.
pub(crate) fn read_proved_catalogue_record(
    view: &dyn View,
    pack: &Name,
) -> crate::core_body::part_a::pack::ProvedCatalogueRecord {
    let Some(entry) = view.get(&proved_catalogue_key(pack)) else {
        return crate::core_body::part_a::pack::ProvedCatalogueRecord::Absent;
    };
    match decode_proved_catalogue(&entry) {
        Some(row) => crate::core_body::part_a::pack::ProvedCatalogueRecord::Present(row),
        None => crate::core_body::part_a::pack::ProvedCatalogueRecord::Unreadable,
    }
}

/// The public half of the signing key this machine made before its first commit (card T26): the one key that
/// names it, which the rooting gives its profile. `None` on a copy that joins later (it makes its key when it
/// answers its pairing) and on a store whose first commit made none.
// TRIAL[join-t26-one-name]: `open` and the bring-in fold with this key ([`fold_at_open`]) and the Gate's own name is the key's from the first commit on; the fold from rows after a call of a vault with no root (`call.rs`, `after_commit`) still names the one machine by the copy's storage id until it calls `fold_at_open` too, so until then such a vault's machine has two names after a call that changed a part's rows.
pub(crate) fn read_machine_key(view: &dyn View) -> Option<core_secret::PublicKey> {
    view.get(&machine_key_row())?.read()
}

/// The Gate's row of this copy; `None` on a copy that joins later (its first commit is its store
/// row alone).
pub(crate) fn read_local(view: &dyn View) -> Option<LocalRow> {
    view.get(&local_key())?.read()
}

/// This copy's state (GA-10b): Replica's, except that a copy made to join a vault made elsewhere
/// (`Start::Joining`: no local row yet, or one made with `MadeWith::Joining`) is NOT joined until
/// its pairing was answered and it has taken the vault's log in (the vault id is in its store).
/// Replica's own "not joined" is a restored image's row; a plain joining copy has no row, which
/// Replica reads as joined.
// TRIAL[gate-b2-1]: Replica gives no public draft of its copy-state row for a plain joining copy (`copy_state_draft` is crate-private, and `CopyStateRow` names an image), so the Gate reads "not joined" from its own local row and the absent log instead of writing Replica's row.
pub(crate) fn copy_state_here(view: &dyn View) -> core_rows::replica::CopyState {
    let copy = core_replica::copies::copy_state(view);
    let joining = read_local(view).is_none_or(|l| l.made_with == MadeWith::Joining);
    let no_row = core_replica::copies::copy_state_row(view).is_none();
    if no_row && joining && core_vault::log::identity(view).is_none_or(|i| i.first.is_none()) {
        core_rows::replica::CopyState {
            joined: false,
            ..copy
        }
    } else {
        copy
    }
}

/// The row of this machine's signing key written (card T26), expecting the row as `view` holds it: wherever the
/// key is made, at the first commit or at a rooting whose keystore does not hold the key the row names.
pub(crate) fn machine_key_batch(view: &dyn View, key: &core_secret::PublicKey) -> Batch {
    let row = machine_key_row();
    let is = view
        .get(&row)
        .map_or(Expected::Absent, |r| Expected::Version(r.version()));
    Batch::new().expect(row.clone(), is).put(Draft::of(
        row,
        crate::kinds::KIND_LOCAL,
        vault_place(),
        key,
    ))
}

/// The local row written, expecting the row as `view` holds it.
pub(crate) fn local_batch(view: &dyn View, row: &LocalRow) -> Batch {
    let key = local_key();
    let is = view
        .get(&key)
        .map_or(Expected::Absent, |r| Expected::Version(r.version()));
    Batch::new().expect(key.clone(), is).put(Draft::of(
        key,
        crate::kinds::KIND_LOCAL,
        vault_place(),
        row,
    ))
}

opened! {
/// The plan of one of `open`'s own commits: no Grant, no signed act passed to the door.
pub fn plan_of(call: CallId, verb: Name, actor: Holder, origin: Origin, end: ReceiptEnd, batch: Batch) -> CommitPlan {
    CommitPlan {
        header: ActHeader { call, verb, actor, for_whom: actor, place: vault_place(), under: Vec::new(), origin, proved: None },
        end,
        word: None,
        batch,
        arrived: Vec::new(),
        acts: Vec::new(),
        clear: Vec::new(),
        keep_answer: None,
    }
}
}

// ---------------------------------------------------------------------------------------------
// The entries
// ---------------------------------------------------------------------------------------------

impl std::ops::Deref for Gate {
    type Target = crate::host::ScheduleRules;

    fn deref(&self) -> &Self::Target {
        &self.ports.schedule
    }
}

impl Gate {
    /// Opens the vault in this store; on an empty store, makes it (the first commit, then the
    /// rooting commit of `start`). The values `OpenArgs` lacks are at their defaults
    /// ([`OpenExtra::default`]).
    pub fn open(args: OpenArgs) -> Result<Gate, Refusal> {
        Gate::open_request(OpenRequest::from(args))
    }

    /// [`Gate::open`] with the values `OpenArgs` lacks handed in.
    pub fn open_request(request: OpenRequest) -> Result<Gate, Refusal> {
        Gate::open_as(request, Opening::MakeOnEmpty)
    }

    /// Opens a vault made and rooted before, and makes nothing: the open of [`Gate::open_request`]
    /// on its own path, with the file key found by the name kept beside the store (never made on a
    /// miss) and the store judged on its snapshot under the Store's writer lock. Refused with
    /// `gate.cannot_open`, no commit written, no root made and the store left as it is: a folder
    /// that keeps no file key's name, a store that holds no commit, a vault read back with no root
    /// (start C, or a rooting refused or cut short). A rooted vault opens as `open` opens it.
    pub fn open_existing(request: OpenRequest) -> Result<Gate, Refusal> {
        Gate::open_as(request, Opening::ExistingOnly)
    }

    /// The one open path of [`Gate::open_request`] and [`Gate::open_existing`].
    fn open_as(request: OpenRequest, opening: Opening) -> Result<Gate, Refusal> {
        let OpenRequest { args, extra } = request;
        let OpenArgs {
            store: at,
            mut keystore,
            compiled,
            bodies,
            ports,
            start,
            first_person,
            times,
        } = args;

        // 1. The build. A core that declares a name twice, or a compiled pack that clashes with
        // it, ends `open` here (step 2, 4.5 "Before any vault: the build").
        let core = core_decl()?;

        // 2. Secret, then the Store. The one write handle moves into the commit door.
        let (store, mut handle) = match &at {
            StoreAt::InMemory => Store::open_in_memory(),
            StoreAt::Folder(folder) => {
                let key = opening.file_key(&mut keystore, folder)?;
                Store::open_observed(folder, key, FORMAT_STAMP, ports.steps.as_deref())?
            }
        };
        // Card T27: the Store's one writer takes the keystore's witness key before anything is committed, so
        // every proof of a commit carries its witness and Secret gives a lent or revealed value, and retires a
        // key, only against a commit this writer made. The key names this open of this store.
        handle.take_witness_key(
            keystore
                .commit_witness_key(Id::of(PURPOSE_FRESH, &[&fresh_bytes(b"witnessed store")]))?,
        );
        let view = store.snapshot();
        let empty = view.seq() == 0;
        // The existing-only open judges this snapshot, under the writer lock the Store holds now.
        opening.refuse_empty(empty)?;

        ports.phase("gate_tables");
        // 3. The tables from the catalogue as it is (on an empty store: the build alone), and the
        // table of verbs for the bodies this machine has.
        let mut tables = open_tables_from(&core, &compiled, &view)?.tables;
        tables.line_raise_allowed = extra.line_raise_allowed;
        // The bytes this program holds of the packs' files: what each linked body was built with, by their hash.
        let linked = bodies.iter().flat_map(|body| body.shipped_files());
        let linked = linked.map(|(_, bytes)| bytes);
        tables.texts.linked = core_pack::files::text::LinkedFiles::of(linked);
        let verbs = build_verb_table(&tables, &crate::core_body::all(), &bodies, &view)?;
        let copy = copy_state_here(&view);
        let machine = machine_here(&view, &copy);
        // Read `machine.crypto.mldsa87_provider` and run ONLY the configured provider's KAT BEFORE
        // constructing `Gate` (so opening an `"ml-dsa"` vault never executes `fastpq`'s self-test
        // and never touches process-global provider state).
        let requested_mldsa87 =
            crate::tables::mldsa87_provider_in_force(&view, &tables.keys, machine);
        let mldsa87_status = core_secret::signing::select_mldsa87_provider(requested_mldsa87);
        // This machine's number of memory and its room are in force before the first pass over a
        // table: an index that the files do not hold is made below, from every row of its table.
        commit::size_store_from(&view, &tables.keys, machine, &mut handle);
        drop(view);
        ports.phase("gate_indexes");
        // A linked pack's indexes of its own tables (row the-inbox-page-reads-one-agents-wakes-by-an-index), kept in
        // memory beside the rows as the core's are below: one that names another's table, or a name not its own, is not.
        for body in &bodies {
            let pack = body.pin().name;
            let own = |index: &RowIndex| index.name.is_under(&pack) && index.table.is_under(&pack);
            for index in body.row_indexes().into_iter().filter(own) {
                handle.keep_index(index);
            }
        }
        let mut gate = Gate::from_parts_with_mldsa87(
            store,
            handle,
            keystore,
            Folded::empty(),
            Arc::new(tables),
            Arc::new(verbs),
            copy.storage,
            copy,
            ports,
            mldsa87_status,
        );
        gate.ports.phase("gate_kinds");
        gate.compiled = compiled;
        gate.bodies = bodies;
        gate.line_raise_allowed = extra.line_raise_allowed;
        // A number of this process (Run's journal tells this boot's tries from an earlier one's).
        gate.boot = Id::of(PURPOSE_BOOT, &[&extra.fresh.draw(b"boot")]);
        gate.fresh = extra.fresh.clone();
        // A plain read an earlier open answered left nothing: no handshake asked before this open is taken.
        gate.reads_answered = crate::call::connection::ReadsAnswered::since(times.authority);
        // The form the Store writes in is this machine's choice from the first record of this open on.
        commit::compress_store(&mut gate, machine);
        // And so are the names of the files it writes.
        commit::name_store_files(&mut gate);

        // 4. The first commit, the same in all three starts.
        if empty {
            first_commit::write(&mut gate, &core, &start, &first_person, &extra, times)?;
            // 5. The tables again from the catalogue as it is now, handed to each notion.
            rebuild_with(&mut gate, &core)?;
        } else {
            // 5. Nothing was committed since step 3 built the tables: those are handed to each notion.
            let tables = gate.tables.clone();
            commit::set_kinds(&mut gate, kinds_for_store(&tables))?;
        }

        // 6. Everything read back: the folded state, the copy, this machine and its key.
        gate.ports.phase("gate_fold");
        read_back(&mut gate, times)?;
        // The existing-only open refuses a vault with no root here, before upkeep or a rooting.
        opening.refuse_unrooted(&gate.folded)?;

        gate.ports.phase("gate_upkeep");
        // 7. A saved cut is progress, never permission to act on this link.
        let saved_reconnect = gate.open_reconnect(times, empty)?;
        if !empty {
            // N4=B: recover durably committed group-commit outcomes, cursor, policy epochs, and
            // pending archival batches from TABLE_LOCAL without touching reconnect/P02 fences.
            let _ = gate.recover_group_commit_from_store();
            // Card T27: a deposit whose put never committed (the process ended between the two) is dropped here.
            crate::tick::deposits::sweep(&mut gate)?;
            let custody: Vec<core_secret::CustodyRecord> = gate
                .store
                .snapshot()
                .scan(&core_secret::custody::TABLE_CUSTODY, b"")
                .into_iter()
                .filter_map(|(_, row)| {
                    core_secret::custody::read_custody_record(&row.body)
                        .ok()
                        .or_else(|| row.read::<core_secret::CustodyRecord>())
                })
                .collect();
            gate.keystore.rehydrate_known_prefixes(&custody);
            auto_land_packs(&mut gate, &core, times)?;
            upkeep(&mut gate, times)?;
            // A Grant taken back ends the open tries under it BEFORE the recovery marks them.
            let _ = crate::tick::recheck_grants(&mut gate, times);
            if !saved_reconnect && sole_local_copy(&gate) {
                after_restart(&mut gate, times)?;
                gate.finish_local_restart();
            } else if !saved_reconnect && clean_paired_home_reopen(&gate) {
                gate.finish_local_restart();
            }
        }

        // 8. The rooting commit of start A or B, in the same open. A store whose first commit was made for start A
        // or B and that holds no root yet (an earlier open's rooting was refused, or the process ended before it)
        // is rooted by this open: an open of start A or B ends rooted or with the rooting's refusal, never Ok
        // with no root. Starts C and `Joining` root nothing, on an empty store and on a later open.
        if matches!(start, Start::OwnersKey | Start::HostedFor { .. }) {
            let start = if empty {
                Some(start)
            } else {
                rooting_left_undone(&gate)
            };
            if let Some(start) = start {
                rooting::root(&mut gate, start, times, &extra)?;
            }
        }
        // A kit's keys were held for the rooting's proof of possession alone: from here on only the kit signs with them.
        gate.keystore.let_kit_go();
        if !gate.ports.outside.is_empty() {
            let read = gate.read_state(times);
            for port in gate.ports.outside.values() {
                port.on_open(&read)?;
            }
        }
        // What this open read of the Store's files was read whole: a page that could not be read never opens a vault
        // as if its rows were not there, even if an earlier upkeep step swallowed a read error.
        if let Some(refusal) = gate.store.unread_since(0) {
            return Err(refusal);
        }
        commit::nothing_unread(&mut gate)?;
        gate.refresh_read_handle();
        Ok(gate)
    }

    /// Roots a vault that was started with no root (start C), in one commit: "the install that
    /// roots it signs one batch act for the rows it holds".
    pub fn root(&mut self, start: Start, times: Times) -> Result<Receipt, Refusal> {
        rooting::root(self, start, times, &OpenExtra::default())
    }

    /// The joining machine's side of a pairing (step 2, 4.5 "A machine that joins later", step 1:
    /// "Pairing, on the owner's yes, gives the new machine the vault's id"): this machine's own key
    /// is made in its keystore, it answers the challenge-bound pin with it (Machine's
    /// `answer_pin`), and ONE commit keeps the vault's id from the pin (Vault's `pin`: VA-12 lets
    /// the log in only after it) and the Gate's local row with this machine's id and the pin itself.
    /// The answer goes back to the machine that showed the link, which redeems it.
    pub fn answer_pairing(
        &mut self,
        offer: &ChallengeBoundPin,
        times: Times,
    ) -> Result<PairingAnswer, Refusal> {
        self.answer_pairing_as(offer, core_machine::DeviceClass::Computer, times)
    }

    /// [`Gate::answer_pairing`] for a host that says what device it runs on (a phone is no full copy's home): the
    /// class is inside the statement this machine signs, so the machine that redeems the answer reads it proved.
    pub fn answer_pairing_as(
        &mut self,
        offer: &ChallengeBoundPin,
        device: core_machine::DeviceClass,
        times: Times,
    ) -> Result<PairingAnswer, Refusal> {
        let view = self.store.snapshot();
        let local = read_local(&view);
        let joining = local
            .as_ref()
            .is_none_or(|l| l.made_with == MadeWith::Joining);
        if !joining
            || self.folded.rooted
            || core_people::person::part_from_rows(&view)
                .first_person()
                .is_some()
        {
            return Err(Refusal::new(
                words::NOT_A_JOINING_COPY,
                "only a copy that joins later, before it holds a vault, answers a pairing",
            ));
        }
        // A second answer (a link lost, shown again, or after a restart before the log arrives)
        // keeps the key, so the machine keeps its id.
        let kept_from_row = read_machine_key(&view)
            .filter(|k| local.as_ref().and_then(|l| l.machine) == Some(MachineId::of_key(k).0))
            .map(|k| KeyHandle(k.id()))
            .filter(|k| self.keystore.holds(k));
        let kept = local
            .as_ref()
            .and_then(|l| l.machine)
            .and(self.signing_key)
            .filter(|k| self.keystore.holds(k))
            .or(kept_from_row);
        let key = kept.unwrap_or_else(|| self.keystore.generate());
        // TRIAL[secret-3]: a key from `generate` is on disk before a row names it.
        if !self.keystore.is_saved() {
            self.keystore.save()?;
        }
        self.finish_answer_pairing(&view, offer, key, device, times)
    }

    /// [`Gate::answer_pairing_as`] using a specific signing key already kept in this machine's
    /// keystore (never generating a second key). Used by one-line machine join so the key proved
    /// during the outside-door handshake is the exact key recorded on the joining copy.
    pub fn answer_pairing_with_key(
        &mut self,
        offer: &ChallengeBoundPin,
        key: KeyHandle,
        device: core_machine::DeviceClass,
        times: Times,
    ) -> Result<PairingAnswer, Refusal> {
        let view = self.store.snapshot();
        let local = read_local(&view);
        let joining = local
            .as_ref()
            .is_none_or(|l| l.made_with == MadeWith::Joining);
        if !joining
            || self.folded.rooted
            || core_people::person::part_from_rows(&view)
                .first_person()
                .is_some()
        {
            return Err(Refusal::new(
                words::NOT_A_JOINING_COPY,
                "only a copy that joins later, before it holds a vault, answers a pairing",
            ));
        }
        if !self.keystore.holds(&key) {
            return Err(Refusal::new(
                crate::words::NO_KEY_HERE,
                "the named signing key is not kept in this keystore",
            ));
        }
        self.finish_answer_pairing(&view, offer, key, device, times)
    }

    fn finish_answer_pairing(
        &mut self,
        view: &dyn View,
        offer: &ChallengeBoundPin,
        key: KeyHandle,
        device: core_machine::DeviceClass,
        times: Times,
    ) -> Result<PairingAnswer, Refusal> {
        let public = self.keystore.public(&key).ok_or_else(|| {
            Refusal::new(crate::words::NO_KEY_HERE, "the key just made is not kept")
        })?;
        let answer = core_machine::pairing::answer_pin_as(&self.keystore, &key, offer, device)
            .ok_or_else(|| {
                Refusal::new(
                    crate::words::NO_KEY_HERE,
                    "the keystore did not sign the pairing's answer",
                )
            })?;
        let machine = MachineId::of_key(&public);
        let storage = self.copy.storage;
        let row = LocalRow {
            storage,
            made_with: MadeWith::Joining,
            account: None,
            machine: Some(machine.0),
            pairing: Some(offer.clone()),
        };
        let batch = core_vault::log::pin(view, offer.pin.vault)?
            .and(local_batch(view, &row))
            .and(machine_key_batch(view, &public));
        let call = CallId::of(&[b"pairing answered", &offer.link.0.to_stored()]);
        let plan = plan_of(
            call,
            VERB_PAIRING_ANSWERED,
            Holder::machine(machine.0),
            Origin::FirstCommit,
            ReceiptEnd::Applied,
            batch,
        );
        let before = self.machine;
        self.machine = machine.0;
        if let Err(refusal) = commit::commit_at(self, plan, times) {
            self.machine = before;
            return Err(refusal);
        }
        self.signing_key = Some(key);
        self.refresh_read_handle();
        Ok(answer)
    }
}

/// Which open [`Gate::open_as`] makes: the two differ only where a vault would be made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Opening {
    /// [`Gate::open_request`]: the file key got or made, a vault made on an empty store, a rooting
    /// an earlier open left undone done.
    MakeOnEmpty,
    /// [`Gate::open_existing`]: a vault made and rooted before is opened; nothing is made.
    ExistingOnly,
}

impl Opening {
    /// The key for the files of the store in `folder`: got or made, or only found.
    fn file_key(self, keystore: &mut Keystore, folder: &Path) -> Result<FileKey, Refusal> {
        match self {
            Opening::MakeOnEmpty => file_key_for(keystore, folder),
            Opening::ExistingOnly => existing_file_key(keystore, folder),
        }
    }

    /// The existing-only open refuses a store that holds no commit, before any first commit.
    fn refuse_empty(self, empty: bool) -> Result<(), Refusal> {
        if self == Opening::ExistingOnly && empty {
            let why = "the store holds no commit, and this open makes no vault";
            return Err(Refusal::new(crate::words::CANNOT_OPEN, why));
        }
        Ok(())
    }

    /// The existing-only open refuses a vault read back with no root (start C, or a rooting
    /// refused or cut short), before upkeep and before a rooting writes anything.
    fn refuse_unrooted(self, folded: &Folded) -> Result<(), Refusal> {
        if self == Opening::ExistingOnly && !folded.rooted {
            let why = "the vault holds no root, and this open roots nothing";
            return Err(Refusal::new(crate::words::CANNOT_OPEN, why));
        }
        Ok(())
    }
}

/// The start of a rooting an earlier open left undone: the store's first commit was made for start A or B (the
/// Gate's local row keeps which, and the account of start B) and the vault holds no root. `None` on a vault made
/// with no root (start C: `Gate::root` roots it when its owner says so), on a copy that joins, on a rooted vault.
fn rooting_left_undone(gate: &Gate) -> Option<Start> {
    let view = gate.store.snapshot();
    if gate.folded.rooted || core_vault::log::identity(&view).is_some() {
        return None;
    }
    let local = read_local(&view)?;
    match local.made_with {
        MadeWith::OwnersKey => Some(Start::OwnersKey),
        MadeWith::HostedFor => local.account.map(|account| Start::HostedFor { account }),
        MadeWith::NoRootYet | MadeWith::Joining => None,
    }
}

/// Builds the tables of declarations and the table of verbs again from the catalogue as it is
/// now (after an install, a switch, a removal: the marker `pack.rebuild_verb_table`), hands each
/// notion its table (`commit::set_kinds`), and keeps both on the Gate.
#[allow(dead_code)] // a seam for tick.rs (the marker `pack.rebuild_verb_table`) and call.rs (an install), built beside this
pub(crate) fn rebuild_tables(gate: &mut Gate, _times: Times) -> Result<(), Refusal> {
    rebuild_with(gate, &core_decl()?)
}

fn rebuild_with(gate: &mut Gate, core: &core_pack_api::Declaration) -> Result<(), Refusal> {
    let view = gate.store.snapshot();
    let mut tables = open_tables_from(core, &gate.compiled, &view)?.tables;
    tables.line_raise_allowed = gate.line_raise_allowed;
    tables.texts.linked = gate.tables.texts.linked.clone();
    let verbs = build_verb_table(&tables, &crate::core_body::all(), &gate.bodies, &view)?;
    commit::set_kinds(gate, kinds_for_store(&tables))?;
    gate.tables = Arc::new(tables);
    let before = std::mem::replace(&mut gate.verbs, Arc::new(verbs));
    gate.stop_organs_out_of_force(&before);
    let folded = Arc::make_mut(&mut gate.folded);
    folded.refresh_role_table(&view, &gate.tables.keys);
    folded.refresh_active_catalogue(&view, &gate.tables);
    gate.refresh_read_handle();
    Ok(())
}

/// The folded state at `open` and at the bring-in (the fold's line BGF-4, card T26): where the store keeps this
/// machine's signing key, the one machine of a vault with no root is named by that key, the name its profile
/// carries after a rooting; a store that keeps none (a copy that joins later) folds as before.
pub(crate) fn fold_at_open(view: &dyn View, cx: &FoldContext<'_>) -> Result<Folded, Refusal> {
    match read_machine_key(view) {
        Some(key) => Folded::at_open_of_key(view, cx, &key),
        None => Folded::at_open(view, cx),
    }
}

/// This machine's one name: the name of its profile or of its signing key (card T26); a copy that holds
/// neither yet (it joins later) is named by its storage id.
fn machine_here(view: &dyn View, copy: &core_rows::replica::CopyState) -> Id {
    let of_key = || read_machine_key(view).map(|key| core_machine::MachineId::of_key(&key).0);
    read_local(view)
        .and_then(|l| l.machine)
        .or_else(of_key)
        .unwrap_or(copy.storage)
}

/// The folded state and this copy's facts, read back from the store as it is.
fn read_back(gate: &mut Gate, times: Times) -> Result<(), Refusal> {
    let view = gate.store.snapshot();
    let copy = copy_state_here(&view);
    let machine = machine_here(&view, &copy);
    let folded = gate.with_mldsa87(|| {
        fold_at_open(
            &view,
            &FoldContext {
                tables: &gate.tables,
                times,
                machine,
                copy: &copy,
            },
        )
    })?;
    let local = read_local(&view);
    gate.signing_key = signing_key_here(&gate.keystore, &folded, local.as_ref(), machine);
    gate.folded = std::sync::Arc::new(folded);
    gate.copy = copy;
    gate.machine = machine;
    // The Store's constraints of a write, as the Settings in force say (its writer opened with every one on).
    commit::relax_store(gate);
    commit::sync_mldsa87_provider(gate, machine);
    gate.refresh_read_handle();
    Ok(())
}

/// The key this machine signs with, if the keystore here holds one: the key that roots the vault
/// (the owner's in start A, our host's in start B), else this machine's own key (from its
/// folded profile, or, for a joining copy that answered a pairing before its log arrives, the
/// kept key whose [`MachineId::of_key`] is `machine`).
fn signing_key_here(
    keystore: &Keystore,
    folded: &Folded,
    local: Option<&LocalRow>,
    machine: Id,
) -> Option<KeyHandle> {
    let held = |key: core_secret::PublicKey| {
        let handle = KeyHandle(key.id());
        keystore.holds(&handle).then_some(handle)
    };
    let root = folded.vault.root().and_then(|r| held(r.key));
    root.or_else(|| {
        folded
            .machine
            .record(&core_machine::MachineId(machine))
            .and_then(|r| held(r.key))
    })
    .or_else(|| {
        local
            .is_some_and(|l| l.made_with == MadeWith::Joining)
            .then(|| {
                keystore.find_key(|public| core_machine::MachineId::of_key(public).0 == machine)
            })?
    })
}

/// True when Pack's Setting `pack.ask_on_every_upgrade` is on (or unreadable / default lost: fail
/// closed). Reads through an overlay containing this build's new defaults and folded settings so a
/// vault upgraded from before the key existed reads its default (`false`) unless the Owner set it on.
fn ask_on_every_upgrade(gate: &Gate, view: &dyn View) -> bool {
    let keys = &gate.tables.keys;
    let mut over = overlay::Overlay::new(view);
    if let Ok(new_keys) = core_setting::keys_new_in_build(view, keys) {
        let _ = over.take_in(new_keys);
    }
    let _ = over.take_in(core_setting::projection_at_open(
        view,
        &gate.folded.setting,
        keys,
        gate.folded.rooted,
    ));
    let value = core_setting::value_in_force(
        &over,
        keys,
        &core_decls::pack::keys::ASK_ON_EVERY_UPGRADE,
        &core_setting::ReadAt::vault(),
    )
    .map(|v| v.value)
    .unwrap_or(core_decls::setting::Value::Bool(true));
    value != core_decls::setting::Value::Bool(false)
}

/// Outcome of inspecting one catalogue row for automatic non-widening landing at open.
enum AutoLandStep {
    Skip,
    Deferred,
    Landed(Batch),
}

/// Returns the linked declaration eligible to auto-land over `row`, or `None`.
fn auto_land_candidate<'a>(
    gate: &'a Gate,
    view: &dyn View,
    row: &core_pack::CatalogueRow,
) -> Option<&'a core_pack_api::Declaration> {
    if row.state != core_pack::PackState::Active
        || row.apart.is_some()
        || core_pack::is_reserved(row.name())
    {
        return None;
    }
    let pin = row.pin_in_force()?;
    let linked = gate.compiled.iter().find(|d| d.name == *row.name())?;
    if linked.version <= pin.version {
        return None;
    }
    if linked.body.carries_code() && !gate.bodies.iter().any(|b| b.pin() == linked.pin()) {
        return None;
    }
    let old = row.declaration(&pin.hash).ok()?;
    if old.pin() != pin || !core_pack::can_auto_land(&old, linked) {
        return None;
    }
    match crate::core_body::part_a::pack::resolve_proved_base(
        view,
        &gate.folded,
        row.name(),
        &|pack| read_proved_catalogue_record(view, pack),
    ) {
        crate::core_body::part_a::pack::ProvedBase::None => {}
        crate::core_body::part_a::pack::ProvedBase::Unreadable => return None,
        crate::core_body::part_a::pack::ProvedBase::Decl(base_decl) => {
            if !core_pack::can_auto_land(&base_decl, linked) {
                return None;
            }
        }
    }
    Some(linked)
}

/// Builds the local-only save of the last Owner-proved `pack.catalogue` row so outgoing sync stays
/// PK-7 proved after a local auto-land.
fn save_proved_catalogue_batch(
    gate: &Gate,
    view: &dyn View,
    over: &overlay::Overlay<'_>,
    pack: &Name,
) -> Batch {
    if !gate.folded.rooted {
        return Batch::new();
    }
    let row_key = core_pack::row_key(pack);
    let Some(found_row) = view.get(&row_key) else {
        return Batch::new();
    };
    let proved = gate
        .folded
        .pins
        .get(pack)
        .is_some_and(|pins| core_pack::proved_by_installs(&row_key, &found_row, pins));
    if !proved {
        return Batch::new();
    }
    let key = proved_catalogue_key(pack);
    let expected = over
        .get(&key)
        .map_or(Expected::Absent, |r| Expected::Version(r.version()));
    Batch::new()
        .expect(key, expected)
        .put(proved_catalogue_draft(pack, &found_row))
}

/// Evaluates one catalogue row for auto-landing against `over`.
fn auto_land_one(
    gate: &Gate,
    view: &dyn View,
    over: &mut overlay::Overlay<'_>,
    row: &core_pack::CatalogueRow,
) -> AutoLandStep {
    let Some(linked) = auto_land_candidate(gate, view, row) else {
        return AutoLandStep::Skip;
    };
    let asked_by = |pack: &Name| {
        core_pack::read_row(over, pack)
            .ok()
            .flatten()
            .and_then(|(_, r)| r.declaration(&r.pin_in_force()?.hash).ok())
            .map(|d| d.grant_asked.powers)
            .unwrap_or_default()
    };
    if core_pack::check_install(&gate.tables, linked).is_err()
        || core_pack::hooks_that_waited_ask_the_power(&gate.tables, linked, &asked_by).is_err()
    {
        return AutoLandStep::Deferred;
    }
    let Ok((_, pack_batch)) = core_pack::auto_land_upgrade(over, linked, vault_place()) else {
        return AutoLandStep::Skip;
    };
    let saved = save_proved_catalogue_batch(gate, view, over, &linked.name);
    AutoLandStep::Landed(over.take_in(pack_batch.and(saved)))
}

/// Auto-lands any installed, active compiled pack whose declaration linked into this build is
/// strictly newer and asks nothing beyond the version in force (`core_pack::can_auto_land`), unless
/// `pack.ask_on_every_upgrade` is on. Rebuilds tables immediately so `upkeep` and subsequent calls
/// see the new pin in force with no Owner act and no extra reopen.
fn auto_land_packs(
    gate: &mut Gate,
    core: &core_pack_api::Declaration,
    times: Times,
) -> Result<(), Refusal> {
    let initial = gate.store.snapshot();
    match read_local(&initial) {
        None => return Ok(()),
        Some(l) if l.made_with == MadeWith::Joining && !gate.folded.rooted => return Ok(()),
        Some(_) => {}
    }
    if ask_on_every_upgrade(gate, &initial) {
        return Ok(());
    }
    for pass in 0..gate.compiled.len().max(1) {
        let view = gate.store.snapshot();
        let (rows, _) = core_pack::read_catalogue(&view);
        let mut over = overlay::Overlay::new(&view);
        let mut batch = Batch::new();
        let (mut landed_any, mut skipped_check) = (false, false);
        for row in &rows {
            match auto_land_one(gate, &view, &mut over, row) {
                AutoLandStep::Skip => {}
                AutoLandStep::Deferred => skipped_check = true,
                AutoLandStep::Landed(part) => {
                    batch = batch.and(part);
                    landed_any = true;
                }
            }
        }
        if !landed_any {
            break;
        }
        let call = CallId::of(&[
            b"pack auto land",
            &gate.boot.to_stored(),
            &(pass as u64).to_le_bytes(),
        ]);
        let plan = plan_of(
            call,
            VERB_PACK_AUTO_LANDED,
            Holder::machine(gate.machine),
            Origin::Host,
            ReceiptEnd::Applied,
            batch,
        );
        commit::commit_at(gate, plan, times)?;
        rebuild_with(gate, core)?;
        if !skipped_check {
            break;
        }
    }
    Ok(())
}

/// What Setting asks of every later open (the default rows of keys new in this build, and its rows as the fold gives
/// them under this build's keys: `core_setting::projection_at_open`) and what
/// Schedule asks (the jobs in force armed, a job armed already left as it is), in one commit when
/// it writes anything. A copy that joins later holds no vault yet and is left as it is.
fn upkeep(gate: &mut Gate, times: Times) -> Result<(), Refusal> {
    let view = gate.store.snapshot();
    match read_local(&view) {
        // A restored copy has no local row either, but already holds the vault to project.
        None if !gate.folded.rooted && core_replica::copies::copy_state_row(&view).is_none() => {
            return Ok(());
        }
        // A copy that joined writes the defaults of its build only once its log is in.
        Some(l) if l.made_with == MadeWith::Joining && !gate.folded.rooted => return Ok(()),
        _ => {}
    }
    let keys = &gate.tables.keys;
    let new_keys = match core_setting::keys_new_in_build(&view, keys) {
        Ok(b) => b,
        // Setting's notes: with the accepted list lost the vault still opens and nothing is written again.
        Err(r) if r.word == core_setting::words::ACCEPTED_LIST_LOST => Batch::new(),
        Err(r) => return Err(r),
    };
    // Setting's rows as the fold gives them under this build's keys, in the same commit as the defaults of the keys
    // new in it: a signed value of a key the build learned gets its row; a stored row no signed act backs stays
    // where its removal would loosen, and is removed with its entry in the list of changes where it would not.
    let projection =
        core_setting::projection_at_open(&view, &gate.folded.setting, keys, gate.folded.rooted);
    // The values an older build kept for a key its pack has retired since: each becomes the edit of the pack's preset
    // at its place.
    let moved = core_setting::moved_at_open(&view, &gate.folded.setting, keys, gate.folded.rooted);
    let mut over = overlay::Overlay::new(&view);
    let mut batch = over.take_in(new_keys);
    batch = batch.and(over.take_in(projection));
    batch = batch.and(over.take_in(moved));
    let jobs = jobs_for_schedule(&gate.tables, &gate.verbs);
    let in_force = in_force_at_vault(&over, keys, &jobs)?;
    let home = arms_as_home(gate);
    let arming = core_schedule::Arming {
        now: times.recording,
        place: vault_place(),
        this_copy: gate.copy.storage,
        armed_by: None,
    };
    let (armed, _refused) = core_schedule::arm_jobs_in_force_best_effort_with_zones(
        &over,
        &jobs,
        &in_force,
        &arming,
        home,
        &gate.known_zones,
    );
    batch = batch.and(over.take_in(armed));
    // Memory's rows beside its erase marks, and the row that says they are all there: written once (a vault of
    // before those rows, a place landed from an image, a vault with delete marks alone), so that a put reads
    // the marks at the keys it hangs on and no longer scans every mark. Over a vault that has them: nothing.
    batch = batch.and(core_memory::erase_marks_by_key(&view, vault_place().world));
    // Row hole-list-index: the order of the entity rows by time, owed once for every row of a vault from before it.
    batch = batch.and(core_memory::index::order_owed(&view, vault_place().world));
    // The views of the fold that stay on one machine, where one is missing or differs (GRANT-ROW, need LANE-N4):
    // Grant's rows and Project's states in force, as a copy that joined folded them before it held their places.
    let projects_folded = core_project::moves::fold_unfolded(
        &view,
        &core_gate_read::fold::project_handed(&gate.folded),
    );
    let refold_projects = !projects_folded.is_empty();
    batch = batch
        .and(grant_rows_missing(gate))
        .and(core_gate_read::fold::house_agents_rows(&view, &gate.folded))
        .and(projects_folded);
    if batch.is_empty() {
        return Ok(());
    }
    commit_upkeep(gate, times, b"open", batch)?;
    if refold_projects {
        // Judge Grants and room links again now that their projects are in force.
        let step =
            gate.with_mldsa87(|| core_gate_read::fold::refold(&gate.read_state(times), 0))?;
        let mut next = step.next;
        next.store_seq = if step.batch.is_empty() {
            gate.folded.store_seq
        } else {
            commit_upkeep(gate, times, b"open projects", step.batch)?
        };
        gate.folded = Arc::new(next);
        gate.refresh_read_handle();
    }
    Ok(())
}

fn commit_upkeep(gate: &mut Gate, times: Times, tag: &[u8], batch: Batch) -> Result<u64, Refusal> {
    let call = CallId::of(&[tag, &gate.boot.to_stored()]);
    let plan = plan_of(
        call,
        VERB_OPEN,
        Holder::machine(gate.machine),
        Origin::Host,
        ReceiptEnd::Applied,
        batch,
    );
    Ok(commit::commit_at(gate, plan, times)?.committed.seq)
}

/// Grant's rows of a rooted vault that the fold holds and the store does not (or holds otherwise): Grant's
/// `rewrite_rows` over the part as folded, which puts and never deletes. Empty in a vault with no root, where the
/// rows are the state.
pub(crate) fn grant_rows_missing(gate: &Gate) -> Batch {
    if !gate.folded.rooted {
        return Batch::new();
    }
    core_grant::rows::rewrite_rows(&gate.store.snapshot(), &gate.folded.grant, &vault_place())
}

/// Does this machine arm the jobs wanted once in the vault? Card T13: only the home in force by
/// Machine's part (`effective_home`: the pick; with none, the machine that made the vault while
/// it is in). With no home in force NO machine arms them, as no machine claims them at the tick
/// (`tick::due::home_in_force`, which also reads Replica's hand-over).
pub(crate) fn arms_as_home(gate: &Gate) -> bool {
    gate.folded.machine.effective_home() == Some(MachineId(gate.machine))
}

/// The jobs in force armed on this machine as the home it now is (Schedule's `arm_jobs_in_force`,
/// a job armed already left as it is), in one commit when it arms anything. A job wanted once in
/// the vault has its row on the home machine only and a due row never travels (step 3, 1.12), so
/// the machine an arriving pick makes the home arms it here: `receive` calls this after the
/// commit of the acts that moved the home (join B; before, only `open` and the rebuild of the
/// tables armed jobs, so a home-only job ran on no machine until the new home was opened again).
// TRIAL[gate-jb-7]: step 3, 1.12 arms "in the commit that makes the job due"; the pick arrives in the commit of its acts and the arming is the next commit of the same receive; the old home's row is not disarmed (Run refuses its claim there: `run.home_machine_only`).
pub(crate) fn arm_jobs_here(gate: &mut Gate, times: Times) -> Result<Option<Receipt>, Refusal> {
    let view = gate.store.snapshot();
    let jobs = jobs_for_schedule(&gate.tables, &gate.verbs);
    let in_force = in_force_at_vault(&view, &gate.tables.keys, &jobs)?;
    let home = arms_as_home(gate);
    let arming = core_schedule::Arming {
        now: times.recording,
        place: vault_place(),
        this_copy: gate.copy.storage,
        armed_by: None,
    };
    let (batch, _refused) = core_schedule::arm_jobs_in_force_best_effort_with_zones(
        &view,
        &jobs,
        &in_force,
        &arming,
        home,
        &gate.known_zones,
    );
    if batch.is_empty() {
        return Ok(None);
    }
    let call = CallId::of(&[
        b"home jobs armed",
        &gate.machine.to_stored(),
        &view.seq().to_le_bytes(),
    ]);
    let plan = plan_of(
        call,
        VERB_HOME_JOBS_ARMED,
        Holder::machine(gate.machine),
        Origin::Host,
        ReceiptEnd::Applied,
        batch,
    );
    Ok(Some(commit::commit_at(gate, plan, times)?.receipt))
}

/// Rooting alone adds no peer. Use the Home in force and every machine in the
/// fold (even a removed one), not the start requested on this open.
pub(crate) fn sole_local_copy(gate: &Gate) -> bool {
    let view = gate.store.snapshot();
    let machines = &gate.folded.machine;
    gate.copy.joined
        && machines.all_machines().iter().all(|m| m.0 == gate.machine)
        && crate::tick::due::home_in_force(gate, &view)
        && read_local(&view)
            .is_some_and(|row| row.made_with != MadeWith::Joining && row.pairing.is_none())
        && view.scan(&core_replica::TABLE_PEER, &[]).is_empty()
}

/// Option B clean paired-Home reopen: a joined Home in force with no open
/// pairing and no open tries may run local Home jobs without reclaiming any
/// earlier-boot try. Any saved reconnect fence or open try keeps it fenced.
fn clean_paired_home_reopen(gate: &Gate) -> bool {
    let view = gate.store.snapshot();
    gate.copy.joined
        && crate::tick::due::home_in_force(gate, &view)
        && read_local(&view)
            .is_some_and(|row| row.made_with != MadeWith::Joining && row.pairing.is_none())
        && core_run::open_tries(&view).is_empty()
}

/// Only a sole local restart or an eligible, reconciled lane may enter. Each
/// commit closes or marks one old try from a fresh snapshot, so sequential
/// commits never clash on a stale row version and one refused try never stops
/// the open or rewinds Ready.
pub(crate) fn after_restart(gate: &mut Gate, times: Times) -> Result<usize, Refusal> {
    // N4=B: ensure the durable group-commit recovery index is loaded before post-restart work.
    let _ = gate.recover_group_commit_from_store();
    let here = run_here(gate, times);
    let mut reclaimed = 0;
    let mut attempted = std::collections::BTreeSet::new();
    loop {
        let view = gate.store.snapshot();
        let recovery = core_run::recover_after_restart(&view, &here, gate.boot);
        let mut committed = false;
        for (try_id, answer) in recovery {
            if !attempted.insert(try_id) {
                continue;
            }
            // Leave any try Run refuses as it is and continue to the next try.
            let (next, mut batch) = match answer {
                Ok(change) => change,
                Err(_) => continue,
            };
            // A replacement under an expired root executor would be Ready but
            // impossible to claim. Use the same close-and-replace transition with
            // the next fence, only where recovery proved a next try is safe.
            if next.is_some()
                && let Some(tr) = core_run::read_try(&view, try_id)
                && let Some(work) = core_run::read_work(&view, tr.work())
                && work.executor().is_some_and(|e| !e.lease_live(here.now))
            {
                let home = crate::tick::due::run_home(gate, &view);
                let Ok(lease) = crate::tick::lease_ms(gate) else {
                    continue;
                };
                match core_run::take_again_as(&view, &here, home, tr.work(), lease) {
                    Ok((_, taken)) => batch = taken,
                    Err(_) => continue,
                }
            }
            let call = CallId::of(&[
                b"after restart",
                &try_id.0.to_stored(),
                &gate.boot.to_stored(),
            ]);
            let plan = plan_of(
                call,
                VERB_AFTER_RESTART,
                Holder::machine(gate.machine),
                Origin::Host,
                ReceiptEnd::Applied,
                batch,
            );
            if commit::commit_at(gate, plan, times).is_ok() {
                reclaimed += 1;
                committed = true;
                break;
            }
        }
        if !committed {
            return Ok(reclaimed);
        }
    }
}

/// Where and when a move of Run's is made at `open`.
pub(crate) fn run_here(gate: &Gate, times: Times) -> core_run::Here {
    core_run::Here {
        machine: MachineId(gate.machine),
        copy: gate.copy,
        now: times.recording,
    }
}

/// The values in force at the vault of the keys the jobs name, for an arming at `open`. A key
/// the table does not declare is left out; Schedule refuses the job that needs it.
fn in_force_at_vault(
    view: &dyn View,
    keys: &core_setting::KeyTable,
    jobs: &core_base::register::Register<core_decls::schedule::JobDecl>,
) -> Result<core_schedule::InForce, Refusal> {
    let named = jobs.iter().flat_map(|job| job.what.keys());
    let mut out = core_schedule::InForce::new();
    for key in named {
        if keys.get(&key).is_some() {
            let v = core_setting::value_in_force(view, keys, &key, &core_setting::ReadAt::vault())?;
            out.insert(key, v.value);
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------------------------------------
// What `open` learned, for a host
// ---------------------------------------------------------------------------------------------

/// What the tables of this open left out, and how the vault stands on this copy.
#[derive(Clone, Debug)]
pub struct OpenReport {
    pub vault: Option<VaultId>,
    pub storage: Id,
    pub joined: bool,
    pub rooted: bool,
    /// `None` on a copy that joins later.
    pub made_with: Option<MadeWith>,
    /// The core's catalogue row against this build's core (G2: `Other` after any change of the
    /// core, and no move of Pack's mends it).
    pub core_row: CoreRow,
    /// Installed declarations left out, with their refusals (PK-5).
    pub left_out: Vec<(Pin, Refusal)>,
    pub unreadable: Vec<RowKey>,
    pub no_pin_in_force: Vec<Name>,
    /// The verbs this machine can run or pass on.
    pub verbs: usize,
}

/// How the vault stands on this copy, without what its tables left out ([`Gate::standing`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Standing {
    pub vault: Option<VaultId>,
    pub joined: bool,
    pub rooted: bool,
}

impl Gate {
    /// How the vault stands: one row read, no table built. [`Gate::open_report`] builds every table of the catalogue
    /// again, so what is asked often (a door's `status`) asks this.
    pub fn standing(&self) -> Standing {
        Standing {
            vault: core_vault::log::identity(&self.store.snapshot()).map(|i| i.vault),
            joined: self.copy.joined,
            rooted: self.folded.rooted,
        }
    }

    /// What the tables of the catalogue as it is now leave out, and how the vault stands.
    pub fn open_report(&self) -> Result<OpenReport, Refusal> {
        let view = self.store.snapshot();
        let opened = open_tables_from(&core_decl()?, &self.compiled, &view)?;
        Ok(OpenReport {
            vault: core_vault::log::identity(&view).map(|i| i.vault),
            storage: self.copy.storage,
            joined: self.copy.joined,
            rooted: self.folded.rooted,
            made_with: read_local(&view).map(|l| l.made_with),
            core_row: opened.core_row,
            left_out: opened.left_out,
            unreadable: opened.unreadable,
            no_pin_in_force: opened.no_pin_in_force,
            verbs: self.verbs.len(),
        })
    }

    /// The pairing link this joining copy has already answered, if any.
    pub fn answered_pairing_link(&self) -> Option<core_machine::pairing::PairingLinkId> {
        read_local(&self.store.snapshot())
            .and_then(|l| l.pairing)
            .map(|p| p.link)
    }

    /// Facts from Machine's fold about `machine` for joining-link verification: how it was
    /// admitted, the act id that started its standing, whether it is currently in, and any
    /// temporary use it was paired for.
    pub fn machine_join_record(
        &self,
        machine: &core_machine::MachineId,
    ) -> Option<(
        core_machine::Admission,
        Option<core_vault::ActId>,
        bool,
        Option<core_machine::TemporaryUse>,
    )> {
        let admission = self.folded.machine.admission(machine)?.clone();
        let (started, _) = self.folded.machine.standing_acts(machine);
        let is_in = self.folded.machine.is_in(machine);
        let temporary = self.folded.machine.temporary_use(machine);
        Some((admission, started, is_in, temporary))
    }

    /// Checks whether `key` is free to become a newly paired machine's key in this vault,
    /// returning Machine's canonical refusal word (`machine.removed` or `machine.known_key`) if
    /// it already belongs to a machine or person.
    pub fn check_new_machine_key(&self, key: &core_secret::PublicKey) -> Result<(), Refusal> {
        let id = core_machine::MachineId::of_key(key);
        if let Some(record) = self.folded.machine.record(&id) {
            return if record.standing == core_machine::MachineStanding::Removed {
                Err(Refusal::new(
                    core_machine::words::REMOVED,
                    "this machine was removed, for good",
                ))
            } else {
                Err(Refusal::new(
                    core_machine::words::KNOWN_KEY,
                    "a machine joins once: this key is already a machine of the vault",
                ))
            };
        }
        if self.folded.people.person_of_key(key).is_some()
            || self.folded.people.key_record(key).is_some()
        {
            return Err(Refusal::new(
                core_machine::words::KNOWN_KEY,
                "this key is a person's key, not a machine's",
            ));
        }
        Ok(())
    }

    /// True when this machine's keystore keeps a signing key that speaks for a standing Owner of
    /// the vault (so this machine can sign `machine.redeem` acts directly without waiting on a
    /// press of an Owner on another device).
    pub fn can_sign_owner_acts_here(&self) -> bool {
        let Some(key) = self.signing_key else {
            return false;
        };
        let Some(public) = self.keystore.public(&key) else {
            return false;
        };
        core_grant::person_signing(
            &self.folded.grant,
            &self.folded.people,
            &self.folded.rooting(),
            &public,
        )
        .ok()
        .is_some_and(|person| core_grant::is_owner(person, &self.folded.grant, &self.folded.people))
    }
}

#[cfg(test)]
mod open_unread_tests {
    use super::*;
    use core_rows::scope::Moment;
    use core_rows::store::{Change, Op, Row, RowKey, Stamp};
    use core_run::{NewWork, StartedUnder, WorkId, WorkKind};
    use std::collections::BTreeSet;

    fn at(ms: u64) -> Times {
        Times {
            recording: Moment(ms),
            authority: Moment(ms),
        }
    }

    fn page_files(dir: &Path) -> BTreeSet<String> {
        std::fs::read_dir(dir)
            .expect("read store dir")
            .map(|e| {
                e.expect("dir entry")
                    .file_name()
                    .into_string()
                    .expect("utf8")
            })
            .filter(|name| name.starts_with("oneiron.pages."))
            .collect()
    }

    fn compact_new_files(dir: &Path, gate: &mut Gate) -> Vec<String> {
        let before = page_files(dir);
        gate.writer.handle.compact().expect("compact store");
        let after = page_files(dir);
        let added: Vec<String> = after.difference(&before).cloned().collect();
        assert!(!added.is_empty(), "compaction wrote a new page file");
        added
    }

    /// Corrupts every page payload byte in `path` while leaving front, head, and index intact so
    /// `Store::open` succeeds and every page read from it fails with `store.damaged`.
    fn corrupt_all_pages(path: &Path) {
        let mut bytes = std::fs::read(path).expect("read page file");
        let head_len = u32::from_le_bytes(bytes[24..28].try_into().unwrap()) as usize;
        let index_at = u64::from_le_bytes(bytes[28..36].try_into().unwrap()) as usize;
        let start = 44 + head_len;
        assert!(index_at > start, "page file holds at least one page byte");
        for b in &mut bytes[start..index_at] {
            *b ^= 0x55;
        }
        std::fs::write(path, &bytes).expect("write corrupted page file");
    }

    #[test]
    fn gate_open_as_rejects_prior_store_unread_fault() {
        let dir = tempfile::tempdir().expect("tempdir");
        let data_dir = dir.path().join("data");
        let keys_dir = dir.path().join("keys");

        let open_disk = |ms: u64, start: Start| {
            let ks = Keystore::open(&keys_dir).expect("keystore opens");
            OpenArgs::new(StoreAt::Folder(data_dir.clone()), ks, at(ms))
                .start(start)
                .first_person("Owner")
                .open()
        };

        // 1. Create and root the vault, then reopen once so open-time `upkeep` settles and becomes
        //    a no-op on subsequent opens.
        let g = open_disk(1_000, Start::OwnersKey).expect("initial rooted open");
        drop(g);
        let mut g = open_disk(2_000, Start::NoRootYet).expect("second clean open settles upkeep");
        g.writer.handle.compact().expect("compact baseline rows");

        // 2. Write a single `TABLE_LOCAL` row under `group_commit:slot:` and compact it into its
        //    own page file. No key outside `[first, last]` touches this file until
        //    `recover_group_commit_from_store()` scans `group_commit:slot:`.
        let probe_key = RowKey::new(
            crate::kinds::TABLE_LOCAL,
            b"group_commit:slot:corrupt-probe".to_vec(),
        );
        let stamp = Stamp {
            who: g.machine,
            when: Moment(2_010),
            basis: Id::of(Purpose::new("test.open.unread.probe"), &[b"probe"]),
            machine: g.machine,
        };
        let proof = g
            .writer
            .handle
            .apply_proved(Change {
                expects: Vec::new(),
                ops: vec![Op::Put {
                    key: probe_key,
                    row: Row::new(
                        crate::kinds::KIND_LOCAL,
                        vault_place(),
                        stamp,
                        b"probe".to_vec(),
                    ),
                }],
            })
            .expect("plant group_commit slot probe");
        Arc::make_mut(&mut g.folded).store_seq = proof.committed().seq;
        let corrupt_files = compact_new_files(&data_dir, &mut g);

        // 3. Enqueue and claim an open `core_run` try in the uncorrupted journal so `after_restart`
        //    attempts `commit::commit_at` on the next open, consumes `nothing_unread` (advancing
        //    `gate.unread_asked == store.unread_so_far()`), and swallows the commit refusal.
        let work = WorkId(Id::of(Purpose::new("test.open.unread.work"), &[b"w1"]));
        let here = run_here(&g, at(2_020));
        let holder = crate::tick::due::worker(&g);
        let named: BTreeSet<MachineId> = [MachineId(g.machine)].into_iter().collect();
        let new = NewWork {
            work,
            kind: WorkKind::new(crate::effect::rows::KIND_SEND_WORK),
            place: vault_place(),
            paid: false,
            named,
            root: None,
            started_under: StartedUnder {
                act: work.0,
                grant: None,
            },
            parent: None,
        };
        let (tr, enq_batch) =
            core_run::enqueue(&g.store.snapshot(), &here, new, 60_000).expect("enqueue work");
        let enq_commit = crate::tick::CoreCommit::new(&g, crate::tick::VERB_TICK, b"unread_enq")
            .batch(enq_batch);
        crate::tick::land(&mut g, enq_commit, at(2_021)).expect("land enqueue");
        let claim_batch = core_run::claim(&g.store.snapshot(), &here, tr, holder, 60_000, None)
            .expect("claim try");
        let claim_commit = crate::tick::CoreCommit::new(&g, crate::tick::VERB_TICK, b"unread_clm")
            .batch(claim_batch);
        crate::tick::land(&mut g, claim_commit, at(2_022)).expect("land claim");
        drop(g);

        // 4. Corrupt the isolated `group_commit:slot:` page file.
        for file in &corrupt_files {
            corrupt_all_pages(&data_dir.join(file));
        }

        // 5. Reopen via `Gate::open` (`Opening::MakeOnEmpty`) and `Gate::open_existing`
        //    (`Opening::ExistingOnly`): both must fail closed with `store.damaged` from
        //    `gate.store.unread_since(0)` even though `after_restart` swallowed `nothing_unread`.
        let err = match open_disk(3_000, Start::NoRootYet) {
            Ok(_) => panic!("Gate::open must fail closed on prior Store unread fault"),
            Err(r) => r,
        };
        assert_eq!(err.word, core_rows::store::words::DAMAGED);

        let existing_ks = Keystore::open(&keys_dir).expect("keystore opens for open_existing");
        let existing_err = match Gate::open_existing(OpenRequest::from(
            OpenArgs::new(StoreAt::Folder(data_dir.clone()), existing_ks, at(3_100))
                .start(Start::NoRootYet)
                .first_person("Owner"),
        )) {
            Ok(_) => panic!("Gate::open_existing must fail closed on prior Store unread fault"),
            Err(r) => r,
        };
        assert_eq!(existing_err.word, core_rows::store::words::DAMAGED);
    }

    /// Row `p0-store-bounded-pass-body-reads-and-early-size-store`: the number of memory of this machine is in force
    /// while the indexes are made. A program of before that kept none of them wrote this vault's files last: they
    /// still hold the entries, and their list names no index. So this open reads every entry through the cache, to
    /// take it out, and makes each index again from the rows of its table.
    #[test]
    fn pass_body_gate_open_applies_memory_limit_before_keep_index_backfill() {
        use crate::core_body::part_a::setting::{SET, SlotValue};
        use crate::types::{CallAnswer, CallReq};
        use core_memory::lineage::EDGE_BY_TO;
        use core_memory::shapes::{KIND_EDGE, KIND_RECORD};
        use core_memory::stored::draft;
        use core_memory::{EdgeBody, RecordBody, RecordId, Source, Writer, WriterClass};
        use core_memory::{edge_key, holders::HOLDERS_BY_PERSON, holders_key, record_key};
        use core_rows::memory::{Holder as RowHolder, Holders, KIND_HOLDERS};
        use core_store::{CopyPacking, PackCodec};
        const LIMIT: u64 = 1 << 20;

        let dir = tempfile::tempdir().expect("tempdir");
        let (data_dir, keys_dir) = (dir.path().join("data"), dir.path().join("keys"));
        let open_disk = |ms: u64, start: Start| {
            let ks = Keystore::open(&keys_dir).expect("keystore opens");
            OpenArgs::new(StoreAt::Folder(data_dir.clone()), ks, at(ms))
                .start(start)
                .first_person("Owner")
                .open()
        };
        let id = |what: &str, n: u32| {
            let parts = [what.as_bytes(), &n.to_le_bytes()];
            Id::of(Purpose::new("test.open.memory"), &parts)
        };
        let entity = |n: u32| core_memory::EntityId(id("entity", n));
        let mut g = open_disk(1_000, Start::OwnersKey).expect("initial rooted open");
        let machine = g.machine;
        let writer = Writer {
            id: machine,
            class: WriterClass::Human,
        };
        let edge = |n: u32| {
            let (from, to) = (entity(n / 50), entity(n % 50));
            let relation = Name::new("test.beside");
            let key = edge_key(from, to, &relation);
            let body = EdgeBody {
                from,
                to,
                relation,
                weight: 1.0,
                level: 0,
                writer,
            };
            draft(key, KIND_EDGE, vault_place(), &body)
        };
        let record = |n: u32| {
            let body = RecordBody {
                text: format!("what was said, {n}. ").repeat(1_600),
                fields: Default::default(),
                writer,
                source: Source::Observed,
                level: 0,
                occurred: None,
            };
            let key = record_key(RecordId(id("record", n)));
            draft(key, KIND_RECORD, vault_place(), &body)
        };
        let holders = |n: u32| {
            let key = holders_key(&record_key(RecordId(id("record", n))));
            let named = vec![RowHolder::Person(id("person", n % 8))];
            draft(key, KIND_HOLDERS, vault_place(), &Holders { named })
        };

        // 1. The owner's limit for this machine, by an act he signs: an open takes out a row that no act backs.
        let slot = SlotValue {
            key: crate::tables::keys::MEMORY_BYTES,
            place: core_setting::SettingPlace::Machine(machine),
            value: core_decls::setting::Value::Text(LIMIT.to_string()),
        };
        let input = core_pack_api::ActInput {
            args: postcard::to_allocvec(&slot).expect("a slot encodes"),
            ..Default::default()
        };
        let call = CallId::of(&[b"the owner's limit"]);
        let presented = g.present_signing_key(call, at(1_005));
        let set = CallReq {
            call,
            presented: presented.expect("the owner's key signs here"),
            verb: SET,
            input: input.encode(),
            for_whom: None,
            place: core_vault::log::log_place(),
        };
        let answer = g.call(set, at(1_005));
        assert!(matches!(answer, CallAnswer::Done { .. }), "{answer:?}");

        // Four thousand edges, and records whose texts leave their pages.
        let stamp = Stamp {
            who: machine,
            when: Moment(1_010),
            basis: id("act", 0),
            machine,
        };
        let rows = (0..4_000).map(edge).chain((0..48).map(record));
        let rows = rows.chain((0..200).map(holders));
        let rows = rows.fold(Batch::new(), Batch::put);
        let w = &mut g.writer.handle;
        w.apply(Change::from_batch(rows, &stamp))
            .expect("the rows are put");
        w.compact().expect("the rows become a file");
        let texts: Vec<RowKey> = (0..48).map(|n| record(n).key).collect();
        let cold = CopyPacking::new(PackCodec::Zstd, 3, 64 * 1024, true).expect("a packing");
        w.move_texts_to(&texts, &[cold], Moment(1_020))
            .expect("the texts move");
        drop(g);

        // 2. The program of before puts one edge more and compacts.
        let mut keystore = Keystore::open(&keys_dir).expect("keystore opens");
        let key = Opening::ExistingOnly
            .file_key(&mut keystore, &data_dir)
            .expect("the file key is found");
        let (store, mut w) = Store::open(&data_dir, key, FORMAT_STAMP).expect("the store opens");
        let more = Batch::new().put(edge(4_000));
        w.apply(Change::from_batch(more, &stamp))
            .expect("an edge is put");
        w.compact().expect("compact without the indexes");
        drop((store, w, keystore));

        // 3. The open that makes them again, from its first page of them to its end, stays under the limit.
        let g = open_disk(2_000, Start::NoRootYet).expect("the vault opens again");
        let stays_under = || {
            let held = g.store.pages_held().expect("a store with files of pages");
            assert!(held.most_held <= LIMIT && held.let_go > 0, "{held:?}");
        };
        stays_under();
        let view = g.store.snapshot();
        for index in [
            core_checkin::ASKS_BY_PERSON,
            core_gate_read::judge::ROOMS_BY_PLACE,
            core_gate_read::judge::THREADS_BY_PLACE,
            core_gate_read::judge::THREADS_BY_MEMBER,
            crate::kinds::RECEIPT_BY_TIME,
            crate::kinds::RECEIPT_BY_ACTOR,
            crate::kinds::model_numbers::LONG_BY_NAMED,
            core_memory::read::ENTITY_BY_KIND,
            core_memory::read::RECORD_BY_KIND,
            core_memory::lineage::LINEAGE_BY_SOURCE,
            EDGE_BY_TO,
            HOLDERS_BY_PERSON,
            core_rows::memory::ENTITY_BY_ABOUT,
        ] {
            let mut of_rows: BTreeSet<(Vec<u8>, Vec<u8>)> = BTreeSet::new();
            for (key, row) in view.scan(&index.table, b"") {
                of_rows.extend((index.keys)(&row).into_iter().map(|at| (at, key.clone())));
            }
            let kept = view.indexed_entries(&index, (b"", b""), None, usize::MAX);
            let kept = kept.expect("the index is kept").into_iter();
            let kept: BTreeSet<_> = kept.map(|(at, key, _)| (at, key)).collect();
            assert!(kept == of_rows, "{} is not its rows'", index.name.as_str());
        }
        let found = |index: &RowIndex, id: Id| view.indexed(index, &id.to_stored()).unwrap().len();
        assert_eq!(found(&EDGE_BY_TO, entity(0).0), 81);
        assert_eq!(found(&HOLDERS_BY_PERSON, id("person", 3)), 25);
        stays_under();
    }
}
