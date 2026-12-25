//! The proof of an invitee, and the accept in one signed act (second pass; step 3, 1.6, row
//! "accept": "the invited person, on the machine the invitation names").
//!
//! What the invited person presents is said neither by step 3 nor by an accepted page
//! (TRIAL[people-16]). Built from today's code, which has an invitation link that the invitee
//! "redeems ... with a key of their own, which binds the invitation to that key"
//! (`crates/oneiron/src/federation/shared_act/membership/invitation.rs:411-420`), and from the
//! page's rule for codes, "hashed at rest" (ARCH-0043 `dr:E100`):
//! - the invitation's row holds a commitment to the link's secret, never the secret, and the key
//!   the invitee will hold when the inviter knows it already ([`invite_by_link`]);
//! - the invitee presents the secret and a key they made, which signs the Gate's challenge
//!   ([`prove_invitee`]);
//! - the accept is ONE signed act, `people.invitee_accepted`, signed by the invitee's new key: it
//!   admits the person and binds that key in the same act, as "the first enrolment binds the
//!   person to that key in the same write" (ARCH-0043 `#owner-enrol`) ([`accept_by_invitee`]).
//!
//! The inviter's yes rides inside that act as a co-signed payload ([`InviterAdmission`]): at the
//! invite the inviter's key signs the invitation's terms under [`PURPOSE_INVITER_ADMISSION`]. A
//! signature is not an act: Vault's frame numbers acts (`ActBody::seq`), so it holds no place in
//! the inviter's sequence and the inviter may sign anything in between (TRIAL[people-17], mends
//! gate-j1-4). People's rule checks it in the fold, on every machine, from the log alone.
//!
//! The account form (card T23, as the owner ruled it on 1 Dec 2026): an invitation may ask for
//! the invitee's ACCOUNT at the machine that admits it, in place of a key
//! ([`LinkInviteDraft::asking_account`]; the inviter co-signs the same terms under
//! [`PURPOSE_INVITER_ADMISSION_BY_ACCOUNT`], so a yes to one proof is never a yes to the other).
//! The invitee presents the secret and is signed in there ([`prove_invitee_by_account`]); the
//! accept is ONE signed act of that machine, `people.invitee_accepted_by_account`, naming the
//! invitee as its actor: it admits the person and binds the account ([`accept_by_account`]).
//!
//! Who says the invitee signed in (the join of card T23): our host, by a vouch of its own for this
//! invitation, this person and this account ([`prove_invitee_by_vouch`]); the Gate copies no rule.
//! [`AcceptArgs`] is the one input form of the accept for both proofs.
// CHOICE[C53]: the invitation names the one machine that admits it; the invitee proves it there.

use crate::acts::{ActDraft, KIND_INVITEE_ACCEPTED, KIND_INVITEE_ACCEPTED_BY_ACCOUNT, KeyClass, KeyRecord, Rooting};
use crate::invitation::{Accepted, Invitation, InvitationId, InvitationState, draft, open, read_invitation, row_key};
use crate::person::{PERSON_LIFE, PersonMove, PersonRow, PersonState, person_draft};
use crate::proof::Challenge;
use crate::{PeoplePart, PersonId, PersonKind, Standing, words};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Refusal;
use core_rows::scope::{Moment, Place};
use core_secret::{PublicKey, Signature};
use core_rows::store::{Batch, Expected, RowKey, View};
use core_vault::{SignedAct, VaultId};
use serde::{Deserialize, Serialize};

/// The purpose of the commitment to a link's secret.
pub const PURPOSE_INVITATION_SECRET: Purpose = Purpose::new("people.invitation_secret");
/// The purpose under which the inviter's key signs the invitation's terms.
pub const PURPOSE_INVITER_ADMISSION: Purpose = Purpose::new("people.inviter_admission");
/// The purpose under which the inviter's key signs the terms of an invitation that asks for the
/// invitee's account, not a key.
pub const PURPOSE_INVITER_ADMISSION_BY_ACCOUNT: Purpose = Purpose::new("people.inviter_admission_by_account");
/// The purpose under which the invitee's new key signs the Gate's challenge on a plain channel.
pub const PURPOSE_INVITEE_PROOF: Purpose = Purpose::new("people.invitee_proof");
/// The purpose under which the invitee's new key signs the Gate's challenge on a sealed
/// TLS 1.3 channel.
pub const PURPOSE_SEALED_INVITEE_PROOF: Purpose = Purpose::new("people.sealed_invitee_proof");

/// The purpose under which our host signs that an invitee signed in, for one challenge.
pub const PURPOSE_INVITEE_SIGN_IN_VOUCH: Purpose = Purpose::new("people.invitee_sign_in_vouch");

/// The commitment to the link's secret that the invitation's row keeps. The row travels, so the
/// secret must be long (32 bytes carried by the link), not a code typed by hand: a short code
/// could be found from the commitment (TRIAL[people-16]).
pub fn secret_commitment(invitation: &InvitationId, secret: &[u8; 32]) -> Id {
    Id::of(PURPOSE_INVITATION_SECRET, &[&invitation.0.to_stored(), secret])
}

/// What the inviter says yes to: the invitation, bound to the vault so it cannot be replayed into
/// another. The name shown is not in it: free text stays off the log.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InvitationTerms {
    pub vault: Option<VaultId>,
    pub invitation: InvitationId,
    pub person: PersonId,
    pub kind: PersonKind,
    pub inviter: PersonId,
    /// The one machine that admits it (PE-5).
    pub machine: Id,
    pub ends_at: Moment,
    /// [`secret_commitment`] of the link's secret.
    pub secret: Id,
    /// The key the invitee will hold, when the inviter knows it at the invite.
    pub invitee_key: Option<PublicKey>,
}

impl InvitationTerms {
    /// The bytes the inviter's key signs.
    pub fn message(&self) -> Vec<u8> {
        postcard::to_allocvec(self).expect("invitation terms encode")
    }
}

/// The inviter's co-signed admission: a signature over the terms, not an act of its own.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InviterAdmission {
    pub terms: InvitationTerms,
    /// A live key of the inviter; or, on our host, our host's key for an inviter who holds no key
    /// and signed in.
    pub key: PublicKey,
    pub signature: Signature,
}

impl InviterAdmission {
    /// True when the inviter's yes is to an invitee who brings a key.
    pub fn verifies(&self) -> bool {
        self.verifies_asking(ProofAsked::Key)
    }
    /// True when the co-signature is over these terms for the proof `asks`.
    pub fn verifies_asking(&self, asks: ProofAsked) -> bool {
        core_secret::verify(&self.key, asks.purpose(), &self.terms.message(), &self.signature)
    }
}

/// The proof an invitation asks its invitee for (card T23): the proof they will act with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProofAsked {
    /// A key the invitee's device makes: it signs the Gate's challenge with the invitation, then
    /// the accept. An invitation to be an Owner always asks for this.
    Key,
    /// The invitee's account at the machine that admits the invitation, a machine that may sign
    /// people in: the person acts by signing in there, with no key of their own.
    Account,
}

impl ProofAsked {
    /// The purpose under which the inviter co-signs the terms of an invitation that asks for this.
    pub fn purpose(self) -> Purpose {
        match self {
            ProofAsked::Key => PURPOSE_INVITER_ADMISSION,
            ProofAsked::Account => PURPOSE_INVITER_ADMISSION_BY_ACCOUNT,
        }
    }
}

/// What an invitation made by [`invite_by_link`] holds for its invitee's proof.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InvitationProof {
    /// The proof the invitation asks for.
    pub asks: ProofAsked,
    /// [`secret_commitment`] of the link's secret. The secret itself is never stored.
    pub secret: Id,
    /// The key the invitee will hold, when known at the invite.
    pub invitee_key: Option<PublicKey>,
    /// In a rooted vault: the inviter's co-signed admission. `None` with no root.
    pub admission: Option<InviterAdmission>,
}

/// `people.invitee_accepted`: the person admitted and their first key bound, in one act signed by
/// that key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InviteeAccepted {
    pub admission: InviterAdmission,
    /// The link's secret: the opening of the commitment the inviter signed. The act spends the
    /// invitation, so the secret it shows opens nothing more (TRIAL[people-16]).
    pub secret: [u8; 32],
    /// The invitee's new key: the act's signer.
    pub key: PublicKey,
    pub class: KeyClass,
}

/// `people.invitee_accepted_by_account`: the person admitted and their account bound, in one act
/// signed by the machine the invitation names, which names the invitee as its actor.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InviteeAcceptedByAccount {
    pub admission: InviterAdmission,
    /// The link's secret, as in [`InviteeAccepted`].
    pub secret: [u8; 32],
    /// That machine's own opaque name for the account. Never a mail address.
    pub subject: Id,
}

// ---------------------------------------------------------------------------------------------
// The invite
// ---------------------------------------------------------------------------------------------

/// What the inviter's side hands to [`invite_by_link`]. Whether the inviter holds the power to add
/// people is Grant's: the Gate judges it before.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkInvite {
    pub inviter: PersonId,
    pub kind: PersonKind,
    pub label: String,
    pub machine: Id,
    pub now: Moment,
    /// How long it waits, a Setting (verbs-b-5).
    pub lasts: u64,
    /// Handed in by the Gate: no randomness here.
    pub nonce: [u8; 32],
    /// The link's secret, made by the Gate and given back to the inviter to pass on. Only its
    /// commitment is written.
    pub secret: [u8; 32],
    /// The key the invitee will hold, when the inviter knows it already (an agent whose machine
    /// made its key, a person who sent theirs).
    pub invitee_key: Option<PublicKey>,
    /// The vault's id in a rooted vault; `None` with no root.
    pub vault: Option<VaultId>,
}

/// What [`invite_by_link`] gives: the invitation, and in a rooted vault the terms the inviter's
/// key signs. [`LinkInviteDraft::batch`] then writes the row with the co-signature inside it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkInviteDraft {
    pub invitation: Invitation,
    pub terms: Option<InvitationTerms>,
}

/// Invite by a link (step 3, 1.6, first row) so that the invitee can accept on their own proof.
pub fn invite_by_link(part: &PeoplePart, args: LinkInvite) -> Result<LinkInviteDraft, Refusal> {
    let made = crate::invitation::invite(
        part, args.inviter, args.kind, &args.label, args.machine, args.now, args.lasts, args.nonce, false,
    )?;
    if let Some(key) = args.invitee_key
        && part.key_record(&key).is_some()
    {
        return Err(Refusal::new(words::KEY_NOT_FRESH, "the invitee's key was enrolled before"));
    }
    let inv = made.invitation;
    let secret = secret_commitment(&inv.id, &args.secret);
    let terms = InvitationTerms {
        vault: args.vault,
        invitation: inv.id,
        person: inv.person,
        kind: inv.kind,
        inviter: inv.inviter,
        machine: inv.machine,
        ends_at: inv.ends_at,
        secret,
        invitee_key: args.invitee_key,
    };
    let invitation = Invitation { proof: Some(InvitationProof { asks: ProofAsked::Key, secret, invitee_key: args.invitee_key, admission: None }), ..inv };
    Ok(LinkInviteDraft { invitation, terms: args.vault.map(|_| terms) })
}

impl LinkInviteDraft {
    /// The same invitation, asking for the invitee's account at the machine that admits it. The
    /// inviter then co-signs the terms under [`PURPOSE_INVITER_ADMISSION_BY_ACCOUNT`]. Refused
    /// when the invitation names the key its invitee will hold, and with no root: before a root a
    /// vault is one machine and proves its people from that machine's rows by their keys.
    pub fn asking_account(mut self) -> Result<LinkInviteDraft, Refusal> {
        if self.terms.is_none() {
            return Err(Refusal::new(words::NO_ROOT, "a vault with no root proves its people by their keys: an invitation there asks for a key"));
        }
        let proof = self.invitation.proof.as_mut().expect("an invitation by link holds its proof");
        if proof.invitee_key.is_some() {
            return Err(Refusal::new(words::OTHER_PROOF_ASKED, "an invitation that names its invitee's key asks for that key"));
        }
        proof.asks = ProofAsked::Account;
        Ok(self)
    }

    /// The invitation's row, with the inviter's co-signature over the terms in a rooted vault.
    /// Refused when the co-signature is missing, extra, does not verify, or is not by a key that
    /// may give the inviter's yes ([`co_signer`]).
    pub fn batch(self, part: &PeoplePart, rooting: &Rooting, cosign: Option<(PublicKey, Signature)>, place: Place) -> Result<Batch, Refusal> {
        let asks = self.invitation.proof.as_ref().map_or(ProofAsked::Key, |p| p.asks);
        let admission = match (self.terms, cosign) {
            (None, None) => None,
            (Some(terms), Some((key, signature))) => {
                let a = InviterAdmission { terms, key, signature };
                if !a.verifies_asking(asks) {
                    return Err(Refusal::new(words::BAD_PROOF, "the co-signature over the invitation's terms does not verify"));
                }
                co_signer(part, rooting, &a)?;
                Some(a)
            }
            _ => return Err(Refusal::new(words::ADMISSION_MISMATCH, "a rooted vault's invitation carries the inviter's co-signature; one with no root none")),
        };
        let mut inv = self.invitation;
        if let Some(p) = inv.proof.as_mut() {
            p.admission = admission;
        }
        Ok(Batch::new().expect(row_key(&inv.id), Expected::Absent).put(draft(&inv, place)))
    }
}

/// Who gave the inviter's yes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CoSigner {
    /// A live key of the inviter.
    Key(KeyRecord),
    /// Our host, for an inviter who holds no key and signed in (TRIAL[people-23]).
    Host,
}

/// The co-signer of an invitation's terms, as the part stands now: a live key of the inviter,
/// not a passkey's limited one (PE-10: a passkey vouches for no other person's key); or our host's
/// key in a hosted vault for an inviter who is in and holds no key.
pub(crate) fn co_signer(part: &PeoplePart, rooting: &Rooting, a: &InviterAdmission) -> Result<CoSigner, Refusal> {
    let inviter = a.terms.inviter;
    // Card T24: the box's key signs nothing but the opening of a hold, as an inner signer too. A
    // co-signature is one signature, so a recovery root's authority key here is the box's alone;
    // the kit invites with a key it enrols.
    if part.recovery_root_holder(&a.key).is_some() {
        return Err(Refusal::new(words::BOX_OPENS_A_HOLD_ONLY, "a recovery root's key alone gives no inviter's yes; it only opens a hold"));
    }
    if part.person_of_key(&a.key) == Some(inviter) {
        let rec = part
            .key_record(&a.key)
            .copied()
            .ok_or_else(|| Refusal::new(words::KEY_NOT_LIVE, "the inviter's key is not on the roster"))?;
        if rec.limited {
            return Err(Refusal::new(words::LIMITED_KEY, "a passkey vouches for no other person's key"));
        }
        return Ok(CoSigner::Key(rec));
    }
    if rooting.is_host(&a.key) && part.is_in(&inviter) && part.keys_of(&inviter).is_empty() {
        return Ok(CoSigner::Host);
    }
    Err(Refusal::new(
        words::NO_VOUCHER,
        "the terms are signed by a live key of the inviter, or by our host for an inviter who holds no key",
    ))
}

// ---------------------------------------------------------------------------------------------
// The proof of an invitee
// ---------------------------------------------------------------------------------------------

/// What an invitee presents to the machine the invitation names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PresentedInvitee {
    pub invitation: InvitationId,
    /// The link's secret.
    pub secret: [u8; 32],
    /// The key the invitee made.
    pub key: PublicKey,
    /// That key's signature over [`invitee_message`] under [`PURPOSE_INVITEE_PROOF`].
    pub signature: Signature,
}

/// The name of the verb an invitee calls on their own proof, before they are in: the Gate proves
/// its caller with [`prove_invitee`], and its own body declares it under this name.
pub const ACCEPT_INVITE: core_base::register::Name = core_base::register::Name::new("people.accept_invite");

/// `people.accept_invite`: the ONE input form for both proofs of an invitee (card T23).
///
/// `with` stands FIRST so that the bytes of the form before this one (the invitation, the secret,
/// the class, the signed accept) refuse here: that form's first byte is the length of the
/// invitation's id (33), which is no tag of `with` (0 or 1).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AcceptArgs {
    pub with: AcceptWith,
    pub invitation: InvitationId,
    /// The link's secret.
    pub secret: [u8; 32],
}

/// What an invitee accepts with: the proof the accept binds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AcceptWith {
    /// A key of their own, presented as `Presented::Key` (a signature over [`invitee_message`]
    /// under [`PURPOSE_INVITEE_PROOF`]): its class, and in a rooted vault the accept their own
    /// device signed (the land step; `None` in the prepare step and with no root).
    Key { class: KeyClass, signed: Option<core_vault::SignedAct> },
    /// Their account at the machine the invitation names, presented as `Presented::SignIn` (our
    /// host's vouch over [`invitee_sign_in_message`] under [`PURPOSE_INVITEE_SIGN_IN_VOUCH`]):
    /// that machine's own opaque name for the account. No machine is named here: the invitation
    /// names the one that admits it (PE-5), and the challenge is that machine's.
    Account { subject: Id },
}

/// The bytes the invitee's key signs on a plain channel under [`PURPOSE_INVITEE_PROOF`]: the
/// Gate's challenge and the invitation, so a caller's proof is never taken for an invitee's, nor
/// one invitation's for another's.
pub fn invitee_message(challenge: &Challenge, invitation: &InvitationId) -> Vec<u8> {
    postcard::to_allocvec(&(challenge, invitation)).expect("an invitee's proof encodes")
}

/// The bytes the invitee's key signs on a sealed TLS 1.3 channel under
/// [`PURPOSE_SEALED_INVITEE_PROOF`]: the Gate's challenge, the invitation, and this channel's
/// RFC 9266 `tls-exporter` channel binding.
pub fn sealed_invitee_message(
    challenge: &Challenge,
    invitation: &InvitationId,
    channel_binding: &[u8; 32],
) -> Vec<u8> {
    postcard::to_allocvec(&(challenge, invitation, channel_binding))
        .expect("a sealed invitee's proof encodes")
}

/// A proved invitee. Not a person who is in: no Grant holds for them; it proves only the right to
/// accept or decline this invitation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProvedInvitee {
    pub invitation: InvitationId,
    pub person: PersonId,
    pub kind: PersonKind,
    pub key: PublicKey,
}

/// Proves an invitee on a plain channel against the invitation's row on this machine
/// (`challenge.machine`, at `challenge.at`): the invitation waits, was made by a link, names this
/// machine (PE-5), has not run out (PE-4), the secret opens its commitment, the key is the one it
/// names if it names one, and the key signs the challenge under [`PURPOSE_INVITEE_PROOF`].
pub fn prove_invitee(view: &dyn View, presented: &PresentedInvitee, challenge: &Challenge) -> Result<ProvedInvitee, Refusal> {
    prove_invitee_with(view, presented, challenge, PURPOSE_INVITEE_PROOF, |inv_id| {
        invitee_message(challenge, inv_id)
    })
}

/// Proves an invitee on a sealed TLS 1.3 channel: the same checks as [`prove_invitee`], verifying
/// the invitee's key under [`PURPOSE_SEALED_INVITEE_PROOF`] over [`sealed_invitee_message`]
/// carrying `channel_binding`.
pub fn prove_invitee_sealed(
    view: &dyn View,
    presented: &PresentedInvitee,
    challenge: &Challenge,
    channel_binding: &[u8; 32],
) -> Result<ProvedInvitee, Refusal> {
    prove_invitee_with(view, presented, challenge, PURPOSE_SEALED_INVITEE_PROOF, |inv_id| {
        sealed_invitee_message(challenge, inv_id, channel_binding)
    })
}

fn prove_invitee_with(
    view: &dyn View,
    presented: &PresentedInvitee,
    challenge: &Challenge,
    purpose: Purpose,
    message: impl FnOnce(&InvitationId) -> Vec<u8>,
) -> Result<ProvedInvitee, Refusal> {
    let (inv, proof) = invitation_opened(view, &presented.invitation, &presented.secret, ProofAsked::Key, challenge)?;
    if proof.invitee_key.is_some_and(|k| k != presented.key) {
        return Err(Refusal::new(words::NOT_THE_INVITEE, "the invitation names another key for its invitee"));
    }
    if !core_secret::verify(&presented.key, purpose, &message(&inv.id), &presented.signature) {
        return Err(Refusal::new(words::BAD_PROOF, "the invitee's signature over the challenge does not verify"));
    }
    Ok(ProvedInvitee { invitation: inv.id, person: inv.person, kind: inv.kind, key: presented.key })
}

/// What both proofs of an invitee share, against the invitation's row on this machine
/// (`challenge.machine`, at `challenge.at`): the invitation waits, was made by a link, names this
/// machine (PE-5), has not run out (PE-4), the secret opens its commitment, and it asks for the
/// proof presented.
fn invitation_opened(
    view: &dyn View,
    invitation: &InvitationId,
    secret: &[u8; 32],
    presented: ProofAsked,
    challenge: &Challenge,
) -> Result<(Invitation, InvitationProof), Refusal> {
    let (inv, _) = read_invitation(view, invitation)
        .ok_or_else(|| Refusal::new(words::INVITATION_UNKNOWN, "no such invitation on this machine"))?;
    if inv.state != InvitationState::Waiting {
        return Err(Refusal::new(words::INVITATION_CLOSED, "the invitation is closed"));
    }
    let proof = inv
        .proof
        .clone()
        .ok_or_else(|| Refusal::new(words::NO_INVITEE_PROOF, "this invitation was made without a link's secret"))?;
    if inv.machine != challenge.machine {
        return Err(Refusal::new(words::WRONG_MACHINE, "this invitation is admitted on another machine"));
    }
    if challenge.at >= inv.ends_at {
        return Err(Refusal::new(words::INVITATION_RAN_OUT, "the invitation has run out"));
    }
    if secret_commitment(&inv.id, secret) != proof.secret {
        return Err(Refusal::new(words::INVITATION_SECRET_WRONG, "the secret does not open the invitation"));
    }
    if proof.asks != presented {
        return Err(Refusal::new(words::OTHER_PROOF_ASKED, "the invitation asks for the other proof: a key of the invitee's, or their account here"));
    }
    Ok((inv, proof))
}

/// What an invitee presents with their account, to the machine the invitation names. The sign-in
/// is that machine's own: its host hands the opaque name of the account that presented the secret.
/// No key and no signature: a machine's word is never possession (PE-13).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PresentedAccount {
    pub invitation: InvitationId,
    /// The link's secret.
    pub secret: [u8; 32],
    /// The machine's own opaque name for the signed-in account. Never a mail address.
    pub subject: Id,
}

/// An invitee proved by the secret and an account at this machine. Not a person who is in: it
/// proves only the right to accept this invitation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProvedAccountInvitee {
    pub invitation: InvitationId,
    pub person: PersonId,
    pub kind: PersonKind,
    pub subject: Id,
}

/// Proves an invitee who presents the secret with their account, against the invitation's row on
/// this machine: the checks of [`prove_invitee`], for an invitation that asks for an account.
/// Whether this machine holds the power to sign people in is judged where the accept counts: in
/// People's fold of the signed accept, on every machine. WHO signed in is not checked here: a
/// caller's door is [`prove_invitee_by_vouch`], which checks our host's vouch and then this.
pub fn prove_invitee_by_account(view: &dyn View, presented: &PresentedAccount, challenge: &Challenge) -> Result<ProvedAccountInvitee, Refusal> {
    let (inv, _) = invitation_opened(view, &presented.invitation, &presented.secret, ProofAsked::Account, challenge)?;
    Ok(ProvedAccountInvitee { invitation: inv.id, person: inv.person, kind: inv.kind, subject: presented.subject })
}

/// The bytes our host signs to vouch that `person`, the invitee of `invitation`, signed in to the
/// account `subject` at this machine, for this challenge: a member's vouch is never taken for an
/// invitee's, nor one invitation's, person's, account's or vault's for another's.
pub fn invitee_sign_in_message(challenge: &Challenge, invitation: &InvitationId, person: PersonId, subject: &Id) -> Vec<u8> {
    postcard::to_allocvec(&(challenge, invitation, person, subject)).expect("an invitee's vouch encodes")
}

/// Proves an invitee who holds no key and signed in (card T23): our host vouches that `person`,
/// who is not in yet, signed in to the account `presented.subject` to accept this invitation, and
/// the checks of [`prove_invitee_by_account`] hold for the person the invitation names. Only on
/// our host: elsewhere a vouch proves nobody. It proves the right to accept this invitation and
/// nothing else: no Grant holds for the person, and no row but the invitation's is read.
pub fn prove_invitee_by_vouch(
    view: &dyn View,
    rooting: &Rooting,
    challenge: &Challenge,
    presented: &PresentedAccount,
    person: PersonId,
    vouch: &Signature,
) -> Result<ProvedAccountInvitee, Refusal> {
    let host = rooting.host()?;
    let message = invitee_sign_in_message(challenge, &presented.invitation, person, &presented.subject);
    if !core_secret::verify(host, PURPOSE_INVITEE_SIGN_IN_VOUCH, &message, vouch) {
        return Err(Refusal::new(words::BAD_PROOF, "our host's vouch for the invitee does not verify"));
    }
    let proved = prove_invitee_by_account(view, presented, challenge)?;
    if proved.person != person {
        return Err(Refusal::new(words::NOT_THE_INVITEE, "the sign-in is vouched for another person than the invitation names"));
    }
    Ok(proved)
}

// ---------------------------------------------------------------------------------------------
// The accept
// ---------------------------------------------------------------------------------------------

/// The draft of the accept, for the invitee's device to sign with the new key. The Gate frames it
/// as that key's first act: `draft.body(vault, proved.key, 1, <the heads>, <the clock>)`. Refused
/// with no root: there is no signed act then.
pub fn invitee_accept_draft(view: &dyn View, proved: &ProvedInvitee, secret: [u8; 32], class: KeyClass) -> Result<ActDraft, Refusal> {
    let (inv, _) = open(view, &proved.invitation)?;
    let admission = inv
        .proof
        .and_then(|p| p.admission)
        .ok_or_else(|| Refusal::new(words::NO_ROOT, "a vault with no root takes no signed act; the accept is rows"))?;
    if class == KeyClass::RecoveryRoot {
        return Err(Refusal::new(words::BAD_PAYLOAD, "the invitee's first key is a device key or a passkey"));
    }
    Ok(ActDraft::of(KIND_INVITEE_ACCEPTED, &InviteeAccepted { admission, secret, key: proved.key, class }))
}

/// Accept, by the proved invitee, on the machine the invitation names (PE-4, PE-5): the closed
/// invitation and the person's row, and in a rooted vault the invitee's signed accept, for the
/// Gate to append as it is and fold in the same commit (as the first pass's [`Accepted`]). The
/// person's Grants are Grant's rows of that commit.
pub fn accept_by_invitee(
    view: &dyn View,
    proved: &ProvedInvitee,
    act: Option<SignedAct>,
    this_machine: Id,
    now: Moment,
    place: Place,
) -> Result<Accepted, Refusal> {
    accept_rows(view, &proved.invitation, act, this_machine, now, place, RowBinding::Key(proved.key), |admission, signed| {
        let ours = signed.body.kind == KIND_INVITEE_ACCEPTED && signed.body.signer == proved.key;
        signed.read::<InviteeAccepted>().filter(|a| ours && a.admission == *admission && a.key == proved.key).map(|a| a.secret)
    })
}

/// The draft of an accept by account, for the machine the invitation names to sign with its own
/// key, naming the invitee as the act's actor ([`ActDraft::body_for`]). Refused with no root.
pub fn account_accept_draft(view: &dyn View, proved: &ProvedAccountInvitee, secret: [u8; 32]) -> Result<ActDraft, Refusal> {
    let (inv, _) = open(view, &proved.invitation)?;
    let admission = inv
        .proof
        .and_then(|p| p.admission)
        .ok_or_else(|| Refusal::new(words::NO_ROOT, "a vault with no root takes no signed act; the accept is rows"))?;
    Ok(ActDraft::of(KIND_INVITEE_ACCEPTED_BY_ACCOUNT, &InviteeAcceptedByAccount { admission, secret, subject: proved.subject }))
}

/// Accept, by an invitee proved with their account, on the machine the invitation names: as
/// [`accept_by_invitee`], with the machine's signed accept that names the invitee as its actor.
pub fn accept_by_account(
    view: &dyn View,
    proved: &ProvedAccountInvitee,
    act: Option<SignedAct>,
    this_machine: Id,
    now: Moment,
    place: Place,
) -> Result<Accepted, Refusal> {
    let bound = RowBinding::Account { machine: this_machine, subject: proved.subject };
    accept_rows(view, &proved.invitation, act, this_machine, now, place, bound, |admission, signed| {
        let ours = signed.body.kind == KIND_INVITEE_ACCEPTED_BY_ACCOUNT && signed.body.actor == Some(proved.person.0);
        signed.read::<InviteeAcceptedByAccount>().filter(|a| ours && a.admission == *admission && a.subject == proved.subject).map(|a| a.secret)
    })
}

/// The proof an accept binds, as the person's row keeps it in a vault with no root: there the
/// rows of the one machine are the roster, and the Gate proves a caller from them (card T23,
/// "Before a root": one machine is not one person).
pub(crate) enum RowBinding {
    Key(PublicKey),
    Account { machine: Id, subject: Id },
}

/// The rows of an accept, for both proofs. `secret_of` reads the secret out of the signed accept
/// when it is this invitee's accept of this invitation (its kind, its signer or actor, the
/// inviter's admission and the proof it binds).
#[allow(clippy::too_many_arguments)]
fn accept_rows(
    view: &dyn View,
    invitation: &InvitationId,
    act: Option<SignedAct>,
    this_machine: Id,
    now: Moment,
    place: Place,
    bound: RowBinding,
    secret_of: impl Fn(&InviterAdmission, &SignedAct) -> Option<[u8; 32]>,
) -> Result<Accepted, Refusal> {
    let (inv, version) = open(view, invitation)?;
    let proof = inv
        .proof
        .clone()
        .ok_or_else(|| Refusal::new(words::NO_INVITEE_PROOF, "this invitation was made without a link's secret"))?;
    if inv.machine != this_machine {
        return Err(Refusal::new(words::WRONG_MACHINE, "this invitation is admitted on another machine"));
    }
    if now >= inv.ends_at {
        return Err(Refusal::new(words::INVITATION_RAN_OUT, "the invitation has run out"));
    }
    match (&proof.admission, &act) {
        (None, None) => {}
        (Some(admission), Some(signed)) => {
            let Some(secret) = Some(signed).filter(|s| s.verify()).and_then(|s| secret_of(admission, s)) else {
                return Err(Refusal::new(words::ADMISSION_MISMATCH, "the signed accept is not this invitee's accept of this invitation"));
            };
            if secret_commitment(&inv.id, &secret) != proof.secret {
                return Err(Refusal::new(words::INVITATION_SECRET_WRONG, "the secret does not open the invitation"));
            }
        }
        _ => {
            return Err(Refusal::new(words::ADMISSION_MISMATCH, "a rooted vault's accept is the invitee's signed act; one with no root none"));
        }
    }
    PERSON_LIFE.go(inv.state.person_state(), PersonMove::Accept, PersonState::In)?;
    let row = PersonRow { person: inv.person, kind: inv.kind, standing: Standing::In, label: inv.label.clone(), first: false, face: None };
    let closed = Invitation { state: InvitationState::Accepted, ..inv.clone() };
    // With no root the person's row keeps the proof the accept binds; in a rooted vault the signed accept does.
    let person_row = if act.is_none() { crate::person::person_draft_bound(&row, &bound, place) } else { person_draft(&row, place) };
    let batch = Batch::new()
        .expect(row_key(&inv.id), Expected::Version(version))
        .expect(RowKey::by_id(core_rows::memory::TABLE_ENTITY, inv.person.0), Expected::Absent)
        .put(draft(&closed, place))
        .put(person_row);
    Ok(Accepted { person: inv.person, batch, admission: act })
}
