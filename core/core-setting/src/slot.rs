// PORTED FROM crates/oneiron/src/setting/signed_act.rs @ fc850abbb26
// PORTED FROM crates/oneiron/src/authority/policy_setting_choice.rs @ fc850abbb26
//! A Setting that travels is a signed act, and the slot it writes to has a standing that every
//! machine must read the same way (step 3, 1.7; ARCH-0086 1.6, "The read of one slot").
//!
//! The Gate folds; this file keeps the rule of Setting's own kinds of signed act: `ACT_KINDS`,
//! [`SettingPart`] (the signed Settings, by key and place) and the fold of one act ([`crate::SettingFold`]). With no root, the
//! rows of this one machine are the state ([`SettingPart::from_rows`]); the rooting install signs
//! one batch act for the rows it holds ([`rooting_payload`]). In a rooted vault the rows of a
//! `sync: vault` key are a view of the fold, written by the Gate from [`projection`].

use crate::change::{
    Actor, ChangeOf, Kin, RowRelation, SlotRef, change_of, record_change, record_pin_change,
    relation,
};
use crate::compare::{Direction, direction_under, meet_many, value_fits};
use core_decls::setting::{
    ChangeSigner, CompareRule, KEY_MODEL_ROLES, KeyDecl, SeatSlotChange, SeatSlotPrevious, SetBy,
    SlotRevision, SuppliedRule, Sync, ValueType,
};
use crate::key::KeyTable;
use crate::read::read_mark;
use crate::row::{
    DefaultRead, RowValue, SettingPlace, SlotId, SlotRead, ValueRow, default_after_open, expect_as_seen, read_accepted, read_default,
    pin_draft, pin_of_row_key, pin_row_key, pin_value_row_key, row_place_id, slot_of_row_key,
    slot_row_key, stored_value, value_draft, value_row_key,
};
use crate::shape::TABLE_SHAPE;
use crate::{TABLE_VALUE, Value, words};
use core_base::fingerprint::Id;
use core_base::register::{Life, Name, Refusal, Row};
use core_rows::store::{Batch, RowKey, View};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

/// The standing of a signed slot is a form of the seam (a pack reads it in the answer of `setting.read`): defined once there.
pub use core_decls::setting::SlotStanding;

/// The moves of a signed slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlotMove {
    /// "A later act that saw the heads replaces them" (and a holder's tap or yes, which is an act
    /// that saw the head it answers).
    ReplaceSeen,
    /// An act that did not see every head arrives.
    ArriveConcurrent,
    /// What an act counts for changes on this machine: "what it waits for arrives", "this
    /// machine's counting lets it through", or a proof ends after the act.
    Recount,
}

macro_rules! slot_rows {
    ($( ($from:ident, $by:ident, [$($to:ident),+], $keeps:expr) ),* $(,)?) => {
        &[ $( $( Row { from: SlotStanding::$from, by: SlotMove::$by, to: SlotStanding::$to, keeps: $keeps }, )+ )* ]
    };
}

const KEEPS: &[&str] = &["SG-1", "SG-2"];

/// Step 3's table 1.7, row by row in its order, then the moves into a state that the table does
/// not write (NOTES.md, point setting-7).
pub static SLOT_LIFE: Life<SlotStanding, SlotMove> = Life {
    of: "Setting, step 3 1.7: a signed slot",
    rows: slot_rows!(
        (Settled, ReplaceSeen, [Settled, Pending, Held, Unreadable], KEEPS),
        (Pending, Recount, [Settled, Pending, Held, Conflict, Unreadable], KEEPS),
        (Pending, ReplaceSeen, [Settled, Pending, Held, Unreadable], KEEPS),
        (Held, Recount, [Settled, Pending, Held, Conflict, Unreadable], KEEPS),
        (Held, ReplaceSeen, [Settled, Pending, Held, Unreadable], KEEPS),
        (Conflict, ReplaceSeen, [Settled, Pending, Held, Unreadable], KEEPS),
        (Unreadable, ReplaceSeen, [Settled, Pending, Held, Unreadable], KEEPS),
        // TRIAL[setting-7]: the table names the moves out of each state; the first act, a concurrent act and a proof that ends are added.
        (Empty, ReplaceSeen, [Settled, Pending, Held, Unreadable], KEEPS),
        // A slot whose every act its key's check refuses reads as empty; an act they waited for arrives and they count.
        (Empty, Recount, [Settled, Pending, Held, Conflict, Unreadable], KEEPS),
        (Settled, ArriveConcurrent, [Settled, Pending, Held, Conflict, Unreadable], KEEPS),
        (Pending, ArriveConcurrent, [Settled, Pending, Held, Conflict, Unreadable], KEEPS),
        (Held, ArriveConcurrent, [Settled, Pending, Held, Conflict, Unreadable], KEEPS),
        (Conflict, ArriveConcurrent, [Settled, Pending, Held, Conflict, Unreadable], KEEPS),
        (Unreadable, ArriveConcurrent, [Settled, Pending, Held, Conflict, Unreadable], KEEPS),
        (Settled, Recount, [Settled, Pending, Held, Conflict, Unreadable], KEEPS),
        (Conflict, Recount, [Settled, Pending, Held, Conflict, Unreadable], KEEPS),
        (Unreadable, Recount, [Settled, Pending, Held, Conflict, Unreadable], KEEPS),
    ),
};

/// One row set or cleared, signed.
pub const ACT_SET: Name = Name::new("setting.set");
/// Many rows in one act: "A batch is one act" (ARCH-0086 1.6); the rooting install's batch.
pub const ACT_BATCH: Name = Name::new("setting.batch");
/// One row set or cleared at a row of a pack's declared kind, signed, with the row named in clear (need G80).
pub const ACT_SET_AT_ROW: Name = Name::new("setting.set_at_row");
/// Setting's kinds of signed act.
pub const ACT_KINDS: &[Name] = &[ACT_SET, ACT_BATCH, crate::mark::ACT_MOVE_MARK, ACT_SET_AT_ROW];

/// What one row of a signed act writes. A value travels as its own bytes, so that one value
/// that does not decode spoils its own slot and not the whole act.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Written {
    Set(Vec<u8>),
    Clear,
    /// Write an explicit Pin override row (`ARCH-0086`).
    PinSet(Vec<u8>),
    /// Clear an explicit Pin override row (`ARCH-0086`).
    PinClear,
}

impl Written {
    /// True when this write sets or clears a Pin override rather than an ordinary Value row.
    pub fn is_pin(&self) -> bool {
        matches!(self, Written::PinSet(_) | Written::PinClear)
    }
}

/// One row of a signed Setting act: the slot in clear, the value, and the heads of the slot the
/// act saw (ARCH-0086 1.6, "What the act carries"). An act replaces only the acts it saw.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlotWrite {
    pub key: Name,
    pub place: SettingPlace,
    pub value: Written,
    pub seen: Vec<Id>,
}

impl SlotWrite {
    pub(crate) fn vote_digest(&self, area: core_rows::scope::Place, version: Id) -> Id {
        let bytes = postcard::to_allocvec(&(area, version, self)).expect("a vote encodes");
        Id::of(crate::change::PURPOSE_CHANGE, &[b"governance", &bytes])
    }

    pub fn set(key: Name, place: SettingPlace, value: &Value, seen: Vec<Id>) -> SlotWrite {
        SlotWrite { key, place, value: Written::Set(encode_value(value)), seen }
    }
    pub fn clear(key: Name, place: SettingPlace, seen: Vec<Id>) -> SlotWrite {
        SlotWrite { key, place, value: Written::Clear, seen }
    }
    pub fn pin_set(key: Name, place: SettingPlace, value: &Value, seen: Vec<Id>) -> SlotWrite {
        SlotWrite { key, place, value: Written::PinSet(encode_value(value)), seen }
    }
    pub fn pin_clear(key: Name, place: SettingPlace, seen: Vec<Id>) -> SlotWrite {
        SlotWrite { key, place, value: Written::PinClear, seen }
    }
}

/// The payload of `setting.set` (one write) and `setting.batch` (one or more).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct SettingActPayload {
    pub writes: Vec<SlotWrite>,
}

impl SettingActPayload {
    /// The original payload stays at the front so that every check of a value (including
    /// a supplied check) sees the same write. The frame signs the complete tuple.
    pub fn encode_governed(
        &self,
        area: core_rows::scope::Place,
        proof: &crate::GovernanceProof,
    ) -> Vec<u8> {
        postcard::to_allocvec(&(self, area, proof)).expect("a governed write encodes")
    }

    pub fn governance(bytes: &[u8]) -> Option<(core_rows::scope::Place, crate::GovernanceProof)> {
        let (payload, area, proof) =
            postcard::from_bytes::<(Self, core_rows::scope::Place, crate::GovernanceProof)>(bytes)
                .ok()?;
        (payload.encode_governed(area, &proof) == bytes).then_some((area, proof))
    }

    pub fn encode(&self) -> Vec<u8> {
        postcard::to_allocvec(self).expect("a setting act payload encodes")
    }
    /// Only circle writes extend the signed bytes. The frame binds the vault and signer;
    /// the trailer binds the area independently of the claimed circle id.
    pub fn encode_at(&self, context: &crate::ReadContext<'_>) -> Vec<u8> {
        if self.writes.iter().any(|w| matches!(w.place, SettingPlace::Circle(_))) {
            postcard::to_allocvec(&(self, context.area)).expect("a scoped setting act encodes")
        } else {
            self.encode()
        }
    }

    pub fn signed_area(bytes: &[u8]) -> Result<core_rows::scope::Place, Refusal> {
        let (payload, area) = postcard::from_bytes::<(Self, core_rows::scope::Place)>(bytes)
            .map_err(|_| unreadable_act("a circle edit needs its signed area"))?;
        if postcard::to_allocvec(&(payload, area)).ok().as_deref() != Some(bytes)
            && Self::governance(bytes).is_none()
        {
            return Err(unreadable_act("not a canonical scoped setting act"));
        }
        Ok(area)
    }

    pub fn decode(bytes: &[u8]) -> Option<SettingActPayload> {
        postcard::from_bytes(bytes).ok()
    }
    /// The values an act of `kind` with `payload` writes on `key`: a set or a batch of Setting's, at any place, each
    /// value the bytes read as. A clear, bytes no value reads from, and an act of another kind give none. It reads the
    /// payload alone: what the act writes, not whether it counted.
    pub fn values_written(kind: &Name, payload: &[u8], key: &Name) -> Vec<Value> {
        let writes = [ACT_SET, ACT_BATCH].contains(kind).then(|| SettingActPayload::decode(payload)).flatten().map(|p| p.writes).unwrap_or_default();
        let on_the_key = writes.into_iter().filter(|w| w.key == *key);
        on_the_key
            .filter_map(|w| match w.value {
                Written::Set(bytes) | Written::PinSet(bytes) => {
                    postcard::from_bytes::<Value>(&bytes).ok()
                }
                Written::Clear | Written::PinClear => None,
            })
            .collect()
    }
}

/// The payload of [`ACT_SET_AT_ROW`], in the stored form (`core_rows::form`): one write at a row, and the row it is
/// at in clear with the row's making, which the one-way id of the write's place ([`crate::row_place_id`]) does not
/// give back. The Gate reads the row named ([`row_named`]) to prove it for the fold ([`crate::SettingHanded::rows`]);
/// the fold refuses the act when the row and the making named do not answer the write's place. A clear at a row is
/// this act with [`Written::Clear`]. It is signed only for a row of a kind whose rows travel as signed acts: the
/// row's key stands in a signed act already (the one that made the row), and a row of another kind has no making to
/// name, so no payload answers a place there.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RowWrite {
    pub write: SlotWrite,
    /// The declared kind of the row.
    pub kind: Name,
    /// The table the row is in.
    pub table: Name,
    /// The row's key in that table.
    #[serde(with = "core_rows::form::bytes")]
    pub row: Vec<u8>,
    /// The signed act that made the row as the signer saw it ([`crate::row_place_id`]). A write signed on a machine
    /// that had not seen the row removed names the old making: it is a write at the old row's place, and the row made
    /// again never reads it.
    pub made: Id,
}

impl RowWrite {
    /// The payload of `write` at the row `row` of the kind `kind` made by the act `made`; `None` when the write's
    /// place is not at that row as so made.
    pub fn naming(kind: &Name, row: &RowKey, made: &Id, write: SlotWrite) -> Option<RowWrite> {
        let named = RowWrite { write, kind: kind.clone(), table: row.table.clone(), row: row.key.clone(), made: *made };
        named.answers().then_some(named)
    }
    /// The row named in clear.
    pub fn row_key(&self) -> RowKey {
        RowKey::new(self.table.clone(), self.row.clone())
    }
    fn answers(&self) -> bool {
        self.write.place.row() == Some(row_place_id(&self.kind, &self.row_key(), Some(&self.made)))
    }
    pub fn encode(&self) -> Vec<u8> {
        core_rows::form::encode(self).expect("a write at a row encodes")
    }
    /// Reads a payload: `None` for bytes that do not decode and for a row that does not answer the write's place.
    pub fn decode(bytes: &[u8]) -> Option<RowWrite> {
        core_rows::form::decode::<RowWrite>(bytes).ok().filter(RowWrite::answers)
    }
}

/// The row an act names in clear, with its kind and the act that made it: `None` for an act of every kind but
/// [`ACT_SET_AT_ROW`] and for a payload the fold refuses. The Gate proves that row for the act (at the act's parents
/// it stood, of that kind, made by that act, and the signer reached it then) and hands
/// `(row_place_id(kind, row, Some(made)), kind)` in [`crate::SettingHanded::rows`].
pub fn row_named(kind: &Name, payload: &[u8]) -> Option<(Name, RowKey, Id)> {
    let named = RowWrite::decode(payload).filter(|_| *kind == ACT_SET_AT_ROW)?;
    Some((named.kind.clone(), named.row_key(), named.made))
}

pub fn encode_value(value: &Value) -> Vec<u8> {
    postcard::to_allocvec(value).expect("a setting value encodes")
}

/// A signed act of a Setting kind, as [`crate::SettingFold`] hands it to the fold of its writes.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SettingAct<'a> {
    pub id: Id,
    pub kind: &'a Name,
    pub payload: &'a [u8],
    /// The line the act's own signature meets, as the Gate's fold judged it (`SuppliedRule::check_signed`); `None`
    /// where it was not judged.
    pub line: Option<u8>,
    /// The line the act's value asks of the next act on the key, as the Gate read it; `None` where it was not read.
    pub asks: Option<u8>,
}

/// Doubt about an entry whose decider and power are proved (ARCH-0086 1.6, "What an act counts for").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Doubt {
    None,
    /// Its carrier raced its own removal: a safe move on every machine.
    Entry,
    /// This install's own floors or holds keep it back: a safe move on this machine only.
    OwnCounting,
}

/// What the authority fold proved about an act, handed in by the Gate (Grant with People and
/// Machine answer "who decided" and "is the power live", by ancestry).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActProofs {
    /// The decider this machine can prove; `None` when only the carrier is proved.
    pub decider: Option<Actor>,
    /// A live power for any move: the owner, a holder's Grant, every yes of its quorum.
    pub power_live: bool,
    pub doubt: Doubt,
    pub kin: Kin,
}

/// What one row of an act counts for on this machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CountsFor {
    /// Any move: the head gives its own value.
    Full,
    /// The head gives the stricter of its value and what it replaced.
    SafeMove,
    /// A safe move on this machine only (the slot reads `Held`).
    Held,
    /// It has no effect: the head gives what it replaced, and the holders are shown it.
    Proposal,
}

impl CountsFor {
    /// The lower of two counts: the one that gives less of the act's own value (`Proposal` the least).
    fn lower(self, other: CountsFor) -> CountsFor {
        if other as u8 > self as u8 { other } else { self }
    }
}

/// The table of ARCH-0086 1.6, "What the act then counts for", for one row of an act.
pub fn counts_for(proofs: &ActProofs, slot: &SlotRef) -> CountsFor {
    let Some(decider) = &proofs.decider else {
        return CountsFor::Proposal;
    };
    let own = relation(decider, slot, &proofs.kin) != RowRelation::Other;
    match (proofs.power_live, own, proofs.doubt) {
        (true, _, Doubt::None) => CountsFor::Full,
        (true, _, Doubt::Entry) | (false, true, Doubt::None | Doubt::Entry) => CountsFor::SafeMove,
        (true, _, Doubt::OwnCounting) | (false, true, Doubt::OwnCounting) => CountsFor::Held,
        (false, false, _) => CountsFor::Proposal,
    }
}

/// What one Pin write counts for on this machine (`ARCH-0086:518`: "Any move of a pin — safe when:
/// never"). A Pin NEVER counts via `SafeMove` or `Held` — only `Full` with live authority and no
/// doubt, else `Proposal` (`Pending`).
pub fn pin_counts_for(proofs: &ActProofs) -> CountsFor {
    match (&proofs.decider, proofs.power_live, proofs.doubt) {
        (Some(_), true, Doubt::None) => CountsFor::Full,
        _ => CountsFor::Proposal,
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum ActValue {
    Bytes(Vec<u8>),
    Clear,
    Unreadable,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct SlotAct {
    seen: Vec<Id>,
    value: ActValue,
    counts: CountsFor,
    /// Who signed the act, kept for the check its key's owning notion supplies (`SuppliedRule::check`): held for a key
    /// that names a supplied rule, for a key declared risky and for a key the folding build did not know. `None`: the
    /// write is not put to the check (a normal key with no supplied rule; a row of a vault with no root, checked when
    /// it was written). Left out of the bytes when none, so the acts of a normal key that names no rule keep theirs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    signer: Option<ChangeSigner>,
    /// The latest acts of the slot among the act's ancestors that it did not name in `seen`, as the Gate proved its
    /// ancestry ([`crate::SettingHanded::ancestors`]): an act written after another cannot pretend it did not see it.
    /// Kept for a key that names a supplied rule (and for a key the folding build did not know, which may name one)
    /// and read only for a key that names one: a key with no rule reads as if none were kept. An act that named every
    /// head it was written after holds none, and its bytes are as they were.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    also_saw: Vec<Id>,
    /// The write is one of the rooting's batch act, which the Gate proved ([`crate::SettingHanded::rootings_batch`]),
    /// and the first act on its place: it is put to no supplied check and counts at the value it stands at, checked
    /// when its row was written with no root. So a check that is handed no value before is never asked about the
    /// rooting. Left out of the bytes when false.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    rooting: bool,
    /// The line the act's own signature meets, as the Gate's fold judged it ([`crate::SettingFold::fold_act_at_line`]):
    /// handed to the check its key's notion supplies for a judged signature (`SuppliedRule::check_signed`) every time
    /// the slot is judged. Kept for a key that names a supplied rule. Left out of the bytes when none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    line: Option<u8>,
    /// The line the act's value asks of the next act, as the Gate's fold read it
    /// ([`crate::SettingFold::fold_act_at_lines`]): an act beside it that meets a lower line reads as not there while
    /// the two stand apart ([`Slot::below_a_line_beside`]). Kept for a key that names a supplied rule. Left out of the
    /// bytes when none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    asks: Option<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
struct Slot {
    acts: BTreeMap<Id, SlotAct>,
}

/// Setting's part of the folded state: the signed Settings, by key and place. Every act on a
/// slot is kept by its id; the heads are the acts no other act on the slot saw. The read is a
/// function of that structure alone, so it does not depend on the order the acts arrived (SG-1).
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SettingPart {
    slots: BTreeMap<SlotId, Slot>,
    /// The Owner's signed moves of a key's mark, by key, each kept by its act's id ([`crate::fold_mark_act`]). Left
    /// out of the bytes when empty, so a part folded before the mark keeps its bytes.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) marks: BTreeMap<Name, BTreeMap<Id, crate::mark::MarkAct>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) governance: BTreeMap<SlotId, Vec<(Id, Option<crate::GovernanceReviewPayload>)>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) votes: BTreeMap<Id, (Id, Id)>,
    /// Explicit Pin overrides, independent of ordinary `slots` (`ARCH-0086`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pins: BTreeMap<SlotId, Slot>,
}

impl SettingPart {
    pub fn new() -> SettingPart {
        SettingPart::default()
    }

    /// The slots that hold at least one act.
    pub fn slots(&self) -> impl Iterator<Item = &SlotId> {
        self.slots.keys()
    }

    /// The Pin slots that hold at least one act.
    pub fn pins(&self) -> impl Iterator<Item = &SlotId> {
        self.pins.keys()
    }

    /// True when some value or Pin slot holds the act.
    pub fn holds(&self, act: &Id) -> bool {
        self.slots.values().any(|s| s.acts.contains_key(act))
            || self.pins.values().any(|s| s.acts.contains_key(act))
    }

    /// True when this slot holds at least one act.
    pub fn has_slot(&self, slot: &SlotId) -> bool {
        self.slots.get(slot).is_some_and(|s| !s.acts.is_empty())
    }

    /// True when this Pin slot holds at least one act.
    pub fn has_pin_slot(&self, slot: &SlotId) -> bool {
        self.pins.get(slot).is_some_and(|s| !s.acts.is_empty())
    }

    /// The heads of a slot: the acts no later act on it saw.
    pub fn heads(&self, slot: &SlotId) -> Vec<Id> {
        self.slots.get(slot).map(Slot::heads).unwrap_or_default()
    }

    /// The heads of a Pin slot: the Pin acts no later Pin act on it saw.
    pub fn pin_heads(&self, slot: &SlotId) -> Vec<Id> {
        self.pins.get(slot).map(Slot::heads).unwrap_or_default()
    }

    /// Reads `slot` considering ONLY the acts in `ancestors` (deterministic replay at an act's
    /// parents), returning the read value, standing, and canonical sorted head ids among
    /// `ancestors`. `None` for a key this build does not know.
    pub fn read_among(
        &self,
        slot: &SlotId,
        keys: &KeyTable,
        empty: &SlotRead,
        ancestors: &BTreeSet<Id>,
    ) -> Option<(SlotRead, SlotStanding, Vec<Id>)> {
        let decl = keys.get(&slot.key)?;
        let rule = keys.supplied(&slot.key);
        Some(self.read_decl_rule_among(slot, decl, rule, empty, ancestors))
    }

    /// Like [`SettingPart::read_among`], taking a validated [`KeyDecl`] with no supplied rule
    /// directly (zero allocation for historical replay of legacy vault-level Bool slots).
    pub fn read_decl_among(
        &self,
        slot: &SlotId,
        decl: &KeyDecl,
        empty: &SlotRead,
        ancestors: &BTreeSet<Id>,
    ) -> (SlotRead, SlotStanding, Vec<Id>) {
        self.read_decl_rule_among(slot, decl, None, empty, ancestors)
    }

    fn read_decl_rule_among(
        &self,
        slot: &SlotId,
        decl: &KeyDecl,
        rule: Option<&SuppliedRule>,
        empty: &SlotRead,
        ancestors: &BTreeSet<Id>,
    ) -> (SlotRead, SlotStanding, Vec<Id>) {
        let Some(held) = self.slots.get(slot) else {
            return (empty.clone(), SlotStanding::Empty, Vec::new());
        };
        let acts: BTreeMap<Id, SlotAct> = held
            .acts
            .iter()
            .filter(|(id, _)| ancestors.contains(id))
            .map(|(id, act)| (*id, act.clone()))
            .collect();
        if acts.is_empty() {
            return (empty.clone(), SlotStanding::Empty, Vec::new());
        }
        let sub = Slot { acts };
        let counted = sub.counted(decl, rule);
        let heads = counted.heads();
        let (read, standing) = counted.read_counted(decl, empty, &slot.place);
        (read, standing, heads)
    }

    /// What the slot gives and its standing. `empty` is what the empty slot gives: the accepted
    /// default for the vault's slot, no row below it. `None` for a key this build does not know:
    /// its acts are stored, inert, and count when the build learns the key.
    pub fn read(&self, slot: &SlotId, keys: &KeyTable, empty: &SlotRead) -> Option<(SlotRead, SlotStanding)> {
        let decl = keys.get(&slot.key)?;
        let rule = keys.supplied(&slot.key);
        Some(self.slots.get(slot).map_or((empty.clone(), SlotStanding::Empty), |s| s.read(decl, rule, empty, &slot.place)))
    }

    /// Reads one historical slot against an explicit [`KeyDecl`] even when the key is no longer
    /// registered in the live [`KeyTable`] (e.g., retired `owner_open` slots during refold).
    pub fn read_decl(&self, slot: &SlotId, decl: &KeyDecl, empty: &SlotRead) -> (SlotRead, SlotStanding) {
        self.slots
            .get(slot)
            .map_or((empty.clone(), SlotStanding::Empty), |s| s.read(decl, None, empty, &slot.place))
    }

    /// What a Pin slot gives and its standing. An empty Pin slot always gives `SlotRead::NoRow`
    /// (never the default). `None` for a key this build does not know.
    pub fn read_pin(&self, slot: &SlotId, keys: &KeyTable) -> Option<(SlotRead, SlotStanding)> {
        let decl = keys.get(&slot.key)?;
        let rule = keys.supplied(&slot.key);
        Some(self.pins.get(slot).map_or(
            (SlotRead::NoRow, SlotStanding::Empty),
            |s| s.read(decl, rule, &SlotRead::NoRow, &slot.place),
        ))
    }

    /// Reads one Pin slot's own value, standing, and canonical sorted signed heads.
    pub fn pin_revision(&self, slot: &SlotId, keys: &KeyTable) -> Result<SlotRevision, Refusal> {
        let decl = keys.require(&slot.key)?;
        if !decl.admits(slot.place.kind()) {
            return Err(Refusal::new(
                words::PLACE_NOT_ADMITTED,
                format!(
                    "the setting key {} admits no value at a {:?}",
                    decl.name,
                    slot.place.kind()
                ),
            ));
        }
        let (read, standing) = self
            .pins
            .get(slot)
            .map_or((SlotRead::NoRow, SlotStanding::Empty), |s| {
                s.read(decl, keys.supplied(&slot.key), &SlotRead::NoRow, &slot.place)
            });
        let value = match read {
            SlotRead::NoRow => None,
            SlotRead::Value(v) => Some(v),
            SlotRead::Unreadable => {
                return Err(Refusal::new(
                    words::ACT_UNREADABLE,
                    format!("pin slot {:?} for {} is unreadable", slot.place, slot.key),
                ));
            }
        };
        let mut heads = self.pin_heads(slot);
        heads.sort();
        heads.dedup();
        Ok(SlotRevision {
            key: slot.key.clone(),
            place: slot.place,
            value,
            standing,
            heads,
        })
    }

    /// Reads one slot's own value (none when absent and inherited), its standing, and its current
    /// signed heads. Refuses an unknown key or a place the key does not admit.
    pub fn slot_revision(&self, slot: &SlotId, keys: &KeyTable) -> Result<SlotRevision, Refusal> {
        let decl = keys.require(&slot.key)?;
        if !decl.admits(slot.place.kind()) {
            return Err(Refusal::new(
                words::PLACE_NOT_ADMITTED,
                format!("the setting key {} admits no value at {:?}", slot.key, slot.place.kind()),
            ));
        }
        let (read, standing) =
            self.read(slot, keys, &SlotRead::NoRow).expect("required key exists");
        let (value, standing) = match read {
            SlotRead::NoRow => (None, standing),
            SlotRead::Value(v) => (Some(v), standing),
            SlotRead::Unreadable => (None, SlotStanding::Unreadable),
        };
        Ok(SlotRevision {
            key: slot.key.clone(),
            place: slot.place,
            value,
            standing,
            heads: self.heads(slot),
        })
    }

    /// Plans a single-role replacement or restoration on `model.roles` at `slot` against the
    /// caller's `observed` slot heads, merging only `role` into the slot's map and capturing the
    /// exact previous state of `role` (including slot absence when inherited).
    ///
    /// Returns `Ok(None)` when `observed` contains duplicates, does not match the slot's current
    /// heads, or the slot is not settled (`Pending`, `Held`, `Conflict`).
    pub fn plan_seat_slot(
        &self,
        slot: &SlotId,
        keys: &KeyTable,
        observed: &[Id],
        role: &str,
        change: &SeatSlotChange,
    ) -> Result<Option<(SeatSlotPrevious, Option<Value>, SlotWrite)>, Refusal> {
        if slot.key != KEY_MODEL_ROLES {
            return Err(Refusal::new(
                words::UNKNOWN_KEY,
                format!("seat slot changes apply only to {}, not {}", KEY_MODEL_ROLES, slot.key),
            ));
        }
        if !valid_seat_token(role) {
            return Err(Refusal::new(
                words::WRONG_TYPE,
                "a model.roles role must be non-empty text without outer space or control chars",
            ));
        }
        validate_seat_change(change)?;
        let decl = keys.require(&slot.key)?;
        if !decl.admits(slot.place.kind()) {
            return Err(Refusal::new(
                words::PLACE_NOT_ADMITTED,
                format!("the setting key {} admits no value at {:?}", slot.key, slot.place.kind()),
            ));
        }
        if decl.value_type != ValueType::Map {
            return Err(Refusal::new(
                words::WRONG_TYPE,
                format!("the setting key {} is not a map", slot.key),
            ));
        }
        let mut seen = observed.to_vec();
        seen.sort();
        if seen.windows(2).any(|w| w[0] == w[1]) || seen != self.heads(slot) {
            return Ok(None);
        }
        let (read, standing) =
            self.read(slot, keys, &SlotRead::NoRow).expect("required key exists");
        if standing == SlotStanding::Unreadable || read == SlotRead::Unreadable {
            return Err(Refusal::new(
                words::ACT_UNREADABLE,
                "the seat slot value is unreadable",
            ));
        }
        if !matches!(standing, SlotStanding::Empty | SlotStanding::Settled) {
            return Ok(None);
        }
        let existing = match read {
            SlotRead::NoRow => None,
            SlotRead::Value(Value::Map(map)) => Some(map),
            SlotRead::Value(_) | SlotRead::Unreadable => {
                return Err(Refusal::new(
                    words::WRONG_TYPE,
                    "the model.roles slot does not hold a map",
                ));
            }
        };
        let previous = match &existing {
            None => SeatSlotPrevious::SlotAbsent,
            Some(map) => match map.get(role) {
                None => SeatSlotPrevious::RoleAbsent,
                Some(Value::List(items)) => SeatSlotPrevious::Offers(items.clone()),
                Some(_) => {
                    return Err(Refusal::new(
                        words::WRONG_TYPE,
                        format!("existing model.roles entry for {role} is not an offer list"),
                    ));
                }
            },
        };
        let next_value = match change {
            SeatSlotChange::Replace(offers) => {
                let mut map = existing.unwrap_or_default();
                let list = offers.iter().cloned().map(Value::Text).collect();
                map.insert(role.to_string(), Value::List(list));
                Some(Value::Map(map))
            }
            SeatSlotChange::Restore(SeatSlotPrevious::SlotAbsent) => match existing {
                None => None,
                Some(mut map) => {
                    map.remove(role);
                    if map.is_empty() { None } else { Some(Value::Map(map)) }
                }
            },
            SeatSlotChange::Restore(SeatSlotPrevious::RoleAbsent) => {
                let mut map = existing.unwrap_or_default();
                map.remove(role);
                Some(Value::Map(map))
            }
            SeatSlotChange::Restore(SeatSlotPrevious::Offers(items)) => {
                let mut map = existing.unwrap_or_default();
                map.insert(role.to_string(), Value::List(items.clone()));
                Some(Value::Map(map))
            }
        };
        let write = match &next_value {
            Some(value) => SlotWrite::set(slot.key.clone(), slot.place, value, seen),
            None => SlotWrite::clear(slot.key.clone(), slot.place, seen),
        };
        Ok(Some((previous, next_value, write)))
    }

    /// Whether an act that saw every head of the slot and wrote `after` (`None`: a clear) would count by the check its
    /// key's owning notion supplies: the Gate's question before it signs a change in a rooted vault, answered from the
    /// same values the fold of that act will hand the check. A key that names no rule, or that this build does not
    /// know, passes.
    pub fn check_next(&self, slot: &SlotId, keys: &KeyTable, after: Option<&Value>, signer: ChangeSigner) -> Result<(), Refusal> {
        let (Some(rule), Some(before)) = (keys.supplied(&slot.key), self.values_replaced(slot, keys, &self.heads(slot), &BTreeSet::new())) else { return Ok(()) };
        (rule.check)(&before, after, signer)
    }

    /// Supplied-rule check for a Pin write against the Pin slot's current heads.
    pub fn check_next_pin(
        &self,
        slot: &SlotId,
        keys: &KeyTable,
        after: Option<&Value>,
        signer: ChangeSigner,
    ) -> Result<(), Refusal> {
        let Some(rule) = keys.supplied(&slot.key) else { return Ok(()) };
        let Some(decl) = keys.get(&slot.key) else { return Ok(()) };
        let before = self
            .pins
            .get(slot)
            .map(|held| {
                let judged = held.judged(decl, rule);
                let seen = self.pin_heads(slot);
                let through = replaced_through(&judged.kept, &judged.refused, seen.iter());
                judged.kept.replaced_by(decl, &through).0
            })
            .unwrap_or_default();
        (rule.check)(&before, after, signer)
    }

    /// THE ONE READ of the counted values an act REPLACED, through refused acts: the latest acts of the slot that the
    /// act names as `seen` or was written after (`ancestors`, as the Gate proved its ancestry), taken as the check of
    /// the key's owning notion leaves those acts (a refused act stands for the counting acts it saw; a proposal beside
    /// a counted act for nothing), each read as a supplied check is handed it: sorted, each once, none for a clear.
    /// Setting's judge of every act ([`Slot::judged`]) and the Gate's early check of an act on the crypto policy read
    /// it by the same steps (SETTING-ONE-JUDGE). Only the acts the act was written after are judged, so the answer is
    /// the same on every machine whatever else it holds, in every order of arrival: the early check refuses once. The
    /// one place the judge at a read may find other values: an act under a Grant among them that an Owner's act the
    /// act was NOT written after overrules ([`Slot::overruled`]); the judge then stands on what that act saw. An act
    /// that saw every head (`check_next`) is written after every act, and the two are one. `None` for a key this
    /// build does not know. What it can NOT reach: a row, the log, or any write.
    pub fn values_replaced(&self, slot: &SlotId, keys: &KeyTable, seen: &[Id], ancestors: &BTreeSet<Id>) -> Option<Vec<Value>> {
        let decl = keys.get(&slot.key)?;
        let held = self.slots.get(slot).map(|held| {
            let saw: BTreeSet<Id> = held.latest_among(ancestors).into_iter().chain(seen.iter().copied()).filter(|s| held.acts.contains_key(s)).collect();
            let behind: BTreeSet<Id> = saw.iter().flat_map(|s| held.ancestors(s, true)).chain(saw.iter().copied()).collect();
            (saw, Slot { acts: held.acts.iter().filter(|(id, _)| behind.contains(id)).map(|(id, act)| (*id, act.clone())).collect() })
        });
        let Some((saw, held)) = held else { return Some(Vec::new()) };
        let judged = keys.supplied(&slot.key).map(|rule| held.judged(decl, rule));
        let no_refusal = BTreeMap::new();
        let (kept, refused) = judged.as_ref().map_or((&held, &no_refusal), |j| (&j.kept, &j.refused));
        Some(kept.replaced_by(decl, &replaced_through(kept, refused, saw.iter())).0)
    }

    /// With no root, the rows of this one machine are the state (step 2, 4.5, start C): each row
    /// is a slot with one head that counts in full, named by the act its row was written by.
    pub fn from_rows(view: &dyn View) -> SettingPart {
        let mut part = SettingPart::default();
        for (row_key, row) in stored_rows(view) {
            let (slot, is_pin) = if let Some(slot) = slot_of_row_key(&row_key) {
                (slot, false)
            } else if let Some(slot) = pin_of_row_key(&row_key) {
                (slot, true)
            } else {
                continue;
            };
            // The same check as the read: a row whose standing says it cannot be read is imported as unreadable, never
            // as its bytes (SG-2); whether the value fits its key is judged when the slot is read.
            let value = match row.read::<ValueRow>().and_then(|b| stored_value(b, &slot.key, &slot.place, None)) {
                Some(v) => ActValue::Bytes(encode_value(&v)),
                None => ActValue::Unreadable,
            };
            let act = SlotAct { seen: Vec::new(), value, counts: CountsFor::Full, signer: None, also_saw: Vec::new(), rooting: false, line: None, asks: None };
            let target = if is_pin { &mut part.pins } else { &mut part.slots };
            target.entry(slot).or_default().acts.insert(row.stamp.basis, act);
        }
        crate::mark::marks_from_rows(view, &mut part);
        part
    }
}

/// The heads of a set of acts, each with the acts it saw: the acts no other one saw. Setting's two folds (a slot's
/// writes, a key's moves of its mark) both read their state from these.
pub(crate) fn heads_of<'a>(acts: impl Iterator<Item = (Id, &'a [Id])> + Clone) -> Vec<Id> {
    let seen: BTreeSet<&Id> = acts.clone().flat_map(|(_, s)| s.iter()).collect();
    acts.map(|(id, _)| id).filter(|id| !seen.contains(id)).collect()
}

impl Slot {
    fn heads(&self) -> Vec<Id> {
        heads_of(self.acts.iter().map(|(id, a)| (*id, a.seen.as_slice())))
    }

    /// The acts of the slot an act was written after: those it named and theirs; with `proved`, those the Gate proved
    /// as well (`also_saw`), which only the judgement of a key that names a supplied rule asks for.
    fn ancestors(&self, id: &Id, proved: bool) -> BTreeSet<Id> {
        let mut out = BTreeSet::new();
        let mut todo = vec![*id];
        while let Some(next) = todo.pop() {
            for s in self.acts.get(&next).into_iter().flat_map(|a| a.seen.iter().chain(a.also_saw.iter().filter(|_| proved))) {
                if self.acts.contains_key(s) && out.insert(*s) {
                    todo.push(*s);
                }
            }
        }
        out
    }

    /// Whether the act `id`, whose own signature meets `line`, stands beside an act that asks a HIGHER line of the next
    /// act and meets it itself: neither written after the other, and no act of the slot that meets that higher line
    /// written after both (the switch review's MED on a fork at an older line). Such an act reads as not there while
    /// the two stand apart, so a signer cannot fork the key at a lower line by naming older parents, nor bring the fork
    /// back by an act below the line written after both; once an act that meets the line is written after both, it is
    /// judged as before. A function of the acts held and their ancestry alone, alike in every order of arrival.
    fn below_a_line_beside(&self, id: &Id, line: u8) -> bool {
        let mine = self.ancestors(id, true);
        let asked_and_met = |act: &SlotAct| act.asks.filter(|asks| *asks > line && act.line.is_some_and(|met| met >= *asks));
        self.acts.iter().filter(|(other, _)| *other != id && !mine.contains(other)).filter_map(|(other, act)| Some((other, asked_and_met(act)?))).any(|(other, asks)| {
            let written_after = |later: &Id| self.ancestors(later, true);
            let joins = |(join, act): (&Id, &SlotAct)| act.line.is_some_and(|met| met >= asks) && written_after(join).is_superset(&[*id, *other].into());
            !written_after(other).contains(id) && !self.acts.iter().any(joins)
        })
    }

    /// The latest acts of the slot among `ancestors`: those no other one of them was written after.
    fn latest_among(&self, ancestors: &BTreeSet<Id>) -> BTreeSet<Id> {
        let among = self.acts.iter().filter(|(id, _)| ancestors.contains(id));
        heads_of(among.flat_map(|(id, a)| [(*id, a.seen.as_slice()), (*id, a.also_saw.as_slice())])).into_iter().collect()
    }

    /// The acts signed under a Grant that an Owner's act overrules. On a key with no meet, an act under a Grant never
    /// forks an Owner's act: where the two wrote different values and neither was written after the other, the
    /// Owner's act counts and the other is held and read as if it were not there, as an act the check refuses is. The
    /// verdict takes only the acts held, who signed each and which was written after which, so every machine that
    /// holds the same acts gives it alike, in every order of arrival (SG-1); it does not ask whether the Owner's act
    /// itself counts by the check (that question is circular: an Owner's act written after one act under a Grant and
    /// beside another, each waiting for the other's verdict). The limit: an Owner's act the check refuses overrules
    /// all the same. Then neither counts, and the value in force falls back to the last value both descend from,
    /// which was in force before; it takes the Owner's own signature. Two acts of the Owner's, or two under Grants,
    /// are left to the design's rule: a conflict. A key with a meet has no fork (two differing heads meet at the
    /// stricter): none is overruled.
    fn overruled(&self, decl: &KeyDecl) -> BTreeSet<Id> {
        if merges_heads(decl) {
            return BTreeSet::new();
        }
        let signed_by = |signer: ChangeSigner| self.acts.iter().filter(move |(_, a)| a.signer == Some(signer));
        let owners: Vec<(&Id, &SlotAct, BTreeSet<Id>)> = signed_by(ChangeSigner::Owner).map(|(id, a)| (id, a, self.ancestors(id, true))).collect();
        let forks_an_owners = |id: &Id, act: &SlotAct| {
            let after = self.ancestors(id, true);
            owners.iter().any(|(owner, owners_act, owners_after)| owners_act.value != act.value && !after.contains(*owner) && !owners_after.contains(id))
        };
        signed_by(ChangeSigner::UnderGrant).filter(|(id, act)| forks_an_owners(id, act)).map(|(id, _)| *id).collect()
    }

    /// The slot as the check of its key's owning notion leaves it (the encryption switch's design, part 8, seam 2): an
    /// act the check refuses gives no value and replaces none, with one case apart: a refused act of the Owner's still
    /// overrules an act under a Grant written beside it ([`Slot::overruled`]). A refused act stays held by its id and
    /// is read as if it were not there: an act that saw it saw what it saw. The verdict is worked out again at every
    /// read from the acts held and what each counts
    /// for, never from the order they arrived in, so every machine that holds the same acts refuses the same ones
    /// (SG-1); the fold holds an act whose arrival changes the verdict of an act already held as a recount
    /// ([`SlotMove::Recount`]). With no supplied rule, the slot itself.
    fn counted(&self, decl: &KeyDecl, rule: Option<&SuppliedRule>) -> Cow<'_, Slot> {
        rule.map_or(Cow::Borrowed(self), |rule| Cow::Owned(self.judged(decl, rule).kept))
    }

    /// Every act of the slot judged by the supplied check `rule` ([`Slot::counted`]): the acts that count, and those
    /// that do not, each with the counting acts it saw.
    fn judged<'a>(&'a self, decl: &'a KeyDecl, rule: &'a SuppliedRule) -> Judging<'a> {
        let mut judging = Judging { slot: self, decl, rule, overruled: self.overruled(decl), kept: Slot::default(), refused: BTreeMap::new() };
        self.acts.keys().for_each(|id| judging.judge(id));
        judging
    }

    fn read(&self, decl: &KeyDecl, rule: Option<&SuppliedRule>, empty: &SlotRead, place: &SettingPlace) -> (SlotRead, SlotStanding) {
        self.counted(decl, rule).read_counted(decl, empty, place)
    }

    fn read_counted(&self, decl: &KeyDecl, empty: &SlotRead, place: &SettingPlace) -> (SlotRead, SlotStanding) {
        if self.acts.is_empty() {
            return (empty.clone(), SlotStanding::Empty);
        }
        let heads = self.heads();
        // A conflict with no value below every head: at the vault, the key's strictest (the empty vault slot is the
        // accepted default, which may be the loosest value: a cap switched on twice must never read as no cap); below
        // the vault, the empty slot, so the read walks on to the value above, which both heads replaced.
        // A circle with conflicting heads must remain visible as a conflict in the
        // projection, not disappear and let another peer appear to win.
        let apart = if matches!(place, SettingPlace::Vault | SettingPlace::Circle(_))
            || matches!(decl.combination, Some(crate::Combination::OrderedNeverMerged))
        {
            SlotRead::Value(decl.strictest.clone())
        } else {
            empty.clone()
        };
        let mut reading = Reading { slot: self, decl, empty, apart, memo: BTreeMap::new(), behind: BTreeSet::new() };
        let read = if heads.is_empty() { SlotRead::Unreadable } else { reading.combine(&heads, 0) };
        let standing = reading.standing(&heads, &read);
        (read, standing)
    }

    /// The values an act that saw `seen` replaces, as a supplied check is handed them: sorted, each once. They are
    /// read with no accepted default (it is a row, and no input of a verdict that must be the same on every
    /// machine): an act that gives no value of its own adds none.
    fn replaced_by<'a>(&'a self, decl: &'a KeyDecl, seen: &[Id]) -> (Vec<Value>, Reading<'a>) {
        let mut reading = Reading { slot: self, decl, empty: &SlotRead::NoRow, apart: SlotRead::NoRow, memo: BTreeMap::new(), behind: BTreeSet::new() };
        let before: BTreeSet<Value> = reading.counted_among(seen).iter().filter_map(|s| reading.contribution(s, 0).as_value(decl)).collect();
        (before.into_iter().collect(), reading)
    }

    /// The standing as the fold sees it, before the projection knows the accepted default.
    fn standing(&self, decl: &KeyDecl, rule: Option<&SuppliedRule>, place: &SettingPlace) -> SlotStanding {
        self.read(decl, rule, &SlotRead::NoRow, place).1
    }
}

/// The work of [`Slot::counted`]: each act judged once, the acts it saw first.
struct Judging<'a> {
    slot: &'a Slot,
    decl: &'a KeyDecl,
    rule: &'a SuppliedRule,
    /// The acts under a Grant that an Owner's act overrules ([`Slot::overruled`]): refused before the check is asked.
    overruled: BTreeSet<Id>,
    /// The acts that count so far, each seeing only acts that count.
    kept: Slot,
    /// The acts that do not count (the check refused them, or an Owner's act overrules them), each with the counting
    /// acts it saw.
    refused: BTreeMap<Id, Vec<Id>>,
}

impl Judging<'_> {
    /// Judges `id` after every act it was written after, with a list of the acts still to judge and no frame for each
    /// act: a slot of many acts that each saw the one before is judged on a small stack.
    fn judge(&mut self, id: &Id) {
        let slot = self.slot;
        let mut todo = vec![(*id, false)];
        while let Some((id, seen_are_judged)) = todo.pop() {
            let Some(act) = slot.acts.get(&id) else { continue };
            if !seen_are_judged {
                if self.kept.acts.contains_key(&id) || self.refused.contains_key(&id) {
                    continue;
                }
                // Acts are named by their content, so an act cannot see itself; if bytes say otherwise, the loop is refused.
                self.refused.insert(id, Vec::new());
                todo.push((id, true));
                todo.extend(act.seen.iter().chain(&act.also_saw).map(|s| (*s, false)));
                continue;
            }
            // What it replaces is worked out from every act of the slot it was written after, named or not.
            let seen = replaced_through(&self.kept, &self.refused, act.seen.iter().chain(&act.also_saw));
            let beside_a_higher_line = act.line.is_some_and(|line| slot.below_a_line_beside(&id, line));
            let counts = !self.overruled.contains(&id) && !beside_a_higher_line && (act.rooting || act.signer.is_none_or(|signer| {
                let (before, reading) = self.kept.replaced_by(self.decl, &seen);
                let after = reading.own(act).as_value(self.decl);
                match (act.line, self.rule.check_signed) {
                    (Some(line), Some(check_signed)) => check_signed(&before, after.as_ref(), signer.signed_in(line)).is_ok(),
                    _ => (self.rule.check)(&before, after.as_ref(), signer).is_ok(),
                }
            }));
            if counts {
                self.refused.remove(&id);
                self.kept.acts.insert(id, SlotAct { seen, also_saw: Vec::new(), ..act.clone() });
            } else {
                self.refused.insert(id, seen);
            }
        }
    }
}

/// The counting acts an act written after the acts `saw` replaces, as [`Slot::judged`] leaves the slot (`kept`, and
/// `refused` with the counting acts each refused act saw): a refused act stands for the counting acts it saw. Of
/// those, only the latest: one that another of them already saw is no head (an act that saw a refused act beside the
/// act that replaced what the refused one saw must not look like the end of a conflict).
fn replaced_through<'s>(kept: &Slot, refused: &BTreeMap<Id, Vec<Id>>, saw: impl Iterator<Item = &'s Id>) -> Vec<Id> {
    let mut seen = BTreeSet::new();
    for s in saw {
        match refused.get(s) {
            Some(through) => seen.extend(through.iter().copied()),
            None if kept.acts.contains_key(s) => drop(seen.insert(*s)),
            None => {}
        }
    }
    let earlier: BTreeSet<Id> = seen.iter().flat_map(|s| kept.ancestors(s, false)).collect();
    seen.into_iter().filter(|s| !earlier.contains(s)).collect()
}

/// One read of one slot: what each act gives, remembered by id (ARCH-0086 1.6, step 1 of the read).
struct Reading<'a> {
    slot: &'a Slot,
    decl: &'a KeyDecl,
    empty: &'a SlotRead,
    /// What a conflict whose heads share no earlier value gives.
    apart: SlotRead,
    memo: BTreeMap<Id, SlotRead>,
    /// The acts a read from inside another walked behind: every act they were written after is worked out.
    behind: BTreeSet<Id>,
}

impl<'a> Reading<'a> {
    fn own(&self, act: &SlotAct) -> SlotRead {
        match &act.value {
            ActValue::Clear => SlotRead::NoRow,
            ActValue::Unreadable => SlotRead::Unreadable,
            ActValue::Bytes(bytes) => match postcard::from_bytes::<Value>(bytes) {
                Ok(v) if value_fits(self.decl, &v) => SlotRead::Value(v),
                _ => SlotRead::Unreadable,
            },
        }
    }

    fn present_seen(&self, act: &SlotAct) -> Vec<Id> {
        act.seen.iter().filter(|s| self.slot.acts.contains_key(s)).copied().collect()
    }

    /// What the act gives, worked out after what it leans on, the earliest first, with a list of the acts still to read
    /// and no frame for each act: a slot of many acts that each saw the one before is read on a small stack. An act
    /// that counts in full gives its own value, so what it saw is not read for it. Asked from inside a read under way
    /// (`depth` 1) for an act not worked out yet, which is the step back from a conflict to acts behind one that
    /// counts in full, it works out every act that one was written after as well, and walks on behind an act that an
    /// earlier read worked out without them (`behind` keeps where it has been). A step back inside that second read
    /// so finds every act worked out, and one that still is not (`depth` 2: acts that name each other in a loop)
    /// reads as unreadable: a slot's read is never more than two reads deep, whatever its acts.
    fn contribution(&mut self, id: &Id, depth: usize) -> SlotRead {
        if let Some(known) = self.memo.get(id) {
            return known.clone();
        }
        let slot: &'a Slot = self.slot;
        if !slot.acts.contains_key(id) {
            return self.empty.clone();
        }
        if depth > 1 {
            return SlotRead::Unreadable;
        }
        let mut todo = vec![(*id, false)];
        while let Some((id, seen_are_read)) = todo.pop() {
            let Some(act) = slot.acts.get(&id) else { continue };
            if !seen_are_read {
                let new = !self.memo.contains_key(&id);
                let walk_behind = depth > 0 && self.behind.insert(id);
                if !new && !walk_behind {
                    continue;
                }
                if new {
                    // Acts are named by their content, so an act cannot see itself; if bytes say otherwise,
                    // the loop reads as unreadable rather than as anything looser.
                    self.memo.insert(id, SlotRead::Unreadable);
                    todo.push((id, true));
                }
                todo.extend(act.seen.iter().filter(|_| depth > 0 || act.counts != CountsFor::Full).map(|s| (*s, false)));
                continue;
            }
            let given = match act.counts {
                CountsFor::Full => self.own(act),
                CountsFor::SafeMove | CountsFor::Held => {
                    let own = self.own(act);
                    let before = self.replaced(act, depth + 1);
                    if self.decl.rule.has_meet() { self.meet_reads(&[own, before]) } else { before }
                }
                CountsFor::Proposal => self.replaced(act, depth + 1),
            };
            self.memo.insert(id, given);
        }
        self.memo.get(id).cloned().unwrap_or(SlotRead::Unreadable)
    }

    /// What the acts this one saw give, each judged the same way; with none, the empty slot.
    fn replaced(&mut self, act: &SlotAct, depth: usize) -> SlotRead {
        let seen = self.present_seen(act);
        if seen.is_empty() { self.empty.clone() } else { self.combine(&seen, depth) }
    }

    /// A row that is no row stands, among others, for what the empty slot gives.
    fn normal(&self, read: &SlotRead) -> SlotRead {
        if *read == SlotRead::NoRow { self.empty.clone() } else { read.clone() }
    }

    fn meet_reads(&self, reads: &[SlotRead]) -> SlotRead {
        if reads.contains(&SlotRead::Unreadable) {
            return SlotRead::Unreadable;
        }
        let mut values: Vec<Value> =
            reads.iter().filter_map(|r| if let SlotRead::Value(v) = r { Some(v.clone()) } else { None }).collect();
        if values.is_empty() {
            return SlotRead::NoRow;
        }
        if reads.contains(&SlotRead::NoRow) {
            match self.empty {
                SlotRead::Value(d) => values.push(d.clone()),
                SlotRead::NoRow => {}
                SlotRead::Unreadable => return SlotRead::Unreadable,
            }
        }
        let strictest = &self.decl.strictest;
        SlotRead::Value(meet_many(self.decl, values, strictest).unwrap_or_else(|| strictest.clone()))
    }

    /// Step 2 of the read: the contributions combined. On a key with no order, acts that give different values
    /// conflict, and the last value every one of them descends from stays in force: the read steps back to the
    /// latest acts they all descend from until those agree, in a loop with no frame for each step.
    fn combine(&mut self, ids: &[Id], depth: usize) -> SlotRead {
        let mut ids = ids.to_vec();
        for stepped_back in 0..=self.slot.acts.len() {
            ids = self.counted_among(&ids);
            let reads: Vec<SlotRead> = ids.iter().map(|id| self.contribution(id, depth)).collect();
            if self.merges_heads() {
                return self.meet_reads(&reads);
            }
            if reads.contains(&SlotRead::Unreadable) {
                return SlotRead::Unreadable;
            }
            let first = self.normal(&reads[0]);
            if reads.iter().all(|r| self.normal(r) == first) {
                // A common value that is "nothing" (a clear): `apart` (at the vault the key's strictest, so that the
                // conflict is a row the reader sees, "in conflict", and never a fall back to the default).
                let nothing_in_common = stepped_back > 0 && reads[0] == SlotRead::NoRow;
                return if nothing_in_common { self.apart.clone() } else { reads[0].clone() };
            }
            ids = self.latest_common(&ids);
            // No value that every one of them descends from.
            if ids.is_empty() {
                return self.apart.clone();
            }
        }
        // More steps back than the slot has acts: the acts name each other in a loop.
        SlotRead::Unreadable
    }

    /// By the acts each act named alone: a read never asks what the Gate proved beside them. The slot of a key that
    /// names a rule is read as [`Slot::counted`] leaves it, each act naming what it truly replaced.
    fn ancestors(&self, id: &Id) -> BTreeSet<Id> {
        self.slot.ancestors(id, false)
    }

    /// The acts of `ids` a value is read from: a pending proposal has no effect (ARCH-0086 1.6, "What the act then
    /// counts for"), so one written beside an act of `ids` that counts, where every counted act it stands on (through
    /// the proposals it saw) is one that act or another counted one of `ids` was written after, is left out: what it
    /// replaced is replaced already, and keeping it would read as a conflict or meet the counted value back down
    /// (O-016). Where no act of `ids` counts, or a proposal stands on an act none of them replaced, `ids` stay: the
    /// proposal gives what it replaced, as before. The standing still names every head that is a proposal (`Pending`).
    fn counted_among(&self, ids: &[Id]) -> Vec<Id> {
        let proposal = |id: &Id| self.slot.acts.get(id).is_some_and(|a| a.counts == CountsFor::Proposal);
        let counted: Vec<&Id> = ids.iter().filter(|id| !proposal(id)).collect();
        if counted.is_empty() || counted.len() == ids.len() {
            return ids.to_vec();
        }
        let replaced: BTreeSet<Id> = counted.iter().flat_map(|id| self.ancestors(id)).collect();
        ids.iter().filter(|id| !proposal(id) || !self.stands_on(id).is_subset(&replaced)).copied().collect()
    }

    /// The counted acts a proposal stands on: the acts it saw, through every proposal among them.
    fn stands_on(&self, proposal: &Id) -> BTreeSet<Id> {
        let (mut out, mut met, mut todo) = (BTreeSet::new(), BTreeSet::new(), vec![*proposal]);
        while let Some(next) = todo.pop() {
            let Some(act) = self.slot.acts.get(&next).filter(|_| met.insert(next)) else { continue };
            if next != *proposal && act.counts != CountsFor::Proposal {
                out.insert(next);
            } else {
                todo.extend(self.present_seen(act));
            }
        }
        out
    }

    /// The latest acts that every one of `ids` descends from.
    fn latest_common(&self, ids: &[Id]) -> Vec<Id> {
        let mut sets = ids.iter().map(|id| self.ancestors(id));
        let first = sets.next().unwrap_or_default();
        let common: BTreeSet<Id> = sets.fold(first, |acc, s| acc.intersection(&s).copied().collect());
        common.iter().filter(|c| !common.iter().any(|d| d != *c && self.ancestors(d).contains(c))).copied().collect()
    }

    fn merges_heads(&self) -> bool {
        merges_heads(self.decl)
    }

    fn standing(&mut self, heads: &[Id], read: &SlotRead) -> SlotStanding {
        if *read == SlotRead::Unreadable {
            return SlotStanding::Unreadable;
        }
        if !self.merges_heads() {
            let given: Vec<SlotRead> = self.counted_among(heads).iter().map(|h| self.contribution(h, 0)).collect();
            if given.iter().any(|g| self.normal(g) != self.normal(&given[0])) {
                return SlotStanding::Conflict;
            }
        }
        let counts = |c: CountsFor| heads.iter().any(|h| self.slot.acts.get(h).is_some_and(|a| a.counts == c));
        if counts(CountsFor::Proposal) {
            SlotStanding::Pending
        } else if counts(CountsFor::Held) {
            SlotStanding::Held
        } else {
            SlotStanding::Settled
        }
    }
}

fn merges_heads(decl: &KeyDecl) -> bool {
    decl.rule.has_meet()
        && !matches!(decl.combination, Some(crate::Combination::OrderedNeverMerged))
}

fn unreadable_act(why: &str) -> Refusal {
    Refusal::new(words::ACT_UNREADABLE, why.to_string())
}

/// How one write of an act is counted: by the act's proofs, or as a proposal whatever they say.
pub(crate) enum CountsBy {
    Proofs,
    /// The key's mark refuses the signer a change of it: the write is kept and has no effect.
    Proposal,
    /// The key's mark grants the signer a change of it (the Owner, or a Grant of the Owner's that names it).
    Full,
    /// The write is at a row the Gate did not prove for this act ([`crate::SettingHanded::rows`]): it is not held.
    NotHeld,
}

/// Folds one signed act of a Setting kind into Setting's part (seam 3: the Gate folds, each notion keeps the rule of
/// its own kinds), for [`crate::SettingFold`], the one entry: it hands who signed, the act's ancestry and how each
/// write is counted (`by_key`: the key's mark, and the row the Gate proved). The act's rows are judged slot by slot
/// with what the authority fold proved (`proofs`); a replay changes nothing (VA-10); a key this build does not know
/// is stored, inert; a write at a row is held only for the row the Gate proved for this act, in an act of
/// [`ACT_SET_AT_ROW`]. The part changes whole or not at all. `rootings_batch`: the Gate proved the act is the one batch
/// act of the vault's rooting ([`crate::SettingHanded::rootings_batch`]).
// CHOICE[C77]: a signed Setting of a pack's key is counted by the core's rule here, body or not; the pack's own check runs only where its body is.
pub(crate) fn fold_act_per_key(
    part: &mut SettingPart,
    act: &SettingAct<'_>,
    keys: &KeyTable,
    by_key: &dyn Fn(&Name, &SettingPlace) -> CountsBy,
    proofs: &ActProofs,
    signer: ChangeSigner,
    ancestors: &BTreeSet<Id>,
    rootings_batch: bool,
) -> Result<(), Refusal> {
    if *act.kind == crate::mark::ACT_MOVE_MARK {
        // This call carries no proof that the signer is an Owner: the Gate folds a mark's move through `SettingFold`.
        return crate::mark::fold_mark_act(part, act.id, act.payload, false, &BTreeSet::new());
    }
    if !ACT_KINDS.contains(act.kind) {
        return Err(Refusal::new(words::NOT_A_SETTING_ACT, format!("{} is not a kind of Setting act", act.kind)));
    }
    let writes = if *act.kind == ACT_SET_AT_ROW {
        let named = RowWrite::decode(act.payload);
        vec![named.ok_or_else(|| unreadable_act("the act's payload does not decode, or the row it names is not the place of its write"))?.write]
    } else {
        SettingActPayload::decode(act.payload).ok_or_else(|| unreadable_act("the act's payload does not decode"))?.writes
    };
    let one = *act.kind == ACT_SET;
    if (one && writes.len() != 1) || writes.is_empty() {
        return Err(unreadable_act("a set act writes one row; a batch act at least one"));
    }
    if writes.iter().any(|w| matches!(w.place, SettingPlace::Circle(_))) {
        SettingActPayload::signed_area(act.payload)?;
    }
    let mut slots_written = BTreeSet::new();
    for w in &writes {
        if !slots_written.insert((w.key.clone(), w.place, w.value.is_pin())) {
            return Err(unreadable_act("an act writes each slot once"));
        }
        if matches!(w.place, SettingPlace::Circle(_)) && !keys.require(&w.key)?.admits(w.place.kind()) {
            return Err(unreadable_act("the key admits no circle"));
        }
        if keys.get(&w.key).is_some_and(|d| d.sync == Sync::Install) {
            return Err(Refusal::new(
                words::INSTALL_KEY_DOES_NOT_TRAVEL,
                format!("the setting key {} is a choice about one machine and is never a signed act", w.key),
            ));
        }
    }
    let mut next = part.clone();
    for w in writes {
        let is_pin = w.value.is_pin();
        let slot_id = SlotId { key: w.key.clone(), place: w.place };
        let counts = match by_key(&w.key, &w.place) {
            // Need G80: a write at a row is held only from an act that names the row in clear, and only for the row
            // the Gate proved for that act. Any other makes no slot and keeps no act, whoever signed it: a value
            // stored unsigned at a row with no making is a place no act names, so no slot of the fold is ever at
            // it and `projection`, which writes the fold's slots alone, never deletes or rewrites its row.
            CountsBy::NotHeld => continue,
            _ if w.place.row().is_some() && *act.kind != ACT_SET_AT_ROW => continue,
            CountsBy::Proofs if is_pin => pin_counts_for(proofs),
            CountsBy::Proofs => counts_for(proofs, &SlotRef::Value { key: w.key.clone(), place: w.place }),
            CountsBy::Proposal => CountsFor::Proposal,
            CountsBy::Full if is_pin => {
                pin_counts_for(&ActProofs { power_live: true, ..proofs.clone() })
            }
            CountsBy::Full => counts_for(&ActProofs { power_live: true, ..proofs.clone() }, &SlotRef::Value { key: w.key.clone(), place: w.place }),
        };
        let slot = if is_pin {
            next.pins.entry(slot_id).or_default()
        } else {
            next.slots.entry(slot_id).or_default()
        };
        if slot.acts.contains_key(&act.id) {
            continue;
        }
        let decl = keys.get(&w.key);
        let rule = keys.supplied(&w.key);
        let before = decl.map(|d| {
            let counted = slot.counted(d, rule);
            (slot.standing(d, rule, &w.place), counted.heads(), counted.acts.keys().copied().collect::<BTreeSet<Id>>())
        });
        let value = match w.value {
            Written::Set(bytes) | Written::PinSet(bytes) => ActValue::Bytes(bytes),
            Written::Clear | Written::PinClear => ActValue::Clear,
        };
        // The signer is kept for every signed act of a key that names a rule, of a risky key (it is the Owner's or
        // under a Grant of his; kept so that a key that gains a rule in a later build has its earlier acts checked, and
        // two builds hold the same bytes for one act) and of a key this build does not know. A normal key that names
        // no rule keeps its bytes. The latest acts of the slot the act was written after and did not name are kept
        // for a key that names a rule, and for a key this build does not know, which may name one.
        let checked = decl.is_none_or(|d| d.supplied_rule.is_some() || d.set_by == SetBy::Risky);
        let also_saw = if decl.is_none_or(|d| d.supplied_rule.is_some()) { slot.latest_among(ancestors).into_iter().filter(|a| !w.seen.contains(a)).collect() } else { Vec::new() };
        // The rooting's batch act signs the rows the vault held with no root, each checked when it was written: its
        // write goes unchecked only when the Gate proved the act, it is a batch act, and it is the first act on its
        // place (it names none as seen and was written after none). Kept as the signer is, so two builds hold one act alike.
        let rooting = rootings_batch && checked && *act.kind == ACT_BATCH && w.seen.is_empty() && also_saw.is_empty();
        let names_a_rule = decl.is_none_or(|d| d.supplied_rule.is_some());
        let (line, asks) = (act.line.filter(|_| names_a_rule), act.asks.filter(|_| names_a_rule));
        slot.acts.insert(act.id, SlotAct { seen: w.seen, value, counts, signer: checked.then_some(signer), also_saw, rooting, line, asks });
        if let (Some(decl), Some((from, heads, counting))) = (decl, before) {
            let counted = slot.counted(decl, rule);
            let by = match counted.acts.get(&act.id) {
                // The arriving act changed whether an act already held counts (one that named it as seen now passes
                // its key's check or fails it; one under a Grant is overruled by it): the slot is counted again,
                // whatever the arriving act itself counts for. The verdicts are the same in every order of arrival,
                // so the fold must hold the act in every order.
                _ if counted.acts.keys().filter(|k| **k != act.id).ne(counting.iter()) => SlotMove::Recount,
                // An act its key's check refuses is held and moves nothing.
                None => continue,
                Some(held) if heads.iter().all(|h| held.seen.contains(h)) => SlotMove::ReplaceSeen,
                Some(_) => SlotMove::ArriveConcurrent,
            };
            // A slot none of whose acts counts reads as at its start, which is no state of step 3's table.
            let to = counted.read_counted(decl, &SlotRead::NoRow, &w.place).1;
            if to != SlotStanding::Empty {
                SLOT_LIFE.go(from, by, to)?;
            }
        }
    }
    *part = next;
    Ok(())
}

/// What an act counts for changed on this machine (a proof, a yes or a lapse arrived; this
/// machine's counting let it through): every row of the act is counted again.
pub fn recount(part: &mut SettingPart, act: &Id, proofs: &ActProofs, keys: &KeyTable) -> Result<(), Refusal> {
    let mut next = part.clone();
    let mut found = false;
    for (slot_id, slot) in next.slots.iter_mut() {
        if !slot.acts.contains_key(act) {
            continue;
        }
        found = true;
        let decl = keys.get(&slot_id.key);
        let rule = keys.supplied(&slot_id.key);
        let before = decl.map(|d| slot.standing(d, rule, &slot_id.place));
        let counts = counts_for(proofs, &SlotRef::Value { key: slot_id.key.clone(), place: slot_id.place });
        if let Some(held) = slot.acts.get_mut(act) {
            // A write at a row was counted by the fold with the row the Gate proved (`SettingHanded::rows`); the proofs
            // of a recount say nothing of a row, so they never raise its count and always lower it: a proposal stays
            // one, and a proof that ended ends what the write counted for.
            held.counts = if slot_id.place.row().is_some() { held.counts.lower(counts) } else { counts };
        }
        if let (Some(decl), Some(from)) = (decl, before) {
            let counted = slot.counted(decl, rule);
            // An act its key's check refuses moves nothing, whatever it is counted for.
            if counted.acts.contains_key(act) {
                SLOT_LIFE.go(from, SlotMove::Recount, counted.read_counted(decl, &SlotRead::NoRow, &slot_id.place).1)?;
            }
        }
    }
    for (slot_id, slot) in next.pins.iter_mut() {
        if !slot.acts.contains_key(act) {
            continue;
        }
        found = true;
        let decl = keys.get(&slot_id.key);
        let rule = keys.supplied(&slot_id.key);
        let before = decl.map(|d| slot.standing(d, rule, &slot_id.place));
        let counts = pin_counts_for(proofs);
        if let Some(held) = slot.acts.get_mut(act) {
            held.counts = if slot_id.place.row().is_some() {
                held.counts.lower(counts)
            } else {
                counts
            };
        }
        if let (Some(decl), Some(from)) = (decl, before) {
            let counted = slot.counted(decl, rule);
            if counted.acts.contains_key(act) {
                let to = counted.read_counted(decl, &SlotRead::NoRow, &slot_id.place).1;
                SLOT_LIFE.go(from, SlotMove::Recount, to)?;
            }
        }
    }
    if !found {
        return Err(Refusal::new(words::ACT_NOT_HELD, "no slot holds that act"));
    }
    *part = next;
    Ok(())
}

/// The batch act the rooting install signs for the rows it holds (ARCH-0086 1.6: "When the vault
/// is rooted, the rooting install signs one batch act for the rows it holds"). Rows of a
/// `sync: install` key stay this machine's. The Gate signs it as `setting.batch`. A value at a row of a pack's kind is
/// not in it: its place is a one-way id, so the rooting signs it as an act that names the row ([`rooting_row_writes`]).
pub fn rooting_payload(view: &dyn View, keys: &KeyTable) -> SettingActPayload {
    SettingActPayload { writes: rooting_writes(view, keys).filter(|w| w.place.row().is_none()).collect() }
}

/// The acts the rooting install signs after its batch act, one of kind [`ACT_SET_AT_ROW`] for each value the vault
/// holds at a row that stands and has a making. `standing`: the rows that stand of the kinds the keys name
/// (`KeyDecl::row_kinds`) whose rows travel as signed acts, each with its kind and the act that made it
/// ([`crate::row_place_id`]); the Gate hands them, since Setting reads no table of a pack. A value at a row not handed
/// (a row with no making among them) is signed nowhere: it stays a row of this machine and no other machine reads it.
pub fn rooting_row_writes(view: &dyn View, keys: &KeyTable, standing: &[(Name, RowKey, Id)]) -> Vec<RowWrite> {
    let named = |w: SlotWrite| standing.iter().find_map(|(kind, row, made)| RowWrite::naming(kind, row, made, w.clone()));
    rooting_writes(view, keys).filter_map(named).collect()
}

/// Every stored value: the rows of `setting.value`, and of `setting.shape` for the keys that are retired.
fn stored_rows(view: &dyn View) -> impl Iterator<Item = (RowKey, core_rows::store::Row)> {
    let of = |table: Name| {
        view.scan(&table, b"")
            .into_iter()
            .map(move |(key, row)| (RowKey::new(table.clone(), key), row))
    };
    of(TABLE_VALUE).chain(of(TABLE_SHAPE))
}

/// The stored values of the keys of this build that travel: each with its slot, its key and what it reads as, by the
/// same check as the read (a row that cannot be read, its standing included, reads unreadable). A row of a retired key
/// that still stands in `setting.value` is not one: the open moves it ([`crate::moved_at_open`]).
fn stored_values<'a>(view: &'a dyn View, keys: &'a KeyTable) -> impl Iterator<Item = (SlotId, &'a KeyDecl, SlotRead)> + 'a {
    stored_rows(view).filter_map(move |(row_key, row)| {
        let slot = slot_of_row_key(&row_key)?;
        let decl = keys
            .get(&slot.key)
            .filter(|d| d.sync != Sync::Install && slot_row_key(d, &slot.place) == row_key)?;
        let value = row.read::<ValueRow>().and_then(|b| stored_value(b, &slot.key, &slot.place, Some(decl)));
        Some((slot, decl, value.map_or(SlotRead::Unreadable, SlotRead::Value)))
    })
}

/// The stored Pins of the keys of this build that travel: each with its slot, its key and what it
/// reads as (a corrupt Pin row reads unreadable, `SG-2`).
fn stored_pins<'a>(
    view: &'a dyn View,
    keys: &'a KeyTable,
) -> impl Iterator<Item = (SlotId, &'a KeyDecl, SlotRead)> + 'a {
    stored_rows(view).filter_map(move |(row_key, row)| {
        let slot = pin_of_row_key(&row_key)?;
        let decl = keys
            .get(&slot.key)
            .filter(|d| d.sync != Sync::Install && pin_row_key(d, &slot.place) == row_key)?;
        let value = row
            .read::<ValueRow>()
            .and_then(|b| stored_value(b, &slot.key, &slot.place, Some(decl)));
        Some((slot, decl, value.map_or(SlotRead::Unreadable, SlotRead::Value)))
    })
}

/// The write the rooting signs for each stored value and Pin of a key that travels.
fn rooting_writes<'a>(
    view: &'a dyn View,
    keys: &'a KeyTable,
) -> impl Iterator<Item = SlotWrite> + 'a {
    // TRIAL[setting-8]: an unreadable row is signed as the key's strictest value, the value it reads as, so the rooting loosens nothing.
    let values = stored_values(view, keys).filter_map(|(slot, decl, read)| {
        Some(SlotWrite::set(slot.key, slot.place, &read.as_value(decl)?, Vec::new()))
    });
    let pins = stored_pins(view, keys).filter_map(|(slot, decl, read)| {
        Some(SlotWrite::pin_set(slot.key, slot.place, &read.as_value(decl)?, Vec::new()))
    });
    values.chain(pins)
}

/// The rows of `setting.value` as the fold gives them, for every slot of a `sync: vault` key the
/// part holds: put where the row differs, deleted where the slot gives no row; and the rows of `setting.mark` for every
/// key whose mark the Owner moved. Each write expects the row as this view saw it.
pub fn projection(view: &dyn View, part: &SettingPart, keys: &KeyTable) -> Batch {
    projection_over(view, part, keys, &|decl| read_default(view, decl))
}

/// [`projection`] for the open of a rooted vault, where the table of keys may be another than the one the rows were
/// written under: the rows of `setting.value` and `setting.mark` as the fold gives them under `keys`. Beside what
/// [`projection`] writes (a key this build learned gets the row of the acts held for it; an act that counts for less
/// under this build loses its row), it looks at the rows of the keys of this build that travel that no signed act
/// backs: a stored value at a place that is no row of a pack's where the part holds no slot, and a stored mark where
/// the part holds no move of it (left from before the root, or written by no signed act). The open loosens nothing:
/// such a row STAYS, and is read as it stands, where its removal would loosen (a value stricter than the accepted
/// default at the vault, a bound below the vault, a row that cannot be read, a mark of risky on a key declared
/// normal) or cannot be compared on a key that has an order, and on a key with no order where it reads the key's
/// declared strictest (it holds it, or cannot be read); any other is removed WITH its entry in the list of
/// changes ([`record_change`]; the entry names no Grant, and its stamp is the open's commit), never without one. It
/// keeps what the fold never writes: a row of a `sync: install` key, a value at a row of a pack's kind that no slot
/// holds (a row with no making is never signed) and every row of a key this build does not know. It may share the
/// commit of [`crate::keys_new_in_build`]: a key new in the build is compared with the default that commit writes.
/// `rooted`: the Gate's word that the vault has its root. With no root the rows are the state and no act backs any:
/// the batch is empty.
pub fn projection_at_open(view: &dyn View, part: &SettingPart, keys: &KeyTable, rooted: bool) -> Batch {
    if !rooted {
        return Batch::new();
    }
    let accepted = read_accepted(view);
    let default_of = |decl: &KeyDecl| default_after_open(view, accepted.as_ref(), decl);
    let mut batch = projection_over(view, part, keys, &default_of);
    // No entry, no removal.
    let removal = |batch: Batch, row: RowKey, key: &Name, of: ChangeOf| match record_change(view, keys, Batch::new(), key, of, None) {
        Ok(entry) => expect_as_seen(view, &row, batch).and(entry).delete(row),
        Err(_) => batch,
    };
    // An edit of a preset bounds nothing: with no signed act behind it, it stays as it stands.
    let unbacked = |(slot, decl, _): &(SlotId, &KeyDecl, SlotRead)| {
        !decl.retired && slot.place.row().is_none() && !part.slots.contains_key(slot)
    };
    for (slot, decl, stored) in stored_values(view, keys).filter(unbacked) {
        let of = change_of(decl, keys.supplied(&slot.key), slot.place, &stored, None, &default_of(decl));
        let stays = match &of {
            ChangeOf::Value { direction: Direction::Loosens | Direction::CannotCompare, .. } => true,
            // A key with no order declares one stricter side, its strictest: a row that reads it stays.
            ChangeOf::Value { direction: Direction::Changed, from, .. } => from.as_ref() == Some(&decl.strictest),
            _ => false,
        };
        if !stays {
            batch = removal(batch, value_row_key(&slot.key, &slot.place), &slot.key, of);
        }
    }
    let pin_removal = |batch: Batch, row: RowKey, key: &Name, of: ChangeOf| match record_pin_change(
        view,
        keys,
        Batch::new(),
        key,
        of,
        None,
    ) {
        Ok(entry) => expect_as_seen(view, &row, batch).and(entry).delete(row),
        Err(_) => batch,
    };
    let unbacked_pin = |(slot, decl, _): &(SlotId, &KeyDecl, SlotRead)| {
        !decl.retired && slot.place.row().is_none() && !part.pins.contains_key(slot)
    };
    for (slot, decl, stored) in stored_pins(view, keys).filter(unbacked_pin) {
        let SlotRead::Value(pin_val) = stored else {
            // An unreadable unbacked Pin stays (SG-2, fails closed).
            continue;
        };
        if let Some(direction) = unbacked_pin_removal_direction(
            part,
            decl,
            keys.supplied(&slot.key),
            &slot,
            &pin_val,
            &default_of(decl),
        ) {
            let of = ChangeOf::Value {
                place: slot.place,
                from: Some(pin_val),
                to: None,
                direction,
            };
            batch = pin_removal(
                batch,
                pin_value_row_key(&slot.key, &slot.place),
                &slot.key,
                of,
            );
        }
    }
    for decl in keys.iter() {
        let (key, stored) = (crate::mark::mark_row_key(&decl.name), read_mark(view, decl));
        let stricter = stored == SetBy::Risky && decl.set_by == SetBy::Normal;
        if view.get(&key).is_some() && part.mark(&decl.name).is_none() && !stricter {
            batch = removal(batch, key, &decl.name, ChangeOf::Mark { from: stored, to: decl.set_by });
        }
    }
    batch
}

/// Returns `None` when a readable unbacked Pin must stay, or `Some(direction)` when removing it
/// cannot loosen past the guaranteed floor (or is required so the Pin cannot widen past a signed
/// ceiling).
fn unbacked_pin_removal_direction(
    part: &SettingPart,
    decl: &KeyDecl,
    supplied: Option<&SuppliedRule>,
    slot: &SlotId,
    pin_val: &Value,
    default: &DefaultRead,
) -> Option<Direction> {
    if decl.rule == CompareRule::NotComparable {
        return (*pin_val != decl.strictest).then_some(Direction::Changed);
    }
    let default_val = match default {
        DefaultRead::Accepted(d) => d.clone(),
        DefaultRead::Lost | DefaultRead::Unreadable => decl.strictest.clone(),
    };
    let mut saw_tightens = false;
    let mut saw_cannot_compare = false;
    let mut saw_guaranteed_same = false;
    let mut check = |baseline: &Value, guaranteed: bool| match direction_under(
        decl, supplied, pin_val, baseline,
    ) {
        Direction::Tightens => saw_tightens = true,
        Direction::CannotCompare => saw_cannot_compare = true,
        Direction::Same if guaranteed => saw_guaranteed_same = true,
        Direction::Same | Direction::Loosens | Direction::Changed => {}
    };
    check(&default_val, true);
    let includes_projects = matches!(
        slot.place,
        SettingPlace::Project(_) | SettingPlace::Person(_) | SettingPlace::Circle(_)
    );
    for (s_id, s_slot) in part.slots.iter().chain(part.pins.iter()) {
        if s_id.key != slot.key {
            continue;
        }
        let guaranteed = s_id.place == SettingPlace::Vault || s_id.place == slot.place;
        let governs =
            guaranteed || (includes_projects && matches!(s_id.place, SettingPlace::Project(_)));
        if !governs {
            continue;
        }
        let (read, _) = s_slot
            .counted(decl, supplied)
            .read_counted(decl, &SlotRead::NoRow, &s_id.place);
        let baseline = match read {
            SlotRead::NoRow => continue,
            SlotRead::Value(v) => v,
            SlotRead::Unreadable => decl.strictest.clone(),
        };
        check(&baseline, guaranteed);
    }
    if saw_tightens {
        Some(Direction::Tightens)
    } else if saw_cannot_compare {
        Some(Direction::CannotCompare)
    } else if saw_guaranteed_same {
        Some(Direction::Same)
    } else {
        None
    }
}

fn projection_over(view: &dyn View, part: &SettingPart, keys: &KeyTable, default_of: &dyn Fn(&KeyDecl) -> DefaultRead) -> Batch {
    let mut batch = crate::mark::mark_projection(view, part, keys);
    for (slot_id, slot) in &part.slots {
        let Some(decl) = keys.get(&slot_id.key) else { continue };
        if decl.sync == Sync::Install {
            continue;
        }
        let empty = match (slot_id.place, default_of(decl)) {
            (SettingPlace::Vault, DefaultRead::Accepted(d)) => SlotRead::Value(d),
            (SettingPlace::Vault, DefaultRead::Lost | DefaultRead::Unreadable) => SlotRead::Unreadable,
            _ => SlotRead::NoRow,
        };
        // A slot whose heads give nothing of their own (a proposal on an empty slot, a clear)
        // writes no row, so that the read follows the accepted default as it changes.
        let slot = slot.counted(decl, keys.supplied(&slot_id.key));
        let (read, standing) = match slot.read_counted(decl, &SlotRead::NoRow, &slot_id.place) {
            (SlotRead::NoRow, standing) => (SlotRead::NoRow, standing),
            _ => slot.read_counted(decl, &empty, &slot_id.place),
        };
        let want = match read {
            SlotRead::NoRow => None,
            SlotRead::Value(v) => Some(ValueRow {
                key: slot_id.key.clone(),
                place: slot_id.place,
                value: RowValue::Set(v),
                standing,
            }),
            SlotRead::Unreadable => Some(ValueRow {
                key: slot_id.key.clone(),
                place: slot_id.place,
                value: RowValue::Unreadable,
                standing: SlotStanding::Unreadable,
            }),
        };
        let rk = slot_row_key(decl, &slot_id.place);
        let now = view.get(&rk);
        let now_body = now.as_ref().and_then(|r| r.read::<ValueRow>());
        match (&want, now.is_some()) {
            (None, false) => {}
            (None, true) => batch = expect_as_seen(view, &rk, batch).delete(rk),
            (Some(body), _) if now_body.as_ref() == Some(body) => {}
            (Some(body), _) => batch = expect_as_seen(view, &rk, batch).put(value_draft(decl, body)),
        }
    }
    for (slot_id, slot) in &part.pins {
        let Some(decl) = keys.get(&slot_id.key) else { continue };
        if decl.sync == Sync::Install {
            continue;
        }
        let slot = slot.counted(decl, keys.supplied(&slot_id.key));
        let (read, standing) = slot.read_counted(decl, &SlotRead::NoRow, &slot_id.place);
        let want = match read {
            SlotRead::NoRow => None,
            SlotRead::Value(v) => Some(ValueRow {
                key: slot_id.key.clone(),
                place: slot_id.place,
                value: RowValue::Set(v),
                standing,
            }),
            SlotRead::Unreadable => Some(ValueRow {
                key: slot_id.key.clone(),
                place: slot_id.place,
                value: RowValue::Unreadable,
                standing: SlotStanding::Unreadable,
            }),
        };
        let rk = pin_row_key(decl, &slot_id.place);
        let now = view.get(&rk);
        let now_body = now.as_ref().and_then(|r| r.read::<ValueRow>());
        match (&want, now.is_some()) {
            (None, false) => {}
            (None, true) => batch = expect_as_seen(view, &rk, batch).delete(rk),
            (Some(body), _) if now_body.as_ref() == Some(body) => {}
            (Some(body), _) => batch = expect_as_seen(view, &rk, batch).put(pin_draft(decl, body)),
        }
    }
    batch
}


fn valid_seat_token(token: &str) -> bool {
    !token.is_empty()
        && token.len() <= 256
        && token.trim() == token
        && !token.chars().any(char::is_control)
}

fn validate_seat_change(change: &SeatSlotChange) -> Result<(), Refusal> {
    match change {
        SeatSlotChange::Replace(offers) => {
            if offers.iter().all(|o| valid_seat_token(o)) {
                Ok(())
            } else {
                Err(Refusal::new(
                    words::WRONG_TYPE,
                    "every model.roles offer must be non-empty text without outer space or controls",
                ))
            }
        }
        SeatSlotChange::Restore(SeatSlotPrevious::SlotAbsent | SeatSlotPrevious::RoleAbsent) => {
            Ok(())
        }
        SeatSlotChange::Restore(SeatSlotPrevious::Offers(entries)) => {
            let ok = entries.iter().all(|entry| match entry {
                Value::Text(s) => valid_seat_token(s),
                Value::Name(_) => true,
                Value::Map(m) => {
                    m.get("model").and_then(Value::as_text).is_some_and(valid_seat_token)
                }
                _ => false,
            });
            if ok {
                Ok(())
            } else {
                Err(Refusal::new(
                    words::WRONG_TYPE,
                    "a restored offer list may hold only offer names or model entries",
                ))
            }
        }
    }
}

#[cfg(test)]
mod seat_slot_tests {
    use super::*;
    use crate::mark::{SettingFold, SettingHanded};
    use core_base::fingerprint::Purpose;
    use core_decls::setting::{CompareRule, PlaceKind};
    use core_rows::act::{ActParts, FoldRule};
    use proptest::prelude::*;

    fn model_roles_keys() -> KeyTable {
        let decl = KeyDecl::new(
            KEY_MODEL_ROLES,
            Value::Map(BTreeMap::new()),
            Value::Map(BTreeMap::new()),
            CompareRule::NotComparable,
        )
        .at(&[PlaceKind::Vault, PlaceKind::Project, PlaceKind::Person, PlaceKind::Machine]);
        KeyTable::build([(Name::new("model"), decl)]).expect("valid table")
    }

    fn test_id(tag: &str) -> Id {
        Id::of(Purpose::new("test.seat_slot"), &[tag.as_bytes()])
    }

    fn fold_write(part: &mut SettingPart, keys: &KeyTable, act_id: Id, write: SlotWrite) {
        let proofs = ActProofs {
            decider: Some(Actor::Person(test_id("carrier"))),
            power_live: true,
            doubt: Doubt::None,
            kin: Kin::default(),
        };
        let payload = SettingActPayload { writes: vec![write] }.encode();
        let parts = ActParts {
            id: act_id,
            vault: None,
            kind: ACT_SET,
            signer: test_id("carrier-key"),
            seq: 1,
            parents: Vec::new(),
            at: core_rows::scope::Moment(1),
            payload,
        };
        let ancestors = BTreeSet::new();
        let rows = BTreeMap::new();
        let handed = SettingHanded {
            keys,
            proofs: &proofs,
            signer_is_owner: false,
            owner_grants: &[],
            ancestors: &ancestors,
            rows: &rows,
            rootings_batch: false,
        };
        SettingFold.fold_act(part, &parts, &handed).expect("fold seat write");
    }

    fn token_strategy() -> impl Strategy<Value = String> {
        "[a-z][a-z0-9._-]{0,12}"
    }

    fn offers_strategy() -> impl Strategy<Value = Vec<String>> {
        prop::collection::vec(token_strategy(), 0..4)
    }

    fn initial_map_strategy() -> impl Strategy<Value = Option<BTreeMap<String, Value>>> {
        prop::option::of(prop::collection::btree_map(
            token_strategy(),
            offers_strategy()
                .prop_map(|xs| Value::List(xs.into_iter().map(Value::Text).collect())),
            0..4,
        ))
    }

    proptest! {
        #[test]
        fn replace_and_undo_restore_exact_slot_and_preserve_other_roles(
            initial in initial_map_strategy(),
            role in token_strategy(),
            replacement in offers_strategy(),
        ) {
            let keys = model_roles_keys();
            let slot = SlotId {
                key: KEY_MODEL_ROLES,
                place: SettingPlace::Project(test_id("proj")),
            };
            let mut part = SettingPart::new();

            if let Some(ref map) = initial {
                let init_write = SlotWrite::set(
                    KEY_MODEL_ROLES,
                    slot.place,
                    &Value::Map(map.clone()),
                    Vec::new(),
                );
                fold_write(&mut part, &keys, test_id("init"), init_write);
            }

            let rev0 = part.slot_revision(&slot, &keys).unwrap();
            prop_assert_eq!(rev0.value.clone(), initial.clone().map(Value::Map));

            let change1 = SeatSlotChange::Replace(replacement.clone());
            let (previous, next_val, write1) = part
                .plan_seat_slot(&slot, &keys, &rev0.heads, &role, &change1)
                .unwrap()
                .expect("matching heads plan succeeds");
            prop_assert_eq!(&write1.seen, &rev0.heads);

            let expected_other: BTreeMap<String, Value> = initial
                .clone()
                .unwrap_or_default()
                .into_iter()
                .filter(|(k, _)| k != &role)
                .collect();
            let after_replace_map = match next_val.as_ref() {
                Some(Value::Map(m)) => m,
                other => panic!("expected map after replace, got {other:?}"),
            };
            for (k, v) in &expected_other {
                prop_assert_eq!(after_replace_map.get(k), Some(v));
            }
            prop_assert_eq!(
                after_replace_map.get(&role),
                Some(&Value::List(replacement.iter().cloned().map(Value::Text).collect()))
            );

            fold_write(&mut part, &keys, test_id("replace"), write1);
            let rev1 = part.slot_revision(&slot, &keys).unwrap();
            prop_assert_eq!(&rev1.heads, &vec![test_id("replace")]);

            // Stale heads are always refused.
            let restore = SeatSlotChange::Restore(previous.clone());
            let stale = part
                .plan_seat_slot(&slot, &keys, &rev0.heads, &role, &restore)
                .unwrap();
            prop_assert!(stale.is_none());

            // Duplicate heads are always refused.
            let dup = part
                .plan_seat_slot(
                    &slot,
                    &keys,
                    &[test_id("replace"), test_id("replace")],
                    &role,
                    &restore,
                )
                .unwrap();
            prop_assert!(dup.is_none());

            // Undo against rev1 restores the exact previous slot (including None when absent).
            let (_, _, write2) = part
                .plan_seat_slot(&slot, &keys, &rev1.heads, &role, &restore)
                .unwrap()
                .expect("undo plan succeeds");
            prop_assert_eq!(&write2.seen, &rev1.heads);
            if initial.is_none() {
                prop_assert_eq!(&write2.value, &Written::Clear);
            }
            fold_write(&mut part, &keys, test_id("undo"), write2);

            let rev2 = part.slot_revision(&slot, &keys).unwrap();
            prop_assert_eq!(rev2.standing, SlotStanding::Settled);
            prop_assert_eq!(rev2.value, initial.map(Value::Map));
            prop_assert_eq!(rev2.heads, vec![test_id("undo")]);
        }
    }

    #[test]
    fn undo_of_initially_absent_slot_preserves_other_role_added_later() {
        let keys = model_roles_keys();
        let slot = SlotId {
            key: KEY_MODEL_ROLES,
            place: SettingPlace::Project(test_id("proj2")),
        };
        let mut part = SettingPart::new();

        let rev0 = part.slot_revision(&slot, &keys).unwrap();
        let c1 = SeatSlotChange::Replace(vec!["m1".into()]);
        let (prev, _, w1) = part
            .plan_seat_slot(&slot, &keys, &rev0.heads, "chat", &c1)
            .unwrap()
            .unwrap();
        assert_eq!(prev, SeatSlotPrevious::SlotAbsent);
        fold_write(&mut part, &keys, test_id("a1"), w1);

        let rev1 = part.slot_revision(&slot, &keys).unwrap();
        let c2 = SeatSlotChange::Replace(vec!["c1".into()]);
        let (_, _, w2) = part
            .plan_seat_slot(&slot, &keys, &rev1.heads, "code", &c2)
            .unwrap()
            .unwrap();
        fold_write(&mut part, &keys, test_id("a2"), w2);

        let rev2 = part.slot_revision(&slot, &keys).unwrap();
        let c3 = SeatSlotChange::Restore(SeatSlotPrevious::SlotAbsent);
        let (_, next_val, w3) = part
            .plan_seat_slot(&slot, &keys, &rev2.heads, "chat", &c3)
            .unwrap()
            .unwrap();
        let expected = Some(Value::Map(BTreeMap::from([(
            "code".to_string(),
            Value::List(vec![Value::Text("c1".into())]),
        )])));
        assert_eq!(next_val, expected);
        fold_write(&mut part, &keys, test_id("a3"), w3);

        let rev3 = part.slot_revision(&slot, &keys).unwrap();
        assert_eq!(rev3.value, next_val);
        assert_eq!(rev3.heads, vec![test_id("a3")]);
    }
}
