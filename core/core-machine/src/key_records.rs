//! A recipient's key is a signed record, one per recipient, algorithm and purpose (the encryption
//! switch, piece 6; the swap drill, rule R3 "New recipient keys distributed and authenticated"; the
//! switch's design, part 15, row "Recipient keys as signed records").
//!
//! The record is a signed act of Machine's ([`crate::acts::KIND_KEY_RECORD_PUBLISHED`]) that binds
//! the vault, the recipient with its role, the purpose, the algorithm id, the key bytes or their
//! digest and a generation; its signer is the trust path of the recipient's kind
//! ([`RecipientRole`]). Two more acts move it: one makes a staged record active, one retires a
//! record that no live capsule names. The part keeps the acts it took in as facts (`KeyRecords`); a record's
//! state is derived from them, so it is the same in every order of folding (KR-5), and every
//! change of a state passes [`KEY_RECORD_LIFE`] through `Life::go` in the one function `change`.
//!
//! An act is judged against what it SAW (the facts whose act is among its ancestors), never against
//! what this machine happens to hold: so every machine gives one verdict for one act. Two acts
//! made apart are both taken in, and the derived state says what stands: the highest generation
//! that was made active is the active one; two different records of one generation are never
//! active (R3: "two different records of one generation are refused").
//!
//! What a sender reads: [`MachinePart::active_key_record`], the active record and never "the newest".
//! What a reader asks, for the 16 bytes a capsule's part carries:
//! [`MachinePart::key_record_by_reference`], then [`KeyRecord::answers`] and [`KeyRecord::opens`]
//! with the inventory's answer at the reader's own head: a retired record still opens a capsule
//! that was sealed apart from its retirement, until that capsule is wrapped again.
//! What Machine does not do here: it checks no key bytes against an algorithm's sizes and knows no
//! algorithm (the catalogue is the leaf's, behind Secret); it holds no private key (key handles are
//! Secret's); it keeps no inventory of capsules (the fact "a live capsule names this record" is
//! handed in, [`LiveCapsules`]).
//!
//! FOR THE JOIN with the Gate (the bodies that publish, activate and retire are not built here):
//! the body signs [`key_record_draft`], [`key_activation_draft`] or [`key_retirement_draft`]; the
//! fold hands [`Handed`] as for every act of Machine's, with [`Handed::signer_acts_as_owner`] (the
//! Gate's Owner verdict for the act's signer at the act's parents; with none handed an Owner-only
//! act counts for nothing), and for a retirement [`Handed::live_capsules`]: the inventory's answer
//! at the act's parents, the same value on every machine and when the log is folded again. With
//! none handed a retirement is refused.

use crate::acts::{Handed, ReceivingKeyStated, Seen, refuse, saw};
use crate::{MachineId, MachinePart, words};
use core_base::fingerprint::{Id, file_hash};
use core_base::register::{Invariant, Life, Name, Refusal, Row};
use core_people::{ActDraft, Rooting};
use core_secret::{AlgorithmId, CapsuleClass, ReceivingKey};
use core_vault::{ActId, Ancestry, VaultId};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// The purpose of a machine's receiving key: what is sealed for the machine (a hand-over, a world
/// key's wrap, a custody deposit). The purpose of generation 1, made from `machine.receiving_key`.
pub const PURPOSE_RECEIVES_SEALED: Name = Name::new("machine.receives_sealed");

/// The kind of a recipient. It decides the trust path (who signs its records) and how the private
/// half of a part's key is made from the recipient's seed. Secret reads it as the recipient's role
/// when it works out a capsule's class (the switch's design, part 6: the role decides first).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum RecipientRole {
    /// A machine of the vault; the recipient's id is the machine's id.
    ///
    /// Trust path: the machine is in on the Owner's yes (MA-1), and the record is signed by the
    /// machine's own signing key while it stands ("a key signs its own binding"). Nobody else
    /// states a machine's key, not the Owner either. The machine's own key makes generation 1 of
    /// a purpose and algorithm active, and no later generation: every later one becomes active on
    /// an Owner's act alone, whatever the machine had seen when it signed, so a machine's key is
    /// replaced only on the Owner's yes ("a machine joins once"). The machine or an Owner retires one.
    ///
    /// The private half: generation 1 of X25519 and of ML-KEM-1024 are the two halves of the one
    /// receiving key, both made from the keystore's one receiving seed as before this piece (no
    /// stored byte changes; a seed that leaks gives both). Every other record, a higher generation
    /// or another algorithm, has a seed of its own, drawn in the keystore and kept there under a
    /// key handle of its own: never derived from another record's seed, so a key treated as
    /// broken says nothing of its successor. No private half leaves the keystore.
    Machine,
    /// The recovery root of a vault the owner roots himself; the recipient's id is the root key's id.
    ///
    /// Trust path: signed by the key that roots the vault. The root or an Owner makes a staged
    /// record active and retires one. On a vault our host roots, the root is the host's key and
    /// its records are [`RecipientRole::HostKey`] records.
    ///
    /// The private half: derived from the one recovery secret the person holds on paper, under a
    /// label that names the algorithm id and the generation, so the sheet alone makes every private
    /// half again and no machine keeps one. A recovery secret treated as broken is a new root, not
    /// a new generation.
    RecoveryRoot,
    /// The key our host holds for a hosted vault; the recipient's id is the host key's id.
    ///
    /// Trust path: signed by the host's key that roots the vault (the key the supervisor pinned).
    /// The host or an Owner makes a staged record active and retires one.
    ///
    /// The private half: made on the host by its supervisor, one seed per record, in the host's
    /// custody. No machine of the owner's holds it; the record carries the public bytes only.
    HostKey,
    /// An escrow holder, whose secret is not at hand; the recipient's id is the one the Owner's
    /// act gives it.
    ///
    /// Trust path: every act is signed by an Owner, who vouches for the bytes handed over in the
    /// holder's ceremony. A key file with a label is not a record.
    ///
    /// The private half: made offline by the holder, one seed per record, kept by the holder. No
    /// machine of the vault ever holds it, so a step that needs it waits for the holder.
    Escrow,
    /// A key another party published (an intake, a legal production, a peer); the recipient's id
    /// is the one the Owner's act gives it.
    ///
    /// Trust path: every act is signed by an Owner, whose act pins the bytes he accepted. A key
    /// the network serves without a record is never used (R3).
    ///
    /// The private half: the other party's. No seed of ours exists.
    OutsideIntake,
}

impl RecipientRole {
    /// The class of a capsule sealed to a recipient of this kind, for Secret's policy (the switch's
    /// design, part 6: the role decides first): a machine is "between your machines"; the recovery
    /// root, the host key and an escrow holder keep what is sealed for years; an outside intake is
    /// "to someone else". Secret passes it to `core_secret::class_of` with what the sealer declared.
    pub fn class(self) -> CapsuleClass {
        match self {
            RecipientRole::Machine => CapsuleClass::BetweenYourMachines,
            RecipientRole::RecoveryRoot | RecipientRole::HostKey | RecipientRole::Escrow => CapsuleClass::KeptForYears,
            RecipientRole::OutsideIntake => CapsuleClass::ToSomeoneElse,
        }
    }
}

/// Who a key belongs to: the kind and the id together, so two kinds never share a record.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Recipient {
    pub role: RecipientRole,
    pub id: Id,
}

impl Recipient {
    pub fn machine(machine: MachineId) -> Recipient {
        Recipient { role: RecipientRole::Machine, id: machine.0 }
    }
}

/// The key a record binds: its exact bytes, or the length and digest of a key too large to travel
/// in an act (R3: "A large key travels as digest, fetch and verify").
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum KeyMaterial {
    Bytes(Vec<u8>),
    Digest { length: u64, digest: [u8; 32] },
}

impl KeyMaterial {
    pub fn length(&self) -> u64 {
        match self {
            KeyMaterial::Bytes(bytes) => bytes.len() as u64,
            KeyMaterial::Digest { length, .. } => *length,
        }
    }
    /// True when `fetched` are the bytes this record binds (R3: "a fetch that ... returns bytes
    /// that do not match the digest stops the seal").
    pub fn is_of(&self, fetched: &[u8]) -> bool {
        match self {
            KeyMaterial::Bytes(bytes) => bytes == fetched,
            KeyMaterial::Digest { length, digest } => fetched.len() as u64 == *length && file_hash(fetched) == *digest,
        }
    }
}

core_base::typed_id!(
    /// The id of a key record: the digest of everything it states, the same on every machine.
    pub KeyRecordId, "machine.key_record"
);

/// What a key record states: the payload of `machine.key_record_published`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyStated {
    pub vault: VaultId,
    pub recipient: Recipient,
    pub purpose: Name,
    /// The catalogue's id of the algorithm (Secret's type, the one door to the catalogue), as the
    /// plain value a capsule's part carries. Machine knows no algorithm by it.
    #[serde(with = "core_secret::algorithm_id_form")]
    pub algorithm: AlgorithmId,
    pub material: KeyMaterial,
    /// Rises within one recipient, purpose and algorithm; the first is 1.
    pub generation: u64,
}

impl KeyStated {
    pub fn id(&self) -> KeyRecordId {
        KeyRecordId::of(&[&postcard::to_allocvec(self).expect("a key record encodes")])
    }
}

/// The payload of `machine.key_record_activated` and `machine.key_record_retired`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyRecordRef {
    pub record: KeyRecordId,
}

/// The states of a key record. `NotPublished` is "no record": the state before the act that
/// publishes it; a record read from the part is never in it. A state is derived from the acts
/// taken in and stored nowhere.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyRecordState {
    NotPublished,
    /// Published and never chosen by a sender.
    Staged,
    /// The one record a sender seals to.
    Active,
    /// No sender seals to it; what was sealed to it still opens.
    OpeningOnly,
    /// No live capsule named it where its retirement was written, and nothing is sealed to it. It
    /// still opens a capsule that was sealed apart from the retirement, for as long as the
    /// inventory in force names it ([`KeyRecord::opens`]). Machine does not say when the private
    /// half may be erased: that needs the inventory in force AND the fence of piece 9 (every
    /// machine that could still take this record as active has acknowledged a head that holds the
    /// retirement, or its lease ran out). Until both hold, Secret keeps the key handle.
    Retired,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyRecordMove {
    Publish,
    Activate,
    /// A record of a higher generation became active.
    SuccessorActivated,
    /// Another, different record of the same generation arrived.
    GenerationConflicted,
    Retire,
}

/// The life of a key record: the one table, and `change` is its one caller.
pub static KEY_RECORD_LIFE: Life<KeyRecordState, KeyRecordMove> = Life {
    of: "Machine, a recipient's key record",
    rows: &[
        Row { from: KeyRecordState::NotPublished, by: KeyRecordMove::Publish, to: KeyRecordState::Staged, keeps: &["KR-2"] },
        Row { from: KeyRecordState::Staged, by: KeyRecordMove::Activate, to: KeyRecordState::Active, keeps: &["KR-1"] },
        // Made active by an act that had not seen the record that stands above it (a successor
        // already active, or another record of its generation): something may be sealed to it.
        Row { from: KeyRecordState::Staged, by: KeyRecordMove::Activate, to: KeyRecordState::OpeningOnly, keeps: &["KR-1", "KR-5"] },
        Row { from: KeyRecordState::Active, by: KeyRecordMove::SuccessorActivated, to: KeyRecordState::OpeningOnly, keeps: &["KR-1", "KR-3"] },
        Row { from: KeyRecordState::Active, by: KeyRecordMove::GenerationConflicted, to: KeyRecordState::OpeningOnly, keeps: &["KR-3", "KR-5"] },
        Row { from: KeyRecordState::OpeningOnly, by: KeyRecordMove::Retire, to: KeyRecordState::Retired, keeps: &["KR-4"] },
        // With no successor: an algorithm that is withdrawn (the drill, step 7b: its key records are
        // retired once the last capsule that names them was wrapped again), a staging taken back.
        Row { from: KeyRecordState::Active, by: KeyRecordMove::Retire, to: KeyRecordState::Retired, keeps: &["KR-4"] },
        Row { from: KeyRecordState::Staged, by: KeyRecordMove::Retire, to: KeyRecordState::Retired, keeps: &["KR-4"] },
    ],
};

/// What the table keeps (the swap drill, R3; the switch's design, part 15).
pub const KEY_RECORD_INVARIANTS: &[Invariant] = &[
    Invariant { id: "KR-1", says: "At most one record is active per recipient, algorithm and purpose" },
    Invariant { id: "KR-2", says: "A sender takes the active record; a staged record is never chosen" },
    Invariant { id: "KR-3", says: "A record leaves active when its successor becomes active, another record claims its generation or it is retired, and never returns" },
    Invariant { id: "KR-4", says: "A record is retired only when no live capsule names it where the retirement is written, and a retired record opens what a live capsule sealed apart still names" },
    Invariant { id: "KR-5", says: "The records are the same in every order the acts are folded in" },
];

/// A key record as the part reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyRecord {
    pub id: KeyRecordId,
    pub stated: KeyStated,
    pub state: KeyRecordState,
    /// The signed act that published it: with its parents, the head of the log that authorised the
    /// record. When two acts made apart state the same record, the least by value.
    pub authorised_by: ActId,
}

impl KeyRecord {
    /// What a capsule's part carries to name this record (the switch's design, part 3: "the first
    /// 16 bytes of the digest of the recipient's signed key record for this algorithm"). The
    /// digest is of what the record STATES ([`KeyStated::id`]), not of one signed act: two acts
    /// that state the same record give one record and one reference. The reference carries no
    /// authorisation: a record is in the part only when an act on its recipient's trust path
    /// published it, and that is checked apart, in the fold.
    pub fn reference(&self) -> [u8; 16] {
        core_secret::key_record_reference(&self.id.0)
    }
    /// R3's check when a record is presented for a seal or an open: it is refused when it is of
    /// another vault, recipient, purpose or algorithm than the one asked for.
    pub fn answers(&self, vault: &VaultId, recipient: &Recipient, purpose: &Name, algorithm: AlgorithmId) -> Result<(), Refusal> {
        let s = &self.stated;
        if s.vault != *vault {
            refuse(words::KEY_RECORD_OTHER_VAULT, "the key record is another vault's")
        } else if s.recipient != *recipient {
            refuse(words::KEY_RECORD_OTHER_RECIPIENT, "the key record is another recipient's")
        } else if s.purpose != *purpose {
            refuse(words::KEY_RECORD_OTHER_PURPOSE, "the key record is for another purpose")
        } else if s.algorithm != algorithm {
            refuse(words::KEY_RECORD_OTHER_ALGORITHM, "the key record is for another algorithm")
        } else {
            Ok(())
        }
    }
    /// True while what was sealed to this record may be opened under it. `live` is the inventory's
    /// answer at the head the READER stands at (Secret's, piece 7), never the answer a retirement
    /// was judged with. An active record and one that only opens always open; a staged record
    /// opens nothing. A RETIRED record opens for as long as a live capsule names it: a retirement
    /// is judged where it was written, so a capsule that another machine sealed apart from it, to
    /// the record it still saw as active, arrives under a record that is already retired, and it
    /// opens until it is wrapped again (R3: "retired only when no live capsule names it"). No
    /// reader answers "may this open" from the state alone.
    pub fn opens(&self, live: &LiveCapsules) -> bool {
        match self.state {
            KeyRecordState::Active | KeyRecordState::OpeningOnly => true,
            KeyRecordState::Retired => live.records.contains(&self.id),
            KeyRecordState::NotPublished | KeyRecordState::Staged => false,
        }
    }
}

/// The inventory's answer, handed in: the key records that a live capsule names, judged at the
/// parents `at` (the inventory is Secret's). The fold reads it for a retirement, judged at the
/// retirement's parents; a reader hands the answer at its own head to [`KeyRecord::opens`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LiveCapsules {
    /// The parents the answer was judged at: the retirement's parents, or the reader's head.
    pub at: BTreeSet<ActId>,
    pub records: BTreeSet<KeyRecordId>,
}

/// The payload of `machine.key_records_named`: the capsule `capsule` (the id its registration names it by) names
/// these key records. Signed in the commit that seals the capsule, so the inventory's answer for a retirement is a
/// value of the log: every machine judges a retirement by the namings and releases the retirement SAW.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyRecordsNamed {
    pub capsule: Id,
    pub records: Vec<KeyRecordId>,
}

/// The payload of `machine.key_records_released`: the capsule ended, and names no key record from here on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyRecordsReleased {
    pub capsule: Id,
}

/// What the log says of one capsule: each naming that counted, by its act, and an Owner's releases, each of which
/// ends every naming of the capsule.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct CapsuleFacts {
    named: BTreeMap<ActId, Naming>,
    released: BTreeSet<ActId>,
}

/// One naming of a capsule: its signer's machine (`None`: an Owner's key), the records it names, whether it is a
/// FIRST naming (one that saw no naming of the capsule in force among its ancestors, or only its own signer's ended
/// ones: the machine that sealed the capsule), and
/// the releases of machines that end it. Each is judged by its act's own ancestry, so the facts are alike in every
/// order of arrival.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Naming {
    by: Option<MachineId>,
    records: BTreeSet<KeyRecordId>,
    first: bool,
    ended: BTreeSet<ActId>,
}

impl CapsuleFacts {
    /// The namings among the ancestors `seen` gives.
    fn seen_by<'a>(&'a self, seen: &'a dyn Fn(&ActId) -> bool) -> impl Iterator<Item = &'a Naming> + 'a {
        self.named.iter().filter(move |(act, _)| seen(act)).map(|(_, naming)| naming)
    }
}

/// One recipient, purpose and algorithm: the unit that has at most one active record.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
struct Slot {
    recipient: Recipient,
    purpose: Name,
    #[serde(with = "core_secret::algorithm_id_form")]
    algorithm: AlgorithmId,
}

impl Slot {
    fn of(stated: &KeyStated) -> Slot {
        Slot { recipient: stated.recipient, purpose: stated.purpose.clone(), algorithm: stated.algorithm }
    }
}

/// The acts taken in for one slot, each fact with every act that made it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct SlotFacts {
    published: BTreeMap<KeyRecordId, (KeyStated, BTreeSet<ActId>)>,
    activated: BTreeMap<KeyRecordId, BTreeSet<ActId>>,
    retired: BTreeMap<KeyRecordId, BTreeSet<ActId>>,
}

impl SlotFacts {
    /// The state of every record of the slot, from the facts made by an act that `seen` admits.
    /// A function of a set of facts, so no order of folding enters it. With every fact admitted it
    /// is the state in force; with the ancestors of one act it is what that act saw. More facts
    /// only move a record forward along the table.
    fn states(&self, seen: &dyn Fn(&ActId) -> bool) -> BTreeMap<KeyRecordId, KeyRecordState> {
        let any = |acts: Option<&BTreeSet<ActId>>| acts.is_some_and(|a| a.iter().any(seen));
        let visible: Vec<(KeyRecordId, u64)> =
            self.published.iter().filter(|(_, (_, by))| by.iter().any(seen)).map(|(id, (stated, _))| (*id, stated.generation)).collect();
        let claimed_twice = |generation: u64| visible.iter().filter(|(_, g)| *g == generation).count() > 1;
        // The highest generation ever made active, retired or not: an older one never returns.
        let top = visible.iter().filter(|(id, _)| any(self.activated.get(id))).map(|(_, g)| *g).max();
        let state = |id: &KeyRecordId, generation: u64| {
            if any(self.retired.get(id)) {
                KeyRecordState::Retired
            } else if !any(self.activated.get(id)) {
                KeyRecordState::Staged
            } else if Some(generation) == top && !claimed_twice(generation) {
                KeyRecordState::Active
            } else {
                KeyRecordState::OpeningOnly
            }
        };
        visible.iter().map(|(id, generation)| (*id, state(id, *generation))).collect()
    }

    fn record(&self, id: &KeyRecordId, state: KeyRecordState) -> Option<KeyRecord> {
        let (stated, by) = self.published.get(id)?;
        Some(KeyRecord { id: *id, stated: stated.clone(), state, authorised_by: *by.first()? })
    }

    fn records(&self) -> impl Iterator<Item = KeyRecord> + '_ {
        self.states(&|_| true).into_iter().filter_map(|(id, state)| self.record(&id, state))
    }
}

/// Machine's key records: the facts of every slot. Read through [`MachinePart::active_key_record`],
/// [`MachinePart::key_record`] and [`MachinePart::key_records_of`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct KeyRecords {
    slots: BTreeMap<Slot, SlotFacts>,
}

impl KeyRecords {
    pub(crate) fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }
    fn slot_of(&self, record: &KeyRecordId) -> Option<(&Slot, &SlotFacts)> {
        self.slots.iter().find(|(_, facts)| facts.published.contains_key(record))
    }
}

impl MachinePart {
    /// The record a sender seals to for this recipient, purpose and algorithm: the active one,
    /// never "the newest" (KR-2). `None` while none is active (only staged records, two records of
    /// one generation), and for a machine that is not in: a removed machine is sealed nothing.
    pub fn active_key_record(&self, recipient: &Recipient, purpose: &Name, algorithm: AlgorithmId) -> Option<KeyRecord> {
        if recipient.role == RecipientRole::Machine && !self.is_in(&MachineId(recipient.id)) {
            return None;
        }
        let slot = Slot { recipient: *recipient, purpose: purpose.clone(), algorithm };
        self.key_records.slots.get(&slot)?.records().find(|r| r.state == KeyRecordState::Active)
    }

    /// The record of this recipient that a capsule's part names by its 16 bytes
    /// ([`KeyRecord::reference`]), in whatever state: what an open resolves a capsule's reference
    /// to, before [`KeyRecord::answers`] and [`KeyRecord::opens`]. Nothing when no record of the
    /// recipient has these bytes, and nothing when two have: a reference that does not name ONE
    /// record names none. It says nothing about whether the recipient is still in.
    pub fn key_record_by_reference(&self, recipient: &Recipient, reference: [u8; 16]) -> Option<KeyRecord> {
        let (_, id, _) = self.one_record_with_reference(|slot| slot.recipient == *recipient, reference)?;
        self.key_record(id)
    }

    /// The ONE published record, among the slots `of` takes, whose reference ([`KeyRecord::reference`]) is these 16
    /// bytes: nothing when no record has them and nothing when two have. The one walk by reference, for
    /// [`Self::key_record_by_reference`] (one recipient) and for the open (every kind of recipient with one id).
    fn one_record_with_reference(&self, of: impl Fn(&Slot) -> bool, reference: [u8; 16]) -> Option<(&Slot, &KeyRecordId, &KeyStated)> {
        let mut named = self.key_records.slots.iter().filter(|(slot, _)| of(slot)).flat_map(|(slot, facts)| facts.published.iter().map(move |(id, (stated, _))| (slot, id, stated))).filter(|(_, id, _)| core_secret::key_record_reference(&id.0) == reference);
        named.next().filter(|_| named.next().is_none())
    }

    /// One key record by its whole id, in whatever state: the id an activation or a retirement
    /// names. It says nothing about whether the recipient is still in.
    pub fn key_record(&self, record: &KeyRecordId) -> Option<KeyRecord> {
        self.key_records.slot_of(record)?.1.records().find(|r| r.id == *record)
    }

    /// Every key record of a recipient, in the order of purpose, algorithm and record id.
    pub fn key_records_of(&self, recipient: &Recipient) -> Vec<KeyRecord> {
        self.key_records.slots.iter().filter(|(slot, _)| slot.recipient == *recipient).flat_map(|(_, facts)| facts.records()).collect()
    }
}

impl MachinePart {
    /// THE INVENTORY'S ANSWER AS A VALUE OF THE LOG, as an act with these parents saw it: the key records named by
    /// a capsule whose naming is among the act's ancestors and whose release is not. The Gate's fold hands it to
    /// `machine.key_record_retired` ([`Handed::live_capsules`]), so the retirement's guard is the same on every
    /// machine and in every order of arrival. It reads acts taken in, never a row, and can NOT reach a capsule.
    pub fn live_capsules_seen_by(&self, parents: &[ActId], ancestry: &Ancestry) -> LiveCapsules {
        self.live_capsules(parents.iter().copied().collect(), &|act| saw(parents, ancestry, act))
    }

    /// The same answer at this machine's own head, with every act taken in: what a READER hands to
    /// [`KeyRecord::opens`], and what the door of a retirement written here reads.
    pub fn live_capsules_now(&self) -> LiveCapsules {
        self.live_capsules(BTreeSet::new(), &|_| true)
    }

    /// The records of every naming seen, of a capsule whose release is not seen: two namings that did not see each
    /// other both guard what they name.
    fn live_capsules(&self, at: BTreeSet<ActId>, seen: &dyn Fn(&ActId) -> bool) -> LiveCapsules {
        let live = self.capsule_names.values().filter(|capsule| !capsule.released.iter().any(seen));
        let named = |capsule: &CapsuleFacts| capsule.seen_by(seen).filter(|naming| !naming.ended.iter().any(seen)).flat_map(|naming| naming.records.iter().copied()).collect::<Vec<_>>();
        LiveCapsules { at, records: live.flat_map(named).collect() }
    }
}

/// Machine's folded key records as a seal asks them (Secret's seam for the inventory): the ACTIVE record of each
/// algorithm of a recipient's purpose, each with its id, what it states and its public bytes. A staged record, one
/// that only opens and a retired one are never answered, so a sender cannot choose them; a machine that is not in
/// answers nothing; a record whose key travels as a digest answers nothing until its bytes are fetched. Two kinds
/// of recipient that share an id are answered together, which the seal refuses as no one set. It gives ids and
/// public bytes and can NOT reach a private half.
impl core_secret::ActiveKeyRecords for MachinePart {
    fn active_set(&self, recipient: Id, purpose: &str) -> Vec<core_secret::HandedKeyRecord<'_>> {
        let of_the_slot = self.key_records.slots.iter().filter(|(slot, _)| slot.recipient.id == recipient && slot.purpose.as_str() == purpose);
        of_the_slot
            .filter(|(slot, _)| slot.recipient.role != RecipientRole::Machine || self.is_in(&MachineId(slot.recipient.id)))
            .filter_map(|(slot, facts)| {
                let active = facts.records().find(|record| record.state == KeyRecordState::Active)?.id;
                let (stated, _) = facts.published.get(&active)?;
                let KeyMaterial::Bytes(public) = &stated.material else { return None };
                Some(core_secret::HandedKeyRecord { id: active.0, recipient, purpose: stated.purpose.as_str(), algorithm: slot.algorithm, public })
            })
            .collect()
    }
}

/// Machine's folded key records as an OPEN asks them (Secret's seam for a capsule in the list form): the ONE record
/// of the recipient, of any kind of recipient that has this id, whose reference a capsule's part carries
/// (the walk of [`MachinePart::key_record_by_reference`], over every kind), answered with what it states while it opens at this
/// machine's own head ([`KeyRecord::opens`] with [`MachinePart::live_capsules_now`]). No record or two with the
/// bytes: not the recipient's. A staged record, a retired one that no live capsule names, and one whose key travels
/// as a digest: it opens nothing. It gives ids and public bytes and can NOT reach a private half.
impl core_secret::KeyRecordsToOpen for MachinePart {
    fn record_named(&self, recipient: Id, reference: [u8; 16]) -> core_secret::NamedRecord<'_> {
        let Some((slot, id, stated)) = self.one_record_with_reference(|slot| slot.recipient.id == recipient, reference) else { return core_secret::NamedRecord::NotTheRecipients };
        let opens = self.key_record(id).is_some_and(|record| record.opens(&self.live_capsules_now()));
        match &stated.material {
            KeyMaterial::Bytes(public) if opens => core_secret::NamedRecord::Opens(core_secret::HandedKeyRecord { id: id.0, recipient, purpose: stated.purpose.as_str(), algorithm: slot.algorithm, public }),
            _ => core_secret::NamedRecord::OpensNothing,
        }
    }
}

/// The draft of `machine.key_record_published`: the record enters staged. Signed by the trust
/// path of the recipient's kind ([`RecipientRole`]).
pub fn key_record_draft(stated: &KeyStated) -> ActDraft {
    ActDraft::of(crate::acts::KIND_KEY_RECORD_PUBLISHED, stated)
}

/// The draft of `machine.key_record_activated`: a staged record becomes the one senders take.
pub fn key_activation_draft(record: KeyRecordId) -> ActDraft {
    ActDraft::of(crate::acts::KIND_KEY_RECORD_ACTIVATED, &KeyRecordRef { record })
}

/// The draft of `machine.key_records_named` for a capsule's registration: its id and the key records it names.
/// It goes into the commit that stores or sends the capsule, beside the registration's row.
pub fn key_records_named_draft(capsule: Id, records: &[Id]) -> ActDraft {
    ActDraft::of(crate::acts::KIND_KEY_RECORDS_NAMED, &KeyRecordsNamed { capsule, records: records.iter().copied().map(KeyRecordId).collect() })
}

/// The draft of `machine.key_records_released`: it goes into the commit that ends the capsule.
pub fn key_records_released_draft(capsule: Id) -> ActDraft {
    ActDraft::of(crate::acts::KIND_KEY_RECORDS_RELEASED, &KeyRecordsReleased { capsule })
}

/// The draft of `machine.key_record_retired`: a record that no live capsule names is retired.
pub fn key_retirement_draft(record: KeyRecordId) -> ActDraft {
    ActDraft::of(crate::acts::KIND_KEY_RECORD_RETIRED, &KeyRecordRef { record })
}

/// The ONE place a key record's state changes: writes a fact, derives every state of the slot
/// before and after, and passes each state that moved through [`KEY_RECORD_LIFE`]. The record the
/// act names moves by the act's own move; another record of the slot moves because of it.
fn change(p: &mut MachinePart, slot: &Slot, named: KeyRecordId, by: KeyRecordMove, write: impl FnOnce(&mut SlotFacts)) -> Result<(), Refusal> {
    let facts = p.key_records.slots.entry(slot.clone()).or_default();
    let before = facts.states(&|_| true);
    write(facts);
    for (id, to) in facts.states(&|_| true) {
        let from = before.get(&id).copied().unwrap_or(KeyRecordState::NotPublished);
        let moved_by = match by {
            _ if id == named => by,
            KeyRecordMove::Publish => KeyRecordMove::GenerationConflicted,
            _ => KeyRecordMove::SuccessorActivated,
        };
        if from != to {
            KEY_RECORD_LIFE.go(from, moved_by, to)?;
        }
    }
    Ok(())
}

/// Whether a machine may take a record, judged where the act was written: the act that started
/// the machine's standing is among the act's ancestors, and no end of that standing is. A removal
/// made apart from the act does not undo it, in either order of folding; a removed machine is
/// sealed nothing all the same ([`MachinePart::active_key_record`]).
fn in_at_parents(p: &MachinePart, machine: &MachineId, act: &Seen<'_>, h: &Handed<'_>) -> Result<(), Refusal> {
    let seen = |a: &ActId| saw(act.parents, h.ancestry, a);
    match p.facts.get(machine) {
        Some(f) if p.record(machine).is_some() && f.started_by.is_none_or(|start| seen(&start)) => {
            if p.ends_held(machine).any(seen) {
                refuse(words::REMOVED, "this machine was removed, for good, before the act was written")
            } else {
                Ok(())
            }
        }
        _ => refuse(words::UNKNOWN_MACHINE, "no such machine in the vault among the acts this act saw"),
    }
}

/// The trust path: who may sign `by` for a record of this recipient ([`RecipientRole`] says why).
/// Only the recipient's own path binds key bytes; an Owner may also make active and retire.
/// "An Owner" is the Gate's verdict for this act ([`Handed::signer_acts_as_owner`]: owner-grade
/// proof and an Owner's Grant at the act's parents). Machine reads no Grant and no membership for
/// it, so a Grant given or taken back apart from the act changes nothing in either order.
fn on_trust_path(p: &MachinePart, act: &Seen<'_>, h: &Handed<'_>, to: &Recipient, by: KeyRecordMove) -> Result<(), Refusal> {
    let owner = h.signer_acts_as_owner;
    let own = match to.role {
        RecipientRole::Machine => {
            let machine = MachineId(to.id);
            if by != KeyRecordMove::Retire {
                in_at_parents(p, &machine, act, h)?;
            }
            p.machine_of_key(&act.signer) == Some(machine) && p.stood_for(&machine, &act.id, act.parents, h.ancestry)
        }
        RecipientRole::RecoveryRoot => matches!(h.rooting, Rooting::SelfHosted { root } if root == act.signer && root.id() == to.id),
        RecipientRole::HostKey => matches!(h.rooting, Rooting::Hosted { host } if host == act.signer && host.id() == to.id),
        RecipientRole::Escrow | RecipientRole::OutsideIntake => owner,
    };
    if own || (owner && by != KeyRecordMove::Publish) {
        Ok(())
    } else {
        refuse(words::KEY_SIGNER_NOT_ON_TRUST_PATH, "a key record is signed by the trust path of its recipient's kind: a machine's own key, the root, the host's key, or an Owner for an escrow holder and an outside key")
    }
}

/// `machine.key_record_published`: a record enters staged. Refused when it names another vault
/// than the act's, when its signer is not the recipient's trust path, and when its generation is
/// not the one above the highest generation of its slot that the act saw (the first is 1).
pub(crate) fn published(p: &mut MachinePart, act: &Seen<'_>, x: KeyStated, h: &Handed<'_>) -> Result<(), Refusal> {
    if act.vault != Some(x.vault) {
        return refuse(words::KEY_RECORD_OTHER_VAULT, "the key record names another vault than the act that carries it");
    }
    if x.material.length() == 0 {
        return refuse(words::PAYLOAD_UNREADABLE, "a key record carries the key bytes, or their length and digest");
    }
    on_trust_path(p, act, h, &x.recipient, KeyRecordMove::Publish)?;
    let (slot, id) = (Slot::of(&x), x.id());
    let seen = |a: &ActId| saw(act.parents, h.ancestry, a);
    let saw_stated = p.key_records.slots.get(&slot).into_iter().flat_map(|f| f.published.iter()).filter(|(_, (_, by))| by.iter().any(seen));
    let mut highest = 0;
    for (other, (stated, _)) in saw_stated {
        if stated.generation == x.generation && *other != id {
            return refuse(words::KEY_GENERATION_CONFLICT, "another record of this generation stands: two different records of one generation are refused");
        }
        if stated.generation >= x.generation {
            return refuse(words::KEY_GENERATION_NOT_HIGHER, "a new key record has a generation above every generation it saw; an older one is not presented again");
        }
        highest = highest.max(stated.generation);
    }
    if x.generation != highest + 1 {
        return refuse(words::KEY_GENERATION_NOT_NEXT, "a new key record has the generation one above the highest it saw; the first is 1");
    }
    change(p, &slot, id, KeyRecordMove::Publish, |f| {
        f.published.entry(id).or_insert_with(|| (x, BTreeSet::new())).1.insert(act.id);
    })
}

/// The slot and the stated record an act names, with the states the act saw in that slot. Refused
/// when the act did not see the record published, or is of another vault than the record.
fn named(p: &MachinePart, act: &Seen<'_>, h: &Handed<'_>, record: &KeyRecordId) -> Result<(Slot, KeyStated, BTreeMap<KeyRecordId, KeyRecordState>), Refusal> {
    let seen = |a: &ActId| saw(act.parents, h.ancestry, a);
    let found = p.key_records.slot_of(record).map(|(slot, facts)| (slot.clone(), facts.published[record].0.clone(), facts.states(&seen)));
    match found {
        Some(found) if act.vault != Some(found.1.vault) => refuse(words::KEY_RECORD_OTHER_VAULT, "the act names a key record of another vault than its own"),
        Some(found) if found.2.contains_key(record) => Ok(found),
        _ => refuse(words::UNKNOWN_KEY_RECORD, "no such key record among the acts this act saw"),
    }
}

/// `machine.key_record_activated`: a staged record becomes the one senders take, and the record
/// that was active only opens from then on. Refused when the act saw the record as anything but
/// staged, saw another record of its generation, or saw a record of its generation or a higher
/// one made active before it; and when a machine's own key signs for any generation but the first.
pub(crate) fn activated(p: &mut MachinePart, act: &Seen<'_>, x: KeyRecordRef, h: &Handed<'_>) -> Result<(), Refusal> {
    let (slot, stated, saw_states) = named(p, act, h, &x.record)?;
    on_trust_path(p, act, h, &stated.recipient, KeyRecordMove::Activate)?;
    if saw_states[&x.record] != KeyRecordState::Staged {
        return refuse(words::KEY_RECORD_NOT_STAGED, "only a staged key record is made active");
    }
    // By the generation's value, not by what the act saw: a machine that had not seen an Owner
    // make an earlier generation active cannot make its own successor the one senders take.
    if stated.recipient.role == RecipientRole::Machine && stated.generation != 1 && !h.signer_acts_as_owner {
        return refuse(words::KEY_SIGNER_NOT_ON_TRUST_PATH, "a machine's own key makes generation 1 active and no later one: a machine joins once, and its key is replaced only on the Owner's yes");
    }
    let facts = &p.key_records.slots[&slot];
    let seen = |a: &ActId| saw(act.parents, h.ancestry, a);
    for other in saw_states.keys().filter(|other| **other != x.record) {
        let generation = facts.published[other].0.generation;
        if generation == stated.generation {
            return refuse(words::KEY_GENERATION_CONFLICT, "two different records claim this generation: neither is made active; a higher generation settles it");
        }
        // Made active as this act saw it, retired since or not. One retired while still staged never was.
        if generation > stated.generation && facts.activated.get(other).is_some_and(|by| by.iter().any(seen)) {
            return refuse(words::KEY_GENERATION_NOT_HIGHER, "a record of a higher generation was made active: an older generation does not come back");
        }
    }
    change(p, &slot, x.record, KeyRecordMove::Activate, |f| {
        f.activated.entry(x.record).or_default().insert(act.id);
    })
}

/// `machine.key_record_retired`: a record is retired once no live capsule names it, whatever its
/// state: one that only opens after its successor became active, an active one whose algorithm is
/// withdrawn, a staged one taken back. The inventory's answer at this act's parents is handed in
/// ([`Handed::live_capsules`]); with none handed, or one judged elsewhere, no retirement counts
/// (`machine.key_record_inventory_not_handed`). A record that was made active and then retired
/// still counts as made active: an older one does not return.
pub(crate) fn retired(p: &mut MachinePart, act: &Seen<'_>, x: KeyRecordRef, h: &Handed<'_>) -> Result<(), Refusal> {
    let (slot, stated, _) = named(p, act, h, &x.record)?;
    on_trust_path(p, act, h, &stated.recipient, KeyRecordMove::Retire)?;
    let Some(judged_here) = h.live_capsules.filter(|live| live.at == act.parents.iter().copied().collect::<BTreeSet<_>>()) else {
        return refuse(words::KEY_RECORD_INVENTORY_NOT_HANDED, "the inventory's answer at this act's parents was not handed in: no retirement counts before somebody has looked for the live capsules that name the record");
    };
    if judged_here.records.contains(&x.record) {
        return refuse(words::KEY_RECORD_NAMED_BY_LIVE_CAPSULE, "a live capsule still names this key record: what it holds is wrapped again and proven first");
    }
    change(p, &slot, x.record, KeyRecordMove::Retire, |f| {
        f.retired.entry(x.record).or_default().insert(act.id);
    })
}

/// Who may say that a capsule names key records: a machine of the vault, for what it sealed (its own key, standing
/// at the act's parents), or an Owner. A naming binds no key byte and changes no record's state: all it can do is
/// hold a retirement back until the capsule's release. Gives the signer's machine, `None` for an Owner's key.
fn seals_or_owns(p: &MachinePart, act: &Seen<'_>, h: &Handed<'_>) -> Result<Option<MachineId>, Refusal> {
    let machine_in = p.machine_of_key(&act.signer).filter(|machine| p.stood_for(machine, &act.id, act.parents, h.ancestry));
    if machine_in.is_some() || h.signer_acts_as_owner {
        Ok(machine_in)
    } else {
        refuse(words::KEY_SIGNER_NOT_ON_TRUST_PATH, "a capsule's naming of key records is signed by a machine of the vault or by an Owner")
    }
}

/// `machine.key_records_named`: the capsule names these records from this act on, for every act that saw it. The
/// machine that sealed it names it first, in the commit of its seal. A capsule's id is the digest of its bytes, so
/// a naming that SAW the capsule named, by another signer or with other records, is refused: no machine becomes a
/// namer of what another sealed by naming it again. One that saw only its own signer's namings with the same records,
/// one of them not ended by a release it saw, states nothing new and is kept as nothing, so its signer's release
/// still ends what it named first; one that saw every such naming ended names the capsule anew and guards it again.
/// Namings that did not see each other all count and guard the union of what they name (a naming can hold a
/// retirement back, never let one through), whatever their ids.
pub(crate) fn named_by_capsule(p: &mut MachinePart, act: &Seen<'_>, x: KeyRecordsNamed, h: &Handed<'_>) -> Result<(), Refusal> {
    let by = seals_or_owns(p, act, h)?;
    let records: BTreeSet<KeyRecordId> = x.records.into_iter().collect();
    let seen = |a: &ActId| saw(act.parents, h.ancestry, a);
    let earlier: Vec<&Naming> = p.capsule_names.get(&x.capsule).map(|facts| facts.seen_by(&seen).collect()).unwrap_or_default();
    if earlier.iter().any(|naming| naming.by != by || naming.records != records) {
        return refuse(words::CAPSULE_NAMED_OTHERWISE, "this capsule is already named, by another signer or with other key records; its id is the digest of its bytes, so its sealer names one set");
    }
    if earlier.iter().any(|naming| !naming.ended.iter().any(seen)) {
        return Ok(());
    }
    p.capsule_names.entry(x.capsule).or_default().named.insert(act.id, Naming { by, records, first: true, ended: BTreeSet::new() });
    Ok(())
}

/// `machine.key_records_released`: the capsule ended; an act that saw this release names it live no more. PROVED,
/// NOT CLAIMED, by the namings among the release's OWN ancestors: a machine's release ends each seen naming it is the
/// first namer of (it sealed the capsule) or whose key records, as stated among the release's own ancestors, are its
/// own (it opens it), and counts only when it
/// ends one; an Owner's release ends every naming. No machine lifts the guard of a naming it neither made first nor
/// opens (a naming of its own made beside the sealer's ends only its own), and the answer is alike in every order.
pub(crate) fn released_by_capsule(p: &mut MachinePart, act: &Seen<'_>, x: KeyRecordsReleased, h: &Handed<'_>) -> Result<(), Refusal> {
    let machine = seals_or_owns(p, act, h)?;
    let seen = |a: &ActId| saw(act.parents, h.ancestry, a);
    let stated_seen = |r: &KeyRecordId| p.key_records.slot_of(r).filter(|(_, facts)| facts.published.get(r).is_some_and(|(_, by)| by.iter().any(seen)));
    let opens = |naming: &Naming, m: &MachineId| naming.records.iter().filter_map(stated_seen).any(|(slot, _)| slot.recipient.role == RecipientRole::Machine && slot.recipient.id == m.0);
    let proves = |naming: &Naming, m: &MachineId| (naming.first && naming.by == Some(*m)) || opens(naming, m);
    if h.signer_acts_as_owner {
        p.capsule_names.entry(x.capsule).or_default().released.insert(act.id);
        return Ok(());
    }
    let ends: Vec<ActId> = match (machine, p.capsule_names.get(&x.capsule)) {
        (Some(m), Some(facts)) => facts.named.iter().filter(|(naming, n)| seen(naming) && proves(n, &m)).map(|(naming, _)| *naming).collect(),
        _ => Vec::new(),
    };
    if ends.is_empty() {
        return refuse(words::KEY_SIGNER_NOT_ON_TRUST_PATH, "a capsule's release is signed by the machine that named it first, by a machine whose key records it names, or by an Owner, after the naming");
    }
    let facts = p.capsule_names.entry(x.capsule).or_default();
    for naming in ends {
        facts.named.entry(naming).and_modify(|n| {
            n.ended.insert(act.id);
        });
    }
    Ok(())
}

/// `machine.receiving_key` as generations: the one receiving key a machine states is generation 1
/// of its records for X25519 and for ML-KEM-1024, published and made active by that act. The act's
/// bytes are what they were. The rule "a machine joins once: its receiving key is not replaced"
/// holds for this kind of act: one that saw another key stated is refused, and a new key is a new
/// generation ([`key_record_draft`]). Two statements made apart are two records of generation 1,
/// and neither is active. An act that names no vault binds nothing. The signer was judged by the caller.
pub(crate) fn first_generation(p: &mut MachinePart, act: &Seen<'_>, x: ReceivingKeyStated, h: &Handed<'_>) -> Result<(), Refusal> {
    let replaced = || refuse(words::KNOWN_KEY, "a machine joins once: its receiving key is not replaced; a new key is a new generation of its key records");
    let recipient = Recipient::machine(x.machine);
    let Some(vault) = act.vault else {
        return refuse(words::KEY_RECORD_OTHER_VAULT, "a machine's receiving key is generation 1 of its key records, and a record binds its vault: this act names none");
    };
    for (algorithm, bytes) in x.key.parts() {
        let stated = KeyStated { vault, recipient, purpose: PURPOSE_RECEIVES_SEALED, algorithm, material: KeyMaterial::Bytes(bytes), generation: 1 };
        let (slot, id) = (Slot::of(&stated), stated.id());
        let saw_another = |f: &SlotFacts| f.published.iter().any(|(other, (_, by))| *other != id && by.iter().any(|a| saw(act.parents, h.ancestry, a)));
        if p.key_records.slots.get(&slot).is_some_and(saw_another) {
            return replaced();
        }
        change(p, &slot, id, KeyRecordMove::Publish, |f| {
            f.published.entry(id).or_insert_with(|| (stated, BTreeSet::new())).1.insert(act.id);
        })?;
        change(p, &slot, id, KeyRecordMove::Activate, |f| {
            f.activated.entry(id).or_default().insert(act.id);
        })?;
    }
    let f = p.facts.get_mut(&x.machine).ok_or_else(|| Refusal::new(words::UNKNOWN_MACHINE, "no facts for this machine"))?;
    // Of two statements made apart the part keeps the least by value, in either order.
    if f.receives.as_ref().is_none_or(|held| x.key < *held) {
        f.receives = Some(x.key);
    }
    Ok(())
}

/// True while the stated receiving key is still what a sender takes as one key: each of its two
/// parts is the active record of its slot AND that record is generation 1 (a later generation
/// with the same bytes is another record). A stated key always has its two records: the act that
/// states it publishes them.
pub(crate) fn receiving_key_is_active(p: &MachinePart, machine: &MachineId, key: &ReceivingKey) -> bool {
    key.parts().into_iter().all(|(algorithm, bytes)| {
        let slot = Slot { recipient: Recipient::machine(*machine), purpose: PURPOSE_RECEIVES_SEALED, algorithm };
        p.key_records.slots.get(&slot).is_some_and(|facts| facts.records().any(|r| r.state == KeyRecordState::Active && r.stated.generation == 1 && r.stated.material == KeyMaterial::Bytes(bytes.clone())))
    })
}

#[cfg(test)]
#[path = "tests_key_record_forms.rs"]
mod tests_key_record_forms;
