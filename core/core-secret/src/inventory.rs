//! The inventory: Secret's register of every live way to every key (the encryption switch's design, version 2,
//! part 9 "The question, and the rewrap"; the switch's piece 7, the registration half).
//!
//! Every capsule sealed to a public key is registered WHEN IT IS MADE. The ONE place that seals one
//! ([`crate::seal_for`]) answers the capsule and its [`Registration`] as one value ([`Registered`]) and gives the
//! capsule out only together with the registration ([`Registered::into_parts`]). The caller commits both whole: the
//! body that asked puts the row that carries the capsule and the registration's row (kind
//! [`KIND_CAPSULE_REGISTRATION`], found by [`Registration::capsule`]) into ONE batch, and the Gate's commit applies
//! a batch whole or not at all. A capsule is retired with its registration in the same way.
//!
//! A registration states, and holds no byte of a key and none of the plain: the key the capsule is a way to, as a
//! commitment; which of the three kinds of stored capsule it is; its class, its list of parts, its object epoch
//! and its payload cipher (what the policy is asked of it); its recipient's key and the key record of each part;
//! where it lives (the purpose it is sealed for and what it is bound to).
//!
//! The one read is [`ways_to_every_key`]: from the registrations of the live capsules, every live way to every
//! key, BY KEY. The same key sealed under another purpose or for another recipient's key is found under that key.
//! It opens nothing and needs no key. The question ("which live ways are not under read"), the dry run and the
//! close's reconciliation stand on this read; they are not built here.
//!
//! A capsule made before the inventory has no registration. It is read as [`InInventory::MadeBefore`], never as a
//! fault ([`in_inventory`]), and it opens as before: no open asks for a registration.
//!
//! What is sealed under a key of this machine (a file piece, the keystore file, a kept value, an archive) is no
//! capsule: it uses no public key, has no point for the policy, and is not registered.

use crate::envelope::{Envelope, ReceivingKey};
use crate::policy::{CapsuleClass, SealUnder};
use crate::words;
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_decls::secret::{CapsuleClass as DeclaredClass, SealedFormatDecl};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The kind of the row a registration is stored as. It travels with the row that carries its capsule.
pub const KIND_CAPSULE_REGISTRATION: Name = Name::new("secret.capsule_registration");
/// The table of the registrations: one row for each capsule that is live, keyed by the capsule's id.
pub const TABLE_CAPSULE_REGISTRATION: Name = Name::new("secret.capsule_registration");
/// The purpose of a capsule's id: the digest of its bytes.
pub const PURPOSE_CAPSULE: Purpose = Purpose::new("secret.capsule");
/// The purpose of the commitment a key is found under in the inventory.
pub const PURPOSE_KEY_COMMITMENT: Purpose = Purpose::new("secret.key_commitment");
/// The purpose of the digest that says what a capsule is bound to.
pub const PURPOSE_CAPSULE_BOUND_TO: Purpose = Purpose::new("secret.capsule_bound_to");

/// The commitment a key is found under in the inventory: the same for the same key bytes, whatever purpose and
/// whichever recipient the key is sealed for, and it shows nothing of them. There is ONE rule for it, so an alias
/// of a key cannot be registered under another commitment.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct KeyCommitment(Id);

impl KeyCommitment {
    /// The commitment of a key of 32 random bytes. Not for a value a person chose: a digest of few possibilities
    /// can be guessed.
    pub fn of(key: &[u8; 32]) -> KeyCommitment {
        KeyCommitment(Id::of_secret(PURPOSE_KEY_COMMITMENT, &[key]))
    }
}

/// What a capsule protects, said by the door that seals it: which of the three kinds of stored capsule it is, with
/// the key's commitment where it wraps a key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Protects {
    /// A wrap of a key.
    Key(KeyCommitment),
    /// A payload sealed directly to its recipient. Its content key exists in this capsule and nowhere else, so the
    /// capsule is the one way to it and is registered under its own id.
    Payload,
    /// A wrap of a key inside a signed or anonymous container, which is made again whole at the boundary that owns it.
    KeyInContainer(KeyCommitment),
}

/// The three kinds of stored capsule, each with its own move when it is wrapped again (the switch's first test,
/// rule R5): a wrap of a key, a payload sealed directly to a recipient, a capsule inside a container.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum StoredKind {
    KeyWrap,
    Payload,
    InContainer,
}

/// A signed key record of the recipient, as the notion that holds key records (Machine, above Secret) answers it:
/// the record's id, and what the record states (its recipient, its purpose, its algorithm, the public bytes).
/// Secret cannot make such an id (it binds the vault, the recipient, the purpose and the generation). A record
/// carries NO word on whether it is active: that is not the caller's to say ([`ActiveKeyRecords`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HandedKeyRecord<'a> {
    pub id: Id,
    /// The recipient the record states, by its id in the notion that holds key records.
    pub recipient: Id,
    /// The purpose the record states (the key's, not the capsule's).
    pub purpose: &'a str,
    pub algorithm: crate::AlgorithmId,
    pub public: &'a [u8],
}

/// The notion that holds key records, as a seal asks it. This is what PROVES that a record is active: the seal
/// looks the slot up ITSELF, in the state the caller hands, and takes what that lookup answers as the one set.
/// A caller hands the state (Machine's folded key records), never a record with a flag beside it, so a staged
/// or a retired record reaches a seal only if the state answers it as active for the slot asked. It can NOT
/// reach a key: an answer is ids and public bytes.
pub trait ActiveKeyRecords {
    /// The ACTIVE record of each algorithm of the slot: the recipient, by its id in this notion, and the purpose
    /// of its key there. These are the records a sender seals to. Empty when the slot has no active record.
    fn active_set(&self, recipient: Id, purpose: &str) -> Vec<HandedKeyRecord<'_>>;
}

/// The case "no record handed": the caller hands no state of key records, because the recipient has none (its
/// receiving key stands in its signed profile alone). It is a case of its own, never a fault and never a part
/// of a set: the registration then holds no record's id.
pub const NO_KEY_RECORD_HANDED: Option<&'static dyn ActiveKeyRecords> = None;

/// What a capsule's part carries to name the recipient's signed key record of its algorithm: the first 16 bytes of
/// the record's id, which is the digest of what the record states (the switch's design, part 3). The ONE rule of the
/// reference: the seal writes it, an open resolves it ([`KeyRecordsToOpen`]) and Machine answers it by it.
pub fn key_record_reference(record: &Id) -> [u8; leaf_crypto::KEY_RECORD_REFERENCE_LEN] {
    let mut first = [0u8; leaf_crypto::KEY_RECORD_REFERENCE_LEN];
    first.copy_from_slice(&record.as_bytes()[..leaf_crypto::KEY_RECORD_REFERENCE_LEN]);
    first
}

/// What the notion that holds key records answers for the reference a capsule's part carries ([`key_record_reference`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NamedRecord<'a> {
    /// ONE record of the recipient has these bytes, and it opens now (active, opening only, or retired while a live
    /// capsule still names it): what it states. Its slot and algorithm are judged by the open, not by the answer.
    Opens(HandedKeyRecord<'a>),
    /// No record of the recipient has these bytes, or more than one has: the reference names no record of its.
    NotTheRecipients,
    /// The record opens nothing now: staged, retired with no live capsule naming it, or a key that travels as a
    /// digest whose bytes this notion does not hold.
    OpensNothing,
}

/// The notion that holds key records, as an OPEN asks it: by the 16 bytes a capsule's part carries. Machine answers
/// it from its folded records ([`NamedRecord`]); the open never takes a capsule's word for a record. It can NOT
/// reach a key: an answer is an id, a slot and public bytes.
pub trait KeyRecordsToOpen {
    fn record_named(&self, recipient: Id, reference: [u8; leaf_crypto::KEY_RECORD_REFERENCE_LEN]) -> NamedRecord<'_>;
}

/// What an open of a capsule in the list form is told besides the bytes: the class it works out
/// ([`crate::policy::class_of`] of the recipient's role and the purpose's declaration, as the seal did), the state
/// of key records each part's reference is resolved in, and the slot the open expects: this machine, by its id in
/// that notion, and the purpose of its key there. A part whose record is of another recipient, purpose or
/// algorithm, or opens nothing, is refused by name before any private key is touched. It can NOT reach a private
/// key: the keystore that opens holds those, and only for the records this context answers.
#[derive(Clone, Copy)]
pub struct OpenContext<'a> {
    pub by_role: CapsuleClass,
    pub declared: Option<CapsuleClass>,
    pub key_records: &'a dyn KeyRecordsToOpen,
    pub slot: (Id, &'a str),
}

/// What a seal to a public key is told of its capsule besides the bytes: the class the recipient's role in its
/// signed key record gives, what the purpose or a pack's declaration of the sealed format states
/// ([`declared_class`]), what the capsule protects, and the recipient's signed key records in force.
#[derive(Clone, Copy)]
pub struct CapsuleContext<'a> {
    pub by_role: CapsuleClass,
    pub declared: Option<CapsuleClass>,
    pub protects: Protects,
    /// The state of key records the seal looks the recipient's slot up in ([`ActiveKeyRecords`]), or
    /// [`NO_KEY_RECORD_HANDED`]. What the lookup of [`CapsuleContext::expected_slot`] answers must be ONE whole
    /// set: one record for each part of the list the capsule is written to, each with its own id, all of that
    /// recipient and purpose, each stating the public bytes of its part of the key sealed to. An answer that is
    /// empty, partial, ambiguous (two records of one algorithm, one id for two) or mismatched is refused with
    /// `secret.key_records_not_one_active_set` before anything is sealed.
    pub key_records: Option<&'a dyn ActiveKeyRecords>,
    /// The slot the caller MEANS to seal to: the recipient, by its id in the notion that holds key records, and
    /// the purpose of its key there. It is the slot the seal looks up, and every record answered must state
    /// both. `None` goes with [`NO_KEY_RECORD_HANDED`] alone: a state handed with no slot named is refused.
    pub expected_slot: Option<(Id, &'a str)>,
}

impl CapsuleContext<'static> {
    /// A capsule for a machine of the same Owner, under a purpose that declares no class, with no key record handed in.
    pub const fn between_machines(protects: Protects) -> CapsuleContext<'static> {
        CapsuleContext { by_role: CapsuleClass::BetweenYourMachines, declared: None, protects, key_records: NO_KEY_RECORD_HANDED, expected_slot: None }
    }
}

/// One live way to one key: what the inventory holds of a capsule. No field is a key byte or a plain byte, and
/// nothing here opens anything. A field added later is added with a default, so a stored registration still reads.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Registration {
    /// The capsule: the digest of its bytes. The registration's row is found by it.
    pub capsule: Id,
    /// The key the capsule is a way to.
    pub key: KeyCommitment,
    pub kind: StoredKind,
    pub class: DeclaredClass,
    /// The capsule's list of parts, each algorithm as the catalogue numbers it, in the order the capsule carries them.
    pub list: Vec<u16>,
    /// The policy's revision at the seal.
    pub epoch: u64,
    /// The cipher of its payload, as the suite table numbers it: the open asks the policy for it with the point.
    pub cipher: u16,
    /// The recipient's key, by its id.
    pub recipient: Id,
    /// The id of the recipient's signed key record of each part of the list, in the list's order, as the caller
    /// of the seal handed them in as one set ([`HandedKeyRecord`]). EMPTY in the case [`NO_KEY_RECORD_HANDED`],
    /// and in no other. It never holds a keystore's handle, which is no record's id.
    pub key_records: Vec<Id>,
    /// Where it lives: the purpose it is sealed for, and a digest of that purpose and of what it is bound to.
    pub purpose: String,
    pub bound_to: Id,
}

/// A capsule with its registration, as the door answers them: one value. There is one way to the capsule, and it
/// gives the registration with it.
#[derive(Clone, Debug, PartialEq, Eq)]
#[must_use = "a capsule is stored with its registration, in one commit"]
pub struct Registered {
    capsule: Envelope,
    registration: Registration,
}

impl Registered {
    /// The capsule and its registration, for the ONE batch that stores both: the row that carries the capsule and
    /// the registration's row are committed whole or not at all.
    pub fn into_parts(self) -> (Envelope, Registration) {
        (self.capsule, self.registration)
    }
}

/// The id of a capsule's bytes: the digest a [`Registration`] names its capsule by ([`Registration::capsule`]), so
/// a reader finds the registration's row of a stored capsule by it. It reads the bytes and opens nothing.
pub fn capsule_id(capsule: &Envelope) -> Id {
    Id::of(PURPOSE_CAPSULE, &[capsule.as_bytes()])
}

fn ids(list: &[crate::AlgorithmId]) -> Vec<u16> {
    list.iter().map(|algorithm| algorithm.0).collect()
}

/// The record each part of a capsule is sealed to: its id and the public bytes it states.
pub(crate) struct PartRecord {
    pub(crate) id: Id,
    pub(crate) public: Vec<u8>,
}

/// The recipient's key record of each part of `list`, in the list's order: none in the case [`NO_KEY_RECORD_HANDED`],
/// or the records of the ONE set the lookup of the slot answers ([`ActiveKeyRecords::active_set`]): for every
/// algorithm of the list exactly one record, all of the slot the caller meant, no id twice; where the receiving key
/// `to` has a part of the algorithm, the record states its bytes. A record the slot answers for an algorithm the list
/// does not name is not sealed to (the class writes a list without it). Asked BEFORE the seal: an answer that is
/// empty, partial, ambiguous or mismatched refuses it, and nothing is sealed.
pub(crate) fn key_records_of(context: &CapsuleContext, list: &[crate::AlgorithmId], to: &ReceivingKey) -> Result<Vec<PartRecord>, Refusal> {
    let Some(holder) = context.key_records else {
        return Ok(Vec::new());
    };
    let parts = to.parts();
    // The slot the caller meant is looked up HERE: what the state answers for it is the active set, and each
    // record answered states that slot (a state that answers with another slot's records is refused).
    let handed = context.expected_slot.map(|(recipient, purpose)| holder.active_set(recipient, purpose)).unwrap_or_default();
    let one_slot = !handed.is_empty() && handed.iter().all(|record| context.expected_slot == Some((record.recipient, record.purpose)));
    // Each part of the list has its one record; where the receiving key has that part, the record states its bytes.
    let record_of = |algorithm: &crate::AlgorithmId| {
        let mut stating = handed.iter().filter(|record| record.algorithm == *algorithm);
        let (record, None) = (stating.next()?, stating.next()) else { return None };
        let of_the_key = parts.iter().filter(|(id, _)| id == algorithm).all(|(_, public)| record.public == &public[..]);
        of_the_key.then(|| PartRecord { id: record.id, public: record.public.to_vec() })
    };
    // One record's id stands for one algorithm: an id handed for two parts is no set.
    let distinct = |records: &Vec<PartRecord>| records.iter().enumerate().all(|(at, record)| !records[..at].iter().any(|before| before.id == record.id));
    one_slot.then(|| list.iter().map(record_of).collect::<Option<Vec<PartRecord>>>()).flatten().filter(distinct).ok_or_else(|| {
        Refusal::new(words::KEY_RECORDS_NOT_ONE_ACTIVE_SET, "the state of key records handed to the seal does not answer, for the recipient and the key purpose the seal was told to expect, one active record for each part of the capsule's list, each with its own id, each stating the public bytes of its part of the key sealed to; nothing was sealed. Hand the state that holds the active record of every part with the slot they are of, or none")
    })
}

/// Registers the capsule the one seal just made. `under` and `list` are what it was written under, and `key_records`
/// the ids of what [`key_records_of`] answered before the seal.
pub(crate) fn register(capsule: Envelope, context: &CapsuleContext, class: CapsuleClass, under: &SealUnder, list: &[crate::AlgorithmId], key_records: Vec<Id>, to: &ReceivingKey, purpose: Purpose, binding: &[u8]) -> Registered {
    let id = capsule_id(&capsule);
    let (key, kind) = match context.protects {
        Protects::Key(key) => (key, StoredKind::KeyWrap),
        Protects::Payload => (KeyCommitment(id), StoredKind::Payload),
        Protects::KeyInContainer(key) => (key, StoredKind::InContainer),
    };
    let registration = Registration {
        capsule: id,
        key,
        kind,
        class: declared_form(class),
        list: ids(list),
        epoch: under.epoch,
        cipher: under.cipher.0,
        recipient: to.id(),
        key_records,
        purpose: purpose.as_str().to_string(),
        bound_to: bound_to(purpose, binding),
    };
    Registered { capsule, registration }
}

/// THE ONE READ: every live way to every key, by key and not by row. `live` are the registrations of the capsules
/// that are live (the Gate reads the rows; Secret reads none). The same key sealed under another purpose, for
/// another recipient's key or in another kind of capsule stands under the one commitment of that key. The ways of
/// a key stand in the order of their capsules' ids, and a registration handed in twice is one way. It opens
/// nothing and needs no key.
pub fn ways_to_every_key(live: &[Registration]) -> BTreeMap<KeyCommitment, Vec<&Registration>> {
    let mut ways: BTreeMap<KeyCommitment, Vec<&Registration>> = BTreeMap::new();
    for registration in live {
        ways.entry(registration.key).or_default().push(registration);
    }
    for of_one_key in ways.values_mut() {
        of_one_key.sort_by_key(|way| way.capsule);
        of_one_key.dedup_by_key(|way| way.capsule);
    }
    ways
}

/// How a stored capsule stands in the inventory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InInventory<'a> {
    Registered(&'a Registration),
    /// The capsule was made before the inventory: it has no registration, and that is no fault. It opens as it
    /// always did; what the inventory can say of it is what its own header says.
    MadeBefore,
}

/// Reads how `capsule` stands in the inventory, from the registration its row was found with (`None`: there is
/// none). Refused with `secret.registration_of_another_capsule` when the registration is of other bytes, or states
/// another list, object epoch or payload cipher than the capsule's own header, or another CLASS than the one the
/// capsule in the list form carries, or, for a capsule of `0x0101`, which carries none, than the fixed one of its
/// purpose ([`crate::policy::unstamped_class`]): a registration speaks for one capsule only. Nothing authenticates a
/// registration: it is checked, never obeyed, and no open is handed one.
pub fn in_inventory<'a>(capsule: &Envelope, registration: Option<&'a Registration>) -> Result<InInventory<'a>, Refusal> {
    let Some(registration) = registration else {
        return Ok(InInventory::MadeBefore);
    };
    let agrees = |point: &crate::envelope::CapsulePoint| ids(&point.list) == registration.list && point.epoch == registration.epoch && point.cipher.0 == registration.cipher;
    if registration.capsule != capsule_id(capsule) || capsule.every_capsule_point(&agrees) != Some(true) {
        return Err(Refusal::new(words::REGISTRATION_OF_ANOTHER_CAPSULE, "the registration is of other bytes or of another point than this capsule's header states; nothing was read from it"));
    }
    // A capsule in the list form carries its class under its authentication; one of `0x0101` carries none and is of
    // its purpose's class.
    let class = capsule.stamped_class().ok_or_else(|| Refusal::new(words::REGISTRATION_OF_ANOTHER_CAPSULE, "the capsule's parts do not carry one class; nothing was read from the registration"))?;
    if wire_class(registration.class) != class.unwrap_or_else(|| crate::policy::unstamped_class_of(&registration.purpose)) {
        return Err(Refusal::new(words::REGISTRATION_OF_ANOTHER_CAPSULE, "the registration states another class than the one the capsule carries, or than the fixed class of its purpose where it carries none; nothing was read from it"));
    }
    Ok(InInventory::Registered(registration))
}

fn bound_to(purpose: Purpose, binding: &[u8]) -> Id {
    Id::of(PURPOSE_CAPSULE_BOUND_TO, &[purpose.as_str().as_bytes(), binding])
}

/// The class a declaration states, as the class whose byte a capsule's header carries. The two are ONE notion at
/// two levels: `core_decls::secret::CapsuleClass` is the declaration's value and the stored name, and the leaf's
/// class is the header's byte. This is the one function between them.
pub fn wire_class(declared: DeclaredClass) -> CapsuleClass {
    match declared {
        DeclaredClass::KeptForYears => CapsuleClass::KeptForYears,
        DeclaredClass::BetweenYourMachines => CapsuleClass::BetweenYourMachines,
        DeclaredClass::ToSomeoneElse => CapsuleClass::ToSomeoneElse,
    }
}

/// [`wire_class`] read the other way, for a registration's stored form.
fn declared_form(class: CapsuleClass) -> DeclaredClass {
    let all = [DeclaredClass::KeptForYears, DeclaredClass::BetweenYourMachines, DeclaredClass::ToSomeoneElse];
    all.into_iter().find(|declared| wire_class(*declared) == class).expect("the three classes stand at both levels")
}

/// The class a pack's declaration states for the sealed format of `purpose`: the `declared` a seal and an open of
/// that purpose is handed ([`CapsuleContext::declared`]). No open is handed it: a declared class that today's
/// form cannot state makes the seal wait ([`crate::policy::unstamped_class`]). `None` when the pack declares no
/// sealed format for the purpose. It gives no key and opens nothing.
// TRIAL[cw2-c7-inventory-1]: `formats` stands in for the field `sealed_formats` of a pack's `Declaration` in `core-pack-api` (the switch's seam 3, `pack-capsule-class`), which the contract's holder adds: the join hands that field here.
pub fn declared_class(formats: &[SealedFormatDecl], purpose: Purpose) -> Option<CapsuleClass> {
    formats.iter().find(|format| format.purpose.as_str() == purpose.as_str()).map(|format| wire_class(format.class))
}

#[cfg(test)]
mod tests;
