//! The proof of a caller: one function, [`prove`], for every way in (DESIGN.md 3.2: "a proof is
//! worth something only if there is one way to make it").
//!
//! What it gives, [`Proved`], names the person, the kind of proof and its strength, and whether
//! it counts for owning. It does not name anyone the caller acts for: acting for someone is not
//! part of the proof (DESIGN.md 3.2, A2); the Grant and the check-in ladder work it out per act.
//! Whether the proved person is an Owner is Grant's: "is this an owner's proof" is Grant's
//! answer over [`Proved::owner_grade`] and its own rows (step 2, choice 17).
//!
//! The challenge is made by the Gate (its nonce is handed in) and spent there once; People only
//! checks what was signed over it.

use crate::acts::{KeyClass, Rooting};
use crate::{HowProved, PeoplePart, PersonId, words};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Refusal;
use core_rows::scope::Moment;
use core_secret::{PublicKey, Signature};
use core_vault::VaultId;
use serde::{Deserialize, Serialize};

/// The purpose under which a caller's key signs a challenge on a plain channel.
pub const PURPOSE_CALLER_PROOF: Purpose = Purpose::new("people.caller_proof");
/// The purpose under which a caller's key signs a challenge bound to a sealed TLS 1.3 channel.
pub const PURPOSE_SEALED_CALLER_PROOF: Purpose = Purpose::new("people.sealed_caller_proof");
/// The purpose under which our host signs that a person signed in, for one challenge.
pub const PURPOSE_SIGN_IN_VOUCH: Purpose = Purpose::new("people.sign_in_vouch");
/// The purpose under which the kit's second key signs a challenge beside the authority key.
pub const PURPOSE_KIT_CALLER: Purpose = Purpose::new("people.kit_caller_proof");

/// The purpose under which our host signs that a person logged in AGAIN ([`FreshLogin`]).
pub const PURPOSE_FRESH_LOGIN: Purpose = Purpose::new("people.fresh_login");

/// Our host's word that `person` logged in AGAIN at `at` (the password typed again, or the outside provider's login
/// done again): card T23-FIRST-KEY's fresh login, signed by the key that roots a hosted vault at that moment, for
/// one vault and the one machine whose Gate takes it. It proves a login moment and nothing more: no power, no owning, no session. Check-in's sudo mode takes
/// it once, within a short window after `at`; a session's ordinary sign-in ([`Presented::SignIn`],
/// [`Presented::Account`]) is no fresh login.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FreshLogin {
    pub person: PersonId,
    pub at: Moment,
    pub signature: Signature,
}

impl FreshLogin {
    /// The bytes our host signs under [`PURPOSE_FRESH_LOGIN`].
    pub fn message(vault: Option<VaultId>, machine: Id, person: PersonId, at: Moment) -> Vec<u8> {
        postcard::to_allocvec(&(vault, machine, person, at)).expect("a fresh login encodes")
    }
}

/// The moment of `login` when our host's key signed it for `person` in `vault` at `machine`; refused with [`words::BAD_PROOF`]
/// otherwise, and with [`words::NOT_HOSTED`] where no host roots the vault. How recent it is, and whether it was
/// used, is Check-in's judgement.
pub fn prove_fresh_login(rooting: &Rooting, vault: Option<VaultId>, machine: Id, person: PersonId, login: &FreshLogin) -> Result<Moment, Refusal> {
    let host = rooting.host()?;
    if login.person != person || !core_secret::verify(host, PURPOSE_FRESH_LOGIN, &FreshLogin::message(vault, machine, person, login.at), &login.signature) {
        return Err(Refusal::new(words::BAD_PROOF, "our host's word on a fresh login of this person does not verify"));
    }
    Ok(login.at)
}

/// A challenge the Gate hands out once.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Challenge {
    pub vault: Option<VaultId>,
    /// The machine that asks.
    pub machine: Id,
    /// Handed in by the Gate: no randomness below it.
    pub nonce: [u8; 32],
    pub at: Moment,
}

impl Challenge {
    /// The bytes a caller's key signs on a plain channel under [`PURPOSE_CALLER_PROOF`].
    pub fn message(&self) -> Vec<u8> {
        postcard::to_allocvec(self).expect("a challenge encodes")
    }
    /// The bytes a caller's key signs on a sealed TLS 1.3 channel under
    /// [`PURPOSE_SEALED_CALLER_PROOF`]: the Gate's challenge paired with that channel's RFC 9266
    /// `tls-exporter` channel binding, so a plain proof or a proof from another sealed channel
    /// never verifies here, and a sealed proof never verifies on a plain channel.
    pub fn sealed_message(&self, channel_binding: &[u8; 32]) -> Vec<u8> {
        postcard::to_allocvec(&(self, channel_binding)).expect("a sealed challenge encodes")
    }
    /// The bytes our host signs to vouch that `person` signed in, for this challenge, naming no
    /// account: read only for a person whose record binds none ([`Presented::SignIn`]).
    pub fn sign_in_message(&self, person: PersonId) -> Vec<u8> {
        postcard::to_allocvec(&(self, person)).expect("a sign-in vouch encodes")
    }
    /// The bytes our host signs to vouch that `person` signed in to the account `subject` at this
    /// machine, for this challenge (join line D16). `subject` is the machine's own opaque name for
    /// the account, the value [`crate::AccountBound::subject`] keeps: an id, so the vouch and the
    /// record are compared as they stand and no name a sign-in gave reaches the proof.
    pub fn account_sign_in_message(&self, person: PersonId, subject: &Id) -> Vec<u8> {
        postcard::to_allocvec(&(self, person, subject)).expect("a sign-in vouch encodes")
    }
}

/// What a caller presents.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Presented {
    /// A signature over the challenge by a key on a plain channel.
    Key { key: PublicKey, signature: Signature },
    /// A signature over the challenge and a TLS 1.3 RFC 9266 channel binding by a key, signed
    /// under [`PURPOSE_SEALED_CALLER_PROOF`] (standing caller) or
    /// [`crate::invitee::PURPOSE_SEALED_INVITEE_PROOF`] (invitee). Only a sealed TLS 1.3 channel
    /// supplies `channel_binding` from its own completed handshake.
    SealedKey { key: PublicKey, signature: Signature, channel_binding: [u8; 32] },
    /// The printed kit (card T24): the recovery root's authority key signs the challenge, and
    /// the kit's second key signs it too, under [`PURPOSE_KIT_CALLER`]. Only the kit's seed makes
    /// the second signature; the recovery box cannot.
    Kit { key: PublicKey, signature: Signature, second: Signature },
    /// A sign-in vouched for by our host, naming no account: our host's key signs that `person`
    /// signed in (start B). It proves only a person whose record binds no account: the first Owner.
    /// An invitee's host presents this form too, with the vouch of
    /// [`crate::invitee::prove_invitee_by_vouch`], which [`prove`] never takes.
    SignIn { person: PersonId, vouch: Signature },
    /// A sign-in to the account `subject` at this machine, vouched for by our host
    /// ([`Challenge::account_sign_in_message`]). It proves the person whose record binds that
    /// account, and nobody through another account of the same machine (join line D16). A MEMBER's
    /// form, never an invitee's: an invitee who accepts with `AcceptWith::Account` presents
    /// [`Presented::SignIn`] with the vouch of [`crate::invitee::prove_invitee_by_vouch`].
    Account { person: PersonId, subject: Id, vouch: Signature },
    /// The one owner of a vault with no root, on its one machine, as this host proves its own
    /// owner (start C). The host's own way (an account of the system, a local socket) is a host's.
    OneMachine,
}

/// The strength of a proof, weakest first. The Gate and Check-in ask for one with
/// [`Proved::at_least`]; a weaker one is refused, never taken in its place (VA-4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Strength {
    /// A host's word: our host for a signed-in person, or this host for its one owner.
    HostWord,
    /// A passkey, or a key only a passkey vouched for (PE-10).
    LimitedKey,
    /// A key bound to the person, with no limits.
    Key,
}

/// The kind of a proof.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProofKind {
    Key { key: PublicKey, class: KeyClass },
    SignIn,
    OneMachine,
}

/// A proved caller.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Proved {
    pub person: PersonId,
    pub kind: ProofKind,
    pub strength: Strength,
    /// The proof may carry owner-grade acts, if Grant says the person is an Owner: an owner-grade
    /// key; a sign-in while the vault does not ask for an owner key (PE-7); the one owner of a
    /// vault with no root.
    pub owner_grade: bool,
}

impl Proved {
    /// Refused when the proof is weaker than `wanted` (VA-4).
    pub fn at_least(&self, wanted: Strength) -> Result<(), Refusal> {
        if self.strength >= wanted {
            Ok(())
        } else {
            Err(Refusal::new(words::PROOF_TOO_WEAK, format!("this act asks for a proof of strength {wanted:?}")))
        }
    }
    /// HOW the caller was proved, as [`crate::SignerProves::how`] says it of a signed act. What the
    /// recovery box releases after a sign-in is the machine's word, not a key of the person's own.
    pub fn how(&self) -> HowProved {
        match (self.kind, self.strength) {
            (ProofKind::SignIn | ProofKind::OneMachine, _) | (ProofKind::Key { .. }, Strength::HostWord) => HowProved::MachineWord,
            (ProofKind::Key { class: KeyClass::RecoveryRoot, .. }, _) => HowProved::Kit,
            (ProofKind::Key { .. }, _) => HowProved::OwnKey,
        }
    }
    /// Refused when the proof does not count for owning (PE-7).
    pub fn owner_grade(&self) -> Result<(), Refusal> {
        if self.owner_grade {
            Ok(())
        } else {
            Err(Refusal::new(words::NOT_OWNER_GRADE, "this proof does not count for owning; an owner key is asked for"))
        }
    }
}

/// Resolves a verified caller key's current standing against People's part as the Gate holds it now.
pub fn resolve_key(part: &PeoplePart, key: &PublicKey) -> Result<Proved, Refusal> {
    let person = part.person_of_key(key).ok_or_else(|| {
        Refusal::new(words::KEY_NOT_BOUND, "the key speaks for nobody who is in")
    })?;
    let rec = part.key_record(key);
    let class = rec.map_or(KeyClass::Device, |r| r.class);
    let limited = rec.is_some_and(|r| r.limited);
    // Card T24: one signature by a recovery root's authority key is what the recovery box
    // released after the sign-in and the PIN. The data and ordinary use come back at once;
    // it never counts for owning, and never where a key of the person's own is asked for.
    if part.recovery_root_holder(key).is_some() {
        return Ok(Proved {
            person,
            kind: ProofKind::Key { key: *key, class },
            strength: Strength::HostWord,
            owner_grade: false,
        });
    }
    Ok(Proved {
        person,
        kind: ProofKind::Key { key: *key, class },
        strength: if limited { Strength::LimitedKey } else { Strength::Key },
        owner_grade: rec.is_some_and(|r| r.owner_grade),
    })
}

/// Proves a caller against People's part as the Gate holds it now.
pub fn prove(part: &PeoplePart, rooting: &Rooting, challenge: &Challenge, presented: &Presented) -> Result<Proved, Refusal> {
    match presented {
        Presented::Key { key, signature } => {
            if !core_secret::verify(key, PURPOSE_CALLER_PROOF, &challenge.message(), signature) {
                return Err(Refusal::new(words::BAD_PROOF, "the signature over the challenge does not verify"));
            }
            resolve_key(part, key)
        }
        Presented::SealedKey { key, signature, channel_binding } => {
            let msg = challenge.sealed_message(channel_binding);
            if !core_secret::verify(key, PURPOSE_SEALED_CALLER_PROOF, &msg, signature) {
                return Err(Refusal::new(
                    words::BAD_PROOF,
                    "the sealed signature over the challenge does not verify",
                ));
            }
            resolve_key(part, key)
        }
        Presented::Kit { key, signature, second } => {
            // The kit proves its owner as an owner key does: it lands at once (card T24). Both
            // signatures are over this challenge; the box's key alone never reaches this arm's answer.
            let root = part.recovery_root_holder(key).filter(|p| part.person_of_key(key) == Some(*p));
            let Some((person, anchor)) = root.and_then(|p| Some((p, part.kit_anchor_of(&p)?))) else {
                return Err(Refusal::new(words::KEY_NOT_BOUND, "the key is no live recovery root of a person who is in"));
            };
            let message = challenge.message();
            if !core_secret::verify(key, PURPOSE_CALLER_PROOF, &message, signature) || !core_secret::verify(&anchor, PURPOSE_KIT_CALLER, &message, second) {
                return Err(Refusal::new(words::BAD_PROOF, "the kit's two signatures over the challenge do not both verify"));
            }
            let owner_grade = part.key_record(key).is_some_and(|r| r.owner_grade);
            Ok(Proved { person, kind: ProofKind::Key { key: *key, class: KeyClass::RecoveryRoot }, strength: Strength::Key, owner_grade })
        }
        Presented::SignIn { person, vouch } => signed_in(part, rooting, challenge, *person, None, vouch),
        Presented::Account { person, subject, vouch } => signed_in(part, rooting, challenge, *person, Some(subject), vouch),
        Presented::OneMachine => {
            if *rooting != Rooting::None {
                return Err(Refusal::new(words::ROOTED, "a rooted vault takes no one-machine proof"));
            }
            let person = part
                .first_person()
                .filter(|p| part.is_in(p))
                .ok_or_else(|| Refusal::new(words::PERSON_NOT_IN, "the vault's one owner is not in"))?;
            Ok(Proved { person, kind: ProofKind::OneMachine, strength: Strength::HostWord, owner_grade: true })
        }
    }
}

/// A sign-in our host vouches for, naming the account's `subject` or none.
fn signed_in(part: &PeoplePart, rooting: &Rooting, challenge: &Challenge, person: PersonId, subject: Option<&Id>, vouch: &Signature) -> Result<Proved, Refusal> {
    let host = rooting.host()?;
    let message = subject.map_or_else(|| challenge.sign_in_message(person), |s| challenge.account_sign_in_message(person, s));
    if !core_secret::verify(host, PURPOSE_SIGN_IN_VOUCH, &message, vouch) {
        return Err(Refusal::new(words::BAD_PROOF, "our host's vouch does not verify"));
    }
    if !part.is_in(&person) {
        return Err(Refusal::new(words::PERSON_NOT_IN, "the signed-in person is not in"));
    }
    // PE-12: our host's word proves the first Owner, and a person whose record binds an account at this machine.
    let first = part.first_person() == Some(person);
    match part.account_of(&person).filter(|a| a.machine == challenge.machine) {
        // Join line D16: the vouch names the account the record binds, and no other of this machine.
        Some(bound) if subject != Some(&bound.subject) => {
            return Err(Refusal::new(words::OTHER_ACCOUNT, "our host's vouch names another account than the person's record binds at this machine, or none"));
        }
        Some(_) => {}
        // OPEN DOOR, not a promise: the first Owner's record binds no account, so the compare of
        // D16 is skipped for them, and a vouch that names ANY account of this machine, or none,
        // proves them. Closing it needs start B to bind the first Owner's account in its first act.
        None if first => {}
        None => return Err(Refusal::new(words::NOT_SIGNED_IN_HERE, "the person's record binds no account at this machine")),
    }
    // The sign-in proves for use. It vouches for owning only for the first Owner, and only while the vault asks for no owner key (PE-7).
    Ok(Proved { person, kind: ProofKind::SignIn, strength: Strength::HostWord, owner_grade: first && !part.owner_key_required() })
}
