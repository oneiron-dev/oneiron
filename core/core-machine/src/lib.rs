//! Notion 11: **Machine** (DESIGN.md 3.4; step 2, 5.1 row 11 and seam 3; step 3, 1.9).
//!
//! The one decision it hides: how a computer joins and how far it is trusted.
//!
//! FIXED SURFACE (other crates are built against it; extend, do not break): [`MachineId`],
//! [`MachineClass`], [`Residence`], [`MachineStanding`], [`MachineRecord`], [`MachinePart`] with
//! `record`, `is_in`, `home`, `admit`, `remove`, `set_home`, `everyone_in`.
//!
//! What this crate adds beside the fixed surface:
//! - pairing ([`pairing`]): the link a machine that is in shows on the owner's yes, the
//!   challenge-bound pin the joining machine receives, the joining machine's proof of its own key,
//!   and the drafts of the commit that admits it, among them the draft of Grant's give with the
//!   machine as holder (a machine's standing is a Grant, not a second system);
//! - the rules of Machine's own kinds of signed act ([`acts`]): [`ACT_KINDS`], their payloads and
//!   [`fold_act`], which fills [`MachinePart`]; who may sign is judged from values handed down
//!   ([`Handed`]);
//! - step 3's table 1.9 as [`MACHINE_LIFE`], with [`INVARIANTS`] MA-1 to MA-5;
//! - the machine profile rows as a view of the part ([`rows`]);
//! - the home pick and the residence level as Setting keys on a machine, and the pure check that a
//!   residence level is within what the machine's Grant admits ([`settings`]);
//! - the naming of a machine for an agent and the value the Gate hands to the judgement (GR-8,
//!   [`naming`]).
//!
//! Added in the second pass (NOTES.md, "Second pass"): the six residence levels as data
//! ([`RESIDENCE_LEVELS`]) and the record's level read from Setting's part
//! ([`MachinePart::follow_setting`]); the owner's answer given after the pairing ([`answers`]); a
//! removal, a machine that gives itself up and a temporary machine whose job has ended
//! ([`removal`]); the one machine of a vault with no root ([`MachinePart::one_machine`]).
//!
//! What Machine does not do: it does not judge whether a machine may become the home machine (that
//! is Replica's, at the hand-over, from the pick given here and a proved full copy); it does not
//! run work (pairing never makes a machine run work, MA-4); it reads no clock and writes nothing
//! itself: a move answers with a `core_rows::store::Batch` and drafts of signed acts for the Gate.

/// Both entry points fold the Owner's display-name act beside the profile acts. Keep the
/// original rules together: no display name is a profile field or a profile revision.
pub mod acts {
    use crate::rows::acts as profile;
    pub use profile::*;
    use crate::{DisplayName, MachineId, MachinePart, words};
    use core_base::fingerprint::Id;
    use core_base::register::{Name, Refusal};
    use core_rows::act::{ActParts, FoldRule};
    use core_secret::PublicKey;
    use core_vault::SignedAct;
    use serde::{Deserialize, Serialize};

    pub const KIND_NAME_SET: Name = Name::new("machine.name_set");

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct NameSet {
        pub machine: MachineId,
        pub name: DisplayName,
    }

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
    const _: () = assert!(ACT_KINDS.len() == profile::ACT_KINDS.len() + 1);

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

    fn set_name(
        part: &mut MachinePart,
        signer: &PublicKey,
        actor: Option<Id>,
        bytes: &[u8],
        h: &Handed<'_>,
    ) -> Result<(), Refusal> {
        if h.rooting == core_people::Rooting::None {
            return refuse(words::NO_ROOT, "a signed machine name needs a root");
        }
        if !signs_name_set(part, signer, actor, h) {
            return refuse(
                words::NOT_AN_OWNER,
                "a machine is named by a holder of machine.power.set_name: every Owner, or anyone an Owner gave it to",
            );
        }
        let set: NameSet = postcard::from_bytes(bytes).map_err(|_| {
            Refusal::new(words::PAYLOAD_UNREADABLE, "the machine name does not read")
        })?;
        if !part.is_in(&set.machine) {
            return refuse(words::UNKNOWN_MACHINE, "the machine is not in the vault");
        }
        part.display_names.insert(set.machine, set.name);
        Ok(())
    }

    pub fn fold_act(
        part: &mut MachinePart,
        act: &SignedAct,
        handed: &Handed<'_>,
    ) -> Result<(), Refusal> {
        if act.body.kind == KIND_NAME_SET {
            return set_name(
                part,
                &act.body.signer,
                act.body.actor,
                &act.body.payload,
                handed,
            );
        }
        profile::fold_act(part, act, handed)
    }

    #[derive(Clone, Copy, Debug, Default)]
    pub struct MachineFold;

    impl FoldRule for MachineFold {
        type Part = MachinePart;
        type Handed<'a> = Handed<'a>;

        fn kinds(&self) -> &[Name] {
            ACT_KINDS
        }

        fn fold_act(
            &self,
            part: &mut MachinePart,
            act: &ActParts,
            handed: &Handed<'_>,
        ) -> Result<(), Refusal> {
            if act.kind != KIND_NAME_SET {
                return profile::MachineFold.fold_act(part, act, handed);
            }
            let Some(signer) = handed.signer_key.filter(|key| key.id() == act.signer) else {
                return refuse(words::SIGNER_NOT_ALLOWED, "the signer's key does not match");
            };
            set_name(part, &signer, None, &act.payload, handed)
        }

        fn ends(&self, kind: &Name) -> Option<Name> {
            profile::MachineFold.ends(kind)
        }
    }
}
pub mod answers;
pub mod hand_over;
pub mod key_records;
pub mod signing_pin;
pub mod merge;
pub mod naming;
pub mod pairing;
pub mod removal;
// The row projection and its original act rules are sibling files. The public `acts`
// module above exports their types and the combined fold, also re-exported at the root.
pub mod rows {
    include!("rows.rs");
}
pub mod settings;
pub mod signature;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_one_name_and_ends;
#[cfg(test)]
mod tests_second_pass;
#[cfg(test)]
mod tests_second_run;
#[cfg(test)]
mod tests_moment;
#[cfg(test)]
mod tests_lost_while_its_winner_stands;
#[cfg(test)]
mod tests_key_records;
#[cfg(test)]
mod tests_key_records_second_run;
#[cfg(test)]
mod tests_active_set;
#[cfg(test)]
mod tests_capsule_names;
#[cfg(test)]
mod tests_list_form;

pub use acts::{ACT_KINDS, Answer, AnswerProof, END_KINDS, Handed, JobEnded, MachineFold, STANDING_MACHINE, SignerProves, ends, fold_act};
pub use hand_over::NextHome;
pub use key_records::{
    KEY_RECORD_INVARIANTS, KEY_RECORD_LIFE, KeyMaterial, KeyRecord, KeyRecordId,
    KeyRecordMove, KeyRecordRef, KeyRecordState, KeyRecordsNamed, KeyRecordsReleased, KeyStated, LiveCapsules, PURPOSE_RECEIVES_SEALED, Recipient, RecipientRole,
    key_activation_draft, key_record_draft, key_records_named_draft, key_records_released_draft, key_retirement_draft,
};
pub use answers::{answer_later, confirm_held, let_drop};
pub use naming::{AgentReach, AgentReachDefault, agent_reach};
pub use pairing::{
    ChallengeBoundPin, NotGivenByPairing, PAIRING_DOES_NOT_GIVE, PAIRING_GIVES, PairingAnswer, PairingLink,
    PairingLinkId, Redeemed, TemporaryUse, receiving_key_draft,
};
pub use removal::{ProvedFullCopies, grants_ended_by_removal, job_end_drafts, removal_leaves_a_full_copy, removal_plan};
pub use signature::{check_statement, sign_statement};
pub use settings::{
    CARD_TOOL_WAIT_DEFAULT_MS, CODE_GUEST_BUDGET_DEFAULT, DEFAULT_WS_LISTEN, HomeCandidate,
    KEY_AGENT_REACH_DEFAULT, KEY_CARD_TOOL_WAIT_MS, KEY_CODE_GUEST_BUDGET, KEY_DOOR_STOP_WAIT_MS, KEY_HOME_PICK,
    KEY_MCP_HTTP_LISTEN, KEY_MLDSA87_PROVIDER, KEY_REMOVE_LAST_FULL_COPY, KEY_RESIDENCE,
    KEY_PEER_REDIAL_MS, KEY_START_SHOWN_CHARS, KEY_STEP_PROFILE, KEY_UNIT_READABLE_PATHS,
    KEY_WS_ADDRESS, KEY_WS_LISTEN, KEY_WS_PLAIN_BEYOND_LOOPBACK, LoopbackListen,
    MLDSA87_PROVIDER_FASTPQ, MLDSA87_PROVIDER_ML_DSA, PEER_REDIAL_DEFAULT_MS, RESIDENCE_LEVELS,
    ResidenceLevel, ResidenceLevelRow, START_SHOWN_DEFAULT_CHARS, STEP_PROFILE_ALL,
    STEP_PROFILE_OFF, StepProfile, UNIT_READABLE_PATHS_TEXT, agent_reach_default, home_candidate, home_keeps_everything,
    mldsa87_provider_of_value, residence_draft, residence_from_setting, residence_within_grant,
    unit_readable_paths_in_force, unit_readable_paths_of_value,
};

use core_base::fingerprint::{Id, Purpose};
use core_grant::GrantPart;
use core_people::PersonId;
use core_base::register::{Invariant, Life, Name, Refusal, Row};
use core_rows::scope::Moment;
use core_secret::{PublicKey, ReceivingKey};

/// The purpose under which a machine's signing key proves its outside WebSocket door over a
/// sealed TLS 1.3 channel binding.
pub const PURPOSE_WS_DOOR_PROOF: Purpose = Purpose::new("host.ws_door.proof");
use core_decls::setting::Value;
use core_setting::SettingPart;
use core_rows::store::KindDecl;
use core_vault::{ActId, Ancestry};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

core_base::typed_id!(
    /// The id of a machine of the vault.
    pub MachineId, "machine.machine"
);

impl MachineId {
    /// A machine's id is made from its own key: "A machine joins once. Enrolment never replaces an
    /// enrolled machine's key" (identity hub `#machine-profile-built`), so one key names one machine
    /// for good, and a removed key can never pair again (MA-2).
    pub fn of_key(key: &PublicKey) -> MachineId {
        MachineId::of(&[&key.id().to_stored()])
    }
}

/// Display text, checked both at the verb and when a signed name arrives from another copy.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String")]
pub struct DisplayName(String);

impl DisplayName {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for DisplayName {
    type Error = &'static str;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        let name = text.trim();
        if !(1..=64).contains(&name.chars().count()) || name.chars().any(char::is_control) {
            return Err("a machine name is 1 to 64 characters with no control characters");
        }
        Ok(Self(name.to_owned()))
    }
}

/// What a machine is to the owner (DESIGN.md 3.4: "a standing (yours, work, rented, hosted,
/// execution node)"; called a class here because [`MachineStanding`] is in or out).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MachineClass {
    Yours,
    Work,
    Rented,
    Hosted,
    ExecutionNode,
}

/// What kind of device a machine is, as its host declared it before the vault opened: the profile
/// records it from the machine's first act (`machine.first_machine`, `machine.paired`), and the
/// signature of the root or of the Owner on that act is the approval. A computer unless the host
/// says phone; a signed payload with any other value does not read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeviceClass {
    #[default]
    Computer,
    Phone,
}

impl DeviceClass {
    /// Reads a host's label: no label is a computer, and a label other than these two is refused.
    pub fn of_label(label: Option<&str>) -> Result<DeviceClass, Refusal> {
        match label {
            None | Some("computer") => Ok(DeviceClass::Computer),
            Some("phone") => Ok(DeviceClass::Phone),
            Some(other) => Err(Refusal::new(words::DEVICE_CLASS_UNKNOWN, format!("a device class is computer or phone, not {other}"))),
        }
    }
    pub(crate) fn is_computer(&self) -> bool {
        *self == DeviceClass::Computer
    }
}

/// How much of the vault a machine keeps: the number of one of the six residence levels, in the
/// page's order (CROSS-ARCH-0024 `#my-network`, item 02: "Thin, shallow (the default), follow
/// worlds, recent N months, predicted, full copy"): 1 thin, 2 shallow, 3 follow worlds, 4 recent
/// N months, 5 predicted (the home machine's walk picks what it holds), 6 full copy. Only a full
/// copy can become the home machine; whether a copy is full is Replica's proof, not this number.
/// The numbers name the levels; they are not one order of "how much" (NOTES.md, machine-9).
/// The table of the six is [`RESIDENCE_LEVELS`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Residence(pub u8);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MachineStanding {
    In,
    Removed,
}

/// What the folded state holds of one machine. Its `residence` is the level the Setting
/// `machine.residence` at the machine's slot says (the owner's choice, not yet capped by the
/// Grant), written by [`MachinePart::follow_setting`]; the level in force is
/// [`MachinePart::level_in_force`].
// TRIAL[machine-10]: the fixed record has a class but no "no class"; read `MachinePart::class_in_force` (the residence half of this point is closed in the second pass).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MachineRecord {
    pub id: MachineId,
    pub key: PublicKey,
    pub class: MachineClass,
    pub residence: Residence,
    pub standing: MachineStanding,
}

/// The states of step 3's table 1.9, in its own words. `New` is "not a machine of this vault".
/// `Conflict` is the table's "answered, two different profiles at one revision".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MachineState {
    New,
    /// "paired, not yet answered": the machine is in and has no class.
    Paired,
    /// "held until an owner's machine confirms": an answer carried without an Owner's key.
    Held,
    Answered,
    /// Two different profiles at one revision: no class until a later act that saw both (MA-3).
    Conflict,
    /// "removed, for good" (MA-2).
    Removed,
}

/// The moves of table 1.9. `Answer` is "say whose it is and what it is for"; `ChangeClass` is the
/// table's "change its role" (a machine's role is called its class here, WORD-LIST: "role" is a
/// ready-made set of powers).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MachineMove {
    Pair,
    /// The machine of the rooting commit (step 2, 4.5, start A or B, item 3).
    FirstMachine,
    /// A restored copy joins as a machine (step 3, 1.9: "a restored machine's join"; 1.13).
    JoinRestoredCopy,
    Answer,
    Confirm,
    LetDrop,
    ChangeClass,
    /// An answer made without seeing another answer of the same machine.
    ArriveConcurrent,
    Settle,
    Remove,
}

/// Step 3, 1.9, in the table's order, with the rows the table lacks marked.
pub static MACHINE_LIFE: Life<MachineState, MachineMove> = Life {
    of: "Machine, step 3 1.9",
    rows: &[
        Row { from: MachineState::New, by: MachineMove::Pair, to: MachineState::Paired, keeps: &["MA-1", "MA-4", "MA-5"] },
        Row { from: MachineState::Paired, by: MachineMove::Answer, to: MachineState::Answered, keeps: &["MA-1"] },
        Row { from: MachineState::Paired, by: MachineMove::Answer, to: MachineState::Held, keeps: &["MA-1"] },
        Row { from: MachineState::Held, by: MachineMove::Confirm, to: MachineState::Answered, keeps: &["MA-1"] },
        Row { from: MachineState::Held, by: MachineMove::LetDrop, to: MachineState::Paired, keeps: &[] },
        Row { from: MachineState::Answered, by: MachineMove::ChangeClass, to: MachineState::Answered, keeps: &["MA-1"] },
        Row { from: MachineState::Conflict, by: MachineMove::Settle, to: MachineState::Answered, keeps: &["MA-3"] },
        Row { from: MachineState::Answered, by: MachineMove::Remove, to: MachineState::Removed, keeps: &["MA-2"] },
        // CHOICE[T7]: the rows the table lacks are added here, each marked, until the table's second pass.
        // TRIAL[machine-1]: rows the table lacks: the rooting commit's machine, a restored copy's join, an answer over a held one, a second held answer dropped, the moves INTO "two profiles at one revision", and a removal of a machine that has no class.
        Row { from: MachineState::New, by: MachineMove::FirstMachine, to: MachineState::Answered, keeps: &["MA-1"] },
        Row { from: MachineState::New, by: MachineMove::JoinRestoredCopy, to: MachineState::Paired, keeps: &["MA-1", "MA-4"] },
        Row { from: MachineState::Held, by: MachineMove::Answer, to: MachineState::Answered, keeps: &["MA-1"] },
        Row { from: MachineState::Held, by: MachineMove::Answer, to: MachineState::Held, keeps: &["MA-1"] },
        Row { from: MachineState::Held, by: MachineMove::LetDrop, to: MachineState::Held, keeps: &[] },
        Row { from: MachineState::Answered, by: MachineMove::ArriveConcurrent, to: MachineState::Conflict, keeps: &["MA-3"] },
        Row { from: MachineState::Held, by: MachineMove::ArriveConcurrent, to: MachineState::Conflict, keeps: &["MA-3"] },
        Row { from: MachineState::Conflict, by: MachineMove::ArriveConcurrent, to: MachineState::Conflict, keeps: &["MA-3"] },
        Row { from: MachineState::Paired, by: MachineMove::Remove, to: MachineState::Removed, keeps: &["MA-2"] },
        Row { from: MachineState::Held, by: MachineMove::Remove, to: MachineState::Removed, keeps: &["MA-2"] },
        Row { from: MachineState::Conflict, by: MachineMove::Remove, to: MachineState::Removed, keeps: &["MA-2"] },
    ],
};

/// The invariants of step 3, 1.9, and GR-8 of 1.8 as far as Machine carries it.
pub const INVARIANTS: &[Invariant] = &[
    Invariant { id: "MA-1", says: "A machine joins only on the owner's yes" },
    Invariant { id: "MA-2", says: "Removal is final, and it holds whichever branch of the log wins" },
    Invariant { id: "MA-3", says: "Two different profiles at one revision leave the machine with no role until a later act that saw both settles it" },
    Invariant { id: "MA-4", says: "Pairing alone never makes a machine run work" },
    Invariant { id: "MA-5", says: "A pairing link works once, on the machine that showed it" },
    Invariant { id: "GR-8", says: "An agent's Grant counts on a machine only where that machine is named for the agent" },
];

/// How a machine came into the part, and the act that started its standing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Admission {
    /// The machine of the rooting commit, signed by the root key.
    FirstMachine,
    /// Paired through a link shown on `admitted_on`.
    Paired { link: PairingLinkId, admitted_on: MachineId },
    /// A restored copy, joined through a machine that is joined or on the owner's word.
    RestoredCopy { image_of: Option<MachineId> },
    /// Put in by the fixed `admit`, with no act (only a Gate building a part by hand does this).
    ByHand,
}

/// What the part keeps beside a [`MachineRecord`]: the acts behind it (vault's NOTES, vault-10:
/// each part records the act that started and the act that ended each standing).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Facts {
    pub(crate) admission: Admission,
    pub(crate) started_by: Option<ActId>,
    pub(crate) ended_by: Option<ActId>,
    pub(crate) answers: Vec<Answer>,
    pub(crate) temporary: Option<TemporaryUse>,
    /// The end of a temporary machine's job, when `machine.job_ended` removed it.
    pub(crate) job_ended: Option<JobEnded>,
    /// The key the machine receives sealed things with, as the machine itself stated it.
    #[serde(default)]
    pub(crate) receives: Option<ReceivingKey>,
    /// The device class its first act recorded.
    #[serde(default)]
    pub(crate) device: DeviceClass,
}

impl Facts {
    pub(crate) fn admitted(admission: Admission, started_by: ActId, answers: Vec<Answer>, temporary: Option<TemporaryUse>) -> Facts {
        Facts { admission, started_by: Some(started_by), ended_by: None, answers, temporary, job_ended: None, receives: None, device: DeviceClass::Computer }
    }
    pub(crate) fn by_hand() -> Facts {
        Facts { admission: Admission::ByHand, started_by: None, ended_by: None, answers: Vec::new(), temporary: None, job_ended: None, receives: None, device: DeviceClass::Computer }
    }
}

/// Machine's part of the folded state: the profiles and the pick of the home machine. With no
/// root the vault is one machine by definition and has no profile (step 2, 4.5 start C): the
/// Gate hands [`MachinePart::one_machine`] for it; the default part is empty.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct MachinePart {
    machines: BTreeMap<MachineId, MachineRecord>,
    /// Last Owner label in Vault order, separate from the profile and agent namings.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    display_names: BTreeMap<MachineId, DisplayName>,
    home: Option<MachineId>,
    /// Beside the fixed fields: the acts behind each record.
    facts: BTreeMap<MachineId, Facts>,
    /// Every pairing link a `machine.paired` act has used, so a link works once in the log (MA-5).
    used_links: BTreeSet<PairingLinkId>,
    /// The act that made the pick of the home machine.
    home_picked_by: Option<ActId>,
    /// The namings of a machine for an agent (GR-8), with the act that made each.
    named: BTreeMap<(PersonId, MachineId), ActId>,
    first_done: bool,
    /// The one machine of a vault with no root (design chapter 1, Machine; card T26).
    one: Option<MachineId>,
    /// True when `one` is the name of the machine's signing key ([`MachinePart::one_machine_of_key`]):
    /// the rooting then signs the profile of that name and of no other.
    #[serde(default)]
    one_named_by_key: bool,
    /// Card T2: the proved ends of each machine's standing held here (a removal, the end of a
    /// temporary machine's job), whether or not the fold has reached them in Vault's order.
    #[serde(default)]
    proved_ends: BTreeMap<MachineId, BTreeSet<ActId>>,
    /// The ends that removed a machine that was in, each with Replica's proof and Setting's switch
    /// at its parents, so the ends of one moment are judged together ([`removal::ends_that_count_for_nothing`]).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    ends_taken: BTreeMap<ActId, removal::EndTaken>,
    /// The ends that count for nothing at their moment (the last full copy), each with the end of
    /// the same moment because of which. They fold `Ok`, end nothing and are not held.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    ends_lost: BTreeMap<ActId, (removal::EndTaken, ActId)>,
    /// The key records of every recipient ([`key_records`]): the acts taken in, as facts.
    #[serde(default, skip_serializing_if = "key_records::KeyRecords::is_empty")]
    key_records: key_records::KeyRecords,
    /// The capsules that name key records, by the capsule's id, with the acts that named and released each
    /// (`machine.key_records_named`, `machine.key_records_released`): the inventory's answer as a value of the log.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    capsule_names: BTreeMap<Id, key_records::CapsuleFacts>,
    /// The ML-DSA-87 key each machine pinned for its receipts, with the acts that pinned it ([`signing_pin`]).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    signing_pins: BTreeMap<MachineId, BTreeMap<Vec<u8>, BTreeSet<ActId>>>,
}

impl MachinePart {
    pub fn record(&self, machine: &MachineId) -> Option<&MachineRecord> {
        self.machines.get(machine)
    }
    /// In: a machine whose record stands, or the one machine of a vault with no root.
    pub fn is_in(&self, machine: &MachineId) -> bool {
        self.one == Some(*machine) || self.record(machine).is_some_and(|r| r.standing == MachineStanding::In)
    }
    /// The home machine, if one is picked and still in. With no root the one machine keeps
    /// everything, so it is the home.
    pub fn home(&self) -> Option<MachineId> {
        self.home.filter(|h| self.is_in(h)).or(self.one)
    }
    pub fn admit(&mut self, record: MachineRecord) {
        self.facts.entry(record.id).or_insert_with(Facts::by_hand);
        self.machines.insert(record.id, record);
    }
    pub fn remove(&mut self, machine: &MachineId) {
        if let Some(r) = self.machines.get_mut(machine) {
            r.standing = MachineStanding::Removed;
        }
    }
    pub fn set_home(&mut self, machine: MachineId) {
        self.home = Some(machine);
    }
    /// True when `machine` is in and no other machine is: the vault stands on this one machine.
    pub fn is_only_machine_in(&self, machine: &MachineId) -> bool {
        self.is_in(machine)
            && self.one.is_none_or(|one| one == *machine)
            && self.machines.values().all(|r| r.standing != MachineStanding::In || r.id == *machine)
    }
    /// Every machine that is in, in id order.
    pub fn everyone_in(&self) -> Vec<MachineId> {
        let records = self.machines.values().filter(|r| r.standing == MachineStanding::In).map(|r| r.id);
        let all: BTreeSet<MachineId> = records.chain(self.one).collect();
        all.into_iter().collect()
    }

    // --- Added beside the fixed surface ------------------------------------------------------

    /// The part of a vault with no root: this copy is the one machine. Card T26 (MA-6): "A machine
    /// has one name, the fingerprint of its signing key, from its first commit. A storage id names a
    /// copy." So the one machine is named by the signing key its keystore holds
    /// ([`MachineId::of_key`]), the name its profile carries after the rooting: a line's issuer or a
    /// try's machine written before the rooting names a machine that is still in after it. The one
    /// machine is in and is the home, so Line can hold money and Run can claim work on it; it has no
    /// record, no class and no state of table 1.9 (`state` gives `New` for it). The first signed act
    /// Machine folds ends it: from the rooting on, the part is the log's (VA-12), and the rooting's
    /// `machine.first_machine` must carry this same key ([`words::NOT_THE_ONE_MACHINE`]).
    // CHOICE[T26]: a machine is named by its signing key from its first commit, with a root or without; the storage id names a copy and nothing else.
    pub fn one_machine_of_key(key: &PublicKey) -> MachinePart {
        MachinePart { one: Some(MachineId::of_key(key)), one_named_by_key: true, ..MachinePart::default() }
    }

    /// The same part named by the copy's storage id, as the trial built it.
    // TRIAL[join-one-name]: kept only until the Gate's `Folded::from_rows` hands the signing key its keystore holds to `one_machine_of_key` (card T26: both keys are made before the first commit); a part made here keeps the trial's two names, and the rooting is not checked against it.
    pub fn one_machine(storage_id: Id) -> MachinePart {
        MachinePart { one: Some(MachineId(storage_id)), ..MachinePart::default() }
    }

    /// The one machine of a vault with no root, if this part is one.
    pub fn the_one_machine(&self) -> Option<MachineId> {
        self.one
    }

    /// Writes each record's level from Setting's part: the value of the Setting `machine.residence`
    /// at the machine's slot ([`settings::residence_from_setting`]). The design makes the level a
    /// Setting on a machine (DESIGN.md 3.4; step 2, 4.2), so the level travels as Setting's signed
    /// act and this record is its read side. A function of Setting's part alone, so it is the same
    /// in every order of folding (SG-1). The Gate calls it after every fold step of a Setting act or
    /// of one of Machine's acts. Gives the machines whose level changed.
    pub fn follow_setting(&mut self, setting: &SettingPart) -> Vec<MachineId> {
        let mut changed = Vec::new();
        for r in self.machines.values_mut() {
            let level = settings::residence_from_setting(setting, &r.id).residence();
            if r.residence != level {
                r.residence = level;
                changed.push(r.id);
            }
        }
        changed
    }

    /// The level in force of a machine: its record's level (the owner's choice) capped by its
    /// Grant now ([`settings::residence_in_force`]). `None`: no record, or no Grant to hold anything.
    pub fn level_in_force(&self, machine: &MachineId, grants: &GrantPart, now: Moment) -> Option<ResidenceLevel> {
        let record = self.record(machine)?;
        settings::residence_in_force(&Value::Int(i64::from(record.residence.0)), grants, machine, now)
    }

    /// The key to seal for a machine: the public receiving key in its signed profile (Secret's type,
    /// what `core_secret::seal_for_machine` takes), while it is in (card T26). A removed machine is
    /// sealed nothing. The fixed [`MachineRecord`] has no field for it; this is the profile's reader.
    /// It is the machine's generation 1 as one key, and it gives nothing once that is no longer
    /// true: a later generation of either part was made active, or two keys were stated apart.
    /// From then on what is sealed for the machine goes to its active key records
    /// ([`MachinePart::active_key_record`], one per part); [`MachinePart::receiving_key_or_refusal`]
    /// says which of the two it is.
    pub fn receiving_key(&self, machine: &MachineId) -> Option<&ReceivingKey> {
        self.receiving_key_or_refusal(machine).ok()
    }

    /// [`MachinePart::receiving_key`], or the true reason there is none: `machine.no_receiving_key`
    /// when the machine is not in or stated no key, `machine.receiving_key_replaced` when it
    /// stated one that is no longer the active generation 1 of both of its parts.
    pub fn receiving_key_or_refusal(&self, machine: &MachineId) -> Result<&ReceivingKey, Refusal> {
        let stated = self.facts.get(machine).filter(|_| self.is_in(machine)).and_then(|f| f.receives.as_ref());
        let key = stated.ok_or_else(|| Refusal::new(words::NO_RECEIVING_KEY, "the machine has stated no receiving key: nothing can be sealed for it"))?;
        if key_records::receiving_key_is_active(self, machine, key) {
            Ok(key)
        } else {
            Err(Refusal::new(words::RECEIVING_KEY_REPLACED, "the machine's stated receiving key was replaced by its key records: what is sealed for it goes to the active record of each part"))
        }
    }

    /// The key a sender seals to for a machine NOW: its stated receiving key while that is the active generation 1
    /// of both parts, and after a rotation the key made of the public bytes of the ACTIVE record of each part
    /// (X25519 and ML-KEM-1024, the two parts of a receiving key). So a rotated machine is still handed its capsule,
    /// sealed to the generation in force, and a staged or a retired record is never sealed to. Refused with
    /// [`MachinePart::receiving_key_or_refusal`]'s word when a part has no active record with its bytes here (a
    /// machine that is not in, no key stated, two records of one generation, a key that travels as a digest). It
    /// gives public bytes and can NOT reach a private half.
    pub fn active_receiving_key(&self, machine: &MachineId) -> Result<ReceivingKey, Refusal> {
        let stated = match self.receiving_key_or_refusal(machine) {
            Ok(key) => return Ok(key.clone()),
            Err(why) => why,
        };
        let part = |algorithm| match self.active_key_record(&Recipient::machine(*machine), &PURPOSE_RECEIVES_SEALED, algorithm)?.stated.material {
            KeyMaterial::Bytes(bytes) => Some(bytes),
            KeyMaterial::Digest { .. } => None,
        };
        // As stored, a receiving key is its ML-KEM-1024 part and then its X25519 part (`ReceivingKey::parts`).
        let whole = part(core_secret::AlgorithmId::ML_KEM_1024).zip(part(core_secret::AlgorithmId::X25519)).and_then(|(ml_kem, x25519)| ReceivingKey::from_bytes(&[ml_kem, x25519].concat()));
        whole.ok_or(stated)
    }

    /// Only machines still in the vault have a display-name row.
    pub fn display_name(&self, machine: &MachineId) -> Option<&str> {
        let name = self.display_names.get(machine)?;
        self.is_in(machine).then_some(name.0.as_str())
    }

    /// The device class in a machine's profile, in or removed: what its first act recorded.
    pub fn device_class(&self, machine: &MachineId) -> Option<DeviceClass> {
        self.facts.get(machine).filter(|_| self.machines.contains_key(machine)).map(|f| f.device)
    }

    /// The end of a temporary machine's job, as the log says it (`machine.job_ended`).
    pub fn job_ended(&self, machine: &MachineId) -> Option<&JobEnded> {
        self.facts.get(machine).and_then(|f| f.job_ended.as_ref())
    }

    /// The machine's state in table 1.9, derived from its answers. It is a function of the set of
    /// answers and what each saw, so it is the same in every order the acts are folded in
    /// ("Poison is derived, never stored", identity hub `#machine-profile-built`).
    pub fn state(&self, machine: &MachineId) -> MachineState {
        let Some(record) = self.machines.get(machine) else { return MachineState::New };
        if record.standing == MachineStanding::Removed {
            return MachineState::Removed;
        }
        match self.facts.get(machine) {
            None => MachineState::Paired,
            Some(f) => merge::derive(&f.answers).0,
        }
    }

    /// The class in force: only an answered machine has one (MA-3: "no role until ... settles it").
    pub fn class_in_force(&self, machine: &MachineId) -> Option<MachineClass> {
        if self.state(machine) != MachineState::Answered {
            return None;
        }
        self.facts.get(machine).and_then(|f| merge::derive(&f.answers).1).map(|a| a.class)
    }

    /// Whose machine it is, by the answer in force.
    pub fn owner_of(&self, machine: &MachineId) -> Option<PersonId> {
        if self.state(machine) != MachineState::Answered {
            return None;
        }
        self.facts.get(machine).and_then(|f| merge::derive(&f.answers).1).map(|a| a.owner)
    }

    /// The machine a key belongs to, in or removed: one key names one machine, with a root or
    /// without (card T26).
    pub fn machine_of_key(&self, key: &PublicKey) -> Option<MachineId> {
        let id = MachineId::of_key(key);
        (self.machines.contains_key(&id) || (self.one_named_by_key && self.one == Some(id))).then_some(id)
    }

    /// The act that started the machine's standing, and the act that ended it.
    pub fn standing_acts(&self, machine: &MachineId) -> (Option<ActId>, Option<ActId>) {
        self.facts.get(machine).map(|f| (f.started_by, f.ended_by)).unwrap_or((None, None))
    }

    /// Whether a machine stood for `act`, written after `parents` (VA-11 as card T2 amends it): the
    /// act that started its standing is among the act's ancestors, and every proved end of it held
    /// here has the act among its own ancestors. An end reaches every act it had not seen, in
    /// whichever order the two are folded: the removal "is proved on its own branch and then holds
    /// whichever branch wins". An act the end had seen keeps its standing when the log is folded
    /// again. The Gate fills People's `Handed::signer_is_machine` with this.
    // CHOICE[T2]: an end of a machine's standing reaches every act that the end had not seen; the Gate proves each end on its own branch and hands it to `hold_end` before it judges the other acts.
    pub fn stood_for(&self, machine: &MachineId, act: &ActId, parents: &[ActId], ancestry: &Ancestry) -> bool {
        let Some(f) = self.facts.get(machine) else { return false };
        if self.ends_held(machine).any(|end| ancestry.reaches(end, act)) {
            return false;
        }
        match f.started_by {
            Some(start) => acts::saw(parents, ancestry, &start),
            None => true,
        }
    }

    /// The trial's form of the same question, asked without the act's id: no end of the machine's
    /// standing is held here at all, and its start is among these parents' ancestors.
    // TRIAL[join-ends]: kept only for the Gate's two callers in `core-gate-read` (the fold's `signer_is_machine` and its machine signer); they hand the act's id to `stood_for`, and this goes. Without the id it cannot spare an act that a held end had seen, so a fold made again after a late end would drop that act.
    pub fn stood_at(&self, machine: &MachineId, parents: &[ActId], ancestry: &Ancestry) -> bool {
        let Some(f) = self.facts.get(machine) else { return false };
        if self.ends_held(machine).next().is_some() || !self.is_in(machine) {
            return false;
        }
        match f.started_by {
            Some(start) => acts::saw(parents, ancestry, &start),
            None => true,
        }
    }

    /// Card T2: holds an end of a machine's standing that was proved on its own branch (its
    /// signature, and its signer's standing in the fold of the end's own ancestors alone). The Gate
    /// calls it for every proved end of [`acts::ends`] before it judges the other acts in Vault's
    /// order; the fold of the end itself then takes it without judging its signer again.
    pub fn hold_end(&mut self, machine: MachineId, end: ActId) {
        self.proved_ends.entry(machine).or_default().insert(end);
    }

    /// Lets go of an end held here that counts for nothing (the moment rule of the last full copy).
    pub(crate) fn release_end(&mut self, end: &ActId) {
        self.proved_ends.retain(|_, ends| {
            ends.remove(end);
            !ends.is_empty()
        });
    }

    /// The ends taken in that removed a machine that was in, in id order.
    pub(crate) fn ends_taken(&self) -> impl Iterator<Item = (&ActId, &removal::EndTaken)> {
        self.ends_taken.iter()
    }

    pub(crate) fn take_end(&mut self, end: ActId, taken: removal::EndTaken) {
        self.ends_taken.insert(end, taken);
    }

    /// Undoes an end taken in: it is no longer held, and its machine is in again unless another end
    /// of it that was taken in still stands (then that machine stays removed, ended by the least of those).
    pub(crate) fn undo_end(&mut self, end: &ActId) {
        let Some(taken) = self.ends_taken.remove(end) else { return };
        self.release_end(end);
        let still = self.ends_taken.iter().find(|(_, t)| t.machine == taken.machine).map(|(e, _)| *e);
        if let Some(f) = self.facts.get_mut(&taken.machine) {
            f.ended_by = still;
            if still.is_none() {
                f.job_ended = None;
            }
        }
        if still.is_none()
            && let Some(r) = self.machines.get_mut(&taken.machine)
        {
            r.standing = MachineStanding::In;
        }
    }

    /// The lead's moment rule: `end` counts for nothing because of `because`, an end of the same
    /// moment earlier in Vault's order. Taken in before, it is undone; held, it is let go. Reached
    /// only from an `Ok` fold, so every order of meeting the ends gives one part.
    pub(crate) fn count_for_nothing(&mut self, end: ActId, taken: removal::EndTaken, because: ActId) {
        self.undo_end(&end);
        self.release_end(&end);
        self.ends_lost.insert(end, (taken, because));
    }

    /// The ends that count for nothing at their moment, each as taken and with the end because of which.
    /// A fold can turn an end other than the one that arrives (an end taken in before that now
    /// loses, or a loser taken again when the end it lost to counts for nothing): the Gate reads
    /// this after each fold of Machine's and compares it with the verdicts it recorded.
    pub fn ends_lost(&self) -> impl Iterator<Item = (&ActId, &(removal::EndTaken, ActId))> {
        self.ends_lost.iter()
    }

    /// An end that counted for nothing counts again (its moment, judged with an end met later, no
    /// longer loses it): its machine is removed, the end held and taken in, as at its own fold.
    pub(crate) fn take_again(&mut self, end: ActId) {
        let Some((taken, _)) = self.ends_lost.remove(&end) else { return };
        self.remove(&taken.machine);
        self.hold_end(taken.machine, end);
        let machine = taken.machine;
        self.ends_taken.insert(end, taken);
        let least = self.ends_held(&machine).next().copied();
        if let Some(f) = self.facts.get_mut(&machine) {
            f.ended_by = least;
        }
    }

    /// The value the Gate acts on after a fold: when `end` counts for nothing at its moment, the end
    /// of the same moment because of which. The Gate drops such an end from the ends it holds for
    /// its other parts (the end's commit counts for nothing).
    pub fn end_counts_for_nothing_because(&self, end: &ActId) -> Option<ActId> {
        self.ends_lost.get(end).map(|(_, because)| *because)
    }

    /// The proved ends of a machine's standing held here, in id order.
    pub fn ends_held(&self, machine: &MachineId) -> impl Iterator<Item = &ActId> {
        self.proved_ends.get(machine).into_iter().flatten()
    }

    /// The machine that made the vault: the one its rooting commit names, in or removed. It is the
    /// home "at first, until the Owner picks another" (card T26); [`MachinePart::home`] still
    /// gives only the pick.
    pub fn first_machine(&self) -> Option<MachineId> {
        self.facts.iter().find(|(_, f)| f.admission == Admission::FirstMachine).map(|(m, _)| *m)
    }

    /// The ONE effective-home verdict (card T26: "at first the machine that made the vault", until
    /// the Owner picks another): the pick that is in; with none, the machine that made the vault
    /// while it is in; with no root, the one machine. [`MachinePart::home`] gives only the pick (its
    /// readers take "none" as "this machine"); the guards before a loss read this one.
    pub fn effective_home(&self) -> Option<MachineId> {
        self.home().or_else(|| self.first_machine().filter(|m| self.is_in(m)))
    }

    /// The pick of the home machine, with the act that made it, whether or not that machine is still in.
    pub fn home_pick(&self) -> Option<(MachineId, Option<ActId>)> {
        self.home.map(|h| (h, self.home_picked_by))
    }

    /// How a machine was admitted to the vault, if known.
    pub fn admission(&self, machine: &MachineId) -> Option<&Admission> {
        self.facts.get(machine).map(|f| &f.admission)
    }

    /// The temporary use a machine was paired for, if any.
    pub fn temporary_use(&self, machine: &MachineId) -> Option<TemporaryUse> {
        self.facts.get(machine).and_then(|f| f.temporary)
    }

    /// True when `agent` is named for `machine` and the machine is in.
    pub fn is_named(&self, agent: &PersonId, machine: &MachineId) -> bool {
        self.is_in(machine) && self.named.contains_key(&(*agent, *machine))
    }

    /// Every machine the part holds, in or removed, in id order.
    pub fn all_machines(&self) -> Vec<MachineId> {
        self.machines.keys().copied().collect()
    }

    /// The answers about a machine, in the order they were folded.
    pub fn answers(&self, machine: &MachineId) -> &[Answer] {
        self.facts.get(machine).map(|f| f.answers.as_slice()).unwrap_or(&[])
    }

    pub(crate) fn facts(&self, machine: &MachineId) -> Option<&Facts> {
        self.facts.get(machine)
    }

    /// From the rooting on, the vault is no longer one machine by definition. Gives the name the
    /// one machine had when its signing key named it (card T26).
    pub(crate) fn end_one_machine(&mut self) -> Option<MachineId> {
        let named_by_key = std::mem::take(&mut self.one_named_by_key);
        self.one.take().filter(|_| named_by_key)
    }
}

/// The powers Machine declares. A verb names the power it needs (grant-5).
pub mod powers {
    use core_base::register::Name;
    /// Hold copies of the rows the Grant's reach admits: what pairing gives, and the only thing.
    /// "A machine holds only the worlds its grant admits" (CROSS-ARCH-0024 `#my-network`, item 03).
    pub const HOLD: Name = Name::new("machine.hold");
    /// Name a machine for an agent by an explicit move act (ARCH-0093 1.6, AGENT-MACHINE-NAMING = A).
    pub const NAME_AGENT: Name = Name::new("machine.name_agent");
    pub const ALL: &[Name] = &[HOLD, NAME_AGENT];
}

/// The words a refusal of Machine can end in.
pub mod words {
    use core_base::register::Name;
    /// A vault with no root is one machine: no machine pairs, and Machine folds no act.
    pub const NO_ROOT: Name = Name::new("machine.no_root");
    pub const NOT_MACHINE_KIND: Name = Name::new("machine.not_machine_kind");
    pub const PAYLOAD_UNREADABLE: Name = Name::new("machine.payload_unreadable");
    /// The act needs an Owner's key (MA-1; table 1.9, every row but the pair's proof).
    pub const NOT_AN_OWNER: Name = Name::new("machine.not_an_owner");
    pub const SIGNER_NOT_ALLOWED: Name = Name::new("machine.signer_not_allowed");
    pub const FIRST_MACHINE_TWICE: Name = Name::new("machine.first_machine_twice");
    pub const NOT_THE_ROOT: Name = Name::new("machine.not_the_root");
    /// Our host's key answers only for a hosted machine ("never a key in the host's custody").
    pub const CUSTODIAL_CLASS: Name = Name::new("machine.custodial_class");
    /// A machine joins once; its key is not a person's key or another machine's.
    pub const KNOWN_KEY: Name = Name::new("machine.known_key");
    /// Removal is final (MA-2).
    pub const REMOVED: Name = Name::new("machine.removed");
    pub const UNKNOWN_MACHINE: Name = Name::new("machine.unknown_machine");
    /// A pairing link works once (MA-5).
    pub const LINK_USED: Name = Name::new("machine.link_used");
    /// A pairing link is admitted only by the machine that showed it (MA-5).
    pub const LINK_NOT_HERE: Name = Name::new("machine.link_not_here");
    /// The joining machine did not prove its key over this link's challenge and pin.
    pub const BAD_POSSESSION: Name = Name::new("machine.bad_possession");
    /// A machine cannot say of itself that it is the owner's.
    pub const CARRIED_OVER_ANSWER: Name = Name::new("machine.carried_over_answer");
    pub const REVISION_NOT_HIGHER: Name = Name::new("machine.revision_not_higher");
    pub const NOT_HELD: Name = Name::new("machine.not_held");
    pub const OWNER_NOT_IN: Name = Name::new("machine.owner_not_in");
    /// The machine has no class: paired, held, or two profiles at one revision.
    pub const NO_CLASS: Name = Name::new("machine.no_class");
    /// Only a machine whose Grant reaches the whole vault can hold a full copy.
    pub const GRANT_NOT_WHOLE_VAULT: Name = Name::new("machine.grant_not_whole_vault");
    /// The machine holds no standing Grant to hold anything.
    pub const HOLDS_NOTHING: Name = Name::new("machine.holds_nothing");
    pub const RESIDENCE_UNKNOWN: Name = Name::new("machine.residence_unknown");
    pub const NOT_AN_AGENT: Name = Name::new("machine.not_an_agent");
    pub const NOT_NAMED_THERE: Name = Name::new("machine.not_named_there");
    pub const LACKS_POWER: Name = Name::new("machine.lacks_power");
    /// A copy that has not joined vouches for no other (RP-15).
    pub const SIGNER_NOT_JOINED: Name = Name::new("machine.signer_not_joined");
    /// Two copies of one image cannot join each other (RP-15).
    pub const SAME_IMAGE: Name = Name::new("machine.same_image");
    /// The machine asked to show a link is not in.
    pub const THIS_MACHINE_NOT_IN: Name = Name::new("machine.this_machine_not_in");
    /// The pairing act that arrived on a joining machine is not the one it answered.
    pub const PIN_MISMATCH: Name = Name::new("machine.pin_mismatch");
    /// An Owner has answered for the machine: a new answer is "change its role" or "settle".
    pub const ALREADY_ANSWERED: Name = Name::new("machine.already_answered");
    /// The machine was not paired for one job (no `TemporaryUse`).
    pub const NOT_TEMPORARY: Name = Name::new("machine.not_temporary");
    /// The job named is not the job the temporary machine was paired for.
    pub const NOT_ITS_JOB: Name = Name::new("machine.not_its_job");
    /// The rooting signs the profile of the name the one machine already has (card T26, MA-6).
    pub const NOT_THE_ONE_MACHINE: Name = Name::new("machine.not_the_one_machine");
    /// A statement's signature is not the named machine's.
    pub const BAD_SIGNATURE: Name = Name::new("machine.bad_signature");
    /// The home machine keeps everything: its level is the full copy until the home is moved.
    pub const HOME_KEEPS_EVERYTHING: Name = Name::new("machine.home_keeps_everything");
    /// No other machine that is in keeps everything: the risky Setting
    /// `machine.remove_last_full_copy` lets the removal through.
    pub const LAST_FULL_COPY: Name = Name::new("machine.last_full_copy");
    /// The machine has stated no receiving key, so nothing can be sealed for it.
    pub const NO_RECEIVING_KEY: Name = Name::new("machine.no_receiving_key");
    /// A device class is computer or phone.
    pub const DEVICE_CLASS_UNKNOWN: Name = Name::new("machine.device_class_unknown");
    /// A key record's act is not signed by the trust path of its recipient's kind.
    pub const KEY_SIGNER_NOT_ON_TRUST_PATH: Name = Name::new("machine.key_signer_not_on_trust_path");
    pub const KEY_RECORD_OTHER_VAULT: Name = Name::new("machine.key_record_other_vault");
    pub const KEY_RECORD_OTHER_RECIPIENT: Name = Name::new("machine.key_record_other_recipient");
    pub const KEY_RECORD_OTHER_PURPOSE: Name = Name::new("machine.key_record_other_purpose");
    pub const KEY_RECORD_OTHER_ALGORITHM: Name = Name::new("machine.key_record_other_algorithm");
    /// Two different records of one generation.
    pub const KEY_GENERATION_CONFLICT: Name = Name::new("machine.key_generation_conflict");
    /// A generation rises; an older one is not presented again.
    pub const KEY_GENERATION_NOT_HIGHER: Name = Name::new("machine.key_generation_not_higher");
    /// A new record's generation is one above the highest its act saw; the first is 1.
    pub const KEY_GENERATION_NOT_NEXT: Name = Name::new("machine.key_generation_not_next");
    pub const UNKNOWN_KEY_RECORD: Name = Name::new("machine.unknown_key_record");
    pub const KEY_RECORD_NOT_STAGED: Name = Name::new("machine.key_record_not_staged");
    /// Retired only when no live capsule names it: the capsules are wrapped again first.
    pub const KEY_RECORD_NAMED_BY_LIVE_CAPSULE: Name = Name::new("machine.key_record_named_by_live_capsule");
    /// A retirement came with no answer of the inventory for its own parents: nobody looked
    /// whether a live capsule names the record, so the retirement counts for nothing.
    pub const KEY_RECORD_INVENTORY_NOT_HANDED: Name = Name::new("machine.key_record_inventory_not_handed");
    /// A capsule's id is the digest of its bytes, so it names one set of key records: a naming of an id already
    /// named with other records proves nothing and counts for nothing.
    pub const CAPSULE_NAMED_OTHERWISE: Name = Name::new("machine.capsule_named_otherwise");
    /// The machine's stated receiving key is no longer what a sender takes as one key: a later
    /// generation of one of its parts was made active, or two keys were stated apart. What is
    /// sealed for the machine goes to its active key records.
    pub const RECEIVING_KEY_REPLACED: Name = Name::new("machine.receiving_key_replaced");
    /// `machine.mcp_http_listen` was given a non-loopback or unreadable address.
    pub const MCP_HTTP_NOT_LOOPBACK: Name = Name::new("machine.mcp_http_not_loopback");
    /// `machine.agent_reach_default` was given a word that is not `any_admitted_machine` or `named_only`.
    pub const AGENT_REACH_DEFAULT_UNKNOWN: Name = Name::new("machine.agent_reach_default_unknown");

    pub const ALL: &[Name] = &[
        NO_ROOT, NOT_MACHINE_KIND, PAYLOAD_UNREADABLE, NOT_AN_OWNER, SIGNER_NOT_ALLOWED, FIRST_MACHINE_TWICE,
        NOT_THE_ROOT, CUSTODIAL_CLASS, KNOWN_KEY, REMOVED, UNKNOWN_MACHINE, LINK_USED, LINK_NOT_HERE,
        BAD_POSSESSION, CARRIED_OVER_ANSWER, REVISION_NOT_HIGHER, NOT_HELD, OWNER_NOT_IN, NO_CLASS,
        GRANT_NOT_WHOLE_VAULT, HOLDS_NOTHING, RESIDENCE_UNKNOWN, NOT_AN_AGENT, NOT_NAMED_THERE, LACKS_POWER,
        SIGNER_NOT_JOINED, SAME_IMAGE, THIS_MACHINE_NOT_IN, PIN_MISMATCH, ALREADY_ANSWERED,
        NOT_TEMPORARY, NOT_ITS_JOB, NOT_THE_ONE_MACHINE, HOME_KEEPS_EVERYTHING,
        BAD_SIGNATURE, LAST_FULL_COPY, NO_RECEIVING_KEY, DEVICE_CLASS_UNKNOWN,
        KEY_SIGNER_NOT_ON_TRUST_PATH, KEY_RECORD_OTHER_VAULT, KEY_RECORD_OTHER_RECIPIENT, KEY_RECORD_OTHER_PURPOSE,
        KEY_RECORD_OTHER_ALGORITHM, KEY_GENERATION_CONFLICT, KEY_GENERATION_NOT_HIGHER, UNKNOWN_KEY_RECORD,
        KEY_RECORD_NOT_STAGED, KEY_RECORD_NAMED_BY_LIVE_CAPSULE, KEY_GENERATION_NOT_NEXT, RECEIVING_KEY_REPLACED,
        KEY_RECORD_INVENTORY_NOT_HANDED, CAPSULE_NAMED_OTHERWISE, MCP_HTTP_NOT_LOOPBACK, AGENT_REACH_DEFAULT_UNKNOWN,
    ];
}

/// Every word a refusal of Machine can end in.
pub fn words() -> Vec<Name> {
    words::ALL.to_vec()
}

/// Every purpose Machine declares, for `core_base::fingerprint::check_purposes_distinct` at `open`.
pub fn purposes() -> Vec<(&'static str, Purpose)> {
    vec![
        ("machine", MachineId::PURPOSE),
        ("machine", PairingLinkId::PURPOSE),
        ("machine", pairing::PURPOSE_PAIRING_POSSESSION),
        ("machine", pairing::PURPOSE_PIN_PRINT),
        ("machine", KeyRecordId::PURPOSE),
        ("machine", signing_pin::PURPOSE_SIGNING_PIN),
    ]
}

/// The profile and display-name views of the fold, and the pairing links.
pub fn kinds() -> Vec<KindDecl> {
    vec![rows::profile_kind(), rows::link_kind(), rows::display_name_kind()]
}
