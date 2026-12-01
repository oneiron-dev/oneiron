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

/// The purpose under which a caller's key signs a challenge.
pub const PURPOSE_CALLER_PROOF: Purpose = Purpose::new("people.caller_proof");
/// The purpose under which our host signs that a person signed in, for one challenge.
pub const PURPOSE_SIGN_IN_VOUCH: Purpose = Purpose::new("people.sign_in_vouch");
/// The purpose under which the kit's second key signs a challenge beside the authority key.
pub const PURPOSE_KIT_CALLER: Purpose = Purpose::new("people.kit_caller_proof");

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
    /// The bytes a caller's key signs.
    pub fn message(&self) -> Vec<u8> {
        postcard::to_allocvec(self).expect("a challenge encodes")
    }
    /// The bytes our host signs to vouch that `person` signed in, for this challenge.
    pub fn sign_in_message(&self, person: PersonId) -> Vec<u8> {
        postcard::to_allocvec(&(self, person)).expect("a sign-in vouch encodes")
    }
}

/// What a caller presents.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Presented {
    /// A signature over the challenge by a key.
    Key { key: PublicKey, signature: Signature },
    /// The printed kit (card T24): the recovery root's authority key signs the challenge, and
    /// the kit's second key signs it too, under [`PURPOSE_KIT_CALLER`]. Only the kit's seed makes
    /// the second signature; the recovery box cannot.
    Kit { key: PublicKey, signature: Signature, second: Signature },
    /// A sign-in vouched for by our host: our host's key signs that `person` signed in (start B).
    SignIn { person: PersonId, vouch: Signature },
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

/// Proves a caller against People's part as the Gate holds it now.
pub fn prove(part: &PeoplePart, rooting: &Rooting, challenge: &Challenge, presented: &Presented) -> Result<Proved, Refusal> {
    match presented {
        Presented::Key { key, signature } => {
            if !core_secret::verify(key, PURPOSE_CALLER_PROOF, &challenge.message(), signature) {
                return Err(Refusal::new(words::BAD_PROOF, "the signature over the challenge does not verify"));
            }
            let person = part
                .person_of_key(key)
                .ok_or_else(|| Refusal::new(words::KEY_NOT_BOUND, "the key speaks for nobody who is in"))?;
            let rec = part.key_record(key);
            let class = rec.map_or(KeyClass::Device, |r| r.class);
            let limited = rec.is_some_and(|r| r.limited);
            // Card T24: one signature by a recovery root's authority key is what the recovery box
            // released after the sign-in and the PIN. The data and ordinary use come back at once;
            // it never counts for owning, and never where a key of the person's own is asked for.
            if part.recovery_root_holder(key).is_some() {
                return Ok(Proved { person, kind: ProofKind::Key { key: *key, class }, strength: Strength::HostWord, owner_grade: false });
            }
            Ok(Proved {
                person,
                kind: ProofKind::Key { key: *key, class },
                strength: if limited { Strength::LimitedKey } else { Strength::Key },
                owner_grade: rec.is_some_and(|r| r.owner_grade),
            })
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
        Presented::SignIn { person, vouch } => {
            let Rooting::Hosted { host } = rooting else {
                return Err(Refusal::new(words::NOT_HOSTED, "a sign-in vouches only on our host"));
            };
            if !core_secret::verify(host, PURPOSE_SIGN_IN_VOUCH, &challenge.sign_in_message(*person), vouch) {
                return Err(Refusal::new(words::BAD_PROOF, "our host's vouch does not verify"));
            }
            if !part.is_in(person) {
                return Err(Refusal::new(words::PERSON_NOT_IN, "the signed-in person is not in"));
            }
            // PE-12: our host's word proves the first Owner, and a person whose record binds an account at this machine.
            let first = part.first_person() == Some(*person);
            if !first && part.account_of(person).is_none_or(|a| a.machine != challenge.machine) {
                return Err(Refusal::new(words::NOT_SIGNED_IN_HERE, "the person's record binds no account at this machine"));
            }
            // The sign-in proves for use. It vouches for owning only for the first Owner, and only while the vault asks for no owner key (PE-7).
            Ok(Proved { person: *person, kind: ProofKind::SignIn, strength: Strength::HostWord, owner_grade: first && !part.owner_key_required() })
        }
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
