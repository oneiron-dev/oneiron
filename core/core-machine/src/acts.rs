//! The rules of Machine's own kinds of signed act (step 2, seam 3: "Machine: profiles and the pick
//! of the home"; step 3, 1.9: "a machine's profile, a restored machine's join, the pick of the home
//! machine").
//!
//! The Gate folds. For one act: Vault checks the frame; then this rule is called with Machine's part
//! as it stood at the act's parents and the values the Gate fills ([`Handed`]). Machine sits above
//! People and Grant, so their parts come in as values and Machine asks them who the signer is
//! (People: which person a key speaks for; Grant with People: is that person an Owner). Whether a
//! signer holds a named power is Grant's judgement and comes in as [`Power`], as in People's
//! `Handed`.
// CHOICE[C7]: Machine keeps the rule of its own kinds of signed act; the Gate folds; the rule takes values.
// CHOICE[C38]: pairing and how far a machine is trusted stay in Machine; what a copy holds and the hand-over of the home are Replica's.

pub use crate::merge::{Answer, AnswerProof};
use crate::key_records;
use crate::pairing::{self, PairingLinkId, TemporaryUse};
use crate::removal::{EndTaken, ProvedFullCopies, ends_that_count_for_nothing, in_vaults_order, removal_leaves_a_full_copy};
use crate::settings::grant_reaches_vault;
use crate::{
    Admission, DeviceClass, DisplayName, Facts, MACHINE_LIFE, MachineClass, MachineId, MachineMove, MachinePart, MachineRecord, MachineStanding,
    MachineState, Residence, settings::ResidenceLevel, words,
};
use core_grant::GrantPart;
use core_people::{PeoplePart, PersonId, PersonKind, Power, Rooting};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_rows::act::{ActParts, FoldRule};
use core_rows::scope::Moment;
use core_secret::{PublicKey, ReceivingKey, Signature};
use core_vault::{ActId, Ancestry, SignedAct, VaultId};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// The machine of the rooting commit (step 2, 4.5, start A or B, item 3: "this machine's profile").
pub const KIND_FIRST_MACHINE: Name = Name::new("machine.first_machine");
/// Table 1.9 "pair": the machine's signed identity for this vault.
pub const KIND_PAIRED: Name = Name::new("machine.paired");
/// Table 1.9 "say whose it is and what it is for", "change its role", "settle": a signed profile.
pub const KIND_PROFILE: Name = Name::new("machine.profile");
/// Table 1.9 "confirm" a held answer.
pub const KIND_ANSWER_CONFIRMED: Name = Name::new("machine.answer_confirmed");
/// Table 1.9 "let it drop" (TRIAL[machine-2]: the table writes nothing; a fold changes only by an act).
pub const KIND_ANSWER_DROPPED: Name = Name::new("machine.answer_dropped");
/// Table 1.9 "remove": a signed revision that restricts.
pub const KIND_REMOVED: Name = Name::new("machine.removed");
/// The pick of the home machine (step 3, 1.13: "the pick, a signed act of Machine's kind").
pub const KIND_HOME_PICKED: Name = Name::new("machine.home_picked");
/// A restored copy joins as a machine (step 3, 1.9 and 1.13 "join").
pub const KIND_RESTORED_COPY_JOINED: Name = Name::new("machine.restored_copy_joined");
/// This agent may act on this machine (GR-8; ARCH-0093 1.6: "by the spawn that started it there,
/// or by the explicit move act").
pub const KIND_AGENT_NAMED: Name = Name::new("machine.agent_named");
/// A temporary machine leaves when its job's try closes (DESIGN.md 3.4 "A temporary machine": "a
/// Machine whose Grant ends with its job"): table 1.9 "remove", with the job and the try named.
pub const KIND_JOB_ENDED: Name = Name::new("machine.job_ended");

/// A machine states the key it receives sealed things with (card T26).
pub const KIND_RECEIVING_KEY: Name = Name::new("machine.receiving_key");
/// A recipient's key record enters staged ([`crate::key_records`]).
pub const KIND_KEY_RECORD_PUBLISHED: Name = Name::new("machine.key_record_published");
/// A staged key record becomes the one senders take.
pub const KIND_KEY_RECORD_ACTIVATED: Name = Name::new("machine.key_record_activated");
/// A key record that no live capsule names is retired.
pub const KIND_KEY_RECORD_RETIRED: Name = Name::new("machine.key_record_retired");
/// A machine pins the post-quantum key its receipts are signed with ([`crate::signing_pin`]).
pub const KIND_SIGNING_KEY_PINNED: Name = Name::new("machine.signing_key_pinned");
/// A capsule sealed in this act's commit names key records: the inventory's answer as a value of the log.
pub const KIND_KEY_RECORDS_NAMED: Name = Name::new("machine.key_records_named");
/// A capsule that named key records ended (opened and adopted, taken back, wrapped again): it names none from here on.
pub const KIND_KEY_RECORDS_RELEASED: Name = Name::new("machine.key_records_released");

pub const KIND_NAME_SET: Name = Name::new("machine.name_set");

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NameSet {
    pub machine: MachineId,
    pub name: DisplayName,
}

/// Machine's kinds of signed act.
pub const ACT_KINDS: &[Name] = &[
    KIND_FIRST_MACHINE,
    KIND_PAIRED,
    KIND_PROFILE,
    KIND_ANSWER_CONFIRMED,
    KIND_ANSWER_DROPPED,
    KIND_REMOVED,
    KIND_HOME_PICKED,
    KIND_RESTORED_COPY_JOINED,
    KIND_AGENT_NAMED,
    KIND_JOB_ENDED,
    KIND_RECEIVING_KEY,
    KIND_KEY_RECORD_PUBLISHED,
    KIND_KEY_RECORD_ACTIVATED,
    KIND_KEY_RECORD_RETIRED,
    KIND_KEY_RECORDS_NAMED,
    KIND_KEY_RECORDS_RELEASED,
    KIND_SIGNING_KEY_PINNED,
    KIND_NAME_SET,
];

/// Card T2: Machine's kinds that are an END: all each does is take a machine's standing away. The
/// seam's Register field for them is [`MachineFold`]'s `ends`.
pub const END_KINDS: &[Name] = &[KIND_REMOVED, KIND_JOB_ENDED];

/// Card T2: the standing an act of Machine's ends: the machine a removal or the end of a temporary
/// machine's job names, or none. The Gate proves such an act on its own branch (the fold of
/// `Ancestry::branch_of(end)`, then [`fold_act`]) and hands it to [`MachinePart::hold_end`]. The
/// Grants of that machine end with it ([`crate::removal::grants_ended_by_removal`]).
pub fn ends(act: &SignedAct) -> Option<MachineId> {
    if act.body.kind == KIND_REMOVED {
        act.read::<Removal>().map(|x| x.machine)
    } else if act.body.kind == KIND_JOB_ENDED {
        act.read::<JobEnded>().map(|x| x.machine)
    } else {
        None
    }
}

// ---------------------------------------------------------------------------------------------
// Payloads
// ---------------------------------------------------------------------------------------------

/// `machine.first_machine`, signed by the root key in the rooting commit.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FirstMachine {
    pub key: PublicKey,
    /// The machine signs its own identity for this vault (identity hub `#machine-profile-built`).
    pub possession: Signature,
    pub owner: PersonId,
    pub class: MachineClass,
    /// The device class the machine's host declared; the root's signature on this act approves it.
    pub device: DeviceClass,
}

/// `machine.paired`: what the owner's yes admits. Every machine that folds it checks the joining
/// machine's proof over the link's challenge and the pin it was given.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Paired {
    pub key: PublicKey,
    pub link: PairingLinkId,
    pub challenge: [u8; 32],
    /// The fingerprint of the pin the joining machine received (vault, checkpoint, roots, quorum).
    pub pin_print: core_base::fingerprint::Id,
    pub possession: Signature,
    /// The machine that showed the link and admitted it (MA-5).
    pub admitted_on: MachineId,
    pub temporary: Option<TemporaryUse>,
    /// The device class the joining machine's host declared; the Owner's yes approves it.
    pub device: DeviceClass,
}

#[derive(Deserialize)]
struct LegacyTemporaryUse {
    job: core_base::fingerprint::Id,
    cutoff: Moment,
}

#[derive(Deserialize)]
struct LegacyPaired {
    key: PublicKey,
    link: PairingLinkId,
    challenge: [u8; 32],
    pin_print: core_base::fingerprint::Id,
    possession: Signature,
    admitted_on: MachineId,
    temporary: Option<LegacyTemporaryUse>,
    device: DeviceClass,
}

impl Paired {
    /// Decodes a `machine.paired` act payload, also reading legacy payloads written before
    /// `TemporaryUse::job` became optional.
    pub fn from_bytes(bytes: &[u8]) -> Option<Paired> {
        if let Ok(p) = postcard::from_bytes::<Paired>(bytes) {
            return Some(p);
        }
        let legacy: LegacyPaired = postcard::from_bytes(bytes).ok()?;
        Some(Paired {
            key: legacy.key,
            link: legacy.link,
            challenge: legacy.challenge,
            pin_print: legacy.pin_print,
            possession: legacy.possession,
            admitted_on: legacy.admitted_on,
            temporary: legacy.temporary.map(|t| TemporaryUse { job: Some(t.job), cutoff: t.cutoff }),
            device: legacy.device,
        })
    }
}

/// `machine.profile`: "the machine, its owner, its keys, its role" (table 1.9). The machine's key
/// is the one it paired with and stays (a profile carries none).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileAnswer {
    pub machine: MachineId,
    pub owner: PersonId,
    pub class: MachineClass,
    pub revision: u64,
}

/// `machine.answer_confirmed` and `machine.answer_dropped`: the answer, by its act.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnswerRef {
    pub machine: MachineId,
    pub answer: ActId,
}

/// Why a machine was removed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RemovalReason {
    /// An Owner removed it.
    ByOwner,
    /// The machine gave itself up (a temporary machine at the end of its job, or a box retired).
    GaveUp,
}

/// `machine.removed`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Removal {
    pub machine: MachineId,
    pub reason: RemovalReason,
}

/// `machine.home_picked`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HomePick {
    pub machine: MachineId,
}

/// `machine.restored_copy_joined`: a restored install with a key of its own joins as a machine.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RestoredCopyJoined {
    pub key: PublicKey,
    pub possession: Signature,
    /// The machine whose saved image the copy was made from, when known.
    pub image_of: Option<MachineId>,
}

/// `machine.agent_named`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentNamed {
    pub agent: PersonId,
    pub machine: MachineId,
    /// Set for the explicit move act: the naming on that machine ends.
    pub moved_from: Option<MachineId>,
}

/// `machine.receiving_key`: signed by the machine's own signing key, which is the proof that the
/// two keys are one machine's ("a key signs its own binding").
// TRIAL[machine-21]: the receiving key rides an act of its own, so no payload that is signed today changes its bytes; once the signed payloads have a form with named fields it belongs in `machine.first_machine` and `machine.paired` (card T26, step 3 1.4: the first commit writes "this machine's two keys and its name"), and this kind goes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReceivingKeyStated {
    pub machine: MachineId,
    pub key: ReceivingKey,
}

/// `machine.job_ended`: the end of a temporary machine's job is a fact of the log, not an end
/// date. Signed by the machine itself, or by an Owner.
// CHOICE[C41]: a sandbox or rented box that joins for one job is a Machine whose standing ends with the job; the provider is a pack.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobEnded {
    pub machine: MachineId,
    /// The job it was paired for (`TemporaryUse::job`).
    pub job: core_base::fingerprint::Id,
    /// The try whose close ended the job: Run's id, a plain value (Run sits above Machine).
    pub closed_try: core_base::fingerprint::Id,
}

/// True when `x` is among the ancestors of an act with these parents (strictly).
pub(crate) fn saw(parents: &[ActId], ancestry: &Ancestry, x: &ActId) -> bool {
    parents.contains(x) || parents.iter().any(|p| ancestry.is_ancestor(x, p))
}

// ---------------------------------------------------------------------------------------------
// Values handed down
// ---------------------------------------------------------------------------------------------

/// The values the Gate hands to [`fold_act`]. Each field says whose it is.
#[derive(Clone, Copy, Debug)]
pub struct Handed<'a> {
    /// Vault's: how the vault is rooted (People's form of it).
    pub rooting: Rooting,
    /// People's part, as it stood at the act's parents.
    pub people: &'a PeoplePart,
    /// Grant's part, as it stood at the act's parents.
    pub grants: &'a GrantPart,
    /// Vault's: the ancestry of the whole log this machine holds (VA-11; MA-3's "saw both").
    pub ancestry: &'a Ancestry,
    /// Grant's judgement of the signer for the named power the kind needs: for
    /// `machine.agent_named` by someone who is no Owner, [`crate::powers::NAME_AGENT`] at the vault.
    pub power: Power,
    /// Replica's: the signing machine's own copy has joined (RP-15: a copy that has not joined
    /// vouches for no other). Read only by `machine.restored_copy_joined`.
    pub signer_joined: bool,
    /// People's ONE answer for this act (card T23: "whom does this signer prove, at these
    /// parents"). Machine keeps no rule of its own of who a key speaks for.
    pub signer_proves: SignerProves,
    /// Secret's: the signer's public key, for the seam's form of the fold ([`MachineFold`]), whose
    /// act parts carry only the key's id. [`fold_act`] reads the key from the signed act itself.
    pub signer_key: Option<PublicKey>,
    /// Replica's: the machines it proved full at the act's parents. Read only by the ends
    /// (`machine.removed`, `machine.job_ended`) through [`crate::removal_leaves_a_full_copy`].
    /// `None`: nothing handed, and no machine counts as a surviving full copy.
    pub full_copies: Option<&'a ProvedFullCopies>,
    /// Setting's: the vault's risky `machine.remove_last_full_copy` at the act's parents. Read only
    /// by the ends, as `full_copies`.
    pub last_copy_allowed: bool,
    /// Setting's verdict for this act's signer on the risky key `machine.home_pick` at the act's
    /// parents (a Grant of the Owner's that names it, or the mark the Owner moved to normal). Read
    /// only by `machine.home_picked`; an Owner picks whatever it says.
    pub home_pick_allowed: bool,
    /// Vault's fold order of the log (`core_vault::Ancestry::order`, its `acts`): "later in Vault's
    /// order" for the ends of one moment. `None`: the ends are ordered parents first by
    /// `ancestry`, ties by act id.
    pub order: Option<&'a [ActId]>,
    /// Secret's inventory: the key records a live capsule names, judged at the act's parents. Read
    /// only by `machine.key_record_retired`. `None`: nothing handed, and no retirement counts.
    pub live_capsules: Option<&'a crate::key_records::LiveCapsules>,
    /// The Gate's verdict for this act's signer (card T24): the signer acts AS AN OWNER for this
    /// act. People's one answer proves the person at owner grade (never a limited key, never our
    /// host's key alone), and that person held an Owner's Grant that stood at the act's parents:
    /// the Grants as the act knew them, never the membership or the Grants of now. Read only by
    /// the three kinds of a key record ([`crate::key_records`]), which read neither `grants` nor
    /// `people` for it. `false`: nothing handed, and an Owner-only act of a key record counts for
    /// nothing.
    pub signer_acts_as_owner: bool,
    /// Gate/Grant's: for `machine.name_set` alone, whether the act's signer holds a verified
    /// Owner-access opening (`machine.owner_open.set_name`) at the act's parents. Ignored by
    /// every other Machine kind; defaults to `false` in [`Handed::new`].
    pub name_set_opened: bool,
}

/// People's answer to "whom does this signer prove, at these parents" (card T23, PE-12), as the
/// value the Gate hands in: a key bound to that person, or a machine that may sign people in at
/// which the person's record binds an account.
// CHOICE[T23]: whom a signer proves is People's one answer, handed in; Machine's own rule is only that a machine's word is never possession.
// TRIAL[join-people-answer]: People's one answer is not in this tree; until the Gate fills it, `NotAsked` reads People's part for the signer's key and keeps the trial's rule for our host's pairing (machine-3), which goes with this variant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignerProves {
    /// The Gate has not asked People.
    NotAsked,
    /// The signer proves this person.
    Person(PersonId),
    /// The signer proves nobody.
    Nobody,
}

impl<'a> Handed<'a> {
    /// The strictest values beside the parts: no power, the signer's copy not joined.
    pub fn new(rooting: Rooting, people: &'a PeoplePart, grants: &'a GrantPart, ancestry: &'a Ancestry) -> Handed<'a> {
        Handed { rooting, people, grants, ancestry, power: Power::Lacks, signer_joined: false, signer_proves: SignerProves::NotAsked, signer_key: None, full_copies: None, last_copy_allowed: false, home_pick_allowed: false, order: None, live_capsules: None, signer_acts_as_owner: false, name_set_opened: false }
    }
}

/// Who signed, as Machine reads it from the parts handed in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Signer {
    Owner(PersonId),
    Person(PersonId),
    Machine(MachineId),
    OurHost,
    Other,
}

pub(crate) fn signer_of(p: &MachinePart, act: &Seen<'_>, h: &Handed<'_>) -> Signer {
    let key = &act.signer;
    let proved = match h.signer_proves {
        SignerProves::Person(person) => Some(person),
        SignerProves::Nobody => None,
        SignerProves::NotAsked => h.people.person_of_key(key),
    };
    if let Some(person) = proved {
        return if core_grant::is_owner(person, h.grants, h.people) { Signer::Owner(person) } else { Signer::Person(person) };
    }
    if let Some(m) = p.machine_of_key(key)
        && p.stood_for(&m, &act.id, &act.parents, h.ancestry)
    {
        return Signer::Machine(m);
    }
    if matches!(h.rooting, Rooting::Hosted { host } if host == *key) {
        return Signer::OurHost;
    }
    Signer::Other
}

// ---------------------------------------------------------------------------------------------
// The fold
// ---------------------------------------------------------------------------------------------

/// Folds one of Machine's signed acts into Machine's part. On a refusal the part is unchanged: the
/// act counts for nothing.
pub fn fold_act(part: &mut MachinePart, act: &SignedAct, handed: &Handed<'_>) -> Result<(), Refusal> {
    let seen = Seen {
        id: act.id(),
        kind: &act.body.kind,
        payload: &act.body.payload,
        signer: act.body.signer,
        actor: act.body.actor,
        parents: &act.body.parents,
        vault: act.body.vault,
        at: act.body.at,
    };
    fold_seen(part, &seen, handed)
}

fn fold_seen(part: &mut MachinePart, act: &Seen<'_>, handed: &Handed<'_>) -> Result<(), Refusal> {
    // A display name is independent of the signed profile's revision.
    if *act.kind == KIND_NAME_SET {
        return set_name(part, act, handed);
    }
    let mut next = part.clone();
    fold_into(&mut next, act, handed)?;
    *part = next;
    Ok(())
}

/// One act as Machine's rules read it: the same values from a signed act ([`fold_act`]) and from the
/// seam's plain parts with the signer's key handed in ([`MachineFold`]).
pub(crate) struct Seen<'a> {
    pub(crate) id: ActId,
    kind: &'a Name,
    payload: &'a [u8],
    pub(crate) signer: PublicKey,
    actor: Option<Id>,
    pub(crate) parents: &'a [ActId],
    pub(crate) vault: Option<VaultId>,
    at: Moment,
}

/// Machine's one fold rule in the one form of every notion's (`core_rows::act::FoldRule`, card T1),
/// with the Register field of card T2: which standing each kind ends.
#[derive(Clone, Copy, Debug, Default)]
pub struct MachineFold;

/// The standing Machine's end kinds end: a machine's being in.
pub const STANDING_MACHINE: Name = Name::new("machine.standing");

impl FoldRule for MachineFold {
    type Part = MachinePart;
    type Handed<'a> = Handed<'a>;
    fn kinds(&self) -> &[Name] {
        ACT_KINDS
    }
    /// The parts carry the signer by its key's id; the Gate hands the key itself in
    /// [`Handed::signer_key`], and a key that is not the act's signer counts for nothing.
    fn fold_act(&self, part: &mut MachinePart, act: &ActParts, handed: &Handed<'_>) -> Result<(), Refusal> {
        let Some(signer) = handed.signer_key.filter(|k| k.id() == act.signer) else {
            let why = if act.kind == KIND_NAME_SET {
                "the signer's key does not match"
            } else {
                "the signer's key was not handed in with the act's parts"
            };
            return refuse(words::SIGNER_NOT_ALLOWED, why);
        };
        let parents: Vec<ActId> = act.parents.iter().map(|p| ActId(p.0)).collect();
        let seen = Seen {
            id: ActId(act.id),
            kind: &act.kind,
            payload: &act.payload,
            signer,
            actor: None,
            parents: &parents,
            vault: act.vault.map(|v| VaultId(v.0)),
            at: act.at,
        };
        fold_seen(part, &seen, handed)
    }
    /// Which machine an act ends is read from the act by [`ends`].
    fn ends(&self, kind: &Name) -> Option<Name> {
        END_KINDS.contains(kind).then_some(STANDING_MACHINE)
    }
}

fn read<T: for<'a> Deserialize<'a>>(act: &Seen<'_>) -> Result<T, Refusal> {
    postcard::from_bytes(act.payload).map_err(|_| unreadable(act.kind))
}

fn unreadable(kind: &Name) -> Refusal {
    Refusal::new(words::PAYLOAD_UNREADABLE, format!("the payload of {kind} does not read"))
}

pub(crate) fn refuse<T>(word: Name, why: &str) -> Result<T, Refusal> {
    Err(Refusal::new(word, why))
}

fn fold_into(p: &mut MachinePart, act: &Seen<'_>, h: &Handed<'_>) -> Result<(), Refusal> {
    if h.rooting == Rooting::None {
        return refuse(words::NO_ROOT, "a vault with no root is one machine: it has no profile and folds no signed act");
    }
    let one = p.end_one_machine();
    let k = act.kind;
    if *k == KIND_FIRST_MACHINE {
        first_machine(p, act, read(act)?, h, one)
    } else if *k == KIND_PAIRED {
        let payload = Paired::from_bytes(act.payload).ok_or_else(|| unreadable(act.kind))?;
        paired(p, act, payload, h)
    } else if *k == KIND_PROFILE {
        profile(p, act, read(act)?, h)
    } else if *k == KIND_ANSWER_CONFIRMED {
        confirm_or_drop(p, act, read(act)?, h, MachineMove::Confirm)
    } else if *k == KIND_ANSWER_DROPPED {
        confirm_or_drop(p, act, read(act)?, h, MachineMove::LetDrop)
    } else if *k == KIND_REMOVED {
        removed(p, act, read(act)?, h)
    } else if *k == KIND_HOME_PICKED {
        home_picked(p, act, read(act)?, h)
    } else if *k == KIND_RESTORED_COPY_JOINED {
        restored_copy_joined(p, act, read(act)?, h)
    } else if *k == KIND_AGENT_NAMED {
        agent_named(p, act, read(act)?, h)
    } else if *k == KIND_JOB_ENDED {
        job_ended(p, act, read(act)?, h)
    } else if *k == KIND_RECEIVING_KEY {
        receiving_key(p, act, read(act)?, h)
    } else if *k == KIND_KEY_RECORD_PUBLISHED {
        key_records::published(p, act, read(act)?, h)
    } else if *k == KIND_KEY_RECORD_ACTIVATED {
        key_records::activated(p, act, read(act)?, h)
    } else if *k == KIND_KEY_RECORD_RETIRED {
        key_records::retired(p, act, read(act)?, h)
    } else if *k == KIND_SIGNING_KEY_PINNED {
        crate::signing_pin::pinned(p, act, read(act)?, h)
    } else if *k == KIND_KEY_RECORDS_NAMED {
        key_records::named_by_capsule(p, act, read(act)?, h)
    } else if *k == KIND_KEY_RECORDS_RELEASED {
        key_records::released_by_capsule(p, act, read(act)?, h)
    } else {
        refuse(words::NOT_MACHINE_KIND, "this kind of signed act is not Machine's")
    }
}

/// True when the signer may sign `machine.name_set`: either as an Owner
/// (`Handed::signer_acts_as_owner`), or with a live bound own key of an in-vault person when
/// the fold verified a separate `machine.owner_open.set_name` opening
/// (`Handed::name_set_opened`), with no separate frame actor and never a machine or
/// recovery-root key.
fn signs_name_set(
    part: &MachinePart,
    signer: &PublicKey,
    actor: Option<Id>,
    h: &Handed<'_>,
) -> bool {
    if h.signer_acts_as_owner {
        return true;
    }
    if !h.name_set_opened
        || actor.is_some()
        || part.machine_of_key(signer).is_some()
        || h.people.recovery_root_holder(signer).is_some()
    {
        return false;
    }
    let Some(bound) = h.people.person_of_key(signer) else {
        return false;
    };
    match h.signer_proves {
        SignerProves::Person(p) => p == bound,
        SignerProves::NotAsked => true,
        SignerProves::Nobody => false,
    }
}

fn set_name(part: &mut MachinePart, act: &Seen<'_>, h: &Handed<'_>) -> Result<(), Refusal> {
    if h.rooting == Rooting::None {
        return refuse(words::NO_ROOT, "a signed machine name needs a root");
    }
    if !signs_name_set(part, &act.signer, act.actor, h) {
        return refuse(
            words::NOT_AN_OWNER,
            "a machine is named by a holder of machine.power.set_name: every Owner, or anyone an Owner gave it to",
        );
    }
    let set: NameSet = postcard::from_bytes(act.payload).map_err(|_| {
        Refusal::new(words::PAYLOAD_UNREADABLE, "the machine name does not read")
    })?;
    if !part.is_in(&set.machine) {
        return refuse(words::UNKNOWN_MACHINE, "the machine is not in the vault");
    }
    part.display_names.insert(set.machine, set.name);
    Ok(())
}

fn require_owner(p: &MachinePart, act: &Seen<'_>, h: &Handed<'_>) -> Result<PersonId, Refusal> {
    match signer_of(p, act, h) {
        Signer::Owner(person) => Ok(person),
        _ => refuse(words::NOT_AN_OWNER, "this act needs the key of an Owner of the vault"),
    }
}

/// A key that already speaks for a person or names a machine cannot be a new machine's: "a key two
/// machines share, a key that is also a roster or actor key" poison a machine (identity hub).
fn require_new_key(p: &MachinePart, key: &PublicKey, h: &Handed<'_>) -> Result<MachineId, Refusal> {
    let id = MachineId::of_key(key);
    if let Some(r) = p.record(&id) {
        return if r.standing == MachineStanding::Removed {
            refuse(words::REMOVED, "this machine was removed, for good")
        } else {
            refuse(words::KNOWN_KEY, "a machine joins once: this key is already a machine of the vault")
        };
    }
    if h.people.person_of_key(key).is_some() || h.people.key_record(key).is_some() {
        return refuse(words::KNOWN_KEY, "this key is a person's key, not a machine's");
    }
    Ok(id)
}

fn admit_new(p: &mut MachinePart, id: MachineId, key: PublicKey, class: MachineClass, facts: Facts) {
    p.machines.insert(
        id,
        MachineRecord { id, key, class, residence: Residence(ResidenceLevel::DEFAULT as u8), standing: MachineStanding::In },
    );
    p.facts.insert(id, facts);
}

// CHOICE[C49]: the first machine's profile is one act of the rooting commit, on the chain of the first act (start A or B, item 3).
fn first_machine(p: &mut MachinePart, act: &Seen<'_>, x: FirstMachine, h: &Handed<'_>, one: Option<MachineId>) -> Result<(), Refusal> {
    if p.first_done || !p.machines.is_empty() {
        return refuse(words::FIRST_MACHINE_TWICE, "the vault's first machine is written once, in the rooting commit");
    }
    if one.is_some_and(|m| m != MachineId::of_key(&x.key)) {
        return refuse(words::NOT_THE_ONE_MACHINE, "the rooting signs the profile of the name this machine already has: its signing key's");
    }
    if h.rooting.root_key() != Some(act.signer) {
        return refuse(words::NOT_THE_ROOT, "the first machine is signed by the key that roots the vault");
    }
    if matches!(h.rooting, Rooting::Hosted { .. }) && x.class != MachineClass::Hosted {
        return refuse(words::CUSTODIAL_CLASS, "our host's key answers only for a hosted machine, never yours, work or rented");
    }
    if !core_secret::verify(&x.key, pairing::PURPOSE_PAIRING_POSSESSION, &pairing::first_machine_message(act.vault, &x.key), &x.possession) {
        return refuse(words::BAD_POSSESSION, "the machine did not sign its own identity for this vault");
    }
    if !h.people.is_in(&x.owner) {
        return refuse(words::OWNER_NOT_IN, "the machine's owner is not a person who is in");
    }
    let id = require_new_key(p, &x.key, h)?;
    MACHINE_LIFE.go(MachineState::New, MachineMove::FirstMachine, MachineState::Answered)?;
    let answer = Answer {
        act: act.id,
        revision: 1,
        owner: x.owner,
        class: x.class,
        proof: AnswerProof::Root,
        confirmed_by: None,
        dropped_by: None,
        saw: BTreeSet::new(),
    };
    let facts = Facts { device: x.device, ..Facts::admitted(Admission::FirstMachine, act.id, vec![answer], None) };
    admit_new(p, id, x.key, x.class, facts);
    p.first_done = true;
    Ok(())
}

/// MA-1: the owner's yes is the signature of an Owner's key on the machine that showed the link.
/// On a hosted vault where no owner key was ever bound, our host's key signs on the owner's
/// sign-in ("on a hosted vault with no enrolled owner key nothing waits, because the managed node
/// stands for him there", ARCH-0086 1.6).
fn paired(p: &mut MachinePart, act: &Seen<'_>, x: Paired, h: &Handed<'_>) -> Result<(), Refusal> {
    match signer_of(p, act, h) {
        Signer::Owner(_) => {}
        // TRIAL[machine-3]: only while the Gate does not hand People's answer (`SignerProves::NotAsked`): a pairing our host signs is taken as the owner's yes while the vault never held an owner key. With the answer handed in, our host's word arrives as the Owner it proves (card T23) and this arm is never read.
        Signer::OurHost if h.signer_proves == SignerProves::NotAsked && !h.people.owner_key_required() => {}
        _ => return refuse(words::NOT_AN_OWNER, "a machine pairs only on the owner's yes, signed by an Owner's key"),
    }
    if p.used_links.contains(&x.link) {
        return refuse(words::LINK_USED, "this pairing link was used before: it works once");
    }
    if !p.is_in(&x.admitted_on) {
        return refuse(words::THIS_MACHINE_NOT_IN, "the machine that showed the link is not in the vault");
    }
    let message = pairing::pairing_message(&x.link, &x.challenge, &x.pin_print, &x.key, x.device);
    if !core_secret::verify(&x.key, pairing::PURPOSE_PAIRING_POSSESSION, &message, &x.possession) {
        return refuse(words::BAD_POSSESSION, "the joining machine did not prove its key over this link's challenge, pin and device class");
    }
    let id = require_new_key(p, &x.key, h)?;
    MACHINE_LIFE.go(MachineState::New, MachineMove::Pair, MachineState::Paired)?;
    let facts = Facts { device: x.device, ..Facts::admitted(Admission::Paired { link: x.link, admitted_on: x.admitted_on }, act.id, Vec::new(), x.temporary) };
    // TRIAL[machine-10]: the fixed record needs a class before any answer; the least trusted owned class stands in, and `class_in_force` says None.
    admit_new(p, id, x.key, MachineClass::Rented, facts);
    p.used_links.insert(x.link);
    Ok(())
}

pub(crate) fn live_machine(p: &MachinePart, machine: &MachineId) -> Result<(), Refusal> {
    match p.record(machine).map(|r| r.standing) {
        None => refuse(words::UNKNOWN_MACHINE, "no such machine in the vault"),
        Some(MachineStanding::Removed) => refuse(words::REMOVED, "this machine was removed, for good"),
        Some(MachineStanding::In) => Ok(()),
    }
}

fn profile(p: &mut MachinePart, act: &Seen<'_>, x: ProfileAnswer, h: &Handed<'_>) -> Result<(), Refusal> {
    live_machine(p, &x.machine)?;
    if !h.people.is_in(&x.owner) {
        return refuse(words::OWNER_NOT_IN, "the machine's owner is not a person who is in");
    }
    // A machine's word is never possession (card T23, PE-13): signed by the key of the machine the
    // answer is about, the answer is carried, whoever that key's sign-in proves.
    let own = p.machine_of_key(&act.signer) == Some(x.machine);
    let proof = match signer_of(p, act, h) {
        Signer::Owner(_) if own => AnswerProof::Carried,
        Signer::Owner(_) => AnswerProof::Owner,
        Signer::Machine(m) if m == x.machine => AnswerProof::Carried,
        Signer::OurHost => AnswerProof::Carried,
        _ => return refuse(words::SIGNER_NOT_ALLOWED, "a profile is signed by an Owner, or carried by the machine itself"),
    };
    let from = p.state(&x.machine);
    if proof == AnswerProof::Carried && !matches!(from, MachineState::Paired | MachineState::Held) {
        return refuse(words::CARRIED_OVER_ANSWER, "a machine cannot say of itself what it is once an Owner has answered");
    }
    let facts = p.facts.get(&x.machine).ok_or_else(|| Refusal::new(words::UNKNOWN_MACHINE, "no facts for this machine"))?;
    let seen: BTreeSet<ActId> =
        facts.answers.iter().filter(|a| saw(&act.parents, h.ancestry, &a.act)).map(|a| a.act).collect();
    if x.revision == 0 || facts.answers.iter().any(|a| seen.contains(&a.act) && a.revision >= x.revision) {
        return refuse(words::REVISION_NOT_HIGHER, "a new answer has a revision higher than every answer it saw");
    }
    let answer = Answer {
        act: act.id,
        revision: x.revision,
        owner: x.owner,
        class: x.class,
        proof,
        confirmed_by: None,
        dropped_by: None,
        saw: seen,
    };
    let f = p.facts.get_mut(&x.machine).expect("the facts were read just above");
    f.answers.push(answer);
    let to = p.state(&x.machine);
    let by = match (from, to) {
        (MachineState::Paired | MachineState::Held, MachineState::Answered | MachineState::Held) => MachineMove::Answer,
        (_, MachineState::Conflict) => MachineMove::ArriveConcurrent,
        (MachineState::Conflict, _) => MachineMove::Settle,
        _ => MachineMove::ChangeClass,
    };
    MACHINE_LIFE.go(from, by, to)?;
    sync_class(p, &x.machine);
    Ok(())
}

/// The fixed record's class follows the answer in force.
fn sync_class(p: &mut MachinePart, machine: &MachineId) {
    if let Some(class) = p.class_in_force(machine)
        && let Some(r) = p.machines.get_mut(machine)
    {
        r.class = class;
    }
}

fn confirm_or_drop(p: &mut MachinePart, act: &Seen<'_>, x: AnswerRef, h: &Handed<'_>, by: MachineMove) -> Result<(), Refusal> {
    require_owner(p, act, h)?;
    // PE-13 applies even when sign-in proves an Owner.
    if by == MachineMove::Confirm && p.machine_of_key(&act.signer) == Some(x.machine) {
        return refuse(words::CARRIED_OVER_ANSWER, "a machine cannot confirm what it said of itself: an Owner confirms it from another key");
    }
    live_machine(p, &x.machine)?;
    let from = p.state(&x.machine);
    if from != MachineState::Held {
        return refuse(words::NOT_HELD, "only a held answer is confirmed or let drop");
    }
    let f = p.facts.get_mut(&x.machine).expect("a machine that is in has its facts");
    let a = f
        .answers
        .iter_mut()
        .find(|a| a.act == x.answer && a.proof == AnswerProof::Carried && a.confirmed_by.is_none() && a.dropped_by.is_none())
        .ok_or_else(|| Refusal::new(words::NOT_HELD, "no such held answer"))?;
    match by {
        MachineMove::Confirm => a.confirmed_by = Some(act.id),
        _ => a.dropped_by = Some(act.id),
    }
    let to = p.state(&x.machine);
    MACHINE_LIFE.go(from, by, to)?;
    sync_class(p, &x.machine);
    Ok(())
}

/// MA-2: a removal is final. A second removal changes nothing. The removal is a restriction, so the
/// machine may also sign its own (TRIAL[machine-4]: table 1.9 names only an Owner).
fn removed(p: &mut MachinePart, act: &Seen<'_>, x: Removal, h: &Handed<'_>) -> Result<(), Refusal> {
    match (signer_of(p, act, h), x.reason) {
        _ if proved_end(p, &x.machine, act) => {}
        (Signer::Owner(_), _) => {}
        (Signer::Machine(m), RemovalReason::GaveUp) if m == x.machine => {}
        _ => return refuse(words::NOT_AN_OWNER, "a machine is removed by an Owner, or gives itself up"),
    }
    let standing = p.record(&x.machine)
        .ok_or_else(|| Refusal::new(words::UNKNOWN_MACHINE, "no such machine in the vault"))?
        .standing;
    end_standing(p, &x.machine, standing, act, h)?;
    Ok(())
}

/// The one guard before a loss ([`removal_leaves_a_full_copy`]) for an end that arrives signed,
/// with Replica's proof and Setting's switch as handed in at the act's parents, judged with the
/// ends of its moment (the ends taken in that this act did not see) undone. The guard is asked
/// whenever the machine is in with the moment undone, so an end that arrives after an end of its
/// moment removed its machine is judged as the one that arrived first was. An end the Gate already
/// proved and held is not judged alone again (card T2): the Gate asks the same guard when it proves
/// the end on its branch. Then the ends of the moment are judged together in Vault's order, held or
/// not ([`ends_that_count_for_nothing`]). An end that counts for nothing folds `Ok` into the part as
/// such ([`MachinePart::end_counts_for_nothing_because`]): false, and the caller ends nothing. An end
/// of the moment taken in before that now counts for nothing is turned into the same state, so the
/// part is the same in every order and nothing is changed on the way to a refusal.
fn judge_the_moment(p: &mut MachinePart, machine: &MachineId, act: &Seen<'_>, h: &Handed<'_>) -> Result<bool, Refusal> {
    let nothing = ProvedFullCopies::default();
    let copies = h.full_copies.unwrap_or(&nothing);
    let unseen = |end: &ActId| !saw(act.parents, h.ancestry, end);
    let taken: BTreeMap<ActId, EndTaken> = p.ends_taken().filter(|(end, _)| unseen(end)).map(|(end, t)| (*end, t.clone())).collect();
    let lost: BTreeMap<ActId, EndTaken> = p.ends_lost().filter(|(end, _)| unseen(end)).map(|(end, (t, _))| (*end, t.clone())).collect();
    let mut before = p.clone();
    taken.keys().for_each(|end| before.undo_end(end));
    if before.is_in(machine) && !proved_end(p, machine, act) {
        removal_leaves_a_full_copy(&before, copies, act.parents, h.last_copy_allowed, machine)?;
    }
    let mut moment = taken;
    moment.extend(lost.iter().map(|(end, t)| (*end, t.clone())));
    moment.insert(act.id, end_taken(machine, act, h));
    let verdicts = ends_that_count_for_nothing(&before, &in_vaults_order(moment.clone(), h.order, h.ancestry));
    lost.keys().filter(|end| !verdicts.contains_key(end)).for_each(|end| p.take_again(*end));
    for (end, because) in &verdicts {
        p.count_for_nothing(*end, moment[end].clone(), *because);
    }
    Ok(!verdicts.contains_key(&act.id))
}

/// The end as Machine takes it in: its machine, Replica's proof if it was judged at the act's parents, Setting's switch.
fn end_taken(machine: &MachineId, act: &Seen<'_>, h: &Handed<'_>) -> EndTaken {
    let judged_here = h.full_copies.filter(|c| c.at == act.parents.iter().copied().collect::<BTreeSet<_>>());
    EndTaken { machine: *machine, proved_full: judged_here.map(|c| c.machines.clone()).unwrap_or_default(), allowed: h.last_copy_allowed }
}

/// Card T2: true when the Gate proved this end on its own branch and handed it in
/// ([`MachinePart::hold_end`]): "a proved end holds whatever arrives later", so the fold in Vault's
/// order does not judge its signer a second time against ends of the same moment.
fn proved_end(p: &MachinePart, machine: &MachineId, act: &Seen<'_>) -> bool {
    p.ends_held(machine).any(|end| *end == act.id)
}

/// The machine is removed for good (MA-2) and the act is held as a proved end of its standing. The
/// end the part names is the least id of the ends held, so two ends of the same moment give one
/// part in either order. An end written after an end already held changes nothing (it reaches no
/// act that the earlier one spares): false then.
fn end_standing(
    p: &mut MachinePart,
    machine: &MachineId,
    standing: MachineStanding,
    act: &Seen<'_>,
    h: &Handed<'_>,
) -> Result<bool, Refusal> {
    if standing != MachineStanding::Removed {
        MACHINE_LIFE.go(p.state(machine), MachineMove::Remove, MachineState::Removed)?;
    }
    if !judge_the_moment(p, machine, act, h)?
        || p.ends_held(machine).any(|end| saw(act.parents, h.ancestry, end))
    {
        return Ok(false);
    }
    p.take_end(act.id, end_taken(machine, act, h));
    Ok(true)
}

/// A temporary machine's job has ended: the machine is removed for good (MA-2), and the act names
/// the job and the try that closed, so "ends with its job" is a fact of the log. Its Grants end by
/// the fold's rule for a removed machine ([`crate::removal::grants_ended_by_removal`]); the
/// compute permit's cutoff stays as the latest bound.
// TRIAL[machine-18]: no kind of Grant ends with an event, so "a Machine whose Grant ends with its job" is built as the machine's own end at the job's end, and its Grant ends because a removed machine's standing ends (step 2, 4.4), not by a rule of Grant's.
fn job_ended(p: &mut MachinePart, act: &Seen<'_>, x: JobEnded, h: &Handed<'_>) -> Result<(), Refusal> {
    match signer_of(p, act, h) {
        _ if proved_end(p, &x.machine, act) => {}
        Signer::Owner(_) => {}
        Signer::Machine(m) if m == x.machine => {}
        _ => return refuse(words::NOT_AN_OWNER, "a temporary machine's end is signed by the machine itself or by an Owner"),
    }
    let standing = p.record(&x.machine)
        .ok_or_else(|| Refusal::new(words::UNKNOWN_MACHINE, "no such machine in the vault"))?
        .standing;
    let Some(temp_job) = p.temporary_use(&x.machine).and_then(|t| t.job) else {
        return refuse(words::NOT_TEMPORARY, "the machine was not paired for one job");
    };
    if temp_job != x.job {
        return refuse(words::NOT_ITS_JOB, "the job named is not the job the machine was paired for");
    }
    if end_standing(p, &x.machine, standing, act, h)?
        && let Some(f) = p.facts.get_mut(&x.machine)
        && f.job_ended.as_ref().is_none_or(|held| x.closed_try < held.closed_try)
    {
        f.job_ended = Some(x);
    }
    Ok(())
}

/// The machine's own statement of its receiving key. Only its signing key binds it, while the
/// machine stands. The key is generation 1 of the machine's key records
/// ([`key_records::first_generation`]): this kind of act never replaces it, and a new key is a
/// new generation.
fn receiving_key(p: &mut MachinePart, act: &Seen<'_>, x: ReceivingKeyStated, h: &Handed<'_>) -> Result<(), Refusal> {
    live_machine(p, &x.machine)?;
    let own = p.machine_of_key(&act.signer) == Some(x.machine);
    if !own || !p.stood_for(&x.machine, &act.id, &act.parents, h.ancestry) {
        return refuse(words::SIGNER_NOT_ALLOWED, "a machine states its own receiving key, signed by its signing key");
    }
    key_records::first_generation(p, act, x, h)
}

/// The owner's pick of the home machine. Machine checks what is Machine's: the machine is in, has a
/// class, and its Grant reaches the whole vault (a machine "holds only the worlds its grant admits",
/// so only such a machine can ever hold a full copy). Whether it holds one is Replica's, at the
/// hand-over (RP-8).
// TRIAL[machine-5]: two picks made apart: the later in the fold's order stands on every machine; the design says only that two can act until they meet (RP-9), not which pick stands after.
/// The home pick is the act of the risky Setting `machine.home_pick`: an Owner's, or a person's whom
/// Setting lets change that key ([`Handed::home_pick_allowed`]). A machine's key never picks.
fn home_picked(p: &mut MachinePart, act: &Seen<'_>, x: HomePick, h: &Handed<'_>) -> Result<(), Refusal> {
    match signer_of(p, act, h) {
        Signer::Owner(_) => {}
        Signer::Person(_) if h.home_pick_allowed => {}
        _ => return refuse(words::NOT_AN_OWNER, "the home is picked by an Owner, or by a person the risky Setting machine.home_pick lets change it"),
    }
    live_machine(p, &x.machine)?;
    if p.state(&x.machine) != MachineState::Answered {
        return refuse(words::NO_CLASS, "only a machine with a class can be picked as the home machine");
    }
    if !grant_reaches_vault(h.grants, &x.machine, act.at) {
        return refuse(words::GRANT_NOT_WHOLE_VAULT, "the machine's Grant does not reach the whole vault, so it can never hold a full copy");
    }
    p.set_home(x.machine);
    p.home_picked_by = Some(act.id);
    Ok(())
}

/// A restored copy joins "through a machine that is joined" or "on the owner's word" (step 3,
/// 1.13). The copy has a key of its own; the image's old machine id is not reused.
// TRIAL[machine-16]: a join through a machine is signed by a machine's key, which cannot sign Grant's give; the copy holds nothing until an Owner gives it a Grant (on the owner's word the give rides the same commit).
fn restored_copy_joined(p: &mut MachinePart, act: &Seen<'_>, x: RestoredCopyJoined, h: &Handed<'_>) -> Result<(), Refusal> {
    match signer_of(p, act, h) {
        Signer::Owner(_) => {}
        Signer::Machine(m) => {
            if !h.signer_joined {
                return refuse(words::SIGNER_NOT_JOINED, "a copy that has not joined vouches for no other");
            }
            if let (Some(Admission::RestoredCopy { image_of: Some(i) }), Some(j)) = (p.facts(&m).map(|f| &f.admission), x.image_of)
                && *i == j
            {
                return refuse(words::SAME_IMAGE, "two copies of one image cannot join each other");
            }
        }
        _ => return refuse(words::SIGNER_NOT_ALLOWED, "a restored copy joins through a machine that is joined, or on the owner's word"),
    }
    let message = pairing::restored_copy_message(act.vault, &x.key, &x.image_of);
    if !core_secret::verify(&x.key, pairing::PURPOSE_PAIRING_POSSESSION, &message, &x.possession) {
        return refuse(words::BAD_POSSESSION, "the restored copy did not prove its own key");
    }
    let id = require_new_key(p, &x.key, h)?;
    MACHINE_LIFE.go(MachineState::New, MachineMove::JoinRestoredCopy, MachineState::Paired)?;
    let facts = Facts::admitted(Admission::RestoredCopy { image_of: x.image_of }, act.id, Vec::new(), None);
    admit_new(p, id, x.key, MachineClass::Rented, facts);
    Ok(())
}

/// GR-8: "this agent may act on this machine". Signed by an Owner, or by someone who holds the
/// power to name (Grant's judgement, handed in).
// TRIAL[machine-6]: ARCH-0093 1.6 names a machine "by the spawn that started it there"; no notion declares a spawn as a signed act, so the spawn's commit carries this act, signed by the spawner.
fn agent_named(p: &mut MachinePart, act: &Seen<'_>, x: AgentNamed, h: &Handed<'_>) -> Result<(), Refusal> {
    match signer_of(p, act, h) {
        Signer::Owner(_) => {}
        Signer::Person(_) if h.power == Power::Holds => {}
        _ => return refuse(words::LACKS_POWER, "naming a machine for an agent needs an Owner or the power to name"),
    }
    if h.people.kind(&x.agent) != Some(PersonKind::Agent) || !h.people.is_in(&x.agent) {
        return refuse(words::NOT_AN_AGENT, "only an agent who is in is named for a machine");
    }
    live_machine(p, &x.machine)?;
    if let Some(from) = x.moved_from
        && p.named.remove(&(x.agent, from)).is_none()
    {
        return refuse(words::NOT_NAMED_THERE, "the agent is not named for the machine it moves from");
    }
    p.named.insert((x.agent, x.machine), act.id);
    Ok(())
}
