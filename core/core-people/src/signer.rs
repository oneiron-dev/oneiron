//! Who must sign each of People's kinds of signed act, as data (second pass; walk 2.9,
//! verbs-b-10: "the Gate signs the draft with the lost device's key, People's fold wants the
//! recovery root"). The Gate signs a draft; it reads [`signer_of`] (or [`signer_for`], which also
//! reads the payload) to pick the key without knowing People's rules. The rules in
//! [`crate::acts`] stay the judgement: an act signed by anyone else counts for nothing.

use crate::acts::{
    ActDraft, Admitted, KIND_HUMAN_BINDING, KIND_INVITEE_ACCEPTED, KIND_INVITEE_ACCEPTED_BY_ACCOUNT, KIND_KEY_ENROLLED, KIND_KEY_REMOVED,
    KIND_PERSON_ADMITTED, KIND_PERSON_LET_BACK_IN, KIND_PERSON_PUT_OUT, KIND_RECOVERY_ROOT_SET, KIND_SIGN_IN_SWITCH, KIND_WAY_BACK_CANCEL_REQUESTED,
    KIND_WAY_BACK_ENDED, KIND_WAY_BACK_HELD, KeyRemoval,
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
    /// The printed kit of the person the act is about: the recovery root's authority key WITH the
    /// seed's second signature ([`crate::acts::kit_second_verifies`]). It signs as an owner key and
    /// lands at once (card T24).
    Kit,
    /// What the recovery box releases after the sign-in and the recovery PIN: the authority key
    /// ALONE. It opens a hold and signs nothing else (card T24, VA-5).
    Box,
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
    /// The machine at the vault's root, with its own key. It settles a hold: it alone signs the
    /// hold's end and, for a landing, the enrolment and the removals the hold names (card T24).
    /// And it signs people in: it signs the accept of an invitee by account, which names the
    /// invitee as its actor (card T23).
    Machine,
}

/// Who must sign one of People's kinds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SignerWanted {
    /// The signer on the kind's ordinary path: the Gate signs with it unless the verb is one of the
    /// other paths `counted` names (the kit signs an enrolment at once; our host signs for a
    /// person who holds no key).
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
    } else if *k == KIND_PERSON_LET_BACK_IN {
        // An owning act: an Owner's owner key, or the Owner's kit.
        wanted(OwnerGradeKey, &[OwnerGradeKey, Kit])
    } else if *k == KIND_KEY_ENROLLED {
        // Another key of theirs; the kit; our host while the account vouches; start A's root
        // enrolling itself; the settling machine, for the key a landed hold names.
        wanted(ActingKey, &[ActingKey, Kit, OurHost, VaultRoot, Machine])
    } else if *k == KIND_KEY_REMOVED {
        wanted(ActingKey, &[ActingKey, OwnerGradeKey, Kit, OurHost, Machine])
    } else if *k == KIND_HUMAN_BINDING {
        wanted(NamedKey, &[NamedKey])
    } else if *k == KIND_RECOVERY_ROOT_SET {
        wanted(ActingKey, &[ActingKey, Kit])
    } else if *k == KIND_WAY_BACK_HELD {
        wanted(Box, &[Box])
    } else if *k == KIND_WAY_BACK_CANCEL_REQUESTED {
        wanted(ActingKey, &[ActingKey, Kit])
    } else if *k == KIND_WAY_BACK_ENDED {
        // The settler alone: no key of a person signs the end of a hold (card T24).
        wanted(Machine, &[Machine])
    } else if *k == KIND_SIGN_IN_SWITCH {
        wanted(OwnerGradeKey, &[OwnerGradeKey])
    } else if *k == KIND_INVITEE_ACCEPTED {
        wanted(NewKey, &[NewKey])
    } else if *k == KIND_INVITEE_ACCEPTED_BY_ACCOUNT {
        wanted(Machine, &[Machine])
    } else if *k == crate::acts::KIND_SUDO_MARK {
        // Card T23-FIRST-KEY: our host for the first Owner, or the machine that signs people in for its actor.
        wanted(OurHost, &[OurHost, Machine])
    } else if [crate::acts::KIND_COMPANION_BOUND, crate::acts::KIND_COMPANION_UNBOUND].contains(k) {
        // The caller's own key; for one who signed in, our host or the machine that signs people in.
        wanted(ActingKey, &[ActingKey, OurHost, Machine])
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

// TRIAL[join-T24-signer]: the Gate's sign step (`call/sign.rs`, `gate_key_for`) matches the signers of before card T24's split without a catch-all, so the old list stays for it; it goes when that match reads `signer::Signer::Box`.
/// The signers as they were before the recovery root was split in two: the kit and the box are
/// both `RecoveryRoot` here.
pub mod before_split {
    use crate::PeoplePart;
    use crate::acts::ActDraft;

    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub enum Signer {
        ActingKey,
        OwnerGradeKey,
        RecoveryRoot,
        VaultRoot,
        OurHost,
        NamedKey,
        NewKey,
        Machine,
    }

    /// [`super::signer_for`], in the old list.
    pub fn signer_for(part: &PeoplePart, draft: &ActDraft) -> Option<Signer> {
        use super::Signer as S;
        super::signer_for(part, draft).map(|s| match s {
            S::ActingKey => Signer::ActingKey,
            S::OwnerGradeKey => Signer::OwnerGradeKey,
            S::Kit | S::Box => Signer::RecoveryRoot,
            S::VaultRoot => Signer::VaultRoot,
            S::OurHost => Signer::OurHost,
            S::NamedKey => Signer::NamedKey,
            S::NewKey => Signer::NewKey,
            S::Machine => Signer::Machine,
        })
    }
}
