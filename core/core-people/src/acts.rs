//! The rules of People's own kinds of signed act (step 2, seam 3): keys, the binding of a person
//! to a key, the recovery root, and the wait of a way back in.
//!
//! The Gate folds (step 2, 3.3, "The Gate folds"). For one act: Vault checks the frame (form,
//! hash, the vault's id, the signer's sequence, the parents, the signature); then this rule is
//! called with the part as it stood at the act's parents and the values the Gate fills
//! ([`Handed`]). The rule checks what is People's: the form, who may sign which kind, what
//! vouches for a key. Whether a signer HOLDS A POWER (to add people, to remove a person, to vouch
//! for another person's first key) and who is an Owner are Grant's judgements, handed in.
// CHOICE[C7]: People keeps the rule of its own kinds of signed act; the Gate folds; the rule takes values.
// CHOICE[C24]: "is this an owner's proof" is Grant's with People: People marks a key owner-grade, Grant says who is an Owner.

use crate::{PeoplePart, PersonId, PersonKind, words};
use crate::invitation::InvitationId;
use crate::invitee::{InviteeAccepted, InviteeAcceptedByAccount, InviterAdmission, ProofAsked};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Life, Name, Refusal, Row as LifeRow};
use core_rows::scope::Moment;
use core_secret::{PublicKey, Signature};
use core_vault::{ActBody, ActId, Ancestry, SignedAct, VaultId};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// A person admitted.
pub const KIND_PERSON_ADMITTED: Name = Name::new("people.person_admitted");
/// A person put out (left, or removed).
pub const KIND_PERSON_PUT_OUT: Name = Name::new("people.person_put_out");
/// A person who left or was put out comes back in, as the same identity, by an Owner's owner key.
pub const KIND_PERSON_LET_BACK_IN: Name = Name::new("people.person_let_back_in");
/// A key enrolled for a person.
pub const KIND_KEY_ENROLLED: Name = Name::new("people.key_enrolled");
/// A key removed.
pub const KIND_KEY_REMOVED: Name = Name::new("people.key_removed");
/// The human binding of a person to a key, signed by that key.
pub const KIND_HUMAN_BINDING: Name = Name::new("people.human_binding");
/// The recovery root set.
pub const KIND_RECOVERY_ROOT_SET: Name = Name::new("people.recovery_root_set");
/// The way back in by sign-in and recovery PIN started: a wait, kept by the vault (card T24).
pub const KIND_WAY_BACK_HELD: Name = Name::new("people.way_back_held");
/// A request to cancel a hold, by any key of the person or by their kit. It travels to the
/// settling machine and changes no standing (card T24).
pub const KIND_WAY_BACK_CANCEL_REQUESTED: Name = Name::new("people.way_back_cancel_requested");
/// The ONE end of a hold, written once by the machine that settles it and by nobody else:
/// cancelled, or landed (card T24). A landing's enrolment and removals are acts of their own.
pub const KIND_WAY_BACK_ENDED: Name = Name::new("people.way_back_ended");
/// "Switch back to web sign-in", made with a key (TRIAL[people-2]).
pub const KIND_SIGN_IN_SWITCH: Name = Name::new("people.sign_in_switch");
/// An invitee admitted and their first key bound, in one act signed by that key (second pass,
/// [`crate::invitee`]; TRIAL[people-17]).
pub const KIND_INVITEE_ACCEPTED: Name = Name::new("people.invitee_accepted");
/// An invitee admitted and their account at the admitting machine bound, in one act signed by
/// that machine and naming the invitee as its actor (card T23, [`crate::invitee`]).
pub const KIND_INVITEE_ACCEPTED_BY_ACCOUNT: Name = Name::new("people.invitee_accepted_by_account");
/// An agent bound as the companion of one person. A later bind of the same agent replaces the person behind it.
pub const KIND_COMPANION_BOUND: Name = Name::new("people.companion_bound");
/// An agent bound to nobody again.
pub const KIND_COMPANION_UNBOUND: Name = Name::new("people.companion_unbound");

/// People's kinds of signed act.
pub const ACT_KINDS: &[Name] = &[
    KIND_PERSON_ADMITTED,
    KIND_PERSON_PUT_OUT,
    KIND_PERSON_LET_BACK_IN,
    KIND_KEY_ENROLLED,
    KIND_KEY_REMOVED,
    KIND_HUMAN_BINDING,
    KIND_RECOVERY_ROOT_SET,
    KIND_WAY_BACK_HELD,
    KIND_WAY_BACK_CANCEL_REQUESTED,
    KIND_WAY_BACK_ENDED,
    KIND_SIGN_IN_SWITCH,
    KIND_INVITEE_ACCEPTED,
    KIND_INVITEE_ACCEPTED_BY_ACCOUNT,
    KIND_SUDO_MARK,
    KIND_COMPANION_BOUND,
    KIND_COMPANION_UNBOUND,
];

/// Card T23-FIRST-KEY: the mark "made in a sudo mode opened by a fresh login (or a key) at `opened_at`", signed by
/// the machine that may sign people in, for the person as its actor, right before the risky change it covers (the
/// change names it as its one parent). It changes no standing; the fold of the change reads it in place of a key
/// ([`crate::PeoplePart::sudo_mark_stands_in`]). It can NOT stand in for anything but the act signed right after it.
pub const KIND_SUDO_MARK: Name = Name::new("people.sudo_mark");

/// The payload of [`KIND_SUDO_MARK`]: whose mode, when it was opened and how, and its last use before this change.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SudoMark {
    pub person: PersonId,
    /// True when a key of the person's own opened the mode; false for a fresh login.
    pub opened_by_key: bool,
    pub opened_at: Moment,
    pub last_use: Moment,
}

// CHOICE[T2]: an end reaches every act it had not seen. People says, per kind, which standing it ends; the Gate's fold proves each end on its own branch and judges every other act against the proved ends.
/// The standing of a key of a person: ended by its removal.
pub const STANDING_KEY: Name = Name::new("people.key_standing");
/// A person's standing "in": ended when they leave or are removed, and with it every key of theirs.
pub const STANDING_PERSON_IN: Name = Name::new("people.person_in");
/// Our host's word for owning, on a vault we host: ended for good by the first owner key's own
/// binding (card T23; PE-7). An act of our host's that had not seen it is kept as a proposal.
pub const STANDING_HOST_WORD_FOR_OWNING: Name = Name::new("people.host_word_for_owning");

/// Card T2, the Register's field for People's kinds (the answer of `core_rows::act::FoldRule::ends`):
/// the standing an act of `kind` ends, or `None`. A request to cancel a way back in is no end, and
/// neither is the end of a hold: the wait is the time given to object, and what a landing takes
/// is taken by its removals, each an act of its own (card T24).
pub fn ends(kind: &Name) -> Option<Name> {
    if *kind == KIND_KEY_REMOVED {
        Some(STANDING_KEY)
    } else if *kind == KIND_PERSON_PUT_OUT {
        Some(STANDING_PERSON_IN)
    } else if *kind == KIND_HUMAN_BINDING {
        Some(STANDING_HOST_WORD_FOR_OWNING)
    } else {
        None
    }
}

/// What one act that counted took standing from, as values for the Gate's second pass.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Ended {
    /// This key no longer stands: removed, replaced as a recovery root, or its person is out.
    Key(PublicKey),
    /// This person is no longer in.
    Person(PersonId),
    /// Our host's word no longer stands for owning: the vault holds an owner key now.
    HostWordForOwning,
}

/// The keys an end of this act would take standing from, read from its payload before it is
/// proved: the key a removal names; every key of the person a put-out names that stands, bound or
/// only enrolled (a key our host enrolled can be handed the custody before its binding). The Gate
/// hands them to `core_vault::end_spares_root`, so that the holder of the root always stays.
pub fn standing_taken(part: &PeoplePart, act: &SignedAct) -> Vec<PublicKey> {
    if act.body.kind == KIND_KEY_REMOVED {
        act.read::<KeyRemoval>().map(|r| vec![r.key]).unwrap_or_default()
    } else if act.body.kind == KIND_PERSON_PUT_OUT {
        act.read::<PutOut>().map(|x| part.standing_keys_of(&x.person)).unwrap_or_default()
    } else {
        Vec::new()
    }
}

/// The immutable proof of the first seal (card T23, Project's rooting): the act by which the
/// rooting admitted the first person, and the key that signed it, the root AT the rooting. It is
/// written once, from the log, and a hand-over of the home never changes it (the custody key the
/// Vault holds now is not it).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FirstAdmission {
    pub act: ActId,
    pub root: PublicKey,
    pub person: PersonId,
}

/// The purpose under which a new key signs that its holder holds it.
pub const PURPOSE_KEY_POSSESSION: Purpose = Purpose::new("people.key_possession");
/// The purpose under which the kit's seed signs an act beside the recovery root's authority key.
pub const PURPOSE_KIT_SECOND: Purpose = Purpose::new("people.kit_second");

// CHOICE[T24]: the vault keeps the recovery wait. The recovery root's authority key alone (what the box releases) opens a hold and signs nothing else; the kit shows itself by a second signature that only its seed can make.
/// What the kit's seed signs beside the authority key: the act's frame and its payload, `what`,
/// as it is before the second signature is added.
pub fn kit_message(body: &ActBody, what: &[u8]) -> Vec<u8> {
    postcard::to_allocvec(&(body.vault, &body.kind, body.signer, body.seq, &body.parents, body.at, what)).expect("a kit statement encodes")
}

/// Adds the kit's second signature (over [`kit_message`] of the body as it stands) after the
/// payload, before the authority key signs the frame. The payload still reads as its kind's form.
pub fn kit_add_second(body: &mut ActBody, second: &Signature) {
    let bytes = postcard::to_allocvec(second).expect("a signature encodes");
    body.payload.extend_from_slice(&bytes);
    body.payload.push(u8::try_from(bytes.len()).expect("a signature is shorter than 256 bytes"));
}

/// True when the act's payload ends in a signature by `anchor`, the second public key of a
/// recovery root, over the frame and the payload before it: the act is the kit's, not the box's.
pub fn kit_second_verifies(anchor: &PublicKey, body: &ActBody) -> bool {
    let Some((n, rest)) = body.payload.split_last() else { return false };
    let Some(cut) = rest.len().checked_sub(usize::from(*n)) else { return false };
    postcard::from_bytes::<Signature>(&rest[cut..])
        .is_ok_and(|second| core_secret::verify(anchor, PURPOSE_KIT_SECOND, &kit_message(body, &rest[..cut]), &second))
}

// ---------------------------------------------------------------------------------------------
// Values handed down
// ---------------------------------------------------------------------------------------------

/// How the vault is rooted: Vault's part, handed down (step 2, 4.3, People's row).
// TRIAL[people-15]: relay mode (DESIGN.md 3.1 names it) is not a start of step 2 4.5; not built.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Rooting {
    /// Start C: no root yet. Nothing is signed; the Gate makes the part from rows (VA-12).
    None,
    /// Start A: the owner's own machine; the root is the owner's key.
    SelfHosted { root: PublicKey },
    /// Start B: our host; the root is our host's key. Our host is no person of the vault.
    Hosted { host: PublicKey },
}

impl Rooting {
    pub fn root_key(&self) -> Option<PublicKey> {
        match self {
            Rooting::None => None,
            Rooting::SelfHosted { root } => Some(*root),
            Rooting::Hosted { host } => Some(*host),
        }
    }
    pub(crate) fn is_host(&self, key: &PublicKey) -> bool {
        matches!(self, Rooting::Hosted { host } if host == key)
    }
    /// Our host's key, the one whose vouch stands for a sign-in; refuses on a vault that is not hosted.
    pub(crate) fn host(&self) -> Result<&PublicKey, Refusal> {
        match self {
            Rooting::Hosted { host } => Ok(host),
            _ => Err(Refusal::new(words::NOT_HOSTED, "a sign-in vouches only on our host")),
        }
    }
}

/// Grant's judgement of the signer for the power the act's kind needs, filled by the Gate from
/// Grant at the act's parents. People does not judge powers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Power {
    Holds,
    Lacks,
}

/// The values the Gate hands to [`fold_act`]. Each field says whose it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Handed {
    /// Vault's: how the vault is rooted.
    pub rooting: Rooting,
    /// Grant's: does the signer (or the person our host vouched for, when our host signs) hold
    /// the power the kind needs: for an admission, to add people; for a removal, to remove; for a
    /// key vouched for another person, to add people; for a companion bound or unbound, the power of
    /// that verb. Read only by those.
    // TRIAL[people-11]: the frame names the actor since card T23 (`ActBody::actor`); the Gate fills this for the person People's answer proves once its sign step names the actor.
    pub power: Power,
    /// The person the Gate judged `power` for, to record who brought a person in and to know who
    /// binds or unbinds a companion.
    pub judged_for: Option<PersonId>,
    /// Grant's: is the person the act is about an Owner, at the act's parents.
    pub person_is_owner: bool,
    /// Grant's: was the person whose power is judged ([`power_judged_for`]; else the person the signer
    /// proves) an Owner as the act knew the Grants, at its own parents. Read only by the two owning
    /// acts on an Owner: a put-out of an Owner, and another person's removal of a key of an Owner.
    /// `Some(false)`: such an act counts for nothing, also from a key of owner grade: a key keeps
    /// its grade when its person's role as Owner is taken back.
    // TRIAL[fo-c-people-2]: `None` is "the Gate's fold does not say yet": the rule then asks the grade of the proof alone. When `fold_people` fills it, this is a `bool` and the strictest value is `false`.
    pub signer_is_owner: Option<bool>,
    /// Grant's: is the person the act puts out the vault's last Owner (GR-5).
    pub person_is_last_owner: bool,
    /// Proved by the Gate for this particular put-out, never read from the payload alone.
    pub lockout_override: bool,
    /// Machine's: is the signer a machine of this vault.
    // TRIAL[join-T24-settles]: People's rule no longer reads it; the field stays while the Gate's fold fills it, and goes when that fold hands `signer_machine`.
    pub signer_is_machine: bool,
    /// Machine's: the machine whose key signed, by its id. The end of a hold, and the enrolment
    /// and removals of a landing, count only from the machine the hold names (card T24).
    pub signer_machine: Option<Id>,
    /// Setting's: the recovery wait in force at the act's parents ([`RECOVERY_WAIT`]), any length
    /// in milliseconds. A hold's end is its stamp plus this; with `None` no hold counts.
    pub recovery_wait: Option<u64>,
    /// Vault's and Machine's: the machine at the vault's root at the act's parents, by its id. A
    /// hold counts only when the machine it names to settle it is this one; with `None` no hold
    /// counts (card T24).
    pub root_machine: Option<Id>,
    /// Machine's and Grant's: the machine whose key signed, when that machine holds the power to
    /// sign people in at the act's parents. An accept by account counts only from the machine the
    /// invitation names, and only when it is this one; with `None` no such accept counts.
    pub signs_people_in: Option<Id>,
    /// Gate/Grant's: for `people.person_let_back_in` alone, whether the act's signer holds a
    /// verified Owner-access opening (`people.owner_open.let_back_in`) at the act's parents.
    /// Ignored by every other People kind; defaults to `false` in [`Handed::new`].
    pub let_back_in_opened: bool,
    /// This machine's own clock. People's fold no longer reads it: a landing is judged by its own
    /// stamp, from the log, the same on every machine (card T24).
    pub now: Moment,
}

/// The key of the Setting that holds the recovery wait, in milliseconds: a RISKY Setting that
/// takes any length (card T24). The Owner, or a holder of a Grant of his that names it, changes
/// it in either direction. Setting's catalogue declares it; People is handed its value.
pub const RECOVERY_WAIT: Name = Name::new("people.recovery_wait_ms");
/// The waits offered beside any other length: none, one hour, one day (the default), three days.
pub const RECOVERY_WAITS_MS: [u64; 4] = [0, 3_600_000, 86_400_000, 259_200_000];
pub const RECOVERY_WAIT_DEFAULT_MS: u64 = 86_400_000;
pub const ROOT_HANDOVER_WAIT_MS: Name = Name::new("people.root_handover_wait_ms");

impl Handed {
    /// The strictest values: no power, nobody an Owner, the signer no machine.
    pub fn new(rooting: Rooting, now: Moment) -> Handed {
        Handed {
            rooting,
            power: Power::Lacks,
            judged_for: None,
            person_is_owner: false,
            signer_is_owner: None,
            person_is_last_owner: false,
            lockout_override: false,
            signer_is_machine: false,
            signer_machine: None,
            recovery_wait: None,
            root_machine: None,
            signs_people_in: None,
            let_back_in_opened: false,
            now,
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Payloads
// ---------------------------------------------------------------------------------------------

/// `people.person_admitted`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Admitted {
    pub person: PersonId,
    pub kind: PersonKind,
    /// The invitation accepted, when it came by one.
    pub invitation: Option<InvitationId>,
    /// Signed by the root in the rooting commit, for a row the first commit (or the one machine)
    /// wrote. Needs no Grant: none exists yet (DESIGN.md 3.1, "The first act").
    pub rooting: bool,
    /// The first person.
    pub first: bool,
}

/// Leave (the person) or remove (a holder of the power).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PutOutHow {
    Leave,
    Remove,
}

/// `people.person_put_out`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PutOut {
    pub person: PersonId,
    pub how: PutOutHow,
}

/// `people.person_let_back_in`: the person the Owner lets back in. Their role is Grant's act in the
/// same commit; the Grants that ended when they went out stay ended.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LetBackIn {
    pub person: PersonId,
}

/// The verb that binds an agent as the companion of one person, and the one that ends it. Each one's power is its own
/// name. People holds the names and the forms, as for `people.rename`: the judgement below the bodies reads them.
pub const BIND_COMPANION: Name = Name::new("people.bind_companion");
pub const UNBIND_COMPANION: Name = Name::new("people.unbind_companion");

/// What `people.bind_companion` takes and `people.companion_bound` keeps: the agent, and the person behind it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BindCompanionArgs {
    pub agent: PersonId,
    pub behind: PersonId,
}

/// What `people.unbind_companion` takes and `people.companion_unbound` keeps.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnbindCompanionArgs {
    pub agent: PersonId,
}

impl BindCompanionArgs {
    /// Whether `by`, who acts for themself, needs no power for it: they are the person named, for an agent they
    /// brought in.
    pub fn is_their_own(&self, p: &PeoplePart, by: PersonId) -> bool {
        self.behind == by && p.brought_by(&self.agent) == Some(by)
    }
}

impl UnbindCompanionArgs {
    /// Whether `by`, who acts for themself, needs no power for it: they are the agent, or the person behind it.
    pub fn is_their_own(&self, p: &PeoplePart, by: PersonId) -> bool {
        self.agent == by || p.companion_of.get(&self.agent) == Some(&by)
    }
}

/// What kind of key it is (ARCH-0096 1.3: "a device's key, their passkey, or the authority key of
/// their recovery root").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum KeyClass {
    Device,
    /// TRIAL[people-10]: a key of Secret's one signature format standing for a passkey.
    Passkey,
    /// The authority key of the person's recovery root: an ordinary key that rests off every device.
    RecoveryRoot,
}

/// The arguments of `people.enrol_key`, including the key's proof of possession.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnrolKeyArgs {
    pub person: PersonId,
    pub key: PublicKey,
    pub class: KeyClass,
    pub possession: Option<Signature>,
}

/// `people.key_enrolled`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyEnrolment {
    pub person: PersonId,
    pub key: PublicKey,
    pub class: KeyClass,
    /// The new key's signature over [`possession_message`]. Not needed when the new key signs
    /// the act itself.
    pub possession: Option<Signature>,
}

/// `people.key_removed`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyRemoval {
    pub person: PersonId,
    pub key: PublicKey,
}

/// `people.human_binding`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HumanBinding {
    pub person: PersonId,
    pub key: PublicKey,
}

/// `people.recovery_root_set`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecoveryRootSet {
    pub person: PersonId,
    /// The authority key of the recovery root.
    pub root: PublicKey,
    /// The root key's signature over [`possession_message`]. Not needed when the root signs.
    pub possession: Option<Signature>,
    /// The second public key of the root, made from the kit's seed and never given to the recovery
    /// box: an act of the authority key counts as the kit's only with this key's signature beside
    /// it ([`kit_second_verifies`]). A root names both keys, or its act does not read (card T24).
    pub anchor: PublicKey,
}

/// `people.invitee_accepted` carrying the new key's own pins (the encryption switch's piece 11): [`InviteeAccepted`]'s
/// fields, then the key's proof of its post-quantum keys (`core_vault::signer_pinned`, made on the invitee's device).
/// The accept's signer is the key it binds, so the act vouches for its own pins and the fold pins them at it. A reader
/// of [`InviteeAccepted`] reads the leading fields as before.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InviteeAcceptedPinned {
    pub accepted: InviteeAccepted,
    pub pinned: core_vault::part::SignerPinned,
}

/// `people.way_back_held`: the new key's enrolment and the lost keys' removal, as one attempt
/// that waits (step 3 1.4, "The way back in"; identity hub `#way-back-recovery-wait`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WayBackHeld {
    pub person: PersonId,
    pub new_key: PublicKey,
    pub class: KeyClass,
    pub possession: Signature,
    pub remove: Vec<PublicKey>,
    /// The end of the wait: the act's stamp plus the wait in force at its parents
    /// ([`Handed::recovery_wait`]).
    pub ends_at: Moment,
    /// The machine that settles the hold: the machine at the vault's root, whose Gate stamped it
    /// (our host on a hosted vault). Only its end counts; a hand-over of the home moves nothing.
    pub settles: Id,
}

/// `people.way_back_cancel_requested`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CancelRequest {
    pub hold: ActId,
}

/// How a hold ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HowEnded {
    /// A request reached the settling machine before the end: this one.
    Cancelled { request: ActId },
    /// No request did: at or after the end, the attempt lands.
    Landed,
}

/// `people.way_back_ended`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WayBackEnd {
    pub hold: ActId,
    pub how: HowEnded,
}

/// `people.sign_in_switch`: the account vouches again, for the owner keys the switch saw.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignInSwitch {
    pub saw: Vec<PublicKey>,
}

/// What a new key signs to show that its holder holds it: the vault, the person, the key, its
/// class. Bound to the vault so it cannot be replayed into another.
pub fn possession_message(vault: Option<VaultId>, person: PersonId, key: PublicKey, class: KeyClass) -> Vec<u8> {
    postcard::to_allocvec(&(vault, person, key, class)).expect("a possession statement encodes")
}

// ---------------------------------------------------------------------------------------------
// The folded rows of keys and waits
// ---------------------------------------------------------------------------------------------

/// The states of one key of a person (step 3, 1.6, "an owner's key"; TRIAL[people-3]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum KeyState {
    /// Not on the roster.
    None,
    /// Enrolled on our host's word; it speaks for nobody until the person's own binding (PE-6).
    Enrolled,
    /// "In, with that key": it speaks for the person.
    With,
    /// "In, without it": removed, for good (PE-9).
    Without,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyMove {
    Enrol,
    Bind,
    Remove,
}

/// Step 3, 1.6, "an owner's key", with the hosted state between (TRIAL[people-3]): the first and
/// fourth rows are 1.6's; the second, third and fifth carry 1.4's "the owner's first key" and
/// ARCH-0043 `#owner-enrol`.
pub static OWNER_KEY_LIFE: Life<KeyState, KeyMove> = Life {
    of: "People, step 3 1.6 (an owner's key)",
    rows: &[
        LifeRow { from: KeyState::None, by: KeyMove::Enrol, to: KeyState::With, keeps: &["PE-3", "PE-8", "PE-9"] },
        LifeRow { from: KeyState::None, by: KeyMove::Enrol, to: KeyState::Enrolled, keeps: &["PE-3", "PE-6", "PE-9"] },
        LifeRow { from: KeyState::Enrolled, by: KeyMove::Bind, to: KeyState::With, keeps: &["PE-6", "PE-7"] },
        LifeRow { from: KeyState::With, by: KeyMove::Remove, to: KeyState::Without, keeps: &["PE-9", "PE-10", "PE-11"] },
        LifeRow { from: KeyState::Enrolled, by: KeyMove::Remove, to: KeyState::Without, keeps: &["PE-9"] },
    ],
};

/// What the roster remembers of one key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyRecord {
    pub person: PersonId,
    pub class: KeyClass,
    pub state: KeyState,
    /// Enrolled for an Owner, vouched for as PE-3 asks: it may carry owner-grade acts. A key of a
    /// person who was no Owner when it was enrolled never becomes owner-grade by a role change.
    pub owner_grade: bool,
    /// A passkey, or a key only a passkey vouched for (PE-10).
    pub limited: bool,
    /// It once spoke for the person. "Has had an owner key" reads this (PE-7).
    pub was_bound: bool,
}

impl KeyRecord {
    fn live(&self) -> bool {
        self.state == KeyState::With
    }
}

/// The states of the way back in (step 3, 1.4, its third table; TRIAL[people-1]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WayBackState {
    /// No wait.
    Rooted,
    Waiting,
    Cancelled,
    Landed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WayBackMove {
    /// By sign-in and recovery PIN.
    Start,
    /// The settling machine's end "cancelled": a request reached it before the end.
    Cancel,
    /// The settling machine's end "landed".
    WaitEnds,
}

/// Step 3, 1.4, "The way back in", row by row.
pub static WAY_BACK_LIFE: Life<WayBackState, WayBackMove> = Life {
    of: "People, step 3 1.4 (the way back in)",
    rows: &[
        LifeRow { from: WayBackState::Rooted, by: WayBackMove::Start, to: WayBackState::Waiting, keeps: &["VA-4", "VA-7"] },
        LifeRow { from: WayBackState::Waiting, by: WayBackMove::Cancel, to: WayBackState::Cancelled, keeps: &["VA-5"] },
        LifeRow { from: WayBackState::Waiting, by: WayBackMove::WaitEnds, to: WayBackState::Landed, keeps: &["VA-4", "VA-5", "PE-9"] },
    ],
};

/// One wait of a way back in, as folded.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HoldRecord {
    pub person: PersonId,
    pub new_key: PublicKey,
    pub class: KeyClass,
    pub remove: Vec<PublicKey>,
    /// The new key's proof of possession, kept for the enrolment a landing writes.
    pub possession: Signature,
    pub ends_at: Moment,
    pub state: WayBackState,
    /// The machine that settles it ([`WayBackHeld::settles`]).
    pub settles: Id,
    /// Every request to cancel that counted, whenever it arrived: a set, so two machines that fold
    /// a request and the end in either order hold the same record.
    pub requests: BTreeSet<ActId>,
    /// The id of the hold's one end, once it is folded. A landing's enrolment and each of its
    /// removals name this act among their parents: that is the link to their own end.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_by: Option<ActId>,
}

// ---------------------------------------------------------------------------------------------
// The draft of an act
// ---------------------------------------------------------------------------------------------

/// The kind and payload of a signed act a move wants made. The Gate fills the frame (the vault,
/// the signer, its sequence, the parents, the authority clock), has it signed and folds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActDraft {
    pub kind: Name,
    pub payload: Vec<u8>,
}

impl ActDraft {
    pub fn of<T: Serialize>(kind: Name, payload: &T) -> ActDraft {
        ActDraft { kind, payload: postcard::to_allocvec(payload).expect("a payload encodes") }
    }
    /// The body to sign.
    pub fn body(self, vault: Option<VaultId>, signer: PublicKey, seq: u64, parents: Vec<ActId>, at: Moment) -> ActBody {
        ActBody { vault, kind: self.kind, payload: self.payload, signer, seq, parents, at, actor: None }
    }
    /// The body of an act made for `actor` and signed by a machine that signs people in (PE-12):
    /// the frame names the person beside the signer.
    pub fn body_for(self, actor: PersonId, vault: Option<VaultId>, signer: PublicKey, seq: u64, parents: Vec<ActId>, at: Moment) -> ActBody {
        ActBody { actor: Some(actor.0), ..self.body(vault, signer, seq, parents, at) }
    }
}

// ---------------------------------------------------------------------------------------------
// The fold
// ---------------------------------------------------------------------------------------------

/// Folds one of People's signed acts into People's part. On a refusal the part is unchanged: the
/// act counts for nothing. An act that counts records, for every key whose standing it started or
/// ended, its own id ([`PeoplePart::key_standing_acts`]).
pub fn fold_act_at(part: &mut PeoplePart, act: &SignedAct, handed: &Handed, ancestry: &Ancestry) -> Result<(), Refusal> {
    fold_seen(part, act, handed, Some(ancestry))
}

// TRIAL[join-T24-ancestry]: the Gate's fold calls this form, with no ancestry; an end "cancelled" then takes a request folded before it as seen. It goes when the Gate calls `fold_act_at`.
pub fn fold_act(part: &mut PeoplePart, act: &SignedAct, handed: &Handed) -> Result<(), Refusal> {
    fold_seen(part, act, handed, None)
}

fn fold_seen(part: &mut PeoplePart, act: &SignedAct, handed: &Handed, ancestry: Option<&Ancestry>) -> Result<(), Refusal> {
    let mut next = part.clone();
    fold_into(&mut next, act, handed, ancestry)?;
    next.note_standing(part, act.id());
    *part = next;
    Ok(())
}

/// The person a People act is about, read from its payload: the person the Gate asks Grant about
/// for `Handed::person_is_owner` and `person_is_last_owner`. For the invitee's accept it is the
/// invitee. `None` for a kind that is not People's or a payload that does not read. With it the
/// Gate need not read People's payloads itself (gate-g4-5).
pub fn person_about(part: &PeoplePart, act: &SignedAct) -> Option<PersonId> {
    let k = &act.body.kind;
    if *k == KIND_PERSON_ADMITTED {
        act.read::<Admitted>().map(|a| a.person)
    } else if *k == KIND_PERSON_PUT_OUT {
        act.read::<PutOut>().map(|a| a.person)
    } else if *k == KIND_PERSON_LET_BACK_IN {
        act.read::<LetBackIn>().map(|a| a.person)
    } else if *k == KIND_KEY_ENROLLED {
        act.read::<KeyEnrolment>().map(|a| a.person)
    } else if *k == KIND_KEY_REMOVED {
        act.read::<KeyRemoval>().map(|a| a.person)
    } else if *k == KIND_HUMAN_BINDING {
        act.read::<HumanBinding>().map(|a| a.person)
    } else if *k == KIND_RECOVERY_ROOT_SET {
        act.read::<RecoveryRootSet>().map(|a| a.person)
    } else if *k == KIND_WAY_BACK_HELD {
        act.read::<WayBackHeld>().map(|a| a.person)
    } else if *k == KIND_WAY_BACK_CANCEL_REQUESTED {
        act.read::<CancelRequest>().and_then(|a| part.hold(&a.hold).map(|h| h.person))
    } else if *k == KIND_WAY_BACK_ENDED {
        act.read::<WayBackEnd>().and_then(|a| part.hold(&a.hold).map(|h| h.person))
    } else if *k == KIND_SIGN_IN_SWITCH {
        part.person_of_key(&act.body.signer)
    } else if *k == KIND_INVITEE_ACCEPTED {
        act.read::<InviteeAccepted>().map(|a| a.admission.terms.person)
    } else if *k == KIND_INVITEE_ACCEPTED_BY_ACCOUNT {
        act.read::<InviteeAcceptedByAccount>().map(|a| a.admission.terms.person)
    } else if *k == KIND_SUDO_MARK {
        act.read::<SudoMark>().map(|a| a.person)
    } else if *k == KIND_COMPANION_BOUND {
        act.read::<BindCompanionArgs>().map(|a| a.agent)
    } else if *k == KIND_COMPANION_UNBOUND {
        act.read::<UnbindCompanionArgs>().map(|a| a.agent)
    } else {
        None
    }
}

/// The person whose power `Handed::power` must give for this act: the person the signing key
/// speaks for, except for the invitee's accept, which needs the INVITER's power to add people at
/// the accept's parents (the invitee is not in yet, and holds no Grant).
// TRIAL[people-11]: for an act a machine signs for the actor its frame names, `None` here: the Gate judges the power of the person People's answer proves (`whom::whom_signer_proves`).
pub fn power_judged_for(part: &PeoplePart, act: &SignedAct) -> Option<PersonId> {
    if act.body.kind == KIND_INVITEE_ACCEPTED {
        return act.read::<InviteeAccepted>().map(|a| a.admission.terms.inviter);
    }
    if act.body.kind == KIND_INVITEE_ACCEPTED_BY_ACCOUNT {
        return act.read::<InviteeAcceptedByAccount>().map(|a| a.admission.terms.inviter);
    }
    part.person_of_key(&act.body.signer)
}

fn read<T: for<'a> Deserialize<'a>>(act: &SignedAct) -> Result<T, Refusal> {
    act.read::<T>().ok_or_else(|| Refusal::new(words::BAD_PAYLOAD, format!("the payload of {} does not read", act.body.kind)))
}

fn refuse<T>(word: Name, why: &str) -> Result<T, Refusal> {
    Err(Refusal::new(word, why))
}

fn fold_into(p: &mut PeoplePart, act: &SignedAct, h: &Handed, ancestry: Option<&Ancestry>) -> Result<(), Refusal> {
    if h.rooting == Rooting::None {
        return refuse(words::NO_ROOT, "a vault with no root folds no signed act");
    }
    let k = &act.body.kind;
    // Card T23: a person's key speaks for its own person. An act it signs that names another person
    // as its actor is nobody's, as `whom_signer_proves` says of the same act. (An accept by account
    // names the invitee and is signed by a machine's key, which the roster never held.)
    let own = p.roster.get(&act.body.signer).map(|r| r.person).or(p.keys.get(&act.body.signer).copied());
    if let (Some(actor), Some(own)) = (act.body.actor, own)
        && actor != own.0
    {
        return refuse(words::KEY_NOT_BOUND, "the key that signed is not bound to the actor the act names");
    }
    // Card T24: what the recovery box releases opens a hold and signs nothing else (VA-5).
    if *k != KIND_WAY_BACK_HELD && p.signed_by_box(&act.body) {
        return refuse(words::BOX_OPENS_A_HOLD_ONLY, "the recovery root's key alone opens a hold; every other act of it needs the kit's second signature");
    }
    if *k == KIND_PERSON_ADMITTED {
        admitted(p, act, read(act)?, h)
    } else if *k == KIND_PERSON_PUT_OUT {
        put_out(p, act, read(act)?, h)
    } else if *k == KIND_PERSON_LET_BACK_IN {
        let_back_in(p, act, read(act)?, h, ancestry)
    } else if *k == KIND_KEY_ENROLLED {
        key_enrolled(p, act, read(act)?, h)
    } else if *k == KIND_KEY_REMOVED {
        key_removed(p, act, read(act)?, h)
    } else if *k == KIND_HUMAN_BINDING {
        human_binding(p, act, read(act)?, h)
    } else if *k == KIND_RECOVERY_ROOT_SET {
        recovery_root_set(p, act, read(act)?, h)
    } else if *k == KIND_WAY_BACK_HELD {
        way_back_held(p, act, read(act)?, h)
    } else if *k == KIND_WAY_BACK_CANCEL_REQUESTED {
        way_back_cancel_requested(p, act, read(act)?)
    } else if *k == KIND_WAY_BACK_ENDED {
        way_back_ended(p, act, read(act)?, h, ancestry)
    } else if *k == KIND_SIGN_IN_SWITCH {
        sign_in_switch(p, act, read(act)?, h)
    } else if *k == KIND_SUDO_MARK {
        sudo_mark(p, act, read(act)?, h)
    } else if *k == KIND_COMPANION_BOUND {
        companion_bound(p, act, read(act)?, h)
    } else if *k == KIND_COMPANION_UNBOUND {
        companion_unbound(p, act, read(act)?, h)
    } else if *k == KIND_INVITEE_ACCEPTED {
        invitee_accepted(p, act, read(act)?, h)
    } else if *k == KIND_INVITEE_ACCEPTED_BY_ACCOUNT {
        invitee_accepted_by_account(p, act, read(act)?, h)
    } else {
        refuse(words::NOT_PEOPLES_KIND, "this kind of signed act is not People's")
    }
}

/// True when our host signs for this person and the account still vouches for them: always for
/// a person who is no Owner ("their sign-in is theirs", ARCH-0096 7); for an Owner only while
/// the vault does not ask for an owner key (PE-7). An act that names its actor is made for that
/// person alone: our host's word for one person never vouches for an act about another.
fn host_vouches(p: &PeoplePart, h: &Handed, act: &SignedAct, person: &PersonId) -> bool {
    h.rooting.is_host(&act.body.signer) && act.body.actor.is_none_or(|actor| actor == person.0) && (!h.person_is_owner || !p.owner_key_required())
}

/// True when the signer acts AS AN OWNER for one of the two owning acts on an Owner (a put-out of
/// an Owner; another person's removal of a key of an Owner). Two answers, and both are asked:
/// - Grant's, handed in: the signer's person IS an Owner at the act's own parents
///   ([`Handed::signer_is_owner`]). A key keeps its owner grade when its person's role as Owner is
///   taken back, so the grade alone would let a former Owner reach an Owner with the old key.
/// - People's one answer ([`crate::whom::whom_signer_proves`]) of the part as it stands: the proof
///   is of owner grade: a bound owner key that is not limited, the kit, or on our host the first
///   Owner's own sign-in while the vault holds no owner key (PE-7). Never the word of a machine for
///   a signed-in member.
fn signs_as_an_owner(p: &PeoplePart, h: &Handed, act: &SignedAct) -> bool {
    h.signer_is_owner != Some(false)
        && crate::whom::whom_signer_proves(p, &h.rooting, &crate::whom::SignerSeen::as_folded(p, act)).is_some_and(|w| w.owner_grade())
}

/// [`signs_as_an_owner`] for an end that is already proved and lands on a later state. The grade is
/// read of the roster's record of the signing key WHATEVER ITS STATE: an end of the same moment
/// may have removed that key or put its person out, and the proof judged its standing (card T2).
/// A key the roster never held is our host's, for the first Owner's own sign-in while the vault
/// holds no owner key (PE-7); a machine's word for any other actor is never of owner grade.
fn proved_as_an_owner(p: &PeoplePart, h: &Handed, act: &SignedAct) -> bool {
    let key = &act.body.signer;
    h.signer_is_owner != Some(false)
        && match p.roster.get(key) {
            Some(r) => r.owner_grade && !r.limited,
            None => h.rooting.is_host(key) && !p.owner_key_required() && p.first.is_some_and(|first| act.body.actor.is_none_or(|actor| actor == first.0)),
        }
}

const NO_OWNERS_OWNER_KEY: &str = "an Owner is put out only by an Owner, with an owner key: no former Owner's key, no passkey, no other key, no sign-in once the vault has held an owner key";

fn require_in(p: &PeoplePart, person: &PersonId) -> Result<(), Refusal> {
    match p.standing(person) {
        None => refuse(words::PERSON_UNKNOWN, "the person is not on the roster"),
        Some(crate::Standing::Out) => refuse(words::PERSON_NOT_IN, "the person is not in"),
        Some(crate::Standing::In) => Ok(()),
    }
}

/// PE-13: a key our host holds is nobody's. Our host's own key is never enrolled for a person,
/// so it can neither bind itself nor become a recovery root (card T23; VA-7).
fn require_not_hosts(h: &Handed, key: &PublicKey) -> Result<(), Refusal> {
    if h.rooting.is_host(key) {
        return refuse(words::HOST_ALONE, "our host's own key is never a person's key");
    }
    Ok(())
}

fn require_fresh(p: &PeoplePart, key: &PublicKey) -> Result<(), Refusal> {
    if p.roster.contains_key(key) || p.keys.contains_key(key) {
        return refuse(words::KEY_NOT_FRESH, "this key was enrolled before; a key is never enrolled twice");
    }
    Ok(())
}

fn check_possession(
    act: &SignedAct,
    person: PersonId,
    key: PublicKey,
    class: KeyClass,
    possession: Option<&Signature>,
) -> Result<(), Refusal> {
    if act.body.signer == key {
        return Ok(());
    }
    let msg = possession_message(act.body.vault, person, key, class);
    match possession {
        Some(sig) if core_secret::verify(&key, PURPOSE_KEY_POSSESSION, &msg, sig) => Ok(()),
        _ => refuse(words::NO_POSSESSION, "the new key did not prove that its holder holds it"),
    }
}

fn admitted(p: &mut PeoplePart, act: &SignedAct, a: Admitted, h: &Handed) -> Result<(), Refusal> {
    use crate::person::{PERSON_LIFE, PersonMove, PersonState, state_in};
    let from = state_in(p, &a.person);
    if from == PersonState::In {
        return refuse(words::ALREADY_ON_ROSTER, "the person is already in: one record per person");
    }
    let by = if a.rooting {
        // The rows the first commit wrote, signed by the root in the rooting commit: only by the
        // root, and only before any key is on the roster, so our host cannot admit anyone later
        // by this path (VA-7).
        if h.rooting.root_key() != Some(act.body.signer) || !p.roster.is_empty() {
            return refuse(words::NOT_THE_ROOTING, "only the root admits by the rooting, before any key is enrolled");
        }
        // A row of the one machine other than the first came in by an accept there.
        let (from, by) = match (a.first, from) {
            (true, from) => (from, PersonMove::FirstCommit),
            (false, PersonState::Outside) => (PersonState::Invited, PersonMove::Accept),
            (false, from) => (from, PersonMove::Accept),
        };
        PERSON_LIFE.go(from, by, PersonState::In)?;
        if a.first && p.first.is_some_and(|f| f != a.person) {
            return refuse(words::NOT_THE_ROOTING, "the vault has another first person");
        }
        None
    } else {
        if a.first {
            return refuse(words::NOT_THE_ROOTING, "only the rooting admits the first person");
        }
        if h.power != Power::Holds {
            return refuse(words::SIGNER_LACKS_POWER, "the signer does not hold the power to add people");
        }
        // The accept move has closed the invitation in this same commit (Invited -> In).
        let from = if from == PersonState::Outside { PersonState::Invited } else { from };
        PERSON_LIFE.go(from, PersonMove::Accept, PersonState::In)?;
        h.judged_for.or_else(|| power_judged_for(p, act))
    };
    p.admit_by(a.person, a.kind, by);
    if a.first {
        p.first = Some(a.person);
        p.first_admission.get_or_insert(FirstAdmission { act: act.id(), root: act.body.signer, person: a.person });
    }
    Ok(())
}

fn put_out(p: &mut PeoplePart, act: &SignedAct, x: PutOut, h: &Handed) -> Result<(), Refusal> {
    use crate::person::{PERSON_LIFE, PersonMove, PersonState, state_in};
    let by = match x.how {
        PutOutHow::Leave => PersonMove::Leave,
        PutOutHow::Remove => PersonMove::Remove,
    };
    PERSON_LIFE.go(state_in(p, &x.person), by, PersonState::Out)?;
    if h.person_is_last_owner && !h.lockout_override {
        return Err(Refusal::new(words::LAST_OWNER, format!("the vault would lose its last Owner; {}", crate::start::LOCK_OUT_WAY)));
    }
    let signer = act.body.signer;
    let allowed = match x.how {
        PutOutHow::Leave => p.person_of_key(&signer) == Some(x.person) || host_vouches(p, h, act, &x.person),
        PutOutHow::Remove => {
            // Putting an Owner out is an owning act, as removing an Owner's key is (PE-11): the power
            // to remove, which the default roles give an Admin and a Deputy, does not carry it alone.
            if h.person_is_owner && !signs_as_an_owner(p, h, act) {
                return refuse(words::NOT_AN_OWNER_KEY, NO_OWNERS_OWNER_KEY);
            }
            h.power == Power::Holds
        }
    };
    if !allowed {
        return refuse(words::SIGNER_LACKS_POWER, "a person leaves on their own proof; a removal needs the power to remove");
    }
    p.put_out(&x.person);
    Ok(())
}

/// True when the signer may sign `people.person_let_back_in`: either as an Owner (owner key,
/// Owner's kit, or first Owner sign-in before an owner key), or with a live bound key of their
/// own when the fold verified a separate `people.owner_open.let_back_in` opening
/// ([`Handed::let_back_in_opened`]), with no separate frame actor (`ActBody::actor == None`).
fn signs_let_back_in(p: &PeoplePart, h: &Handed, act: &SignedAct) -> bool {
    if signs_as_an_owner(p, h, act) {
        return true;
    }
    h.let_back_in_opened
        && act.body.actor.is_none()
        && crate::whom::whom_signer_proves(
            p,
            &h.rooting,
            &crate::whom::SignerSeen::as_folded(p, act),
        )
        .is_some_and(|w| w.how() == crate::whom::HowProved::OwnKey)
}

/// A person who left or was put out comes back in (the owner's ruling on removal; ARCH-0043: what
/// they wrote stayed theirs). An owning act: an Owner with an owner key or kit
/// ([`signs_as_an_owner`]), or a proved actor's own key when separately opened through
/// `people.owner_open.let_back_in` ([`signs_let_back_in`]); ordinary add/remove power does not
/// carry it. Their keys that were not removed speak for them again; a removed key stays removed
/// (PE-9).
fn let_back_in(p: &mut PeoplePart, act: &SignedAct, x: LetBackIn, h: &Handed, ancestry: Option<&Ancestry>) -> Result<(), Refusal> {
    use crate::person::{PERSON_LIFE, PersonMove, PersonState, state_in};
    let from = state_in(p, &x.person);
    if from == PersonState::In {
        return refuse(words::ALREADY_ON_ROSTER, "the person is already in");
    }
    if from == PersonState::Outside {
        return refuse(words::PERSON_UNKNOWN, "only a person who was in the vault is let back in");
    }
    if !signs_let_back_in(p, h, act) {
        return refuse(words::NOT_AN_OWNER_KEY, "a person is let back in only by an Owner, with an owner key");
    }
    PERSON_LIFE.go(from, PersonMove::LetBackIn, PersonState::In)?;
    // Folded without the log's ancestry (in order, one act after another), it lifts every open put-out.
    p.let_back_in(&x.person, act.id(), |out| ancestry.is_none_or(|a| crate::had_seen(out, &act.body.parents, a)));
    Ok(())
}

/// Who may bind or unbind: one for whom it is their own to do ([`BindCompanionArgs::is_their_own`],
/// [`UnbindCompanionArgs::is_their_own`]), or a holder of the verb's power. Asked before anything else, so that nobody
/// else learns anything of the persons named.
fn require_own_or_power(own: bool, holds: bool) -> Result<(), Refusal> {
    if own || holds {
        return Ok(());
    }
    refuse(
        words::MAY_NOT_BIND_COMPANION,
        "with no power a person binds to themself an agent they brought in or unbinds one they are \
         behind, and an agent unbinds itself: anything else needs the power by a Grant",
    )
}

fn require_an_agent(p: &PeoplePart, agent: &PersonId) -> Result<(), Refusal> {
    require_in(p, agent)?;
    if p.kind(agent) != Some(PersonKind::Agent) {
        return refuse(words::NOT_AN_AGENT, "only an agent is bound as a companion");
    }
    Ok(())
}

/// People's rule of a bind, for the verb's body and for the fold alike. `direct`: the caller, when they act for
/// themself by no other call; `holds`: whether the caller holds the verb's power by a Grant.
pub fn may_bind_companion(
    p: &PeoplePart,
    a: &BindCompanionArgs,
    direct: Option<PersonId>,
    holds: bool,
) -> Result<(), Refusal> {
    require_own_or_power(direct.is_some_and(|by| a.is_their_own(p, by)), holds)?;
    require_an_agent(p, &a.agent)?;
    require_in(p, &a.behind)?;
    if a.behind == a.agent {
        return refuse(words::COMPANION_OF_ITSELF, "an agent is not its own companion");
    }
    Ok(())
}

/// People's rule of an unbind, for the verb's body; the values as in [`may_bind_companion`].
pub fn may_unbind_companion(
    p: &PeoplePart,
    a: &UnbindCompanionArgs,
    direct: Option<PersonId>,
    holds: bool,
) -> Result<(), Refusal> {
    require_own_or_power(direct.is_some_and(|by| a.is_their_own(p, by)), holds)?;
    require_an_agent(p, &a.agent)?;
    match p.companion_of(&a.agent) {
        Some(_) => Ok(()),
        None => refuse(words::NOT_BOUND, "the agent is bound to nobody"),
    }
}

fn companion_bound(
    p: &mut PeoplePart,
    act: &SignedAct,
    a: BindCompanionArgs,
    h: &Handed,
) -> Result<(), Refusal> {
    let by = h.judged_for.or_else(|| power_judged_for(p, act));
    may_bind_companion(p, &a, by, h.power == Power::Holds)?;
    p.companion_of.insert(a.agent, a.behind);
    Ok(())
}

/// The kept entry goes, also when the agent or the person behind it went out on a machine the signer had not heard of:
/// an entry left would bind the agent again once they are let back in.
fn companion_unbound(
    p: &mut PeoplePart,
    act: &SignedAct,
    a: UnbindCompanionArgs,
    h: &Handed,
) -> Result<(), Refusal> {
    let by = h.judged_for.or_else(|| power_judged_for(p, act));
    let own = by.is_some_and(|by| a.is_their_own(p, by));
    require_own_or_power(own, h.power == Power::Holds)?;
    match p.companion_of.remove(&a.agent) {
        Some(_) => Ok(()),
        None => refuse(words::NOT_BOUND, "the agent is bound to nobody"),
    }
}

/// What vouches for a new key.
enum Voucher {
    /// A live key already bound to the same person.
    OwnKey(KeyRecord),
    /// The person's recovery root (the kit): no wait.
    RecoveryRoot,
    /// Our host, on the person's sign-in, while the account vouches.
    Host,
    /// Start A: the owner's key that roots the vault enrols itself, in the rooting commit.
    FirstAct,
    /// TRIAL[people-6]: a holder of the power to add people, for a person who holds no key yet.
    PowerHolder(KeyRecord),
    /// A hold that landed names this key, and the machine that settled it signs (card T24).
    LandedHold { owner_grade: bool },
}

/// The landed hold of `person` that the signing machine settled, whose end is a parent of `act`,
/// and that `fits`: what lets the settling machine write a landing's enrolment and removals as
/// acts of their own. Each such act is bound to its own end: it names that end among its parents.
fn landed_by_signer<'a>(p: &'a PeoplePart, act: &SignedAct, h: &Handed, person: &PersonId, fits: impl Fn(&HoldRecord) -> bool) -> Option<&'a HoldRecord> {
    p.holds.values().find(|hold| {
        hold.state == WayBackState::Landed
            && hold.person == *person
            && h.signer_machine == Some(hold.settles)
            && hold.ended_by.is_some_and(|end| act.body.parents.contains(&end))
            && fits(hold)
    })
}

fn voucher_of(p: &PeoplePart, act: &SignedAct, person: &PersonId, key: &PublicKey, h: &Handed) -> Result<Voucher, Refusal> {
    let signer = act.body.signer;
    let signer_rec = p.roster.get(&signer).copied().filter(|r| r.live() && p.is_in(&r.person));
    if let Some(r) = signer_rec {
        if r.person == *person {
            return Ok(if r.class == KeyClass::RecoveryRoot { Voucher::RecoveryRoot } else { Voucher::OwnKey(r) });
        }
    }
    // Before our host's own rule: on a hosted vault the settling machine IS our host, and what a
    // landed hold names is the one thing it enrols for an Owner who has held a key (VA-7 stands).
    if landed_by_signer(p, act, h, person, |hold| hold.new_key == *key).is_some() {
        let owner_grade = p.recovery_roots.get(person).and_then(|r| p.roster.get(r)).is_some_and(|r| r.owner_grade);
        return Ok(Voucher::LandedHold { owner_grade });
    }
    if h.rooting.is_host(&signer) {
        return if host_vouches(p, h, act, person) {
            Ok(Voucher::Host)
        } else {
            // PE-7 and VA-7: once the vault has held an owner key, our host never enrols one alone.
            refuse(words::HOST_ALONE, "once the vault has held an owner key, the account alone no longer vouches")
        };
    }
    if matches!(h.rooting, Rooting::SelfHosted { root } if root == signer && root == *key)
        && p.roster.is_empty()
        && p.first == Some(*person)
    {
        return Ok(Voucher::FirstAct);
    }
    let holds_none = !p.roster.values().any(|r| r.person == *person);
    match signer_rec {
        Some(r) if holds_none && h.power == Power::Holds => Ok(Voucher::PowerHolder(r)),
        _ => refuse(words::NO_VOUCHER, "nothing that is already the person's vouches for the new key"),
    }
}

fn key_enrolled(p: &mut PeoplePart, act: &SignedAct, e: KeyEnrolment, h: &Handed) -> Result<(), Refusal> {
    require_in(p, &e.person)?;
    require_fresh(p, &e.key)?;
    require_not_hosts(h, &e.key)?;
    if e.class == KeyClass::RecoveryRoot {
        return refuse(words::BAD_PAYLOAD, "a recovery root is set by its own kind of act");
    }
    check_possession(act, e.person, e.key, e.class, e.possession.as_ref())?;
    let hosted = matches!(h.rooting, Rooting::Hosted { .. });
    // (binds now, owner-grade, limited)
    let (bind, grade, limited) = match voucher_of(p, act, &e.person, &e.key, h)? {
        // TRIAL[people-22]: a member's key vouches only a member's key, so an Owner added later gets an owner key only through their recovery root.
        Voucher::OwnKey(r) => {
            if r.limited && r.class != KeyClass::Passkey {
                return refuse(words::LIMITED_KEY, "a key only a passkey vouched for vouches for no further key");
            }
            (true, r.owner_grade, r.limited)
        }
        Voucher::RecoveryRoot => (true, true, false),
        Voucher::Host => (false, true, false),
        Voucher::FirstAct => (true, true, false),
        Voucher::PowerHolder(r) => {
            if r.limited {
                return refuse(words::LIMITED_KEY, "a passkey vouches for no other person's key");
            }
            if h.person_is_owner && !r.owner_grade {
                return refuse(words::NOT_AN_OWNER_KEY, "an Owner's first key is vouched for by an owner key");
            }
            (!hosted, r.owner_grade, false)
        }
        Voucher::LandedHold { owner_grade } => {
            if !landed_by_signer(p, act, h, &e.person, |hold| hold.new_key == e.key && hold.class == e.class).is_some() {
                return refuse(words::BAD_PAYLOAD, "a landing enrols the key in the class its hold names");
            }
            (true, owner_grade, false)
        }
    };
    let to = if bind { KeyState::With } else { KeyState::Enrolled };
    OWNER_KEY_LIFE.go(KeyState::None, KeyMove::Enrol, to)?;
    let rec = KeyRecord {
        person: e.person,
        class: e.class,
        state: to,
        owner_grade: h.person_is_owner && grade,
        limited: limited || e.class == KeyClass::Passkey,
        was_bound: bind,
    };
    p.roster.insert(e.key, rec);
    if bind {
        p.bind_key(e.person, e.key);
    }
    Ok(())
}

fn human_binding(p: &mut PeoplePart, act: &SignedAct, b: HumanBinding, _h: &Handed) -> Result<(), Refusal> {
    require_in(p, &b.person)?;
    let Some(rec) = p.roster.get(&b.key).copied().filter(|r| r.person == b.person) else {
        return refuse(words::KEY_NOT_LIVE, "the key is not enrolled for this person");
    };
    if act.body.signer != b.key {
        // PE-6: "a Hosted fold refuses a human binding the host signs alone".
        return refuse(words::BINDING_NOT_SELF, "a binding is signed by the key it binds, never by the host alone");
    }
    OWNER_KEY_LIFE.go(rec.state, KeyMove::Bind, KeyState::With)?;
    p.roster.insert(b.key, KeyRecord { state: KeyState::With, was_bound: true, ..rec });
    p.bind_key(b.person, b.key);
    Ok(())
}

fn key_removed(p: &mut PeoplePart, act: &SignedAct, r: KeyRemoval, h: &Handed) -> Result<(), Refusal> {
    let Some(rec) = p.roster.get(&r.key).copied().filter(|x| x.person == r.person && x.state != KeyState::Without) else {
        return refuse(words::KEY_NOT_LIVE, "the key is not live for this person");
    };
    let signer = act.body.signer;
    let signer_rec = p.roster.get(&signer).copied().filter(|x| x.live() && p.is_in(&x.person));
    let held_owner_key = rec.owner_grade && rec.was_bound;
    let allowed = if signer == r.key || landed_by_signer(p, act, h, &r.person, |hold| hold.remove.contains(&r.key)).is_some() {
        // The key itself; or a removal of a landing, written by the machine that settled the hold
        // as an act of its own: an end as card T2 has it.
        true
    } else if let Some(s) = signer_rec {
        if s.limited {
            return refuse(words::LIMITED_KEY, "a passkey, or a key only a passkey vouched for, removes no other key");
        }
        if s.person == r.person {
            true
        } else {
            // PE-11, and its reach to every key of an Owner: one who came in as a member holds keys
            // of no owner grade, and the power to remove alone must not leave them keyless.
            if (held_owner_key || h.person_is_owner) && !signs_as_an_owner(p, h, act) {
                return refuse(words::NOT_AN_OWNER_KEY, "another person removes an owner key, or any key of an Owner, only as an Owner, with an owner key");
            }
            h.power == Power::Holds
        }
    } else if h.rooting.is_host(&signer) {
        if held_owner_key {
            return refuse(words::HOST_ALONE, "the host never removes an owner key");
        }
        host_vouches(p, h, act, &r.person)
    } else {
        false
    };
    if !allowed {
        return refuse(words::NO_VOUCHER, "the signer may not remove this key");
    }
    end_key(p, &r, rec)
}

/// What a removal writes once it counts: the key's state, its binding, and the person's recovery
/// root and its anchor when the key was that root. One place for the ordinary fold and for
/// [`fold_proved_end`].
fn end_key(p: &mut PeoplePart, r: &KeyRemoval, rec: KeyRecord) -> Result<(), Refusal> {
    OWNER_KEY_LIFE.go(rec.state, KeyMove::Remove, KeyState::Without)?;
    p.roster.insert(r.key, KeyRecord { state: KeyState::Without, ..rec });
    p.unbind_key(&r.key);
    if p.recovery_roots.get(&r.person) == Some(&r.key) {
        p.recovery_roots.remove(&r.person);
        p.anchors.remove(&r.person);
    }
    Ok(())
}

/// For the Gate's fold of an end that is already proved (card T2; a key's removal or a
/// put-out): it writes what the end writes WITHOUT judging its signer's standing again, since an
/// end of the same moment may have removed that signer. The roster's key state, the binding, the
/// recovery root and its anchor, the person's standing and the end's act are written as
/// [`fold_act_at`] writes them, so two ends of one moment give the same part in either order. On a
/// refusal the part is unchanged.
///
/// ONE RULE IS JUDGED AGAIN, against the state the end LANDS on: a removal of a person who is an
/// Owner there. The signer of an end picks its parents, so a removal can be proved on a branch from
/// before the give that made its person an Owner. `handed` says it of the landing:
/// - `person_is_owner`: Grant's answer of the state the end lands on (not of the end's own branch);
/// - `signer_is_owner`: Grant's answer for the signer at the act's own parents, as in the ordinary fold.
///
/// With `person_is_owner`, the removal lands only when its signer was an Owner and the roster's
/// record of the signing key is of owner grade ([`proved_as_an_owner`]); else it counts for nothing
/// with `people.not_an_owner_key`. With the strictest values ([`Handed::new`]) nothing is asked,
/// and the end lands as it was proved.
pub fn fold_proved_end(part: &mut PeoplePart, act: &SignedAct, handed: &Handed, ancestry: &Ancestry) -> Result<(), Refusal> {
    let _ = ancestry;
    use crate::person::{PERSON_LIFE, PersonMove, PersonState, state_in};
    let mut next = part.clone();
    let k = &act.body.kind;
    if *k == KIND_KEY_REMOVED {
        let r: KeyRemoval = read(act)?;
        let Some(rec) = next.roster.get(&r.key).copied().filter(|x| x.person == r.person) else {
            return refuse(words::KEY_NOT_LIVE, "the key is not enrolled for this person");
        };
        if rec.state != KeyState::Without {
            end_key(&mut next, &r, rec)?;
        }
    } else if *k == KIND_PERSON_PUT_OUT {
        let x: PutOut = read(act)?;
        let by = match x.how {
            PutOutHow::Leave => PersonMove::Leave,
            PutOutHow::Remove => PersonMove::Remove,
        };
        if x.how == PutOutHow::Remove && handed.person_is_owner && !proved_as_an_owner(&next, handed, act) {
            return refuse(words::NOT_AN_OWNER_KEY, NO_OWNERS_OWNER_KEY);
        }
        let from = state_in(&next, &x.person);
        if from != PersonState::Out {
            PERSON_LIFE.go(from, by, PersonState::Out)?;
            next.put_out(&x.person);
        } else {
            // A second proved put-out of one moment is kept beside the first: what an act "had
            // seen of the person's put-outs" is then one answer, whichever of them the fold met first.
            next.put_out_acts.entry(x.person).or_default().insert(act.id());
        }
    } else {
        return refuse(words::BAD_PAYLOAD, "only a key's removal or a put-out is an end");
    }
    next.note_standing(part, act.id());
    *part = next;
    Ok(())
}

fn recovery_root_set(p: &mut PeoplePart, act: &SignedAct, s: RecoveryRootSet, h: &Handed) -> Result<(), Refusal> {
    require_in(p, &s.person)?;
    require_fresh(p, &s.root)?;
    require_not_hosts(h, &s.root)?;
    let signer = act.body.signer;
    let Some(sr) = p.roster.get(&signer).copied().filter(|x| x.live() && x.person == s.person) else {
        // VA-7: the root is the person's own; our host never sets it.
        return refuse(words::NO_VOUCHER, "the recovery root is set by a key of the person's own");
    };
    if sr.limited {
        return refuse(words::LIMITED_KEY, "a passkey sets no recovery root");
    }
    check_possession(act, s.person, s.root, KeyClass::RecoveryRoot, s.possession.as_ref())?;
    require_fresh(p, &s.anchor)?;
    require_not_hosts(h, &s.anchor)?;
    if s.anchor == s.root {
        return refuse(words::BAD_PAYLOAD, "the kit's second key is another key than the authority key");
    }
    if let Some(old) = p.recovery_roots.get(&s.person).copied()
        && let Some(oldr) = p.roster.get(&old).copied()
    {
        OWNER_KEY_LIFE.go(oldr.state, KeyMove::Remove, KeyState::Without)?;
        p.roster.insert(old, KeyRecord { state: KeyState::Without, ..oldr });
        p.unbind_key(&old);
    }
    OWNER_KEY_LIFE.go(KeyState::None, KeyMove::Enrol, KeyState::With)?;
    let rec = KeyRecord {
        person: s.person,
        class: KeyClass::RecoveryRoot,
        state: KeyState::With,
        owner_grade: h.person_is_owner && sr.owner_grade,
        limited: false,
        was_bound: true,
    };
    p.roster.insert(s.root, rec);
    p.bind_key(s.person, s.root);
    p.recovery_roots.insert(s.person, s.root);
    p.anchors.insert(s.person, s.anchor);
    Ok(())
}

fn way_back_held(p: &mut PeoplePart, act: &SignedAct, w: WayBackHeld, h: &Handed) -> Result<(), Refusal> {
    require_in(p, &w.person)?;
    // VA-7: only the person's recovery root, released to them after sign-in and recovery PIN,
    // starts this way back in; our host's key never does.
    let Some(root) = p.recovery_roots.get(&w.person).copied() else {
        return refuse(words::NO_RECOVERY_ROOT, "the person has no recovery root");
    };
    if act.body.signer != root || !p.roster.get(&root).is_some_and(|r| r.live()) {
        return refuse(words::NO_RECOVERY_ROOT, "only the person's live recovery root starts the way back in");
    }
    require_fresh(p, &w.new_key)?;
    require_not_hosts(h, &w.new_key)?;
    if w.class == KeyClass::RecoveryRoot {
        return refuse(words::BAD_PAYLOAD, "the way back in enrols a device key or a passkey");
    }
    check_possession(act, w.person, w.new_key, w.class, Some(&w.possession))?;
    for k in &w.remove {
        if *k == root || !p.roster.get(k).is_some_and(|r| r.person == w.person && r.state != KeyState::Without) {
            return refuse(words::KEY_NOT_LIVE, "a key to remove is not a live key of this person");
        }
    }
    // The end is the hold's stamp plus the wait in force at its parents: the opener picks neither,
    // and no reader's clock is asked.
    let Some(wait) = h.recovery_wait else {
        return refuse(words::WAIT_NOT_IN_FORCE, "no hold counts until the recovery wait in force at its parents is handed in (the Setting people.recovery_wait_ms)");
    };
    if w.ends_at != Moment(act.body.at.0.saturating_add(wait)) {
        return refuse(words::WAIT_NOT_IN_FORCE, "the hold's end is its stamp plus the recovery wait in force (the Setting people.recovery_wait_ms)");
    }
    // Only the machine at the vault's root at the hold's parents settles it; the payload's word
    // alone proves nothing (card T24).
    if h.root_machine != Some(w.settles) {
        return refuse(words::HOLD_NAMES_NO_SETTLER, "the hold names a machine to settle it that is not the machine at the vault's root at its parents");
    }
    WAY_BACK_LIFE.go(WayBackState::Rooted, WayBackMove::Start, WayBackState::Waiting)?;
    p.holds.insert(
        act.id(),
        HoldRecord {
            person: w.person,
            new_key: w.new_key,
            class: w.class,
            remove: w.remove,
            possession: w.possession,
            ends_at: w.ends_at,
            state: WayBackState::Waiting,
            settles: w.settles,
            requests: BTreeSet::new(),
            ended_by: None,
        },
    );
    Ok(())
}

/// A request to cancel (card T24, VA-5): by any key of the person, or by their kit (the box's key
/// alone was refused before this rule). It is kept on the hold and changes no standing, whenever
/// it arrives: the settling machine answers it with the hold's one end, or it came too late: the
/// hold had landed.
fn way_back_cancel_requested(p: &mut PeoplePart, act: &SignedAct, a: CancelRequest) -> Result<(), Refusal> {
    let Some(person) = p.holds.get(&a.hold).map(|hold| hold.person) else {
        return refuse(words::HOLD_NOT_WAITING, "no such wait");
    };
    if p.person_of_key(&act.body.signer) != Some(person) {
        return refuse(words::NO_VOUCHER, "only a key of the person, or their kit, asks to cancel their wait");
    }
    p.holds.entry(a.hold).and_modify(|hold| {
        hold.requests.insert(act.id());
    });
    Ok(())
}

/// The ONE end of a hold (card T24, VA-5): it counts only from the machine the hold names, and
/// only once. "Cancelled" names a request that counted and that the end has seen; "landed"
/// carries a stamp at or past the end the hold names. Everything is read from the log, so every
/// machine gives the same verdict in every arrival order; no reader's clock is asked. A landing
/// enrols and removes nothing itself: the settling machine writes the enrolment and each removal
/// as acts of their own, in the same commit.
fn way_back_ended(p: &mut PeoplePart, act: &SignedAct, e: WayBackEnd, h: &Handed, ancestry: Option<&Ancestry>) -> Result<(), Refusal> {
    let Some(hold) = p.holds.get(&e.hold).cloned() else {
        return refuse(words::HOLD_NOT_WAITING, "no such wait");
    };
    if h.signer_machine != Some(hold.settles) {
        return refuse(words::NO_VOUCHER, "only the machine the hold names settles it");
    }
    if hold.state != WayBackState::Waiting {
        return refuse(words::HOLD_NOT_WAITING, "the hold has its end already; it is settled once");
    }
    let state = match e.how {
        HowEnded::Cancelled { request } => {
            let seen = ancestry.is_none_or(|a| crate::had_seen(&request, &act.body.parents, a));
            if !hold.requests.contains(&request) || !seen {
                return refuse(words::HOLD_NOT_WAITING, "the end names no request to cancel that counted and that it had seen");
            }
            WAY_BACK_LIFE.go(hold.state, WayBackMove::Cancel, WayBackState::Cancelled)?
        }
        HowEnded::Landed => {
            if act.body.at < hold.ends_at {
                return refuse(words::WAIT_NOT_OVER, "the wait has not ended");
            }
            // VA-5: a request the end had seen cancels; a landing after it is refused. A request
            // the end had not seen is too late.
            if let Some(a) = ancestry {
                if hold.requests.iter().any(|r| crate::had_seen(r, &act.body.parents, a)) {
                    return refuse(words::HOLD_NOT_WAITING, "the end had seen a request to cancel: it cancels, it does not land");
                }
            }
            require_in(p, &hold.person)?;
            WAY_BACK_LIFE.go(hold.state, WayBackMove::WaitEnds, WayBackState::Landed)?
        }
    };
    p.holds.insert(e.hold, HoldRecord { state, ended_by: Some(act.id()), ..hold });
    Ok(())
}

fn sign_in_switch(p: &mut PeoplePart, act: &SignedAct, s: SignInSwitch, h: &Handed) -> Result<(), Refusal> {
    if !matches!(h.rooting, Rooting::Hosted { .. }) {
        return refuse(words::NOT_HOSTED, "the switch back to web sign-in exists only on our host");
    }
    // "counts ONLY with the cosign of a live owner proof key": a web session alone never turns it.
    let Some(r) = p.roster.get(&act.body.signer).copied().filter(|r| r.live() && r.owner_grade && p.is_in(&r.person)) else {
        return refuse(words::NOT_AN_OWNER_KEY, "the switch is made with an owner key, never without one");
    };
    if r.limited {
        return refuse(words::LIMITED_KEY, "a passkey turns no switch");
    }
    p.sign_in_switch = Some(s.saw.into_iter().collect::<BTreeSet<_>>());
    Ok(())
}

/// `people.invitee_accepted` (second pass): the inviter's yes is the co-signed terms inside the
/// act; the link's secret opens their commitment; the invitee's new key signs the act and is bound
/// in it. `Handed::power` is the INVITER's power to add people at the act's parents
/// ([`power_judged_for`]); `Handed::person_is_owner` says whether the same commit makes the
/// invitee an Owner (Grant's rows of that commit).
// TRIAL[people-18]: PE-5 is not checked here: the act does not say which machine carried it; only the named machine's accept move holds it.
fn invitee_accepted(p: &mut PeoplePart, act: &SignedAct, a: InviteeAccepted, h: &Handed) -> Result<(), Refusal> {
    use crate::invitee::CoSigner;
    use crate::person::{PERSON_LIFE, PersonMove, PersonState};
    let t = &a.admission.terms;
    let cosigner = inviter_said_yes(p, act, &a.admission, &a.secret, ProofAsked::Key, h)?;
    if act.body.signer != a.key {
        return refuse(words::BINDING_NOT_SELF, "the invitee's own new key signs the accept that binds it");
    }
    if t.invitee_key.is_some_and(|k| k != a.key) {
        return refuse(words::NOT_THE_INVITEE, "the invitation names another key for its invitee");
    }
    invitation_still_open(p, act, &a.admission)?;
    require_fresh(p, &a.key)?;
    require_not_hosts(h, &a.key)?;
    if a.class == KeyClass::RecoveryRoot {
        return refuse(words::BAD_PAYLOAD, "the invitee's first key is a device key or a passkey");
    }
    // PE-3: an Owner's first key is vouched for by an owner key; our host's word never makes one.
    let vouch_grade = match cosigner {
        CoSigner::Key(r) => r.owner_grade,
        CoSigner::Host => false,
    };
    if h.person_is_owner && !vouch_grade {
        return refuse(words::NOT_AN_OWNER_KEY, "an Owner's first key is vouched for by an owner key");
    }
    // The invitation's own row closed in the commit of the accept (Invited -> In).
    PERSON_LIFE.go(PersonState::Invited, PersonMove::Accept, PersonState::In)?;
    OWNER_KEY_LIFE.go(KeyState::None, KeyMove::Enrol, KeyState::With)?;
    p.admit_by(t.person, t.kind, h.judged_for.or(Some(t.inviter)));
    p.roster.insert(
        a.key,
        KeyRecord {
            person: t.person,
            class: a.class,
            state: KeyState::With,
            owner_grade: h.person_is_owner && vouch_grade,
            limited: a.class == KeyClass::Passkey,
            was_bound: true,
        },
    );
    p.bind_key(t.person, a.key);
    p.accepted.insert(t.invitation);
    Ok(())
}

/// What both forms of an invitee's accept ask of the inviter's yes: the terms are this vault's and
/// co-signed for the proof this accept brings (`asks`), by a key that may give the inviter's yes;
/// the inviter holds the power to add people; the link's secret opens the terms' commitment.
fn inviter_said_yes(
    p: &PeoplePart,
    act: &SignedAct,
    admission: &InviterAdmission,
    secret: &[u8; 32],
    asks: ProofAsked,
    h: &Handed,
) -> Result<crate::invitee::CoSigner, Refusal> {
    let t = &admission.terms;
    if t.vault != act.body.vault {
        return refuse(words::ADMISSION_MISMATCH, "the invitation's terms are another vault's");
    }
    if !admission.verifies_asking(asks) {
        return refuse(words::BAD_PROOF, "the co-signature over the invitation's terms does not verify for the proof this accept brings");
    }
    let cosigner = crate::invitee::co_signer(p, &h.rooting, admission)?;
    if h.power != Power::Holds {
        return refuse(words::SIGNER_LACKS_POWER, "the inviter does not hold the power to add people");
    }
    if crate::invitee::secret_commitment(&t.invitation, secret) != t.secret {
        return refuse(words::INVITATION_SECRET_WRONG, "the secret does not open the invitation");
    }
    Ok(cosigner)
}

/// PE-4 and PE-1 for both forms of the accept: the invitation had not run out when the accept was
/// signed, no accept spent it, and its person is not on the roster.
fn invitation_still_open(p: &PeoplePart, act: &SignedAct, admission: &InviterAdmission) -> Result<(), Refusal> {
    let t = &admission.terms;
    if act.body.at >= t.ends_at {
        return refuse(words::INVITATION_RAN_OUT, "the invitation had run out when the accept was signed");
    }
    if p.accepted.contains(&t.invitation) {
        return refuse(words::INVITATION_CLOSED, "the invitation was accepted already");
    }
    if crate::person::state_in(p, &t.person) != crate::person::PersonState::Outside {
        return refuse(words::ALREADY_ON_ROSTER, "the person is on the roster already: one record per person");
    }
    Ok(())
}

/// `people.sudo_mark` (card T23-FIRST-KEY): it counts only on a hosted vault, signed by our host for the first Owner
/// (the act names no actor: our host's key speaks for them), or by a machine that holds the power to sign people in
/// at the act's parents, for the person as its actor; with a last use not later than the act and not before the mode
/// opened. It is kept with its signer, for the change signed right after it.
fn sudo_mark(p: &mut PeoplePart, act: &SignedAct, m: SudoMark, h: &Handed) -> Result<(), Refusal> {
    let by_host = matches!(h.rooting, Rooting::Hosted { host } if host == act.body.signer) && act.body.actor.is_none() && p.first_person() == Some(m.person);
    let by_machine = matches!(h.rooting, Rooting::Hosted { .. }) && h.signs_people_in.is_some() && act.body.actor == Some(m.person.0);
    if !(by_host || by_machine) || m.last_use > act.body.at || m.opened_at > m.last_use {
        return refuse(words::NOT_SIGNED_IN_HERE, "a sudo mode's mark is signed on a hosted vault by the machine that may sign people in, for the person as its actor");
    }
    p.note_sudo_mark(act.id(), m, act.body.signer);
    Ok(())
}

/// `people.invitee_accepted_by_account` (card T23): the invited person accepts with the link's
/// secret and their account at the machine that admits the invitation. The act is that machine's:
/// it names the invitee as its actor, and it counts only from the machine the terms name (PE-5),
/// holding the power to sign people in (`Handed::signs_people_in`). The inviter's yes is the one
/// they signed for an account. The act admits the person, binds the account and spends the
/// invitation. It binds no key (PE-13), and it makes no Owner: an invitation to be an Owner asks
/// for a key.
fn invitee_accepted_by_account(p: &mut PeoplePart, act: &SignedAct, a: InviteeAcceptedByAccount, h: &Handed) -> Result<(), Refusal> {
    use crate::person::{PERSON_LIFE, PersonMove, PersonState};
    let t = &a.admission.terms;
    inviter_said_yes(p, act, &a.admission, &a.secret, ProofAsked::Account, h)?;
    // A machine's key is nobody's (PE-13): a key the roster ever held for a person signs no accept by account.
    if h.signs_people_in != Some(t.machine) || act.body.actor != Some(t.person.0) || p.roster.contains_key(&act.body.signer) {
        return refuse(
            words::NOT_SIGNED_IN_HERE,
            "an accept by account is signed by the machine the invitation names, holding the power to sign people in, for the invitee as its actor",
        );
    }
    invitation_still_open(p, act, &a.admission)?;
    if h.person_is_owner {
        return refuse(words::NOT_AN_OWNER_KEY, "an invitation to be an Owner asks for a key");
    }
    PERSON_LIFE.go(PersonState::Invited, PersonMove::Accept, PersonState::In)?;
    p.admit_by(t.person, t.kind, h.judged_for.or(Some(t.inviter)));
    p.accounts.insert(t.person, crate::AccountBound { machine: t.machine, subject: a.subject, by: Some(act.id()) });
    p.accepted.insert(t.invitation);
    Ok(())
}
