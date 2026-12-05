// PORTED FROM crates/oneiron-authority/src/authority/crypto.rs @ fc850abbb26 (a signed act verifies through core-secret's one verifier; no second verifier here)
//! Notion 6: **Vault** (DESIGN.md 3.1; step 2, 5.1 row 6, seam 3 and 4.5; step 3, 1.4).
//!
//! The one decision it hides: what roots a vault, and how every signed act hangs from that root.
//!
//! After step 2 the Vault holds the FRAME of the authority log: the form of a signed act, the
//! order of the fold, the container of a checkpoint. It does not hold the rules of the kinds of
//! signed act: each notion keeps the rule of its own kinds, and the Gate folds (seam 3). The
//! question "is this an owner's proof" is Grant's with People, not the Vault's.
//!
//! FIXED SURFACE (other crates are built against it; extend, do not break): [`ActId`],
//! [`VaultId`], [`ActBody`], [`SignedAct`] with `sign`, `id`, `verify`, `read`; [`vault_id_of`];
//! [`PURPOSE_ACT_SIGNATURE`].
//!
//! The convention for every notion that keeps a rule of its own kinds of signed act:
//! `pub const ACT_KINDS: &[Name]`, a type `<Notion>Part` (its part of the folded state) and
//! `pub fn fold_act(part: &mut <Notion>Part, act: &SignedAct, <values handed down>) ->
//! Result<(), Refusal>`. The Gate calls it in the frame's order; a rule takes values, never a
//! handle (step 2, 4.1 rule 2).
//!
//! The modules:
//! - [`log`]: the log as rows (the signed acts, the heads, each signer's last number, the acts
//!   held aside, the verdicts) and the frame's checks, as moves that answer with a batch;
//! - [`order`]: the order of the fold and the ancestry of the log;
//! - [`part`]: Vault's own kinds ([`ACT_KINDS`]), [`VaultPart`], [`fold_frame`], [`fold_act`];
//! - [`start`]: Vault's share of the three starts (step 2, 4.5);
//! - [`checkpoint`]: the container of a checkpoint and the checks of a joining machine;
//! - [`end`]: the whole vault deleted or erased;
//! - [`life`]: step 3's table 1.4 as `Life` statics, and [`INVARIANTS`].

pub mod checkpoint;
pub mod end;
mod layout_before_actor;
pub mod life;
pub mod log;
pub mod order;
pub mod part;
pub mod start;

pub use life::INVARIANTS;
pub use log::{Appended, Arrival, HeldAside, HeldReason, Verdict, append, append_many};
pub use order::{Ancestry, Order, fold_order, refold_from};
pub use part::{ACT_KINDS, Handed, RootKey, RootedBy, VaultPart, VaultRule, end_spares_root, fold_act, fold_frame, fold_pins_offered, keys_offered, offered_pins, take_pins_at_binding, take_pins_beside, vouch_for_offer};

use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_rows::act::{ActParts, ParentRef, VaultRef};
use core_rows::scope::Moment;
use core_secret::{KeyHandle, Keystore, PublicKey, Signature, SignatureUse, SignatureVerdict, SignerKeys};
use serde::{Deserialize, Serialize};

core_base::typed_id!(
    /// The id of one signed act: the fingerprint of its canonical bytes.
    pub ActId, "vault.signed_act"
);
core_base::typed_id!(
    /// The id of a vault: the fingerprint of its first signed act (identity hub `#vault-id`).
    pub VaultId, "vault.id"
);

/// The purpose under which a signed act is signed.
pub const PURPOSE_ACT_SIGNATURE: Purpose = Purpose::new("vault.act_signature");
/// The purpose of the format-2 proof inside a [`part::SignerPinned`].
pub const PURPOSE_SIGNER_PINNED: Purpose = Purpose::new("vault.signer_pinned");

/// The bytes the proof of a [`part::SignerPinned`] signs: the vault and every key pinned, so a proof is of one vault.
pub fn signer_pinned_message(vault: VaultId, keys: &SignerKeys) -> Vec<u8> {
    postcard::to_allocvec(&(vault, keys.classical, &keys.hash_based, &keys.lattice)).expect("the keys pinned encode")
}

/// The payload of the act that pins a key's post-quantum keys: the root's in a vault rooted before format 2, or a
/// key's offer before the act that binds it ([`part::fold_pins_offered`]): the keys made from the kept seed of `key`
/// and their proof. The act itself is then signed in format 1 ([`SignedAct::sign`]).
/// `None` when the key is not kept here.
pub fn signer_pinned(keystore: &Keystore, key: &KeyHandle, vault: VaultId) -> Option<part::SignerPinned> {
    let keys = keystore.signer_keys(key)?;
    let proof = keystore.sign_for_use(key, SignatureUse::Root, PURPOSE_SIGNER_PINNED, &signer_pinned_message(vault, &keys))?;
    Some(part::SignerPinned { pins: part::PostQuantumPins::of(&keys)?, proof })
}

/// Whether `pinned` holds keys its `classical` key proved for `vault`: its proof is that key's dual signature under the
/// root's rule over the vault and the keys ([`signer_pinned_message`]). The one check of every pin an act carries for
/// a key other than the act's own first act ([`part::SignerPinned`], [`part::PinnedRootHandedOn`]).
pub(crate) fn pins_proved(vault: VaultId, classical: PublicKey, pinned: &part::SignerPinned) -> bool {
    let keys = pinned.pins.with(classical);
    keys.well_formed() && core_secret::verify_verdict(&keys, PURPOSE_SIGNER_PINNED, &signer_pinned_message(vault, &keys), &pinned.proof).meets(core_secret::rule_of(SignatureUse::Root))
}

/// What is signed in a signed act.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActBody {
    /// The vault this act belongs to. `None` only in the first signed act, whose fingerprint IS
    /// the vault's id.
    pub vault: Option<VaultId>,
    /// The kind of act: a registered name, declared by the notion the kind is about.
    pub kind: Name,
    /// The payload, in the form its kind declares. The frame does not read it. One binary in the stored form; the
    /// postcard bytes the act is signed over are the same as a plain list's (a length, then the bytes).
    #[serde(with = "core_rows::form::bytes")]
    pub payload: Vec<u8>,
    /// The key that signs.
    pub signer: PublicKey,
    /// This signer's sequence number: 1 for its first act, then one more each time.
    pub seq: u64,
    /// The acts this one was written after (the heads the signer had seen).
    pub parents: Vec<ActId>,
    /// The authority clock at signing.
    pub at: Moment,
    /// The person this act is made for, when it names one beside the signer (card T23: "every act names its
    /// actor"). `None`: the act is its signer's own. The frame carries it under the signature and judges nothing:
    /// whether the signer proves that person is People's one answer (`core_people::whom_signer_proves`).
    pub actor: Option<Id>,
}

impl ActBody {
    /// The bytes that are signed and named by the act's id. An act that names no actor signs the bytes the frame
    /// had before it could name one (the last entry is left out), so no such act's id or signature changed.
    fn canonical(&self) -> Vec<u8> {
        let mut bytes = postcard::to_allocvec(self).expect("an act body encodes");
        if self.actor.is_none() {
            bytes.pop();
        }
        bytes
    }
}

/// One signed act of the vault's authority log, in the frame every kind shares.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignedAct {
    pub body: ActBody,
    pub signature: Signature,
}

/// An act as a row of the log keeps it (`core_rows::form`): the frame's fields by name, with `actor` left out when
/// the act names none. A row written before the frame could name an actor reads back, and an act that names no actor
/// is stored as it always was. For a field of a stored form that holds an act: `#[serde(with = "core_vault::stored::Act")]`,
/// or `stored::opt` for an act or none. The act's own positional copy (postcard) always writes the entry, since a
/// positional copy cannot leave one out and be read back. It changes no signed byte and judges nothing.
pub mod stored {
    use super::*;

    #[derive(Serialize, Deserialize)]
    #[serde(remote = "ActBody")]
    struct Body {
        vault: Option<VaultId>,
        kind: Name,
        #[serde(with = "core_rows::form::bytes")]
        payload: Vec<u8>,
        signer: PublicKey,
        seq: u64,
        parents: Vec<ActId>,
        at: Moment,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        actor: Option<Id>,
    }

    #[derive(Serialize, Deserialize)]
    #[serde(remote = "SignedAct")]
    pub struct Act {
        #[serde(with = "Body")]
        body: ActBody,
        signature: Signature,
    }

    /// One act as the whole body of a row, as it is read back.
    #[derive(Serialize, Deserialize)]
    #[serde(transparent)]
    pub(crate) struct Row(#[serde(with = "Act")] pub(crate) SignedAct);

    /// The same body to write, from a borrowed act: storing an act copies none of it.
    pub(crate) struct RowOf<'a>(pub(crate) &'a SignedAct);

    impl Serialize for RowOf<'_> {
        fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
            Act::serialize(self.0, to)
        }
    }

    /// The same form for a field that holds an act or none.
    pub mod opt {
        use super::{Row, RowOf, SignedAct};
        use serde::{Deserialize, Deserializer, Serialize, Serializer};

        pub fn serialize<S: Serializer>(act: &Option<SignedAct>, to: S) -> Result<S::Ok, S::Error> {
            act.as_ref().map(RowOf).serialize(to)
        }
        pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<Option<SignedAct>, D::Error> {
            Ok(Option::<Row>::deserialize(from)?.map(|row| row.0))
        }
    }
}

impl SignedAct {
    /// Signs a body with a key the keystore holds. `None` when the key is not there, or is not
    /// the body's signer.
    pub fn sign(body: ActBody, keystore: &Keystore, key: &KeyHandle) -> Option<SignedAct> {
        if keystore.public(key)? != body.signer {
            return None;
        }
        let signature = keystore.sign(key, PURPOSE_ACT_SIGNATURE, &body.canonical())?;
        Some(SignedAct { body, signature })
    }

    /// Signs a body as [`Self::sign`] does, in the format the rule of `use_of` writes (the switch's piece 11;
    /// `core_secret::SIGNATURE_RULES`): a root act and an act on the policy key in format 2, Ed25519 + SLH-DSA.
    /// A format-2 act is judged by [`Self::verify_verdict`] against the signer's pinned keys; [`Self::verify`], which
    /// holds the classical key alone, does not count it, so no fold is handed one before its signer's pins are.
    pub fn sign_for_use(body: ActBody, keystore: &Keystore, key: &KeyHandle, use_of: SignatureUse) -> Option<SignedAct> {
        if keystore.public(key)? != body.signer {
            return None;
        }
        let signature = keystore.sign_for_use(key, use_of, PURPOSE_ACT_SIGNATURE, &body.canonical())?;
        Some(SignedAct { body, signature })
    }

    /// What the act's signature is against the signer's PINNED keys: a legacy, classical-only mark (format 1), the
    /// dual record that signed it (format 2), or refused, also when the pinned classical key is not the body's
    /// signer. Says nothing about standing; reaches no row.
    pub fn verify_verdict(&self, pinned: &SignerKeys) -> SignatureVerdict {
        if pinned.classical != self.body.signer {
            return SignatureVerdict::Refused;
        }
        core_secret::verify_verdict(pinned, PURPOSE_ACT_SIGNATURE, &self.body.canonical(), &self.signature)
    }

    /// The act's id: the same on every machine.
    pub fn id(&self) -> ActId {
        let sig = postcard::to_allocvec(&self.signature).expect("a signature encodes");
        ActId::of(&[&self.body.canonical(), &sig])
    }

    /// True when the signature is the signer's over this body, by what the act itself carries: a first act that pins
    /// keys as a dual signature under them, any other act by the classical key alone ([`Self::counts`] with no pins).
    /// Says nothing about standing.
    pub fn verify(&self) -> bool {
        self.counts(None)
    }

    /// Card T1: this act as `core_rows`' one plain value, for every notion's `FoldRule`. `None` unless the signature
    /// is the signer's over the body: only Vault's verification hands an act on.
    pub fn parts(&self) -> Option<ActParts> {
        self.verify().then(|| self.parts_as_framed())
    }

    /// Whether the frame counts this act's signature. A first act that pins keys ([`Self::own_pins`]) counts only as
    /// a dual signature under them that meets the root's rule: no pin stands unproven. Any other act counts against
    /// `pinned`, its signer's pinned keys, when there are any (format 1 as a legacy mark, format 2 by every part),
    /// else against the classical key alone (format 1).
    pub fn counts(&self, pinned: Option<&SignerKeys>) -> bool {
        match (self.own_pins(), pinned) {
            (Some(own), _) => self.verify_verdict(&own).meets(core_secret::rule_of(SignatureUse::Root)),
            (None, Some(keys)) => self.verify_verdict(keys) != SignatureVerdict::Refused,
            (None, None) => core_secret::verify(&self.body.signer, PURPOSE_ACT_SIGNATURE, &self.body.canonical(), &self.signature),
        }
    }

    /// Whether the classical part of this act's format-2 signature is its signer's: the one part a log can check before
    /// it holds the signer's pins ([`core_secret::classical_part_verifies`]). Never a verdict: the act counts only by
    /// [`Self::counts`].
    pub fn classical_part_verifies(&self) -> bool {
        core_secret::classical_part_verifies(&self.body.signer, PURPOSE_ACT_SIGNATURE, &self.body.canonical(), &self.signature)
    }

    /// Whether this act counts among the acts of a vault whose first act is `first`: by the pins `first` carries
    /// when this act is that act's signer's ([`Self::counts`]). For a reader that holds the acts and not the log (an
    /// archive brought in); the log's own frame asks [`log::counts_in_log`].
    pub fn counts_after(&self, first: Option<&SignedAct>) -> bool {
        self.counts(first.and_then(SignedAct::own_pins).filter(|pins| pins.classical == self.body.signer).as_ref())
    }

    /// The keys a first act made since format 2 pins for its own signer ([`part::PinnedFirstAct`]): the vault's id is
    /// the act's fingerprint, so the pins are the vault's from its first act on. `None` for any other act.
    pub fn own_pins(&self) -> Option<SignerKeys> {
        let first = self.body.vault.is_none() && self.body.kind == part::KIND_FIRST_ACT;
        first.then(|| self.read::<part::PinnedFirstAct>()).flatten().map(|pinned| pinned.pins.with(self.body.signer)).filter(SignerKeys::well_formed)
    }

    /// The post-quantum keys this act proves, with the key they are of: a first act's own pins, a
    /// [`part::SignerPinned`]'s for its signer, a [`part::PinnedRootHandedOn`]'s for the incoming root, each by that
    /// key's own dual signature over the vault ([`pins_proved`]). For an act its frame counted; says nothing about
    /// standing (the fold judges who may pin): a pin proves only whose keys these are.
    pub fn pins_carried(&self) -> Option<(PublicKey, part::PostQuantumPins)> {
        if let Some(own) = self.own_pins() {
            return Some((self.body.signer, part::PostQuantumPins::of(&own)?));
        }
        let vault = self.body.vault?;
        if self.body.kind == part::KIND_SIGNER_PINNED {
            let (key, pinned) = part::offered_pins(self)?;
            pins_proved(vault, key, &pinned).then_some((key, pinned.pins))
        } else if self.body.kind == part::KIND_ROOT_HANDED_ON {
            let handed: part::PinnedRootHandedOn = self.read()?;
            pins_proved(vault, handed.handed.to, &handed.pinned).then_some((handed.handed.to, handed.pinned.pins))
        } else {
            None
        }
    }

    /// The parts of an act the frame has verified already (`log::append`, `part::fold_frame`).
    pub(crate) fn parts_as_framed(&self) -> ActParts {
        ActParts {
            id: self.id().0,
            vault: self.body.vault.map(|v| VaultRef(v.0)),
            kind: self.body.kind.clone(),
            signer: self.body.signer.id(),
            seq: self.body.seq,
            parents: self.body.parents.iter().map(|p| ParentRef(p.0)).collect(),
            at: self.body.at,
            payload: self.body.payload.clone(),
        }
    }

    /// Reads the payload as a value of the kind's declared form.
    pub fn read<T: for<'a> Deserialize<'a>>(&self) -> Option<T> {
        postcard::from_bytes(&self.body.payload).ok()
    }
}

/// Whether every act of `acts`, in the order of the log they came from, counts as the log's frame counts it: a
/// format-2 act by the pins an act before it proved for its signer ([`SignedAct::pins_carried`]; a pin is never
/// replaced). For a reader that holds the acts and not the log (an archive brought in).
pub fn count_in_order(acts: &[SignedAct]) -> bool {
    let mut pins: std::collections::BTreeMap<PublicKey, SignerKeys> = std::collections::BTreeMap::new();
    acts.iter().all(|act| {
        let counts = act.counts(pins.get(&act.body.signer));
        if let Some((key, carried)) = act.pins_carried().filter(|_| counts) {
            pins.entry(key).or_insert_with(|| carried.with(key));
        }
        counts
    })
}

/// The id of the vault that `first` roots: the fingerprint of the first signed act.
pub fn vault_id_of(first: &SignedAct) -> VaultId {
    vault_id_of_first(&first.id())
}

/// The id of the vault whose first signed act has the id `first` (one derivation for the frame and the fold).
pub fn vault_id_of_first(first: &ActId) -> VaultId {
    VaultId::of(&[&first.0.to_stored()])
}

/// The words a refusal of the Vault can end in.
pub mod words {
    use core_base::register::Name;
    pub const BAD_SIGNATURE: Name = Name::new("vault.bad_signature");
    pub const PARENTS_NOT_CANONICAL: Name = Name::new("vault.parents_not_canonical");
    pub const VAULT_MISSING: Name = Name::new("vault.vault_missing");
    pub const WRONG_VAULT: Name = Name::new("vault.wrong_vault");
    pub const FIRST_ACT_MALFORMED: Name = Name::new("vault.first_act_malformed");
    pub const SECOND_FIRST_ACT: Name = Name::new("vault.second_first_act");
    pub const FIRST_ACT_NOT_PINNED: Name = Name::new("vault.first_act_not_pinned");
    pub const NOT_ROOTED: Name = Name::new("vault.not_rooted");
    pub const NO_PARENTS: Name = Name::new("vault.no_parents");
    pub const SEQUENCE_REUSED: Name = Name::new("vault.sequence_reused");
    pub const SEQUENCE_GAP: Name = Name::new("vault.sequence_gap");
    pub const SEQUENCE_OFF_CHAIN: Name = Name::new("vault.sequence_off_chain");
    pub const ALREADY_IN_LOG: Name = Name::new("vault.already_in_log");
    pub const KEY_NOT_HERE: Name = Name::new("vault.key_not_here");
    pub const PAYLOAD_UNREADABLE: Name = Name::new("vault.payload_unreadable");
    pub const NOT_VAULT_KIND: Name = Name::new("vault.not_vault_kind");
    pub const NOT_THE_ROOT: Name = Name::new("vault.not_the_root");
    pub const NOT_ON_ROOT_CHAIN: Name = Name::new("vault.not_on_root_chain");
    pub const NOT_THE_ANCHOR: Name = Name::new("vault.not_the_anchor");
    pub const APPOINTMENT_NOT_HERE: Name = Name::new("vault.appointment_not_here");
    pub const JOIN_MALFORMED: Name = Name::new("vault.join_malformed");
    pub const CHECKPOINT_NOT_PINNED: Name = Name::new("vault.checkpoint_not_pinned");
    pub const CHECKPOINT_CONTENT: Name = Name::new("vault.checkpoint_content");
    pub const CHECKPOINT_QUORUM: Name = Name::new("vault.checkpoint_quorum");
    pub const NO_END_ASKED: Name = Name::new("vault.no_end_asked");
    pub const WAIT_NOT_OVER: Name = Name::new("vault.wait_not_over");
    pub const ROOT_STAYS: Name = Name::new("vault.root_stays");
    pub const END_UNREADABLE: Name = Name::new("vault.end_unreadable");
    pub const DELETED: Name = Name::new("vault.deleted");
    pub const NO_ROOT_WAY: Name = Name::new("vault.no_root_way");
    pub const SIGNER_ALREADY_PINNED: Name = Name::new("vault.signer_already_pinned");
    /// A key that is not the root pins its keys only BEFORE the act that binds it, which builds on the pin: never after.
    pub const PIN_NOT_AT_ENROLMENT: Name = Name::new("vault.pin_not_at_enrolment");
    /// The Gate's door: an Owner's key is bound while line 2 of the signature policy stands only once the device that
    /// keeps it offered its pins (a key from a build before pins is told to pin first).
    pub const PIN_FIRST: Name = Name::new("vault.pin_first");
    /// A root whose keys are pinned hands over only by its dual signature, naming the incoming root's proved pins.
    pub const ROOT_HAND_OVER_UNPROVEN: Name = Name::new("vault.root_hand_over_unproven");
    /// A proof was asked for an act whose kind ends no standing (card T2).
    pub const NOT_AN_END: Name = Name::new("vault.not_an_end");
}

/// Every word a refusal of the Vault can end in.
pub fn words() -> Vec<Name> {
    use words::*;
    vec![
        BAD_SIGNATURE, PARENTS_NOT_CANONICAL, VAULT_MISSING, WRONG_VAULT, FIRST_ACT_MALFORMED, SECOND_FIRST_ACT,
        FIRST_ACT_NOT_PINNED, NOT_ROOTED, NO_PARENTS, SEQUENCE_REUSED, SEQUENCE_GAP, SEQUENCE_OFF_CHAIN, ALREADY_IN_LOG,
        KEY_NOT_HERE, PAYLOAD_UNREADABLE, NOT_VAULT_KIND, NOT_THE_ROOT, NOT_ON_ROOT_CHAIN, NOT_THE_ANCHOR,
        APPOINTMENT_NOT_HERE, JOIN_MALFORMED, CHECKPOINT_NOT_PINNED, CHECKPOINT_CONTENT, CHECKPOINT_QUORUM,
        NO_END_ASKED, WAIT_NOT_OVER, ROOT_STAYS, END_UNREADABLE, DELETED, NO_ROOT_WAY, NOT_AN_END, SIGNER_ALREADY_PINNED,
        ROOT_HAND_OVER_UNPROVEN, PIN_NOT_AT_ENROLMENT, PIN_FIRST,
    ]
}

/// Every purpose Vault declares, for `core_base::fingerprint::check_purposes_distinct` at `open`.
pub fn purposes() -> Vec<Purpose> {
    vec![
        ActId::PURPOSE,
        VaultId::PURPOSE,
        PURPOSE_ACT_SIGNATURE,
        PURPOSE_SIGNER_PINNED,
        log::PURPOSE_LOG_PLACE,
        checkpoint::CheckpointId::PURPOSE,
        checkpoint::PURPOSE_CHECKPOINT_ATTESTATION,
        checkpoint::PURPOSE_CHECKPOINT_COVERED,
        checkpoint::PURPOSE_CHECKPOINT_IMAGE,
    ]
}

/// Vault's kinds of row, with how each travels and what a restore does with it.
pub fn kinds() -> Vec<core_rows::store::KindDecl> {
    use core_rows::store::{KindDecl, OverLive, Shape};
    let derived = |kind: Name, table: Name, reason: &str| {
        let mut k = KindDecl::new(kind, table, Shape::Table).stays_on_one_machine(reason);
        k.over_live = OverLive::NotImaged;
        k
    };
    // VA-8: a restore never rolls back who may do what; the live log stands, and an act the image
    // holds and the live log lacks comes in through `log::append`, never as a raw row.
    // TRIAL[vault-12]: `OverLive` has no "union" for an append-only log; `Live` is the nearest.
    let mut act = KindDecl::new(log::KIND_SIGNED_ACT, log::TABLE_ACT, Shape::Record);
    act.over_live = OverLive::Live;
    let mut end = KindDecl::new(end::KIND_END, end::TABLE_END, Shape::Table);
    end.over_live = OverLive::Live;
    vec![
        act,
        derived(log::KIND_HEAD, log::TABLE_HEAD, "this machine's heads, made again from the acts it holds"),
        derived(log::KIND_SIGNER_SEQ, log::TABLE_SIGNER_SEQ, "made again from the acts this machine holds"),
        derived(log::KIND_SIGNER_PINS, log::TABLE_SIGNER_PINS, "made again from the acts this machine holds"),
        derived(log::KIND_IDENTITY, log::TABLE_IDENTITY, "made again from the first act, or from the pin of this machine's pairing"),
        derived(log::KIND_HELD_ASIDE, log::TABLE_HELD, "an act held aside is not in the log; the machine that sent it sends it again"),
        derived(log::KIND_HELD_WAIT, log::TABLE_HELD_WAIT, "an index of the acts held aside here"),
        derived(log::KIND_VERDICT, log::TABLE_VERDICT, "each machine folds for itself; a peer's verdict is never believed"),
        end,
    ]
}

#[cfg(test)]
mod tests_frame;
#[cfg(test)]
mod tests_stored_act;
#[cfg(test)]
mod tests_signature_format;

#[cfg(test)]
mod tests {
    use super::*;

    const KIND: Name = Name::new("vault.test");

    fn body(ks: &Keystore, h: &KeyHandle) -> ActBody {
        ActBody {
            vault: None,
            kind: KIND,
            payload: postcard::to_allocvec(&7u32).unwrap(),
            signer: ks.public(h).unwrap(),
            seq: 1,
            parents: vec![],
            at: Moment(5),
            actor: None,
        }
    }

    #[test]
    fn a_signed_act_verifies_and_a_changed_one_does_not() {
        let mut ks = Keystore::in_memory();
        let h = ks.generate();
        let act = SignedAct::sign(body(&ks, &h), &ks, &h).unwrap();
        assert!(act.verify());
        assert_eq!(act.read::<u32>(), Some(7));
        let mut forged = act.clone();
        forged.body.seq = 2;
        assert!(!forged.verify());
        assert_ne!(forged.id(), act.id());
        assert_eq!(vault_id_of(&act), vault_id_of(&act.clone()));
    }

    /// Card T23: the actor an act names is under the signature and in the act's id; an act that names none has
    /// the id it had before the frame could name one; the stored row and a positional copy keep the actor.
    #[test]
    fn the_actor_an_act_names_is_signed_and_kept() {
        let mut ks = Keystore::in_memory();
        let h = ks.generate();
        let own = SignedAct::sign(body(&ks, &h), &ks, &h).unwrap();
        let actor = Id::of(Purpose::new("vault.test_actor"), &[b"a person"]);
        let made_for = SignedAct::sign(ActBody { actor: Some(actor), ..body(&ks, &h) }, &ks, &h).unwrap();
        assert!(made_for.verify());
        assert_ne!(made_for.id(), own.id());
        // The actor cannot be added, taken away or changed after signing.
        for other in [None, Some(Id::of(Purpose::new("vault.test_actor"), &[b"another"]))] {
            let mut forged = made_for.clone();
            forged.body.actor = other;
            assert!(!forged.verify());
        }
        let mut claimed = own.clone();
        claimed.body.actor = Some(actor);
        assert!(!claimed.verify());
        // No two frames sign the same bytes: the frame without an actor is a strict prefix of the frame with one.
        let (bare, named) = (own.body.canonical(), made_for.body.canonical());
        assert!(named.len() > bare.len() && named.starts_with(&bare));
        // Both forms an act is kept in give the actor back.
        for act in [&own, &made_for] {
            assert_eq!(core_rows::form::decode::<SignedAct>(&core_rows::form::encode(act).unwrap()).ok().as_ref(), Some(act));
            assert_eq!(postcard::from_bytes::<SignedAct>(&postcard::to_allocvec(act).unwrap()).ok().as_ref(), Some(act));
        }
    }

    #[test]
    fn a_key_signs_only_as_itself() {
        let mut ks = Keystore::in_memory();
        let h = ks.generate();
        let other = ks.generate();
        assert!(SignedAct::sign(body(&ks, &h), &ks, &other).is_none());
    }
}
