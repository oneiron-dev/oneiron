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
        KeyCommitment(Id::of(PURPOSE_KEY_COMMITMENT, &[key]))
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

/// A signed key record of the recipient, as the caller read it from the notion that holds key records (Machine,
/// above Secret): the record's id, and the algorithm and the public bytes the record states. Secret cannot make
/// such an id (it binds the vault, the recipient, the purpose and the generation); it takes one only for the part
/// of the recipient's key whose algorithm and bytes the record states.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HandedKeyRecord<'a> {
    pub id: Id,
    pub algorithm: crate::AlgorithmId,
    pub public: &'a [u8],
}

/// What a seal to a public key is told of its capsule besides the bytes: the class the recipient's role in its
/// signed key record gives, what the purpose or a pack's declaration of the sealed format states
/// ([`declared_class`]), what the capsule protects, and the recipient's signed key records in force.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CapsuleContext<'a> {
    pub by_role: CapsuleClass,
    pub declared: Option<CapsuleClass>,
    pub protects: Protects,
    /// The recipient's signed key records in force, as the caller read them; empty when it read none.
    pub key_records: &'a [HandedKeyRecord<'a>],
}

impl CapsuleContext<'static> {
    /// A capsule for a machine of the same Owner, under a purpose that declares no class, with no key record handed in.
    pub const fn between_machines(protects: Protects) -> CapsuleContext<'static> {
        CapsuleContext { by_role: CapsuleClass::BetweenYourMachines, declared: None, protects, key_records: &[] }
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
    /// of the seal handed them in ([`HandedKeyRecord`]). EMPTY when no record was handed for every part: "no
    /// record handed" is its own case. It never holds a keystore's handle, which is no record's id.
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

fn capsule_id(capsule: &Envelope) -> Id {
    Id::of(PURPOSE_CAPSULE, &[capsule.as_bytes()])
}

fn ids(list: &[crate::AlgorithmId]) -> Vec<u16> {
    list.iter().map(|algorithm| algorithm.0).collect()
}

/// Registers the capsule the one seal just made. `under` is what it was written under. The recipient's key records
/// are the ids handed in with `context`, one for each part the list names: a record counts for a part only when it
/// states that part's algorithm and the public bytes of `to`. Where a part has none, the registration holds none.
pub(crate) fn register(capsule: Envelope, context: &CapsuleContext, class: CapsuleClass, under: &SealUnder, to: &ReceivingKey, purpose: Purpose, binding: &[u8]) -> Registered {
    let list = leaf_crypto::parts_of(under.exchange).expect("the seal was written in an exchange whose parts are known");
    let parts = to.parts();
    let key_record = |algorithm: &crate::AlgorithmId| {
        let (_, public) = parts.iter().find(|(id, _)| id == algorithm)?;
        context.key_records.iter().find(|record| record.algorithm == *algorithm && record.public == &public[..]).map(|record| record.id)
    };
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
        key_records: list.iter().map(key_record).collect::<Option<Vec<Id>>>().unwrap_or_default(),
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
/// another list, object epoch or payload cipher than the capsule's own header: a registration speaks for one
/// capsule only.
pub fn in_inventory<'a>(capsule: &Envelope, registration: Option<&'a Registration>) -> Result<InInventory<'a>, Refusal> {
    let Some(registration) = registration else {
        return Ok(InInventory::MadeBefore);
    };
    let agrees = |point: &crate::envelope::CapsulePoint| ids(&point.list) == registration.list && point.epoch == registration.epoch && point.cipher.0 == registration.cipher;
    if registration.capsule != capsule_id(capsule) || capsule.every_capsule_point(&agrees) != Some(true) {
        return Err(Refusal::new(words::REGISTRATION_OF_ANOTHER_CAPSULE, "the registration is of other bytes or of another point than this capsule's header states; nothing was read from it"));
    }
    Ok(InInventory::Registered(registration))
}

/// The class the registration of `capsule` states, for the open that is handed it ([`crate::Keystore::open_registered_for_this_machine`]);
/// `None` when no registration is handed. Refused with `secret.registration_of_another_capsule` when the
/// registration is not this capsule's ([`in_inventory`]) or lives under another purpose or binding than the open names.
pub(crate) fn registered_class(capsule: &Envelope, registration: Option<&Registration>, purpose: Purpose, binding: &[u8]) -> Result<Option<CapsuleClass>, Refusal> {
    let InInventory::Registered(registration) = in_inventory(capsule, registration)? else { return Ok(None) };
    if registration.purpose != purpose.as_str() || registration.bound_to != bound_to(purpose, binding) {
        return Err(Refusal::new(words::REGISTRATION_OF_ANOTHER_CAPSULE, "the registration lives under another purpose or binding than this open names; nothing was read from it"));
    }
    Ok(Some(wire_class(registration.class)))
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
