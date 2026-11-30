//! Who must sign each of People's kinds of signed act, as data (second pass; walk 2.9,
//! verbs-b-10: "the Gate signs the draft with the lost device's key, People's fold wants the
//! recovery root"). The Gate signs a draft; it reads [`signer_of`] (or [`signer_for`], which also
//! reads the payload) to pick the key without knowing People's rules. The rules in
//! [`crate::acts`] stay the judgement: an act signed by anyone else counts for nothing.

use crate::acts::{
    ActDraft, Admitted, KIND_HUMAN_BINDING, KIND_INVITEE_ACCEPTED, KIND_KEY_ENROLLED, KIND_KEY_REMOVED,
    KIND_PERSON_ADMITTED, KIND_PERSON_PUT_OUT, KIND_RECOVERY_ROOT_SET, KIND_SIGN_IN_SWITCH, KIND_WAY_BACK_CANCELLED,
    KIND_WAY_BACK_HELD, KIND_WAY_BACK_LANDED, KeyRemoval,
};
use crate::PeoplePart;
use core_base::register::Name;

/// One kind of signer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Signer {
    /// A live key bound to the person who acts: the key the caller proved with. A rule may still
    /// refuse a passkey's limited key where PE-10 says so.
    ActingKey,
    /// A live, owner-grade key that is not limited, of the person who acts (PE-7, PE-10, PE-11).
    OwnerGradeKey,
    /// The recovery root's key of the person the act is about: the printed kit, or the recovery
    /// box's release after the sign-in and the recovery PIN.
    // TRIAL[people-20]: the kit and the box hold the same root key, so no fold can tell the box's release (which waits) from the kit (which does not): the wait rests on the box.
    RecoveryRoot,
    /// The vault's root key (Vault's): the owner's key in start A, our host's in start B.
    VaultRoot,
    /// Our host's key in a hosted vault, for a person who signed in, while the account vouches.
    OurHost,
    /// The key the payload names, signing for itself; it stands already (a human binding: the
    /// key was enrolled on our host's word).
    NamedKey,
    /// The key the payload brings in, signing its own first act: it has NO standing before this
    /// act, so the Gate's check of the signer's standing at the parents must let it through and
    /// leave the judgement to People's rule (the invitee's accept).
    NewKey,
    /// A machine of the vault (the landing of a wait, at `tick`).
    Machine,
}

/// Who must sign one of People's kinds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SignerWanted {
    /// The signer on the kind's ordinary path: the Gate signs with it unless the verb is one of the
    /// other paths `counted` names (the kit's way back in signs an enrolment with the recovery
    /// root; our host signs for a person who holds no key).
    pub ordinary: Signer,
    /// Every signer whose act the rule can count, the ordinary one first. Any other is refused.
    pub counted: &'static [Signer],
}

impl SignerWanted {
    pub fn admits(&self, signer: Signer) -> bool {
        self.counted.contains(&signer)
    }
    /// True when the kind's signer has no standing before the act ([`Signer::NewKey`]).
    pub fn signs_before_standing(&self) -> bool {
        self.ordinary == Signer::NewKey
    }
}

const fn wanted(ordinary: Signer, counted: &'static [Signer]) -> Option<SignerWanted> {
    Some(SignerWanted { ordinary, counted })
}

/// Who must sign each of People's kinds. `None` for a kind that is not People's.
pub fn signer_of(kind: &Name) -> Option<SignerWanted> {
    use Signer::*;
    let k = kind;
    if *k == KIND_PERSON_ADMITTED {
        // The inviter (the first pass's invite), or the root for the rows of the rooting commit.
        wanted(ActingKey, &[ActingKey, VaultRoot])
    } else if *k == KIND_PERSON_PUT_OUT {
        wanted(ActingKey, &[ActingKey, OurHost])
    } else if *k == KIND_KEY_ENROLLED {
        // Another key of theirs; the kit; our host while the account vouches; start A's root enrolling itself.
        wanted(ActingKey, &[ActingKey, RecoveryRoot, OurHost, VaultRoot])
    } else if *k == KIND_KEY_REMOVED {
        wanted(ActingKey, &[ActingKey, OwnerGradeKey, RecoveryRoot, OurHost])
    } else if *k == KIND_HUMAN_BINDING {
        wanted(NamedKey, &[NamedKey])
    } else if *k == KIND_RECOVERY_ROOT_SET {
        wanted(ActingKey, &[ActingKey, RecoveryRoot])
    } else if *k == KIND_WAY_BACK_HELD {
        wanted(RecoveryRoot, &[RecoveryRoot])
    } else if *k == KIND_WAY_BACK_CANCELLED {
        wanted(ActingKey, &[ActingKey, RecoveryRoot])
    } else if *k == KIND_WAY_BACK_LANDED {
        wanted(Machine, &[Machine, ActingKey])
    } else if *k == KIND_SIGN_IN_SWITCH {
        wanted(OwnerGradeKey, &[OwnerGradeKey])
    } else if *k == KIND_INVITEE_ACCEPTED {
        wanted(NewKey, &[NewKey])
    } else {
        None
    }
}

/// The signer of one draft, reading its payload where the kind alone does not say: the rooting
/// commit's admissions are the root's; the removal of a key that was bound as an owner key is an
/// owner key's (PE-11), even when the remover holds the power as an Admin. Otherwise
/// [`signer_of`]'s ordinary signer.
pub fn signer_for(part: &PeoplePart, draft: &ActDraft) -> Option<Signer> {
    let wanted = signer_of(&draft.kind)?;
    if draft.kind == KIND_PERSON_ADMITTED && postcard::from_bytes::<Admitted>(&draft.payload).is_ok_and(|a| a.rooting) {
        return Some(Signer::VaultRoot);
    }
    if draft.kind == KIND_KEY_REMOVED
        && postcard::from_bytes::<KeyRemoval>(&draft.payload)
            .is_ok_and(|r| part.key_record(&r.key).is_some_and(|x| x.owner_grade && x.was_bound))
    {
        return Some(Signer::OwnerGradeKey);
    }
    Some(wanted.ordinary)
}
