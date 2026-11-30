//! Whom a signer proves (card T23): the ONE answer of People that every notion reads.
//!
//! Every signed act has one signer. Whether that signer speaks for a person, and for which one,
//! is People's to say and nobody else's: Grant (whose power is judged), Machine (whose machine
//! it is) and Project (whose revision it is) read [`whom_signer_proves`] and keep no rule of
//! their own. The answer is over KEYS: a key that stood at the act's parents proves its person.
//! One case of the accepted pages is kept beside it: on our host, while the vault holds no owner
//! key, our host's key carries the first Owner's own sign-in (ARCH-0096 1.1, "owning rides
//! sign-in" before the first owner key).
//!
//! What it never says: that a role proves anyone; that a machine's word proves a member. A rented
//! node's key, or another member's machine, proves nobody.
// CHOICE[T23]: one door for humans and agents. A signer proves a person by a key of that person's own; our host's word stands only for the first Owner's sign-in while the vault holds no owner key.

use crate::acts::{KeyClass, Rooting};
use crate::{PeoplePart, PersonId};
use core_secret::PublicKey;
use core_vault::{ActBody, ActId, Ancestry};

/// How the signer proves the person.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProvedBy {
    /// A key bound to the person, standing at the act's parents.
    Key { class: KeyClass, owner_grade: bool, limited: bool },
    /// The person's printed kit: their recovery root's authority key with the seed's second
    /// signature. It signs as an owner key (card T24).
    Kit { owner_grade: bool },
    /// Our host's key, for the first Owner's own sign-in, while the vault holds no owner key.
    FirstOwnerSignIn,
    // OPEN[T23-hosted-sign-in]: waits for the owner. On a vault that we host, may a member who only signs in, with no key of their own, act on our host's word (for everything their Grant covers; for use only; not at all)? Nothing constructs this variant; his answer is one change, in `whom_signer_proves`.
    /// A member's sign-in at a machine that may sign people in. Not built.
    HostedSignIn,
}

/// The answer: the person, and how the signer proves them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SignerProves {
    pub person: PersonId,
    pub by: ProvedBy,
}

impl SignerProves {
    /// True when the proof may carry owner-grade acts, if Grant says the person is an Owner.
    pub fn owner_grade(&self) -> bool {
        match self.by {
            ProvedBy::Key { owner_grade, limited, .. } => owner_grade && !limited,
            ProvedBy::Kit { owner_grade } => owner_grade,
            ProvedBy::FirstOwnerSignIn => true,
            ProvedBy::HostedSignIn => false,
        }
    }
}

/// Where the question is asked: at the parents of a signed act, or of the part as it stands (for
/// what is not an act of the log, as a project's revision).
#[derive(Clone, Copy, Debug)]
pub enum At<'a> {
    Parents { parents: &'a [ActId], ancestry: &'a Ancestry },
    Now,
}

/// The signer of one act, as values: its key, whether the act shows the kit's second signature
/// ([`PeoplePart::signed_by_kit`]), and where it was signed.
#[derive(Clone, Copy, Debug)]
pub struct SignerSeen<'a> {
    pub key: PublicKey,
    pub kit_second: bool,
    pub at: At<'a>,
}

impl<'a> SignerSeen<'a> {
    /// The signer of a signed act of any notion's kind.
    pub fn of(part: &PeoplePart, body: &'a ActBody, ancestry: &'a Ancestry) -> SignerSeen<'a> {
        SignerSeen { key: body.signer, kit_second: part.signed_by_kit(body), at: At::Parents { parents: &body.parents, ancestry } }
    }
}

/// WHOM DOES THIS SIGNER PROVE, AT THESE PARENTS. `None`: nobody, and the act counts for nothing
/// on any person's power.
///
/// - A key bound to a person who is in, standing at the parents, proves that person.
/// - A recovery root's authority key proves its person only with the kit's second signature.
///   Alone it is what the recovery box releases, and proves nobody: it enrols nothing, removes
///   nothing and gives nothing (card T24). People's own rule for the opening of a hold reads the
///   recovery root itself.
/// - Our host's key proves the first Owner, while that person is in and the vault holds no owner
///   key (PE-7). Whether they are an Owner still is Grant's.
/// - Any other signer proves nobody: a machine that is not our host, a key enrolled on our host's
///   word and not yet bound by the person (PE-6), a removed key, a key of a person who is out.
pub fn whom_signer_proves(part: &PeoplePart, rooting: &Rooting, seen: &SignerSeen<'_>) -> Option<SignerProves> {
    let key = &seen.key;
    if let Some(person) = part.person_of_key(key) {
        // At an act's parents the key must have SPOKEN for its person: the act that bound it is
        // among them. A key our host enrolled proves nobody to an act that saw only its enrolment.
        if let At::Parents { parents, ancestry } = seen.at
            && !part.spoke_at(key, parents, ancestry)
        {
            return None;
        }
        let rec = part.key_record(key);
        let owner_grade = rec.is_some_and(|r| r.owner_grade);
        let is_root = part.recovery_root_holder(key).is_some();
        let by = match (is_root, seen.kit_second) {
            (true, true) => ProvedBy::Kit { owner_grade },
            (true, false) => return None,
            (false, _) => ProvedBy::Key { class: rec.map_or(KeyClass::Device, |r| r.class), owner_grade, limited: rec.is_some_and(|r| r.limited) },
        };
        return Some(SignerProves { person, by });
    }
    if rooting.is_host(key) && !part.owner_key_required() {
        let first = part.first_person().filter(|p| part.is_in(p))?;
        return Some(SignerProves { person: first, by: ProvedBy::FirstOwnerSignIn });
    }
    None
}
