//! `receive`: the pure function the Gate's entry `receive` calls for each arriving unit (step 2,
//! 4.4, picture 3, the table "what arrives / what it makes this machine do / the check it passes
//! first"; step 3, 1.13, "a row that arrives").
//!
//! | What arrives | What this function answers | The check it passes first |
//! |---|---|---|
//! | an ordinary row | the row (stamp kept), its lineage, sealed here when a source was erased, and its holders list as Memory's move makes it, without a person erased here (a held row that comes without it is read by no member until it comes); its index entries in the same commit (Memory's `index_arrived`); a redaction seals what was derived here | its digest; the declared table; the sender may carry it and this machine may carry it now (the two [`Carriage`]s); a row of local authority is never replaced by a peer; a delete or an erase mark here keeps it out, for the row and every row that travels with it (RP-3, ME-4; Memory's `admit_way_in`, a vector entry included) |
//! | a signed act | Vault's append, and [`Then::Fold`]: the Gate runs the fold step in the same commit; the views of it are rewritten there | Vault's frame (signature, parents, sequence); a vault with no root takes nothing in (VA-12). Standing is the fold's (RP-5) |
//! | a signed Setting whose key has a hook | the same as a signed act: the hook is data the Gate applies when the act counts | the fold |
//! | a delete or an erase | the mark; the row's bytes, its lineage, its archive mark and every index entry removed in the same commit (ME-8), and so the rows of this machine's own reach, by Memory's own move (`erase_arrived_with`, `delete_arrived_with`: rows derived here, parts written here, and the rows written here of the kinds the row's kind declares as erased with it), each with its mark; for an erase, [`Then::RetireKeys`] and this machine's confirmation, at once when it held none of the bytes, else after its sweep (memory-20; never from a copy that has not joined) | the mark's digest and form; a row the engine protects keeps its row (the mark is kept as evidence); a replayed purge under a hold is refused; a row of local authority is never removed by a peer (#7793); a secret's custody row is not revoked by a peer's marker alone |
//! | the revocation of a key, the removal of a machine | a signed act: nothing is destroyed by the arrival | the fold |
//! | a catalogue row | the row, and [`Then::RebuildTables`] | the plain hash of the declaration against its pin |
//!
//! It does not run the rules for content again (RP-1): no Grant of the writer is judged, no
//! check of a verb is run. What it judges is what THIS machine may carry now, from the values the
//! Gate hands down.

use crate::bytes::{BytesBound, BytesHere, Received, bind, bind_key, over_the_bound};
use crate::versions_beside::{
    KIND_VERSION_BESIDE, KIND_VERSIONS_SEEN, KeyState, TABLE_VERSION_BESIDE, TABLE_VERSIONS_SEEN,
    VersionBeside, VersionId, VersionsSeen, delete_mark_row_here, is_versions_beside_table,
    join_states, parse_version_beside_key, read_beside, read_local_state, seen_draft, seen_key,
    version_beside_key, version_beside_row, winner_and_beside,
};
use crate::copies::pending::Pending;
use crate::holding::{Carriage, EraseConfirmation, confirm_here, vault_wide};
use crate::life::{ARRIVAL_LIFE, ArrivalMove, ArrivalState};
use crate::merge::{AnyMark, MergeRule, Merged, is_memory_table, merge_rows, rule_for};
use crate::reach::{Removal, delete_mark_of, is_mark_table, kept_out_here, memory_mark_arrived, owes_sweep_here};
use crate::unit::{CarriedRow, CarriedUse, CatalogueUnit, MarkUnit, Unit};
use crate::{KIND_SET_ASIDE, TABLE_DELETE_MARK, TABLE_ERASE_CONFIRMATION, TABLE_SET_ASIDE, WORK_INDEX_ARRIVAL, words};
use core_base::fingerprint::Id;
use core_machine::{MachineId, MachinePart};
use core_memory::shapes::{TABLE_DOCUMENT, TABLE_LINEAGE, TABLE_MARK};
use core_memory::{Lineage, Mark, MarkLanding, SealCause, SourceMark};
use core_memory::{
    Body, WayIn, holders_key, index, index_arrived, lineage_key, redaction_arrived, seal_arrival,
};
use core_rows::memory::{Holder, Holders, KIND_HOLDERS, KIND_LINEAGE, TABLE_ENTITY, TABLE_HOLDERS};
use core_base::register::{Name, Refusal, Register};
use core_rows::scope::{Moment, Place};
use core_rows::store::{
    Batch, BlobHash, Change, Draft, Expected, KindDecl, Op, ReaderRule, Row, RowKey, Stamp, View,
    Want, core_only_table,
};
use core_vault::log::{Appended, Arrival, TABLE_ACT, append, may_take_in, retry};
use core_vault::{ActId, SignedAct};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

use ArrivalMove as AM;
use ArrivalState as AS;

/// The values the Gate hands down for one arrival (step 2, 4.1 rule 2: values, not handles).
#[derive(Clone, Copy)]
pub struct Handed<'a> {
    /// This machine.
    pub this: MachineId,
    /// The machine the unit came from, as the port's check of the peer proved it.
    pub from: MachineId,
    /// Machine's part of the folded state.
    pub machines: &'a MachinePart,
    /// What this machine may carry now, by its Grant ([`Carriage::of`] over `GrantPart`).
    pub this_carries: &'a Carriage,
    /// What the sending machine may carry, by its Grant.
    pub sender_carries: &'a Carriage,
    /// The table of kinds in force here.
    pub kinds: &'a Register<KindDecl>,
    /// Rows the engine holds under a hold of its own (ARCH-0038 `#held-version-purge`): a purge of
    /// one is refused while the hold stands. The sealed copy for a legal order is not such a hold.
    // TRIAL[replica-15]: no notion keeps such holds yet; the Gate hands in the held rows' keys.
    pub under_hold: &'a BTreeSet<RowKey>,
    /// Earlier work still owed for this unit's erase, including units sharing its commit.
    /// A raw row view cannot see Store markers. See [`sweep_owed_for`].
    pub sweep_owed: bool,
    /// Tables of rows the engine protects beside the authority log (receipts, a project's signed
    /// revisions): a delete mark for one of them is kept as evidence and the row stays (RP-3).
    pub protected: &'a [Name],
    /// For each removed machine, the last recording moment of its rows that its remover saw (RP-13).
    // TRIAL[replica-7]: "the point the remover saw" is handed as a moment of the recording clock, not as a point of the log's ancestry.
    pub removed_through: &'a BTreeMap<MachineId, Moment>,
    /// For each catalogue row whose pack an install act folded here names (PK-7, F17), the content hashes of the
    /// declarations those acts named: the Owner's install decision, not the sender's word. A catalogue row that
    /// arrives at such a key lands only where [`Handed::proves`] holds for it; at a key no act names, its digest
    /// alone is checked, as before.
    pub pins: &'a BTreeMap<RowKey, BTreeSet<[u8; 32]>>,
    /// Pack's rule over a catalogue row (Replica reads no catalogue row): whether the row at a key is proved by the
    /// hashes the install acts named.
    pub proves: fn(&RowKey, &Row, &BTreeSet<[u8; 32]>) -> bool,
    /// The catalogue's table, the one [`crate::units_for_peer`] is handed for the sending side: a
    /// catalogue unit lands only at a key of it. None: no catalogue unit lands here.
    pub catalogue_table: Option<&'a Name>,
    /// The recording clock of this commit, for Replica's own rows.
    pub at: Moment,
}

/// Where RP-13 cuts what a removed machine wrote ("believed only up to the point the remover
/// saw"), in either of two forms (replica-7, gate-g7r-10).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RemovalCut {
    /// The last recording moment of its rows that its remover saw: the form [`receive`] reads from
    /// [`Handed::removed_through`]. The Gate hands the removing act's moment, which is the signer's
    /// clock: a skewed clock moves the cut.
    Moment(Moment),
    /// The point of the log the remover saw, as the Gate's verdict from the log's ancestry: the
    /// bases (a row's [`Stamp::basis`]) of every write the removing act has in its past. A row of
    /// the removed machine is believed only when its basis is among them; an empty set believes
    /// nothing (the removing act is not here).
    Seen(BTreeSet<Id>),
}

impl RemovalCut {
    /// True when a row with this stamp was written before the cut, and so is believed.
    pub fn believes(&self, stamp: &Stamp) -> bool {
        match self {
            RemovalCut::Moment(cut) => stamp.when <= *cut,
            RemovalCut::Seen(bases) => bases.contains(&stamp.basis),
        }
    }
}

/// The cuts one arrival is judged by: the moments of [`Handed`], or the Gate's own map.
#[derive(Clone, Copy)]
enum Cuts<'a> {
    Moments(&'a BTreeMap<MachineId, Moment>),
    Given(&'a BTreeMap<MachineId, RemovalCut>),
}

impl Cuts<'_> {
    /// False when the row's writer was removed and the row lies past the point its remover saw.
    fn believes(&self, stamp: &Stamp) -> bool {
        let writer = MachineId(stamp.machine);
        match self {
            Cuts::Moments(m) => m.get(&writer).is_none_or(|cut| RemovalCut::Moment(*cut).believes(stamp)),
            Cuts::Given(c) => c.get(&writer).is_none_or(|cut| cut.believes(stamp)),
        }
    }
}

/// Where the arrival ended, in the table's words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Applied,
    /// An exact repeat, or a copy the held row already outranks: nothing of it is written.
    Unchanged,
    /// Held aside until what it needs arrives (a signed act whose parents are not here).
    Waiting,
    /// Kept apart for a person to re-link or drop.
    SetAside,
    /// A delete mark for a row the engine protects: the mark is kept as evidence, the row stays.
    KeptAsEvidence,
    /// Refused, with something to write: a held act whose frame now fails leaves the held rows.
    /// Every other refusal writes nothing and is an `Err`.
    Refused,
}

/// What the Gate must do next, in the same commit or after it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Then {
    /// Run the fold step on this act in the same commit; the views of it (Grant rows, Setting rows,
    /// machine profiles, a key's hook) are rewritten there. An act the fold cannot prove changes nothing.
    Fold(ActId),
    /// A catalogue row came in: build the tables of kinds again (and the table of verbs).
    RebuildTables,
    /// Retire the keys of what was erased (Secret).
    RetireKeys(RowKey),
    /// A machine confirmed the erase of the bytes it held: once this machine's sweep is done,
    /// Memory's `confirm_erase` takes it (see [`crate::holding::next_memory_confirmation`]).
    ConfirmErase { asked: RowKey, machine: MachineId },
}

/// The answer of [`receive`].
#[derive(Clone, Debug, PartialEq)]
pub struct Taken {
    pub outcome: Outcome,
    /// Rows as they arrived, with the stamps they carry: the Gate puts these ops in the commit as
    /// they are.
    // TRIAL[replica-1]: a `Batch` cannot carry a stamp, and an arriving row must keep its writer's stamp; such rows travel beside the batch as stamped ops.
    pub carried: Vec<Op>,
    /// This machine's own rows and removals: the Gate stamps them as for any batch.
    pub batch: Batch,
    pub then: Vec<Then>,
}

impl Taken {
    fn unchanged() -> Taken {
        Taken { outcome: Outcome::Unchanged, carried: Vec::new(), batch: Batch::new(), then: Vec::new() }
    }
    /// The one change the Gate applies: the carried ops, then its own batch stamped with `stamp`.
    pub fn into_change(self, stamp: &Stamp) -> Change {
        let mut change = Change::from_batch(self.batch, stamp);
        let mut ops = self.carried;
        ops.append(&mut change.ops);
        change.ops = ops;
        change
    }
    pub fn is_empty(&self) -> bool {
        self.carried.is_empty() && self.batch.is_empty()
    }
}

/// A unit set aside on this machine, kept whole.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetAsideBody {
    pub key: RowKey,
    pub row: Row,
    /// Why it was set aside.
    pub why: Name,
}

fn set_aside_key(key: &RowKey, row: &Row) -> RowKey {
    let mut k = postcard::to_allocvec(key).expect("a row key encodes");
    k.extend_from_slice(&row.version().to_stored());
    RowKey::new(TABLE_SET_ASIDE, k)
}

pub(crate) fn set_aside_draft(key: &RowKey, row: &Row, why: Name) -> Draft {
    // The set-aside row holds the arrived row's words: it carries the row's readers unchanged.
    crate::draft_in_form(set_aside_key(key, row), KIND_SET_ASIDE, row.place, &SetAsideBody { key: key.clone(), row: row.clone(), why }).with_readers(row.readers.clone())
}

fn expect_as_now(batch: Batch, view: &dyn View, key: &RowKey) -> Batch {
    let is = view.get(key).map(|r| Expected::Version(r.version())).unwrap_or(Expected::Absent);
    batch.expect(key.clone(), is)
}

fn refuse(word: Name, why: impl Into<String>) -> Result<Taken, Refusal> {
    ARRIVAL_LIFE.go(AS::Arrives, AM::TakeIn, AS::Refused)?;
    Err(Refusal::new(word, why))
}

/// Puts a unit aside once: a set-aside row that stands under the same key for the same row answers
/// for it, and nothing is written again.
// PORTED FROM crates/oneiron/src/sync/quarantine/writes_batch.rs @ fc850abbb26 (FIX 2691: a divergent copy meets this vault's copy at every pass; one record per rejection, under its key and a digest of the row). The record keeps the unit whole for a person here, not a hash: card RP-11's "kept for review" (`SetAsideBody`).
fn put_aside(view: &dyn View, batch: Batch, key: &RowKey, row: &Row, why: Name) -> Batch {
    // The same row set aside for another reason since: the record takes the reason of this pass.
    let stands = view.get(&set_aside_key(key, row)).and_then(|r| r.read_in_form::<SetAsideBody>().ok());
    if stands.is_some_and(|s| s.why == why) {
        return batch;
    }
    batch.put(set_aside_draft(key, row, why))
}

/// Puts aside one of two contents under one identity, ONE row for each content: the same content
/// set aside here under an earlier stamp gives way to `row`, and under a later stamp it answers
/// for `row`, so the rows set aside are the same whatever the order of arrival (RP-10).
fn put_content_aside(view: &dyn View, mut batch: Batch, key: &RowKey, row: &Row) -> Batch {
    let prefix = postcard::to_allocvec(key).expect("a row key encodes");
    for (k, held) in view.scan(&TABLE_SET_ASIDE, &prefix) {
        let Ok(aside) = held.read_in_form::<SetAsideBody>() else { continue };
        let twice = aside.key == *key && aside.why == words::TWO_PAYLOADS_ONE_IDENTITY && aside.row != *row;
        if !twice || !crate::merge::same_content(&aside.row, &row.kind, &row.place, &row.body) {
            continue;
        }
        if crate::merge::later(&aside.row, row) == std::cmp::Ordering::Greater {
            return batch;
        }
        let earlier = RowKey::new(TABLE_SET_ASIDE, k);
        batch = batch.expect(earlier.clone(), Expected::Version(held.version())).delete(earlier);
    }
    put_aside(view, batch, key, row, words::TWO_PAYLOADS_ONE_IDENTITY)
}

fn set_aside(view: &dyn View, key: &RowKey, row: &Row, why: Name) -> Result<Taken, Refusal> {
    ARRIVAL_LIFE.go(AS::Arrives, AM::TakeIn, AS::SetAside)?;
    Ok(Taken { outcome: Outcome::SetAside, carried: Vec::new(), batch: put_aside(view, Batch::new(), key, row, why), then: Vec::new() })
}

/// The checks of carriage and of the sender, shared by every unit that carries a row.
fn may_carry(place: &Place, stamp: &Stamp, h: &Handed<'_>, cuts: Cuts<'_>, mark: bool) -> Result<(), (Name, String)> {
    if !h.machines.is_in(&h.from) {
        return Err((words::SENDER_REMOVED, format!("the machine {} is not in the vault", h.from)));
    }
    // TRIAL[replica-14]: RP-13 makes sync cut a removed machine's rows, which is a judgement of standing that RP-5 and RP-1 keep out of sync; here the two cannot be told apart, so the cut is a value the fold hands in.
    if !cuts.believes(stamp) {
        return Err((words::WRITTEN_AFTER_REMOVAL, "the row was written by a removed machine after the point its remover saw".into()));
    }
    if h.sender_carries.is_nothing() {
        return Err((
            words::SENDER_MAY_NOT_CARRY,
            "the sending machine holds no standing Grant to carry rows".into(),
        ));
    }
    if h.this_carries.is_nothing() {
        return Err((
            words::NOT_CARRIED_HERE,
            "this machine holds no standing Grant to carry rows now".into(),
        ));
    }
    if vault_wide(place) {
        return Ok(());
    }
    let admits = |c: &Carriage| if mark { c.admits_world(place.world) } else { c.admits(place) };
    if !admits(h.sender_carries) {
        return Err((words::SENDER_MAY_NOT_CARRY, "the sending machine's Grant does not admit the row's place".into()));
    }
    if !admits(h.this_carries) {
        return Err((words::NOT_CARRIED_HERE, "this machine's Grant does not admit the row's place now".into()));
    }
    Ok(())
}

/// A table of rows that stay on one machine: some declared kind in it stays (#7793: a row of
/// local authority is never replaced or removed by a peer).
fn local_authority(kinds: &Register<KindDecl>, table: &Name, kind: Option<&Name>) -> bool {
    if let Some(k) = kind.and_then(|k| kinds.get(k)) {
        return !k.travels();
    }
    kinds.iter().any(|d| &d.what.table == table && !d.what.travels())
}

/// The two markers that can keep this unit from confirming an erase. Only the asked
/// row's own mark may confirm it, including when carried as an ordinary row.
pub fn sweep_owed_for(unit: &Unit, owes: impl Fn(&Name, &[u8]) -> bool) -> bool {
    let key = match unit {
        Unit::EraseMark(m) => &m.key,
        Unit::Row(c) if c.key.table == TABLE_MARK => &c.key,
        _ => return false,
    };
    let Some(asked) = core_memory::row_of_mark_key(key) else {
        return false;
    };
    let key = core_memory::erase_marker_key(&asked);
    owes(&core_memory::words::WORK_ERASE_SWEEP_ARRIVED, &key)
        || owes(&core_memory::words::WORK_ERASE_SWEEP, &key)
}

/// The one function the Gate calls for each arriving unit. `view` must be the raw snapshot
/// (every row, of any kind), so that rows of kinds this machine does not know are merged too.
// CHOICE[C58]: `receive` runs on a copy that has not joined: taking in what arrives is the join's own work (seam 11).
pub fn receive(view: &dyn View, unit: &Unit, h: &Handed<'_>) -> Result<Taken, Refusal> {
    take(view, unit, h, Cuts::Moments(h.removed_through), None, None, &mut Vec::new())
}

/// [`receive`], for a machine whose Gate carries large bytes between machines (need G3; the
/// exchange in order: [`crate::bytes`]). A row that names uses and would stand here as it arrived
/// lands only with its bytes: while this machine lacks some, nothing of the unit is written, the
/// outcome is [`Outcome::Waiting`] and [`Received::lacking`] says which to gather; called again with
/// them gathered, the row lands and the steps that bind the bytes to it stand in the same change.
/// A row that arrives again as it stands here takes the uses it lacks the same way. A row that
/// replaces another ends the uses the arriving row does not name. `unit_bound` is the most bytes
/// this machine gathers for ONE unit, over all its uses: a unit that lacks more is refused with
/// `replica.large_bytes_over_the_bound`, which names the Setting, before a byte is asked.
/// [`receive`] itself, which is handed nothing of bytes, lands a row that names uses as before uses
/// were named, with none bound; it takes them here at the next exchange (the row held as it arrived).
pub fn receive_with_bytes(view: &dyn View, unit: &Unit, h: &Handed<'_>, bytes: &BytesHere<'_>, unit_bound: BytesBound<'_>) -> Result<Received, Refusal> {
    receive_with_all_bytes(view, unit, h, bytes, &BTreeMap::new(), unit_bound)
}

/// [`receive_with_bytes`], also handing the locally used large bytes of any `replica.version_beside`
/// keys so large bytes travel with versions beside (on both `Row` and `DeleteMark` units).
pub fn receive_with_all_bytes(
    view: &dyn View,
    unit: &Unit,
    h: &Handed<'_>,
    bytes: &BytesHere<'_>,
    used_beside: &BTreeMap<RowKey, Vec<BlobHash>>,
    unit_bound: BytesBound<'_>,
) -> Result<Received, Refusal> {
    let mut lacking = Vec::new();
    let taken = take(
        view,
        unit,
        h,
        Cuts::Moments(h.removed_through),
        Some(bytes),
        Some(used_beside),
        &mut lacking,
    )?;
    // The bytes of ONE unit: what is lacking and what is gathered (each part staged as it is whole).
    // Past the bound the unit is refused before a byte is asked; the sum is of the lengths the far
    // side stated, and nothing is sized by them or by their count.
    let in_all = lacking.iter().map(|u| u.len).chain(bytes.gathered.iter().map(|g| g.len())).fold(0u64, u64::saturating_add);
    if in_all > unit_bound.max_bytes {
        return Err(over_the_bound(in_all, unit_bound));
    }
    Ok(Received { taken, lacking })
}

/// [`receive`], with RP-13's cut for each removed machine given by the Gate in either form
/// ([`RemovalCut`]): the Gate holds the log's ancestry and can hand the point the remover saw as
/// a verdict, where [`Handed::removed_through`] can only say a moment. `h.removed_through` is not
/// read; a removed machine missing from `cuts` is believed in everything, as in [`receive`].
pub fn receive_with_cuts(view: &dyn View, unit: &Unit, h: &Handed<'_>, cuts: &BTreeMap<MachineId, RemovalCut>) -> Result<Taken, Refusal> {
    take(view, unit, h, Cuts::Given(cuts), None, None, &mut Vec::new())
}

fn take(
    view: &dyn View,
    unit: &Unit,
    h: &Handed<'_>,
    cuts: Cuts<'_>,
    bytes: Option<&BytesHere<'_>>,
    used_beside: Option<&BTreeMap<RowKey, Vec<BlobHash>>>,
    lacking: &mut Vec<CarriedUse>,
) -> Result<Taken, Refusal> {
    match unit {
        Unit::Row(c) => take_row(view, c, h, cuts, bytes, used_beside, lacking),
        Unit::Act(act) => take_act(view, act),
        Unit::DeleteMark(m) => take_mark(view, m, false, h, cuts, bytes, used_beside, lacking),
        Unit::EraseMark(m) => take_mark(view, m, true, h, cuts, bytes, used_beside, lacking),
        Unit::Catalogue(c) => take_catalogue(view, c, h),
    }
}

// ---------------------------------------------------------------------------------------------
// An ordinary row
// ---------------------------------------------------------------------------------------------

/// The arriving row's large bytes bound to it where it stands here as it arrived (it landed, or it
/// is the row held already): [`bind`]'s steps after the row's own. `Err`: the uses that are lacking.
fn with_bytes(mut taken: Taken, c: &CarriedRow, held: Option<&Row>, bytes: Option<&BytesHere<'_>>) -> Result<Taken, Vec<CarriedUse>> {
    let landed = taken.carried.iter().any(|op| matches!(op, Op::Put { key, row } if *key == c.key && *row == c.row));
    if !landed && held != Some(&c.row) {
        return Ok(taken);
    }
    let steps = bind(c, held, landed && held.is_some(), bytes)?;
    if !steps.is_empty() && !landed {
        taken.batch = taken.batch.expect(c.key.clone(), Expected::Version(c.row.version()));
    }
    taken.carried.extend(steps);
    Ok(taken)
}

/// The unit waits for its row's large bytes: nothing of it is written.
fn waits_for_bytes(lacks: Vec<CarriedUse>, lacking: &mut Vec<CarriedUse>) -> Result<Taken, Refusal> {
    ARRIVAL_LIFE.go(AS::Arrives, AM::TakeIn, AS::Waiting)?;
    lacking.extend(lacks);
    Ok(Taken { outcome: Outcome::Waiting, ..Taken::unchanged() })
}

fn take_row(
    view: &dyn View,
    c: &CarriedRow,
    h: &Handed<'_>,
    cuts: Cuts<'_>,
    bytes: Option<&BytesHere<'_>>,
    used_beside: Option<&BTreeMap<RowKey, Vec<BlobHash>>>,
    lacking: &mut Vec<CarriedUse>,
) -> Result<Taken, Refusal> {
    if !c.digest_holds() {
        return set_aside(view, &c.key, &c.row, words::DIGEST_MISMATCH);
    }
    // A mark or an act sent as a plain row takes the path of its own unit.
    if (c.key.table == TABLE_MARK || c.key.table == TABLE_DELETE_MARK)
        && AnyMark::read(&c.row, &c.key.table).is_some_and(|m| m.keeps_out())
    {
        let m = MarkUnit::new(c.key.clone(), c.row.clone());
        let erase = AnyMark::read(&c.row, &c.key.table).is_some_and(|m| m.is_erase());
        return take_mark(view, &m, erase, h, cuts, bytes, used_beside, lacking);
    }
    if c.key.table == TABLE_ACT {
        return match core_vault::log::read_act(&c.row) {
            Some(act) => take_act(view, &act),
            None => set_aside(view, &c.key, &c.row, words::UNIT_UNREADABLE),
        };
    }
    // A lineage lands only beside its row ([`may_ride`]): as a unit's own row it would land by the
    // later stamp over a lineage sealed here, and the row would read as not sealed again.
    if c.key.table == TABLE_LINEAGE {
        return refuse(words::NOT_ITS_LINEAGE, "a lineage arrives beside its row, never as a unit's own row");
    }
    // A holders list lands only beside its row, in that row's unit: alone it would say who reads a row that is not
    // here, or change the list of one that is with no row of it. An older peer that sends a list alone has it
    // refused here, and the row's next unit brings it.
    if c.key.table == TABLE_HOLDERS {
        return refuse(words::NOT_ITS_HOLDERS, "a holders list arrives beside its row, never as a unit's own row");
    }
    if is_versions_beside_table(&c.key.table) {
        return refuse(
            words::NOT_ITS_VERSION_BESIDE,
            "versions_seen and version_beside arrive beside their row (or delete mark), never as a unit's own row",
        );
    }
    let local = match may_land(view, &c.key, Some(&c.row), h) {
        Ok(batch) => batch,
        Err(r) => return refuse(r.word, r.why),
    };
    let kind = h.kinds.get(&c.row.kind);
    if let Some(k) = kind
        && k.table != c.key.table
    {
        return set_aside(view, &c.key, &c.row, words::WRONG_TABLE);
    }
    // A row of a held kind lands with or without its list, so no unit is refused at every exchange. The sender
    // carries the list it holds beside the row, every time (`behind`'s units). With no list here the row is held by no
    // member, the Owner alone (Memory's `on_the_way` reads the kind by `View::kind_of`; a kind folded later is judged
    // so too), never open; the next exchange brings the sender's list. A sender that holds none holds the row the
    // same way, so the two machines come to one state.
    if local_authority(h.kinds, &c.key.table, Some(&c.row.kind)) {
        return refuse(words::LOCAL_AUTHORITY, "a row of local authority is never replaced by a peer");
    }
    // A redaction mark travels as a row (it keeps nothing out); like every mark it sits at the
    // whole of its row's world and is carried by world.
    if let Err((word, why)) = may_carry(&c.row.place, &c.row.stamp, h, cuts, is_mark_table(&c.key)) {
        return refuse(word, why);
    }
    // A machine's word about what it follows is written by that machine alone (third pass, 5a).
    if let Err((word, why)) = crate::holding::follows_written_by_its_machine(&c.key, &c.row) {
        return refuse(word, why);
    }
    // A peer cannot choose a different merge path for a hand-over, even before the
    // kind table arrives. Its signed steps decide progress, never a beside version.
    let rule = if c.key.table == crate::copies::rows::TABLE_HOME_HANDOVER {
        MergeRule::LaterStamp
    } else {
        rule_for(kind, &c.key.table, c.merge)
    };
    if rule == MergeRule::BothStand {
        // Erase still outranks forever; a delete mark enters the observed-remove BothStand join
        // so an unseen edit stands beside the delete and a settle can bring the row back.
        if let Err(r) = core_memory::admit_way_in(view, &c.key, WayIn::RestoreFromBackup) {
            ARRIVAL_LIFE.go(AS::Arrives, AM::TakeIn, AS::Refused)?;
            return Err(r);
        }
        for (k, r) in &c.with {
            if let Err(r) = may_ride(view, c, k, r, h, cuts) {
                ARRIVAL_LIFE.go(AS::Arrives, AM::TakeIn, AS::Refused)?;
                return Err(r);
            }
        }
        return take_both_stand_row(view, c, kind, h, cuts, bytes, used_beside, lacking);
    }
    // Every arriving row, a vector entry included, passes Memory's `admit_way_in` (ME-4, ME-8).
    if let Err(r) = keeps_out(view, &c.key, &c.row.stamp) {
        ARRIVAL_LIFE.go(AS::Arrives, AM::TakeIn, AS::Refused)?;
        return Err(r);
    }
    // A thin index entry is kept out whenever its target row is deleted or erased (RP-3, RP-4),
    // and is never kept beside a locally held target row (the full row is the sole authority).
    if c.key.table == crate::TABLE_THIN_INDEX {
        let Some(target) = crate::thin_index::target_of_thin_index_key(&c.key) else {
            return set_aside(view, &c.key, &c.row, words::UNIT_UNREADABLE);
        };
        if let Err(r) = keeps_out(view, &target, &c.row.stamp) {
            ARRIVAL_LIFE.go(AS::Arrives, AM::TakeIn, AS::Refused)?;
            return Err(r);
        }
        if view.get(&target).is_some() {
            let mut taken = Taken::unchanged();
            if let Some(stale) = view.get(&c.key) {
                taken.batch = taken
                    .batch
                    .expect(c.key.clone(), Expected::Version(stale.version()))
                    .delete(c.key.clone());
            }
            let to = if taken.is_empty() { AS::Unchanged } else { AS::Applied };
            ARRIVAL_LIFE.go(AS::Arrives, AM::TakeIn, to)?;
            taken.outcome = if to == AS::Applied { Outcome::Applied } else { Outcome::Unchanged };
            return Ok(taken);
        }
    }
    for (k, r) in &c.with {
        if let Err(r) = may_ride(view, c, k, r, h, cuts) {
            ARRIVAL_LIFE.go(AS::Arrives, AM::TakeIn, AS::Refused)?;
            return Err(r);
        }
    }
    let mut taken = Taken { batch: local, ..Taken::unchanged() };
    let mut landed = false;
    let mut standing = Stands::Arriving;
    let held = view.get(&c.key);
    match &held {
        None => {
            taken.batch = taken.batch.expect(c.key.clone(), Expected::Absent);
            taken.carried.push(Op::Put { key: c.key.clone(), row: c.row.clone() });
            landed = true;
        }
        Some(held) => match merge_arrival(rule, &c.key, held, &c.row) {
            Ok(Merged::Keep) => standing = Stands::of(held, &c.row, held),
            Ok(Merged::Take(row)) => {
                standing = Stands::of(&row, &c.row, held);
                taken.batch = taken.batch.expect(c.key.clone(), Expected::Version(held.version()));
                taken.carried.push(Op::Put { key: c.key.clone(), row });
                landed = true;
            }
            Ok(Merged::SetAside { stands, aside }) => {
                ARRIVAL_LIFE.go(AS::Arrives, AM::TakeIn, AS::SetAside)?;
                taken.outcome = Outcome::SetAside;
                taken.batch = put_content_aside(view, taken.batch, &c.key, &aside);
                let standing = Stands::of(&stands, &c.row, held);
                if stands != *held {
                    taken.batch = taken.batch.expect(c.key.clone(), Expected::Version(held.version()));
                    taken.carried.push(Op::Put { key: c.key.clone(), row: stands });
                    landed = true;
                }
                let taken = match with_bytes(taken, c, Some(held), bytes) {
                    Ok(taken) => taken,
                    Err(lacks) => return waits_for_bytes(lacks, lacking),
                };
                let (taken, lineage_changed) = take_companions(view, taken, c, kind, standing, cuts)?;
                let taken = drop_stale_thin_index(view, taken, &c.key);
                let taken = with_vector_node(taken, &c.key, Some(held), landed, h);
                return Ok(with_index(view, taken, kind, &c.key, landed || lineage_changed, h));
            }
            // Two copies that do not merge by their own rule (a roster whose roles differ):
            // the arrival is set aside, the held row stays (RP-10).
            Err(r) => return set_aside(view, &c.key, &c.row, r.word),
        },
    }
    taken = match with_bytes(taken, c, held.as_ref(), bytes) {
        Ok(taken) => taken,
        Err(lacks) => return waits_for_bytes(lacks, lacking),
    };
    let (mut taken, lineage_changed) = take_companions(view, taken, c, kind, standing, cuts)?;
    if landed && c.key.table == TABLE_ERASE_CONFIRMATION
        && let Some(conf) = c.row.read_in_form::<EraseConfirmation>().ok()
    {
        taken.then.push(Then::ConfirmErase { asked: conf.asked, machine: conf.machine });
    }
    // A redaction that arrives seals what was derived HERE from the redacted row, by Memory's own
    // move (R5, ME-13): the sender's seals do not name rows derived on this machine. Also where a
    // stronger mark stands here and the redaction mark does not land (a delete does not follow
    // lineage). An exact repeat of the mark held is not asked again.
    if c.key.table == TABLE_MARK
        && held.as_ref() != Some(&c.row)
        && matches!(AnyMark::read(&c.row, &c.key.table), Some(AnyMark::Memory(Mark::Redacted { .. })))
    {
        match redaction_arrived(view, &c.key, &c.row, MarkLanding::ByCaller) {
            Ok(arrived) => taken.batch = taken.batch.and(arrived.batch),
            Err(r) => return refuse(r.word, r.why),
        }
    }
    let mut taken = drop_stale_thin_index(view, taken, &c.key);
    let to = if taken.is_empty() { AS::Unchanged } else { AS::Applied };
    ARRIVAL_LIFE.go(AS::Arrives, AM::TakeIn, to)?;
    taken.outcome = if to == AS::Applied { Outcome::Applied } else { Outcome::Unchanged };
    let taken = with_vector_node(taken, &c.key, held.as_ref(), landed, h);
    Ok(with_index(view, taken, kind, &c.key, landed || lineage_changed, h))
}

/// Removes any stale `replica.thin_index` row when a full `memory.entity` row lands or stands here.
fn drop_stale_thin_index(view: &dyn View, mut taken: Taken, key: &RowKey) -> Taken {
    if key.table == TABLE_ENTITY {
        let idx = crate::thin_index::thin_index_key(key);
        if let Some(stale) = view.get(&idx) {
            taken.batch = taken
                .batch
                .expect(idx.clone(), Expected::Version(stale.version()))
                .delete(idx);
        }
    }
    taken
}

/// A vector entry that lands takes the node of the vector held before it out of the graph of that
/// vector's space, and owes the fill that links the node of the one that arrived (Memory's move for
/// an arrived vector, `index::vector_arrived_over`, on values: `held` is the row held before the
/// landing). Without it an arrived vector of another space leaves its old node in the graph and its
/// new one unlinked. A machine that keeps no index has no graph.
fn with_vector_node(mut taken: Taken, key: &RowKey, held: Option<&Row>, landed: bool, h: &Handed<'_>) -> Taken {
    if landed && key.table == index::TABLE_VECTOR && keeps_index(h.kinds) {
        let held_space = held.and_then(|r| r.body::<index::VectorEntry>()).map(|v| v.space);
        taken.batch = taken.batch.and(index::vector_arrived_over(&key.key, held_space));
    }
    taken
}

/// The one door every path that lands an arriving row passes (a row, a row that travels with it, a
/// catalogue row) and every mark that would remove one (`row` none): a roster (a room's, a private
/// thread's) is made on every machine from counted acts, by Scope's signed fold, so a roster row
/// that arrives is neither installed nor merged, and no peer's mark removes one; a record of a
/// hand-over lands only as a later state of the one held, each step proved by its signed word
/// ([`crate::copies::arriving_handover_holds`]), and no peer's mark removes one either.
/// Returns the local writes that must commit alongside the carried row.
fn may_land(
    view: &dyn View,
    key: &RowKey,
    row: Option<&Row>,
    h: &Handed<'_>,
) -> Result<Batch, Refusal> {
    if roster_made_here(&key.table) {
        return Err(Refusal::new(words::LOCAL_AUTHORITY, "a roster is made here from counted acts, never taken from a row that arrives"));
    }
    if key.table == crate::copies::rows::TABLE_HOME_HANDOVER {
        let row = row.ok_or_else(|| {
            Refusal::new(words::LOCAL_AUTHORITY, "a hand-over is never removed by a peer's mark")
        })?;
        if row.kind != crate::copies::rows::KIND_HOME_HANDOVER {
            return Err(Refusal::new(words::WRONG_TABLE, "not a hand-over record"));
        }
        let record = crate::copies::arriving_handover_holds(
            key, row, view.get(key).as_ref(), h.machines,
        )?;
        return record.arrival_term(view, h.machines, h.at);
    }
    Ok(Batch::new())
}

/// A table of rosters (a room's, a private thread's): each machine makes its rows from counted acts,
/// by Scope's signed fold, so no row of it is taken from a peer, and the compare of two copies
/// leaves it out (the one list both read).
pub(crate) fn roster_made_here(table: &Name) -> bool {
    *table == core_scope::TABLE_ROOM || *table == core_scope::TABLE_THREAD
}

/// How an arriving row meets the row held under its key, on every path: a record of a hand-over
/// never goes back (card T26), any other row by its kind's rule.
fn merge_arrival(rule: MergeRule, key: &RowKey, held: &Row, arriving: &Row) -> Result<Merged, Refusal> {
    crate::copies::handover_that_stands(key, held, arriving).map_or_else(|| merge_rows(rule, key, held, arriving), Ok)
}

/// A delete or an erase mark here keeps the row out, whatever arrives later (RP-3, ME-4); a delete
/// mark of Replica's that is ordered by stamps keeps out a row stamped at or before it, and a row
/// written again after it lands (`stamp`: the arriving row's).
fn keeps_out(view: &dyn View, key: &RowKey, stamp: &Stamp) -> Result<(), Refusal> {
    kept_out_here(view, key, stamp, WayIn::Arrival)
}

/// True when `key` and `row` are the lineage of the unit's own row, at that row's place (where
/// Memory writes it): the one row that rides beside a row ([`CarriedRow::with`]), on every way in
/// that reads a unit.
pub(crate) fn is_lineage_of(own: &CarriedRow, key: &RowKey, row: &Row) -> bool {
    *key == lineage_key(&own.key) && row.kind == KIND_LINEAGE && row.place == own.row.place && row.read::<Lineage>().is_some()
}

/// True when `key` and `row` are a holders list that rides beside the unit's own row, as Memory writes it: the list
/// of that row, or of a row on its way to a reader ([`list_rides_for`]). A list is never a unit of its own.
pub(crate) fn is_holders_of(own: &CarriedRow, key: &RowKey, row: &Row) -> bool {
    list_rides_for(own, key).is_some() && row.kind == KIND_HOLDERS && row.body::<Holders>().is_some()
}

/// The row a holders list at `key` beside the unit's own row is about: that row itself, a claim's subject entity, or
/// a source of the lineage that rides beside it (Memory's `on_the_way`: a row about a held row, or written from one,
/// is held where that row is). `None` for a list about any other row.
fn list_rides_for(own: &CarriedRow, key: &RowKey) -> Option<RowKey> {
    let about = core_memory::row_of_holders_key(key)?;
    let subject = core_rows::memory::claim_of_key(&own.key).map(|(entity, _)| core_memory::entity_key(entity));
    let mut sources = own.with.iter().filter(|(k, r)| is_lineage_of(own, k, r)).filter_map(|(_, r)| r.read::<Lineage>()).flat_map(|l| l.sources.into_keys());
    (about == own.key || subject.as_ref() == Some(&about) || sources.any(|source| source == about)).then_some(about)
}

pub(crate) fn is_versions_seen_of(target: &RowKey, key: &RowKey, row: &Row) -> bool {
    *key == seen_key(target) && row.kind == KIND_VERSIONS_SEEN && row.read_in_form::<VersionsSeen>().is_ok()
}

pub(crate) fn is_version_beside_of(target: &RowKey, key: &RowKey, row: &Row) -> bool {
    let Some((t, vid)) = parse_version_beside_key(key) else { return false };
    t == *target
        && row.kind == KIND_VERSION_BESIDE
        && row.read_in_form::<VersionBeside>().is_ok_and(|vb| {
            vb.key == *target
                && VersionId::of_row(&vb.row) == vid
                && row.place == vb.row.place
                && row.readers == vb.row.readers
                && row.stamp == vb.row.stamp
        })
}

pub(crate) fn is_lineage_of_beside(with: &[(RowKey, Row)], target: &RowKey, key: &RowKey, row: &Row) -> bool {
    let Some(about) = core_memory::row_of_lineage_key(key) else { return false };
    parse_version_beside_key(&about).is_some_and(|(t, _)| t == *target)
        && with.iter().any(|(vk, vr)| *vk == about && row.place == vr.place)
        && row.kind == KIND_LINEAGE
        && row.read::<Lineage>().is_some()
}

pub(crate) fn is_holders_of_beside(with: &[(RowKey, Row)], target: &RowKey, key: &RowKey, row: &Row) -> bool {
    let Some(about) = core_memory::row_of_holders_key(key) else { return false };
    if row.kind != KIND_HOLDERS || row.body::<Holders>().is_none() {
        return false;
    }
    if parse_version_beside_key(&about).is_some_and(|(t, _)| t == *target)
        && with.iter().any(|(vk, _)| *vk == about)
    {
        return true;
    }
    with.iter().any(|(lk, lr)| {
        is_lineage_of_beside(with, target, lk, lr)
            && lr.read::<Lineage>().is_some_and(|l| l.sources.contains_key(&about))
    })
}

/// True for a row that may ride beside the unit's own row: its lineage, its holders list,
/// or (for a `BothStand` row) its `versions_seen`, `version_beside` rows, and their lineage/holders.
pub(crate) fn rides_beside(own: &CarriedRow, key: &RowKey, row: &Row) -> bool {
    is_lineage_of(own, key, row)
        || is_holders_of(own, key, row)
        || is_versions_seen_of(&own.key, key, row)
        || is_version_beside_of(&own.key, key, row)
        || is_lineage_of_beside(&own.with, &own.key, key, row)
        || is_holders_of_beside(&own.with, &own.key, key, row)
}

/// True for a row that may ride beside a `BothStand` delete mark.
pub(crate) fn rides_beside_mark(m: &MarkUnit, marked: &RowKey, key: &RowKey, row: &Row) -> bool {
    is_versions_seen_of(marked, key, row)
        || is_version_beside_of(marked, key, row)
        || is_lineage_of_beside(&m.with, marked, key, row)
        || is_holders_of_beside(&m.with, marked, key, row)
}

/// THE ONE JUDGE of a holders list that arrives beside its row: it is taken only as Memory's move makes it. Memory
/// writes a list at a held row's birth, in the row's own batch (`with_holders_at_birth`: the writer alone, at the
/// row's place), and changes it only by a person's erase (`holders_without`). So a list is refused by word
/// ([`words::HOLDERS_NOT_AS_MEMORY_MADE`]) when it is not at its row's key or place, when the row's kind HERE
/// (`kind`, `None` for a kind this machine does not know yet) is not held, when it names any holder but the person
/// who wrote it (its stamp's actor) or, beside the row's birth write (one act), another than the row's writer, or
/// when the row that stands is ONE write on both sides (or merged from both: `standing`, after the merge) and the list
/// is later than the one held here and differs from it by more than the persons an erase here took off (a list
/// beside a write that replaces the held one is that write's own; beside one that loses, it is not taken).
/// `here` is `None` on a fresh state, which replaces the part whole and holds no list to compare. A give that
/// changes a list (a later run) travels with its act and is judged there, not here.
pub(crate) fn holders_as_memory_made(here: Option<(&dyn View, Stands)>, own: &CarriedRow, kind: Option<&KindDecl>, key: &RowKey, row: &Row) -> Result<(), Refusal> {
    let refused = |why: &str| Err(Refusal::new(words::HOLDERS_NOT_AS_MEMORY_MADE, why.to_string()));
    let Some(list) = row.body::<Holders>().filter(|_| is_holders_of(own, key, row)) else { return refused("a holders list rides beside its own row, at that row's key") };
    // The list of a row on the way (a claim's subject, a source) names its own writer alone; it is taken only while
    // that row is not here ([`take_holders`]), so its place and kind are judged with that row's own unit.
    if list_rides_for(own, key).as_ref() != Some(&own.key) {
        return match list.named.iter().all(|holder| *holder == Holder::Person(row.stamp.who)) {
            true => Ok(()),
            false => refused("a holders list names its row's writer alone"),
        };
    }
    if row.place != own.row.place {
        return refused("a holders list stands at its row's place");
    }
    if kind.is_some_and(|k| k.readers != ReaderRule::Holders) {
        return refused("a holders list rides beside a row of a held kind only");
    }
    let born_together = own.row.stamp.basis == row.stamp.basis;
    if list.named.iter().any(|holder| *holder != Holder::Person(row.stamp.who) || (born_together && *holder != Holder::Person(own.row.stamp.who))) {
        return refused("a holders list names its row's writer alone");
    }
    let Some((view, Stands::Same | Stands::Both)) = here else { return Ok(()) };
    let Some(held) = view.get(key) else { return Ok(()) };
    // Both lists are read without the persons an erase here took off: a list held here that still names one (its
    // erase ran where the person's row was not held) gives way to the peer's list without them, so both sides come
    // to the same list whichever side cleared it first.
    let changed = held.body::<Holders>().map_or(true, |here| without_the_erased(view, &list) != without_the_erased(view, &here));
    if changed && crate::merge::later(&held, row) == std::cmp::Ordering::Less {
        return refused("a later holders list differs from the one held here by more than a person erased here");
    }
    Ok(())
}

/// The checks of a row that rides beside a unit's own row, before anything of the unit is written:
/// the door ([`may_land`]); it is that row's lineage, at that row's place, or that row's holders
/// list, and nothing else, so no unit writes another table of this machine beside its own row; and
/// what a mark here keeps out.
/// The two Grants were asked for that place with the unit's own row ([`may_carry`]); a mark sent as
/// a row is asked by its world only and has no lineage, so nothing rides beside one. The removal
/// cut refuses nothing here: a lineage whose writer is not believed leaves its row to land, and
/// [`take_companion`] says what becomes of it. It reaches no table but Memory's lineage.
fn may_ride(view: &dyn View, c: &CarriedRow, key: &RowKey, row: &Row, h: &Handed<'_>, cuts: Cuts<'_>) -> Result<(), Refusal> {
    may_land(view, key, Some(row), h)?;
    if is_mark_table(&c.key) || !rides_beside(c, key, row) {
        let word = if is_versions_beside_table(&key.table) {
            words::NOT_ITS_VERSION_BESIDE
        } else {
            words::NOT_ITS_LINEAGE
        };
        return Err(Refusal::new(
            word,
            format!("a row of {} rides beside a row; only the row's own companions do", key.table),
        ));
    }
    if key.table == TABLE_VERSIONS_SEEN {
        return Ok(());
    }
    if key.table == TABLE_VERSION_BESIDE {
        let Ok(vb) = row.read_in_form::<VersionBeside>() else {
            return Err(Refusal::new(
                words::NOT_ITS_VERSION_BESIDE,
                "version_beside companion does not read",
            ));
        };
        if let Some(k) = h.kinds.get(&vb.row.kind)
            && k.table != c.key.table
        {
            return Err(Refusal::new(
                words::WRONG_TABLE,
                "a version_beside row does not match its declared table",
            ));
        }
        if let Err((word, why)) = may_carry(&vb.row.place, &vb.row.stamp, h, cuts, false) {
            return Err(Refusal::new(word, why));
        }
        return Ok(());
    }
    if is_lineage_of_beside(&c.with, &c.key, key, row) || is_holders_of_beside(&c.with, &c.key, key, row) {
        return Ok(());
    }
    if rule_for(h.kinds.get(&c.row.kind), &c.key.table, c.merge) == MergeRule::BothStand {
        return core_memory::admit_way_in(view, key, WayIn::RestoreFromBackup);
    }
    keeps_out(view, key, &row.stamp)
}

fn may_ride_mark(view: &dyn View, m: &MarkUnit, marked: &RowKey, key: &RowKey, row: &Row, h: &Handed<'_>, cuts: Cuts<'_>) -> Result<(), Refusal> {
    may_land(view, key, Some(row), h)?;
    if !rides_beside_mark(m, marked, key, row) {
        return Err(Refusal::new(
            words::NOT_ITS_VERSION_BESIDE,
            format!("a row of {} may not ride beside this delete mark", key.table),
        ));
    }
    if key.table == TABLE_VERSION_BESIDE {
        let Ok(vb) = row.read_in_form::<VersionBeside>() else {
            return Err(Refusal::new(
                words::NOT_ITS_VERSION_BESIDE,
                "version_beside companion does not read",
            ));
        };
        if let Some(k) = h.kinds.get(&vb.row.kind)
            && k.table != marked.table
        {
            return Err(Refusal::new(
                words::WRONG_TABLE,
                "a version_beside row does not match its declared table",
            ));
        }
        if let Err((word, why)) = may_carry(&vb.row.place, &vb.row.stamp, h, cuts, false) {
            return Err(Refusal::new(word, why));
        }
    }
    Ok(())
}

/// Two lineages of one row joined where neither machine can say which reading is the later write's (a lineage
/// held sealed here, one write on both sides, a row merged from both): every source and direct source of either
/// stays; a source both read stands at the HIGHER of the two levels where both saw it at one place, and is unknown
/// where they did not or where either reading is unknown; the stronger seal stands. Stricter than Memory's
/// `Lineage::join`, which keeps the later write's place: here no place stands for both, so once the Owner opens a
/// seal no reader is admitted whom either reading refused. The held reading's moment is kept.
fn grown(mut held: Lineage, arriving: Lineage) -> Lineage {
    held.written_from.extend(arriving.written_from);
    for (key, read) in arriving.sources {
        let now = held.sources.entry(key).or_insert(read);
        *now = match (*now, read) {
            (SourceMark::Seen { place, written, level }, SourceMark::Seen { place: there, level: other, .. }) if place == there => SourceMark::Seen { place, written, level: level.max(other) },
            _ => SourceMark::Unknown,
        };
    }
    held.sealed = held.sealed.max(arriving.sealed);
    held
}

/// Which write the row that stands after a unit is: what decides the lineage beside it, on every path of a
/// unit's row (landed, kept, merged, set aside).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stands {
    /// The unit's row, as it came.
    Arriving,
    /// The row held here, another write's than the unit's.
    Held,
    /// The row held here, which is the unit's own write (one row on both sides).
    Same,
    /// A row merged from both writes.
    Both,
}

impl Stands {
    /// Which write `stands` is, beside the unit's row `arriving` and the row `held` here before it.
    fn of(stands: &Row, arriving: &Row, held: &Row) -> Stands {
        match (stands == arriving, stands == held) {
            (true, true) => Stands::Same,
            (true, false) => Stands::Arriving,
            (false, true) => Stands::Held,
            (false, false) => Stands::Both,
        }
    }
}

/// Every row that rides beside a unit's own row ([`take_companion`]), and whether any of them changes what is
/// held (its row's index entries then follow).
fn take_companions(view: &dyn View, mut taken: Taken, c: &CarriedRow, kind: Option<&KindDecl>, standing: Stands, cuts: Cuts<'_>) -> Result<(Taken, bool), Refusal> {
    let hkey = core_memory::holders_key(&c.key);
    let parent_opened = standing == Stands::Arriving
        && kind.is_some_and(|k| k.readers != ReaderRule::Holders)
        && c.row.readers.is_none()
        && !c.with.iter().any(|(k, _)| *k == hkey);
    let mut changed = false;
    for (k, r) in &c.with {
        let before = taken.carried.len() + taken.batch.wants.len();
        taken = if k.table == TABLE_HOLDERS {
            holders_as_memory_made(Some((view, standing)), c, kind, k, r)?;
            match list_rides_for(c, k) {
                Some(about) if about == c.key => take_holders(view, taken, k, r, standing),
                _ => take_list_on_the_way(view, taken, k, r),
            }
        } else {
            take_companion(view, taken, k, r, standing, parent_opened, cuts)
        };
        changed |= taken.carried.len() + taken.batch.wants.len() != before;
    }
    // An arriving row that replaces a held row with an open kind and no `readers` field
    // (opened on its peer by the Gate's open-held-row move) carries no holders list beside it:
    // drop any stale holders row standing here so both machines converge and reindex as shared.
    if parent_opened && let Some(stale) = view.get(&hkey) {
        taken.batch = taken
            .batch
            .expect(hkey.clone(), Expected::Version(stale.version()))
            .delete(hkey);
        changed = true;
    }
    Ok((taken, changed))
}

/// A row that travels with its row, after [`may_ride`]: its lineage. The lineage that stands beside a row is
/// decided by WHICH WRITE that row is (`standing`), never by the lineage's own stamp: Memory's put again that adds
/// nothing to a row's lineage writes the row under a new stamp and leaves the lineage under its older one (need
/// HEALTH-PUT-AGAIN), so the stamps of a row and of its lineage may cross. So a row never stands beside another
/// write's lineage alone, on every path:
/// - the held row stands and is another write's ([`Stands::Held`]): the lineage held (or none) stays as it is, and
///   nothing of the arriving one is written, sealed here or joined;
/// - the unit's row stands ([`Stands::Arriving`]): its lineage, sealed here where a source was erased, redacted or
///   dropped here (ME-7, `seal_arrival`); a lineage held unsealed was the replaced write's and goes, one held
///   SEALED is joined to it ([`grown`]), so the seal stays;
/// - one write on both sides ([`Stands::Same`]) or a row merged from both ([`Stands::Both`]): the two lineages
///   joined ([`grown`]), so nothing either machine knew of the words' sources is dropped.
/// A lineage that is NOT believed (a removed machine wrote it after the point its remover saw, RP-13) is sealed as
/// by a redaction, the seal the Owner opens; it changes nothing held while the unit's row did not land, and where it
/// did, the held readings stay, grown by what it carried (`Lineage::grown_by`). A lineage sealed or joined here is
/// this machine's own and is written in the batch; one taken as it came keeps its stamp. It reaches no table but
/// Memory's lineage, at the key the unit's own row names.
// TRIAL[replica-17]: the lineage travels inside its row's unit; a lineage sealed on arrival is written under this machine's stamp, so lineage rows may differ by machine (ME-7).
fn take_companion(view: &dyn View, mut taken: Taken, key: &RowKey, row: &Row, standing: Stands, parent_opened: bool, cuts: Cuts<'_>) -> Taken {
    // `may_ride` lets nothing through beside a row but a lineage that reads and a holders list (taken apart).
    let Some(carried) = row.read::<Lineage>() else { return taken };
    let believed = cuts.believes(&row.stamp);
    let held_row = view.get(key);
    let held = held_row.as_ref().and_then(|r| r.read::<Lineage>());
    if standing == Stands::Held || (standing == Stands::Same && !believed && held.is_some()) {
        return taken;
    }
    let mut here = seal_arrival(view, &carried);
    if !believed {
        here.sealed = here.sealed.max(Some(SealCause::SourceRedacted));
    }
    let (here, joined) = match held.clone() {
        None => (here, false),
        Some(held) if !believed => (held.grown_by(here), true),
        Some(held) if standing == Stands::Arriving && held.sealed.is_none() => (here, false),
        Some(held) => (grown(held, here), true),
    };
    let opens_named_only = parent_opened
        && believed
        && row.readers.is_none()
        && held_row
            .as_ref()
            .is_some_and(|h| h.readers.is_some() && core_memory::readers_only_named(h));
    let readers_changed = standing == Stands::Arriving
        && held_row.as_ref().is_some_and(|h| h.readers != row.readers)
        && (opens_named_only || row.readers.is_some());
    if held.as_ref() == Some(&here) && !readers_changed {
        return taken;
    }
    let keeps_held_floor = held_row.as_ref().is_some_and(|h| {
        h.readers.is_some()
            && !opens_named_only
            && core_rows::readers::Readers::meet_fields(h.readers.as_ref(), row.readers.as_ref())
                != row.readers
    });
    if here == carried && believed && !joined && !keeps_held_floor {
        taken.batch = taken.batch.expect(key.clone(), held_row.map_or(Expected::Absent, |h| Expected::Version(h.version())));
        taken.carried.push(Op::Put { key: key.clone(), row: row.clone() });
    } else {
        let readers = if opens_named_only {
            None
        } else {
            core_rows::readers::Readers::meet_fields(held_row.as_ref().and_then(|h| h.readers.as_ref()), row.readers.as_ref())
        };
        taken.batch = expect_as_now(taken.batch, view, key).put(Draft::of(key.clone(), row.kind.clone(), row.place, &here).with_readers(readers));
    }
    taken
}

/// The holders list beside its row, after its judge ([`holders_as_memory_made`]). The list that stands is the list
/// of the WRITE that stands (`standing`), as for the lineage ([`take_companion`]), never chosen by the list's own
/// stamp alone: the held row stays ([`Stands::Held`]): the held list stays; the unit's row replaces it
/// ([`Stands::Arriving`]): the carried list replaces the held one; one write on both sides or a row merged from both
/// ([`Stands::Same`], [`Stands::Both`]): the later of the two lists (which its judge let differ only by a person
/// erased here). A person whose erase stands HERE is left out of a list that arrives after the erase (the erase took
/// them off every list held here in its own commit; a list sent before it must not name them again), and that list
/// is written as this machine's own. It reaches no table but Memory's holders list, at the key the unit's own row
/// names.
fn take_holders(view: &dyn View, mut taken: Taken, key: &RowKey, row: &Row, standing: Stands) -> Taken {
    let Some(arrived) = row.body::<Holders>() else { return taken };
    if standing == Stands::Held {
        return taken;
    }
    let held = view.get(key);
    let keeps_held = match standing {
        Stands::Held => true,
        Stands::Arriving => false,
        Stands::Same | Stands::Both => held.as_ref().is_some_and(|held| crate::merge::later(held, row) != std::cmp::Ordering::Less),
    };
    if keeps_held && held.is_some() {
        return taken;
    }
    let carried = without_the_erased(view, &arrived);
    if held.as_ref().and_then(|held| held.body::<Holders>()).is_some_and(|here| here == carried) {
        return taken;
    }
    taken.batch = expect_as_now(taken.batch, view, key);
    if carried == arrived {
        taken.carried.push(Op::Put { key: key.clone(), row: row.clone() });
    } else {
        // The list rebuilt from the arriving one is a new draft: it keeps the meet of the readers of the list held here
        // and of the list that arrived, as `take_companion` does.
        let readers = core_rows::readers::Readers::meet_fields(held.as_ref().and_then(|h| h.readers.as_ref()), row.readers.as_ref());
        taken.batch = taken.batch.put(Draft::of(key.clone(), KIND_HOLDERS, row.place, &carried).with_readers(readers));
    }
    taken
}

/// The list of another row on a unit's row's way to a reader (a claim's subject, a source), after its judge: it
/// lands as it came only while that row and any list of it are not here, so a row about a held row, or written from
/// one, that lands first is held as that row is; once that row is here, its own unit decides its list.
fn take_list_on_the_way(view: &dyn View, mut taken: Taken, key: &RowKey, row: &Row) -> Taken {
    let Some(about) = core_memory::row_of_holders_key(key) else { return taken };
    if view.get(&about).is_some() || view.get(key).is_some() {
        return taken;
    }
    taken.batch = taken.batch.expect(key.clone(), Expected::Absent);
    taken.carried.push(Op::Put { key: key.clone(), row: row.clone() });
    taken
}

/// The list without every person whose erase stands here: the one reading of a list against this machine's erases
/// (an arriving list, the list it is judged against, a list a restore puts back).
pub(crate) fn without_the_erased(view: &dyn View, list: &Holders) -> Holders {
    Holders { named: list.named.iter().filter(|holder| !erased_here(view, holder)).cloned().collect() }
}

/// True for a person holder whose own row an erase here keeps out.
pub(crate) fn erased_here(view: &dyn View, holder: &Holder) -> bool {
    matches!(holder, Holder::Person(person) if matches!(core_memory::mark_of(view, &RowKey::by_id(TABLE_ENTITY, *person)), Some(Mark::Erased { .. })))
}

/// True when this machine keeps indexes: its table of kinds declares Memory's index kinds.
pub(crate) fn keeps_index(kinds: &Register<KindDecl>) -> bool {
    kinds.get(&index::TABLE_ROW).is_some()
}

/// True when a row of this kind and table has index entries to make: a kind that enters the shared index (Memory's
/// `enters_shared_index`: something indexed, not held), and an edit of an entity's document (its kind indexes
/// nothing, but its entity's entry holds its words; Memory judges that entity's kind when it makes the entry).
/// And an entity row of a held kind (row m3-resident-on-the-second-machine): Memory's write files it in its order
/// by time on the machine that writes it (row hole-list-index: `index_into`), a holder's list and find of its held
/// notes read that order, and a held note that arrived from the first machine was missing from both on the second.
pub(crate) fn owes_index(kind: Option<&KindDecl>, table: &Name) -> bool {
    kind.is_some_and(|k| core_memory::enters_shared_index(k) || (*table == TABLE_ENTITY && matches!(k.readers, ReaderRule::Holders)))
        || *table == TABLE_DOCUMENT
}

/// "markers for the indexes" (step 2, 4.4), done in the same commit where the batch can carry it:
/// one unit is one row with ONE index upkeep, and the row is carried with its own stamp, so its
/// entries are made here with Memory's `index_arrived` over the store as it stands after this
/// commit (the carried rows and this batch laid over the view). A row whose lineage was sealed
/// here loses its entries the same way. A machine that keeps no index makes none.
// TRIAL[replica-13]: the marker `replica.index_arrival` stays for a way in that lands many rows in one commit (a replacement): Memory's third pass gives `index_arrived_many` (one upkeep for many rows), but it needs the table of kinds, which the replacement's fixed signature does not take.
fn with_index(view: &dyn View, mut taken: Taken, kind: Option<&KindDecl>, key: &RowKey, touched: bool, h: &Handed<'_>) -> Taken {
    if !touched || !owes_index(kind, &key.table) || !keeps_index(h.kinds) {
        return taken;
    }
    let mut after = Pending::stand_in(view, h.this.0, h.at);
    after.take_ops(&taken.carried);
    after.take(taken.batch.clone());
    taken.batch = taken.batch.and(index_arrived(&after, key, h.kinds));
    taken
}

/// The marker of an arriving row whose entries a later commit makes (a way in of many rows).
pub(crate) fn index_marker(batch: Batch, key: &RowKey) -> Batch {
    batch.owe(WORK_INDEX_ARRIVAL, index::encode_row_key(key))
}

// ---------------------------------------------------------------------------------------------
// A signed act
// ---------------------------------------------------------------------------------------------

fn act_taken(appended: Appended, from: AS, by: AM) -> Result<Taken, Refusal> {
    let (to, outcome, then) = match &appended.arrival {
        Arrival::AlreadyInLog => (AS::Unchanged, Outcome::Unchanged, vec![]),
        Arrival::Framed => (AS::Applied, Outcome::Applied, vec![Then::Fold(appended.id)]),
        Arrival::HeldAside(_) | Arrival::StillHeld(_) => (AS::Waiting, Outcome::Waiting, vec![]),
        Arrival::SetAside(_) => (AS::Refused, Outcome::Refused, vec![]),
    };
    // A repeat of an act already in the log is the row "an exact repeat"; from a retry it is the
    // act that another arrival already framed.
    let to = if from == AS::Waiting && to == AS::Unchanged { AS::Applied } else { to };
    ARRIVAL_LIFE.go(from, by, to)?;
    Ok(Taken { outcome, carried: Vec::new(), batch: appended.batch, then })
}

/// A signed act: Vault's frame only. Who may sign what is the fold's (RP-5); the revocation of a
/// key or the removal of a machine destroys nothing by its arrival.
fn take_act(view: &dyn View, act: &SignedAct) -> Result<Taken, Refusal> {
    let appended = match may_take_in(view).and_then(|()| append(view, act)) {
        Ok(a) => a,
        Err(r) => {
            ARRIVAL_LIFE.go(AS::Arrives, AM::TakeIn, AS::Refused)?;
            return Err(r);
        }
    };
    act_taken(appended, AS::Arrives, AM::TakeIn)
}

/// A held act tried again from Vault's marker `vault.retry_held` ("what it needs arrives").
pub fn retry_held(view: &dyn View, id: &ActId) -> Result<Taken, Refusal> {
    let appended = retry(view, id)?;
    act_taken(appended, AS::Waiting, AM::NeedsArrive)
}

// ---------------------------------------------------------------------------------------------
// A delete mark, an erase mark
// ---------------------------------------------------------------------------------------------

fn take_mark(
    view: &dyn View,
    m: &MarkUnit,
    erase: bool,
    h: &Handed<'_>,
    cuts: Cuts<'_>,
    bytes: Option<&BytesHere<'_>>,
    used_beside: Option<&BTreeMap<RowKey, Vec<BlobHash>>>,
    lacking: &mut Vec<CarriedUse>,
) -> Result<Taken, Refusal> {
    if !m.digest_holds() {
        return set_aside(view, &m.key, &m.mark, words::DIGEST_MISMATCH);
    }
    if erase && !m.with.is_empty() {
        return refuse(words::NOT_ITS_VERSION_BESIDE, "an erase mark never carries versions beside");
    }
    let not_a_mark = || refuse(words::NOT_A_MARK, "the mark row is not a delete or an erase mark of a row");
    if m.key.table != TABLE_MARK && m.key.table != TABLE_DELETE_MARK {
        return not_a_mark();
    }
    let (Some(marked), Some(mark)) = (m.marked(), AnyMark::read(&m.mark, &m.key.table)) else { return not_a_mark() };
    if !mark.keeps_out() || mark.is_erase() != erase {
        return not_a_mark();
    }
    if let Err((word, why)) = may_carry(&m.mark.place, &m.mark.stamp, h, cuts, true) {
        return refuse(word, why);
    }
    if marked.table == core_secret::custody::TABLE_CUSTODY {
        return refuse(words::CUSTODY_NEEDS_ACT, "a secret's custody row is not revoked by a peer's marker alone");
    }
    if let Err(r) = may_land(view, &marked, None, h) {
        return refuse(r.word, r.why);
    }
    if marked.table == TABLE_ACT || h.protected.contains(&marked.table) {
        ARRIVAL_LIFE.go(AS::ProtectedMarkArrives, AM::RefuseMark, AS::Unchanged)?;
        return Ok(Taken {
            outcome: Outcome::KeptAsEvidence,
            carried: Vec::new(),
            batch: put_aside(view, Batch::new(), &m.key, &m.mark, words::ROW_PROTECTED),
            then: Vec::new(),
        });
    }
    let held_kind = view.get(&marked).map(|r| r.kind);
    if local_authority(h.kinds, &marked.table, held_kind.as_ref()) {
        return refuse(words::LOCAL_AUTHORITY, "a row of local authority is never removed by a peer");
    }
    // A mark names content. Replica's mark is made for no row of Memory's tables ([`crate::mark_delete`]): Memory
    // marks its content by its own move, and a side row of Memory's (a lineage, a mark, an index entry) goes only
    // with its row, so a peer's mark for one would take a lineage sealed here from under its row. No mark names a
    // row of a table only the core's own moves take out. Memory's mark for a side row is refused by Memory's own
    // move below, before anything is written.
    if (matches!(mark, AnyMark::Replica(_)) && is_memory_table(&marked.table)) || core_only_table(&marked.table).is_some() {
        return not_a_mark();
    }
    if h.under_hold.contains(&marked) {
        return refuse(words::PURGE_UNDER_HOLD, "the engine holds this row under a hold of its own; the purge waits until the hold ends");
    }
    // What the mark reaches on THIS machine besides the row it names: Memory's own move (third
    // pass; replica-18 gone): rows derived here from it, its parts written here, each with its
    // mark, under one index upkeep. A row under a hold makes the whole unit wait, as the row
    // itself would; a row that must stay refuses it (Memory's reach names only Memory's rows, so
    // this never meets one; the check stands for the day it would).
    let arrived = match &mark {
        AnyMark::Memory(_) => memory_mark_arrived(view, Some(h.kinds), &m.key, &m.mark)?,
        AnyMark::Replica(_) => None,
    };
    // TRIAL[replica-21]: a row of local authority derived here from the erased row is in this machine's reach and goes (Memory's rule of reach), though #7793 says a peer never removes such a row: the peer names only its own rows; this is the machine's own reach.
    let stays = |k: &RowKey| k.table == TABLE_ACT || k.table == core_secret::custody::TABLE_CUSTODY || h.protected.contains(&k.table);
    if let Some(a) = &arrived {
        let reached: Vec<&RowKey> = a.reach.iter().map(|r| &r.key).chain(a.sealed.iter()).collect();
        if reached.iter().any(|k| stays(k)) {
            return refuse(words::ROW_PROTECTED, "a row this mark reaches here is one the engine protects; the mark is not taken in");
        }
        if reached.iter().any(|k| h.under_hold.contains(*k)) {
            return refuse(words::PURGE_UNDER_HOLD, "a row this erase reaches here is under a hold of the engine's own; the purge waits until the hold ends");
        }
    }
    // Any delete mark (Replica's or Memory's) of a row whose erase stands here (or whose owning
    // entity or parent row was erased here) orders nothing: it must never land or write
    // `version_beside` / `versions_seen` back into a store that erased the row.
    if !erase
        && (matches!(core_memory::mark_of(view, &marked), Some(Mark::Erased { .. }))
            || core_memory::admit_way_in(view, &marked, WayIn::RestoreFromBackup).is_err())
    {
        ARRIVAL_LIFE.go(AS::Arrives, AM::TakeIn, AS::Unchanged)?;
        return Ok(Taken::unchanged());
    }
    // Observed-remove delete for BothStand kinds: hard delete still outranks (row stays deleted),
    // while any unseen edit on the receiving side is kept as a version beside the delete's mark.
    if !erase {
        let held_decl = held_kind.as_ref().and_then(|k| h.kinds.get(k));
        let mark_decl = match &mark {
            AnyMark::Memory(mem) => mem.kept_kind().and_then(|k| h.kinds.get(k)),
            AnyMark::Replica(_) => None,
        };
        let is_both_stand = held_decl
            .or(mark_decl)
            .is_some_and(|d| d.written_apart == core_rows::store::WrittenApart::BothStand)
            || !m.with.is_empty()
            || view.get(&seen_key(&marked)).is_some();
        if is_both_stand {
            for (k, r) in &m.with {
                if let Err(r) = may_ride_mark(view, m, &marked, k, r, h, cuts) {
                    ARRIVAL_LIFE.go(AS::Arrives, AM::TakeIn, AS::Refused)?;
                    return Err(r);
                }
            }
            return take_both_stand_delete_mark(
                view, m, &marked, &mark, arrived, h, cuts, bytes, used_beside, lacking,
            );
        }
    }
    let mut taken = Taken::unchanged();
    // The mark that stands here after the join: what it keeps out is judged on it, not on the unit's.
    let mut stands = m.mark.clone();
    match view.get(&m.key) {
        None => {
            taken.batch = taken.batch.expect(m.key.clone(), Expected::Absent);
            taken.carried.push(Op::Put { key: m.key.clone(), row: m.mark.clone() });
        }
        Some(held) => match merge_rows(MergeRule::StrongerMark, &m.key, &held, &m.mark)? {
            Merged::Take(row) => {
                taken.batch = taken.batch.expect(m.key.clone(), Expected::Version(held.version()));
                taken.carried.push(Op::Put { key: m.key.clone(), row: row.clone() });
                stands = row;
            }
            _ => stands = held,
        },
    }
    // The bytes go in the same commit as the mark (ME-3 on this machine: the mark lands with the
    // purge), with every index entry (ME-8), and so do the rows of this machine's own reach. A
    // machine that never held the row keeps the mark alone.
    let mut sweep_owed = h.sweep_owed;
    let mut thin_targets = vec![marked.clone()];
    match arrived {
        Some(a) => {
            thin_targets.extend(a.reach.iter().map(|r| r.key.clone()));
            sweep_owed |= owes_sweep_here(&a.batch);
            taken.batch = taken.batch.and(a.batch);
            if erase {
                taken.then.extend(a.retire.into_iter().map(Then::RetireKeys));
            }
        }
        // Replica's own mark: the row held at its key goes where the mark keeps it out. A row written
        // again after a mark ordered by stamps stands, whichever of the two arrived first.
        None if view.get(&marked).is_some_and(|held| !delete_mark_of(&stands).keeps_out(&held.stamp)) => {
            thin_targets.clear();
        }
        None => {
            let mut removal = Removal::new(view);
            removal.remove(&marked);
            taken.batch = taken.batch.and(removal.finish());
        }
    }
    if erase {
        let already: BTreeSet<RowKey> = taken
            .batch
            .wants
            .iter()
            .filter_map(|w| if let Want::Delete(k) = w { Some(k.clone()) } else { None })
            .collect();
        taken.batch = taken
            .batch
            .and(crate::versions_beside::erased_with(view, &thin_targets, &already));
    }
    for target in thin_targets {
        let idx = crate::thin_index::thin_index_key(&target);
        if let Some(held) = view.get(&idx) {
            taken.batch = taken
                .batch
                .expect(idx.clone(), Expected::Version(held.version()))
                .delete(idx);
        }
    }
    // The erase takes Replica's delete mark of its row with it, and those of the rows it reaches here, as at the commit
    // door of the machine that erased.
    let erases = crate::reach::puts_of(&taken.batch).chain([(&m.key, stands.body.as_slice())]);
    taken.batch = taken.batch.clone().and(crate::reach::delete_marks_erases_take(view, erases));
    // This machine's confirmation (memory-20): where bytes of the erase were taken out here, it
    // comes after this machine's sweep of its old carriers (Memory's `sweep_step` says
    // `confirm_here`; the Gate's tick then calls `crate::confirm_here`); where none were held,
    // there is nothing to sweep and it comes now. A restored copy that has not joined takes the
    // erase in (the join's own work) but never confirms it: its bytes came with an image, and its
    // word would count for a machine of the vault (RP-12, seam 11).
    let asked_here = matches!(&mark, AnyMark::Memory(Mark::Erased { case, .. }) if *case == marked);
    if erase && asked_here && !sweep_owed {
        taken.batch = taken.batch.and(confirm_here(view, &marked, h.this, h.at));
    }
    let to = if taken.is_empty() { AS::Unchanged } else { AS::Applied };
    ARRIVAL_LIFE.go(AS::Arrives, AM::TakeIn, to)?;
    taken.outcome = if to == AS::Applied { Outcome::Applied } else { Outcome::Unchanged };
    Ok(taken)
}

// ---------------------------------------------------------------------------------------------
// A catalogue row
// ---------------------------------------------------------------------------------------------

fn take_catalogue(view: &dyn View, c: &CatalogueUnit, h: &Handed<'_>) -> Result<Taken, Refusal> {
    if !c.digest_holds() {
        return refuse(words::CATALOGUE_DIGEST, "the declaration is not the one its digest pins");
    }
    if h.pins.get(&c.key).is_some_and(|pins| !(h.proves)(&c.key, &c.row, pins)) {
        return refuse(words::CATALOGUE_DIGEST, "the declaration is not one the install acts of its pack pin");
    }
    if !h.machines.is_in(&h.from) {
        return refuse(words::SENDER_REMOVED, "the sending machine is not in the vault");
    }
    if h.sender_carries.is_nothing() {
        return refuse(
            words::SENDER_MAY_NOT_CARRY,
            "the sending machine holds no standing Grant to carry rows",
        );
    }
    let local = match may_land(view, &c.key, Some(&c.row), h) {
        Ok(batch) => batch,
        Err(r) => return refuse(r.word, r.why),
    };
    // A catalogue unit is asked no Grant, no cut and no rule of a row: it lands only in the
    // catalogue's own table. At any other key it would land a row of that table by the later stamp
    // (a lineage over the one sealed here, a Grant, a Setting, a secret's custody).
    if h.catalogue_table != Some(&c.key.table) {
        return refuse(words::NOT_IN_THE_CATALOGUE, "a catalogue unit lands only at a key of the catalogue's table");
    }
    if let Err(r) = keeps_out(view, &c.key, &c.row.stamp) {
        ARRIVAL_LIFE.go(AS::Arrives, AM::TakeIn, AS::Refused)?;
        return Err(r);
    }
    let mut taken = Taken { batch: local, ..Taken::unchanged() };
    match view.get(&c.key) {
        None => {
            taken.batch = taken.batch.expect(c.key.clone(), Expected::Absent);
            taken.carried.push(Op::Put { key: c.key.clone(), row: c.row.clone() });
        }
        Some(held) => {
            if let Merged::Take(row) = merge_arrival(MergeRule::LaterStamp, &c.key, &held, &c.row)? {
                taken.batch = taken.batch.expect(c.key.clone(), Expected::Version(held.version()));
                taken.carried.push(Op::Put { key: c.key.clone(), row });
            }
        }
    }
    let to = if taken.is_empty() { AS::Unchanged } else { AS::Applied };
    ARRIVAL_LIFE.go(AS::Arrives, AM::TakeIn, to)?;
    if to == AS::Applied {
        taken.outcome = Outcome::Applied;
        taken.then.push(Then::RebuildTables);
    }
    Ok(taken)
}

// ---------------------------------------------------------------------------------------------
// What a person does with a unit set aside
// ---------------------------------------------------------------------------------------------

fn read_set_aside(view: &dyn View, key: &RowKey) -> Result<(Row, SetAsideBody), Refusal> {
    let row = view.get(key).filter(|_| key.table == TABLE_SET_ASIDE);
    let row = row.ok_or_else(|| Refusal::new(words::NOTHING_SET_ASIDE, "no unit is set aside under this key"))?;
    let body = row.read_in_form::<SetAsideBody>().ok().ok_or_else(|| Refusal::new(words::NOTHING_SET_ASIDE, "the set-aside row does not read"))?;
    Ok((row, body))
}

/// Re-links a unit set aside: it becomes the live row, with the stamp it carries, and the row it
/// replaces is set aside in its place, so that neither is lost (RP-10). The receipt that names
/// where it came from is the Gate's. A row deleted or erased here since it was set aside is not
/// brought back by a re-link either (RP-3 by every way in): the set-aside row stays for a drop.
pub fn relink(view: &dyn View, set_aside_key: &RowKey) -> Result<Taken, Refusal> {
    let (row, body) = read_set_aside(view, set_aside_key)?;
    // A relink has no Machine proof. A set-aside offer or decision must come back
    // through receive; it cannot replace a signed step or a local term directly.
    if body.key.table == crate::copies::rows::TABLE_HOME_HANDOVER
        || body.key.table == crate::copies::rows::TABLE_COMPARE_WITH_HOME
    {
        return Err(Refusal::new(words::LOCAL_AUTHORITY, "a Home proof cannot be relinked"));
    }
    keeps_out(view, &body.key, &body.row.stamp)?;
    ARRIVAL_LIFE.go(AS::SetAside, AM::Relink, AS::Applied)?;
    let mut batch = Batch::new().expect(set_aside_key.clone(), Expected::Version(row.version())).delete(set_aside_key.clone());
    batch = expect_as_now(batch, view, &body.key);
    if let Some(live) = view.get(&body.key) {
        batch = batch.put(set_aside_draft(&body.key, &live, words::RELINKED_OVER));
    }
    Ok(Taken { outcome: Outcome::Applied, carried: vec![Op::Put { key: body.key, row: body.row }], batch, then: Vec::new() })
}

/// Drops a unit set aside. The receipt that it was dropped is the Gate's.
pub fn drop_set_aside(view: &dyn View, set_aside_key: &RowKey) -> Result<Batch, Refusal> {
    let (row, _) = read_set_aside(view, set_aside_key)?;
    ARRIVAL_LIFE.go(AS::SetAside, AM::Drop, AS::Refused)?;
    Ok(Batch::new().expect(set_aside_key.clone(), Expected::Version(row.version())).delete(set_aside_key.clone()))
}

// ---------------------------------------------------------------------------------------------
// BothStand observed-remove row & delete mark landing
// ---------------------------------------------------------------------------------------------

fn arriving_state_from_row(c: &CarriedRow) -> KeyState {
    let mut state = KeyState::default();
    let main_id = VersionId::of_row(&c.row);
    state.record(main_id.machine, main_id.moment);
    state.versions.insert(main_id, c.row.clone());
    for (k, r) in &c.with {
        if k.table == TABLE_VERSION_BESIDE
            && let Ok(vb) = r.read_in_form::<VersionBeside>()
            && vb.key == c.key
        {
            let vid = VersionId::of_row(&vb.row);
            state.record(vid.machine, vid.moment);
            state.versions.insert(vid, vb.row);
        } else if k.table == TABLE_VERSIONS_SEEN
            && let Ok(vs) = r.read_in_form::<VersionsSeen>()
        {
            for (m, t) in vs.seen {
                state.record(m, t);
            }
            for d in vs.deletes {
                state.record(d.machine, d.moment);
                state.deletes.insert(d);
            }
        }
    }
    state
}

fn arriving_state_from_mark(m: &MarkUnit, marked: &RowKey) -> KeyState {
    let mut state = KeyState::default();
    let mut saw_seen = false;
    for (k, r) in &m.with {
        if k.table == TABLE_VERSION_BESIDE
            && let Ok(vb) = r.read_in_form::<VersionBeside>()
            && vb.key == *marked
        {
            let vid = VersionId::of_row(&vb.row);
            state.record(vid.machine, vid.moment);
            state.versions.insert(vid, vb.row);
        } else if k.table == TABLE_VERSIONS_SEEN
            && let Ok(vs) = r.read_in_form::<VersionsSeen>()
        {
            saw_seen = true;
            for (mach, t) in vs.seen {
                state.record(mach, t);
            }
            for d in vs.deletes {
                state.record(d.machine, d.moment);
                state.deletes.insert(d);
            }
        }
    }
    if !saw_seen {
        let did = VersionId::of_stamp(&m.mark.stamp);
        state.record(did.machine, did.moment);
        state.deletes.insert(did);
    }
    state
}

fn arriving_lineage_for<'a>(with: &'a [(RowKey, Row)], target: &RowKey, main_id: Option<VersionId>, vid: VersionId) -> Option<&'a Row> {
    let want_key = if main_id == Some(vid) {
        lineage_key(target)
    } else {
        lineage_key(&version_beside_key(target, vid))
    };
    with.iter().find(|(k, _)| *k == want_key).map(|(_, r)| r)
}

fn arriving_holders_for<'a>(with: &'a [(RowKey, Row)], target: &RowKey, main_id: Option<VersionId>, vid: VersionId) -> Option<&'a Row> {
    let want_key = if main_id == Some(vid) {
        holders_key(target)
    } else {
        holders_key(&version_beside_key(target, vid))
    };
    with.iter().find(|(k, _)| *k == want_key).map(|(_, r)| r)
}

fn arriving_uses_for<'a>(
    main_id: Option<VersionId>,
    main_uses: &'a [CarriedUse],
    beside_uses: &'a [(RowKey, Vec<CarriedUse>)],
    target: &RowKey,
    vid: VersionId,
) -> &'a [CarriedUse] {
    if main_id == Some(vid) {
        return main_uses;
    }
    let vb_key = version_beside_key(target, vid);
    beside_uses
        .iter()
        .find(|(k, _)| *k == vb_key)
        .map_or(&[], |(_, u)| u.as_slice())
}

fn version_standing(local_src: Option<&RowKey>, in_arriving: bool) -> Stands {
    if local_src.is_some() && in_arriving {
        Stands::Same
    } else if local_src.is_some() {
        Stands::Held
    } else {
        Stands::Arriving
    }
}

fn check_same_write_holders(
    view: &dyn View,
    existing_key: &RowKey,
    arriving_row: &Row,
) -> Result<(), Refusal> {
    let Some(held) = view.get(existing_key) else {
        return Ok(());
    };
    let Some(list) = arriving_row.body::<Holders>() else {
        return Err(Refusal::new(
            words::HOLDERS_NOT_AS_MEMORY_MADE,
            "a holders list rides beside its own row, at that row's key",
        ));
    };
    let changed = held.body::<Holders>().map_or(true, |here| {
        without_the_erased(view, &list) != without_the_erased(view, &here)
    });
    if changed && crate::merge::later(&held, arriving_row) == std::cmp::Ordering::Less {
        return Err(Refusal::new(
            words::HOLDERS_NOT_AS_MEMORY_MADE,
            "a later holders list differs from the one held here by more than a person erased here",
        ));
    }
    Ok(())
}

/// Validates every `TABLE_HOLDERS` companion arriving beside a `BothStand` row or delete mark
/// through `holders_as_memory_made` (including version_beside lists, same-write list checks across
/// migrated storage locations, and on-the-way source holders lists of version_beside lineages).
fn validate_both_stand_holders(
    view: &dyn View,
    target: &RowKey,
    with: &[(RowKey, Row)],
    main: Option<(&CarriedRow, Option<&KindDecl>)>,
    local_live_id: Option<VersionId>,
    local_beside_map: &BTreeMap<VersionId, (RowKey, Row)>,
    kinds: &Register<KindDecl>,
) -> Result<(), Refusal> {
    for (k, r) in with {
        if k.table != TABLE_HOLDERS {
            continue;
        }
        let Some(about) = core_memory::row_of_holders_key(k) else {
            return Err(Refusal::new(
                words::HOLDERS_NOT_AS_MEMORY_MADE,
                "a holders list rides beside its own row, at that row's key",
            ));
        };
        if let Some((t, vid)) = parse_version_beside_key(&about)
            && t == *target
        {
            let Some((_, vb_outer)) = with.iter().find(|(vk, _)| *vk == about) else {
                return Err(Refusal::new(
                    words::HOLDERS_NOT_AS_MEMORY_MADE,
                    "a holders list rides beside its own row, at that row's key",
                ));
            };
            let Ok(vb) = vb_outer.read_in_form::<VersionBeside>() else {
                return Err(Refusal::new(
                    words::HOLDERS_NOT_AS_MEMORY_MADE,
                    "a holders list rides beside its own row, at that row's key",
                ));
            };
            let synth = CarriedRow::new(
                about.clone(),
                vb.row.clone(),
                MergeRule::BothStand,
                Vec::new(),
            );
            let vb_kind = kinds.get(&vb.row.kind);
            if local_beside_map.contains_key(&vid) {
                holders_as_memory_made(Some((view, Stands::Same)), &synth, vb_kind, k, r)?;
            } else {
                holders_as_memory_made(None, &synth, vb_kind, k, r)?;
                if local_live_id == Some(vid) {
                    check_same_write_holders(view, &holders_key(target), r)?;
                }
            }
        } else if let Some((c, kind)) = main
            && list_rides_for(c, k).is_some()
        {
            let arr_main_id = VersionId::of_row(&c.row);
            if about == c.key {
                let standing = if local_live_id == Some(arr_main_id) {
                    Stands::Same
                } else {
                    Stands::Arriving
                };
                holders_as_memory_made(Some((view, standing)), c, kind, k, r)?;
                if let Some((local_vb_key, _)) = local_beside_map.get(&arr_main_id) {
                    check_same_write_holders(view, &holders_key(local_vb_key), r)?;
                }
            } else {
                holders_as_memory_made(Some((view, Stands::Arriving)), c, kind, k, r)?;
            }
        } else {
            let found = with.iter().find_map(|(lk, lr)| {
                if !is_lineage_of_beside(with, target, lk, lr) {
                    return None;
                }
                if !lr
                    .read::<Lineage>()
                    .is_some_and(|l| l.sources.contains_key(&about))
                {
                    return None;
                }
                let vb_key = core_memory::row_of_lineage_key(lk)?;
                let (_, vb_outer) = with.iter().find(|(vk, _)| *vk == vb_key)?;
                let vb = vb_outer.read_in_form::<VersionBeside>().ok()?;
                Some((vb_key, vb.row, lk.clone(), lr.clone()))
            });
            let Some((vb_key, vb_row, lk, lr)) = found else {
                return Err(Refusal::new(
                    words::HOLDERS_NOT_AS_MEMORY_MADE,
                    "a holders list rides beside its own row, at that row's key",
                ));
            };
            let synth = CarriedRow::new(vb_key, vb_row, MergeRule::BothStand, vec![(lk, lr)]);
            holders_as_memory_made(None, &synth, None, k, r)?;
        }
    }
    Ok(())
}

/// Lands or migrates the lineage row for `storage_key` (either `target` or `vb_key`), strictly
/// isolated to THIS version's own local lineage (`local_source_key`) so an independent version
/// never inherits a seal, sources, or readers floor from another version that previously occupied
/// `storage_key`.
#[allow(clippy::too_many_arguments)]
fn place_lineage(
    view: &dyn View,
    mut taken: Taken,
    storage_key: &RowKey,
    local_source_key: Option<&RowKey>,
    arriving_lineage: Option<&Row>,
    standing: Stands,
    cuts: Cuts<'_>,
) -> (Taken, bool) {
    let dest_key = lineage_key(storage_key);
    let before_len = taken.carried.len() + taken.batch.wants.len();
    let own_held_row = local_source_key.and_then(|src| view.get(&lineage_key(src)));
    let dest_before = view.get(&dest_key);

    let put_exact = |taken: &mut Taken, row: Row| {
        if dest_before.as_ref() != Some(&row) {
            taken.batch = expect_as_now(std::mem::take(&mut taken.batch), view, &dest_key);
            taken.carried.push(Op::Put {
                key: dest_key.clone(),
                row,
            });
        }
    };

    let delete_dest = |taken: &mut Taken| {
        if let Some(ref old_dest) = dest_before {
            taken.batch = std::mem::take(&mut taken.batch)
                .expect(dest_key.clone(), Expected::Version(old_dest.version()))
                .delete(dest_key.clone());
        }
    };

    let arr_carried = arriving_lineage
        .filter(|_| standing != Stands::Held)
        .and_then(|arr| arr.read::<Lineage>().map(|lin| (arr, lin)));

    if let Some((arr, carried)) = arr_carried {
        let believed = cuts.believes(&arr.stamp);
        let own_held = own_held_row.as_ref().and_then(|r| r.read::<Lineage>());
        if standing == Stands::Same && !believed && own_held.is_some() {
            if let Some(ref src_lin) = own_held_row {
                put_exact(&mut taken, src_lin.clone());
            }
        } else {
            let mut here = seal_arrival(view, &carried);
            if !believed {
                here.sealed = here.sealed.max(Some(SealCause::SourceRedacted));
            }
            let (here, joined) = match own_held.clone() {
                None => (here, false),
                Some(held) if !believed => (held.grown_by(here), true),
                Some(held) if standing == Stands::Arriving && held.sealed.is_none() => {
                    (here, false)
                }
                Some(held) => (grown(held, here), true),
            };
            let readers_changed = standing == Stands::Arriving
                && own_held_row.as_ref().is_some_and(|h| h.readers != arr.readers)
                && arr.readers.is_some();
            if own_held.as_ref() == Some(&here) && !readers_changed {
                if let Some(ref src_lin) = own_held_row {
                    put_exact(&mut taken, src_lin.clone());
                }
            } else {
                let keeps_held_floor = own_held_row.as_ref().is_some_and(|h| {
                    h.readers.is_some()
                        && core_rows::readers::Readers::meet_fields(
                            h.readers.as_ref(),
                            arr.readers.as_ref(),
                        ) != arr.readers
                });
                if here == carried && believed && !joined && !keeps_held_floor {
                    put_exact(&mut taken, arr.clone());
                } else {
                    let readers = core_rows::readers::Readers::meet_fields(
                        own_held_row.as_ref().and_then(|h| h.readers.as_ref()),
                        arr.readers.as_ref(),
                    );
                    taken.batch = expect_as_now(taken.batch, view, &dest_key).put(
                        Draft::of(dest_key.clone(), arr.kind.clone(), arr.place, &here)
                            .with_readers(readers),
                    );
                }
            }
        }
    } else if let Some(ref src_lin) = own_held_row {
        put_exact(&mut taken, src_lin.clone());
    } else {
        delete_dest(&mut taken);
    }

    let changed = taken.carried.len() + taken.batch.wants.len() != before_len;
    (taken, changed)
}

/// Lands or migrates the holders list for `storage_key` (either `target` or `vb_key`), strictly
/// isolated to THIS version's own local holders list (`local_source_key`).
fn place_holders(
    view: &dyn View,
    mut taken: Taken,
    storage_key: &RowKey,
    local_source_key: Option<&RowKey>,
    arriving_holders: Option<&Row>,
    standing: Stands,
) -> (Taken, bool) {
    let dest_key = holders_key(storage_key);
    let before_len = taken.carried.len() + taken.batch.wants.len();
    let own_held = local_source_key.and_then(|src| view.get(&holders_key(src)));
    let dest_before = view.get(&dest_key);

    let put_exact = |taken: &mut Taken, row: Row| {
        if dest_before.as_ref() != Some(&row) {
            taken.batch = expect_as_now(std::mem::take(&mut taken.batch), view, &dest_key);
            taken.carried.push(Op::Put {
                key: dest_key.clone(),
                row,
            });
        }
    };

    let delete_dest = |taken: &mut Taken| {
        if let Some(ref old_dest) = dest_before {
            taken.batch = std::mem::take(&mut taken.batch)
                .expect(dest_key.clone(), Expected::Version(old_dest.version()))
                .delete(dest_key.clone());
        }
    };

    let arr_list = arriving_holders
        .filter(|_| standing != Stands::Held)
        .and_then(|arr| arr.body::<Holders>().map(|list| (arr, list)));

    if let Some((arr, arrived)) = arr_list {
        let keeps_held = matches!(standing, Stands::Same | Stands::Both)
            && own_held
                .as_ref()
                .is_some_and(|h| crate::merge::later(h, arr) != std::cmp::Ordering::Less);
        if keeps_held && let Some(ref src_h) = own_held {
            put_exact(&mut taken, src_h.clone());
        } else {
            let carried = without_the_erased(view, &arrived);
            if own_held
                .as_ref()
                .and_then(|h| h.body::<Holders>())
                .is_some_and(|here| here == carried)
                && let Some(ref src_h) = own_held
            {
                put_exact(&mut taken, src_h.clone());
            } else if carried == arrived {
                put_exact(&mut taken, arr.clone());
            } else {
                let readers = core_rows::readers::Readers::meet_fields(
                    own_held.as_ref().and_then(|h| h.readers.as_ref()),
                    arr.readers.as_ref(),
                );
                taken.batch = expect_as_now(taken.batch, view, &dest_key).put(
                    Draft::of(dest_key.clone(), KIND_HOLDERS, arr.place, &carried)
                        .with_readers(readers),
                );
            }
        }
    } else if let Some(ref src_h) = own_held {
        put_exact(&mut taken, src_h.clone());
    } else {
        delete_dest(&mut taken);
    }

    let changed = taken.carried.len() + taken.batch.wants.len() != before_len;
    (taken, changed)
}

#[allow(clippy::too_many_arguments)]
fn take_both_stand_row(
    view: &dyn View,
    c: &CarriedRow,
    kind: Option<&KindDecl>,
    h: &Handed<'_>,
    cuts: Cuts<'_>,
    bytes: Option<&BytesHere<'_>>,
    used_beside: Option<&BTreeMap<RowKey, Vec<BlobHash>>>,
    lacking: &mut Vec<CarriedUse>,
) -> Result<Taken, Refusal> {
    let held = view.get(&c.key);
    let local_live_id = held.as_ref().map(VersionId::of_row);
    let local_beside: Vec<(RowKey, VersionId, Row)> = read_beside(view, &c.key);
    let local_beside_map: BTreeMap<VersionId, (RowKey, Row)> = local_beside
        .iter()
        .map(|(k, vid, r)| (*vid, (k.clone(), r.clone())))
        .collect();

    validate_both_stand_holders(
        view,
        &c.key,
        &c.with,
        Some((c, kind)),
        local_live_id,
        &local_beside_map,
        h.kinds,
    )?;
    let local = read_local_state(view, &c.key);
    let arriving = arriving_state_from_row(c);
    let arr_main_id = VersionId::of_row(&c.row);

    let joined = join_states(&local, &arriving, |place| h.sender_carries.carries(place, false));
    let (new_live, new_beside) = winner_and_beside(&joined);

    // 1. Check large bytes before writing anything.
    let mut use_blob_ops: Vec<Op> = Vec::new();
    let mut drop_blob_ops: Vec<Op> = Vec::new();
    let mut missing_bytes: Vec<CarriedUse> = Vec::new();

    if let Some(here) = bytes {
        let local_used_for = |storage: &RowKey| -> &[BlobHash] {
            if *storage == c.key {
                here.used
            } else {
                used_beside.and_then(|m| m.get(storage)).map_or(&[], Vec::as_slice)
            }
        };
        let mut handle_version_blobs = |dest_key: &RowKey, vid: VersionId, vrow: &Row, replacing_dest: bool| {
            let local_src: Option<&RowKey> = if local_live_id == Some(vid) {
                Some(&c.key)
            } else {
                local_beside_map.get(&vid).map(|(k, _)| k)
            };
            let arr_uses =
                arriving_uses_for(Some(arr_main_id), &c.uses, &c.beside_uses, &c.key, vid);
            let is_in_arriving = arriving.versions.contains_key(&vid);
            if let Some(src_key) = local_src {
                if src_key != dest_key {
                    for hash in local_used_for(src_key) {
                        use_blob_ops.push(Op::UseBlobFor { key: dest_key.clone(), hash: *hash });
                    }
                    if *dest_key == c.key {
                        let moved: BTreeSet<BlobHash> =
                            local_used_for(src_key).iter().copied().collect();
                        for old_hash in here.used {
                            if !moved.contains(old_hash) {
                                drop_blob_ops.push(Op::DropBlobFor {
                                    key: c.key.clone(),
                                    hash: *old_hash,
                                });
                            }
                        }
                    }
                } else if is_in_arriving && !arr_uses.is_empty() {
                    let same_place = view.get(dest_key).is_none_or(|r| r.place == vrow.place);
                    match bind_key(dest_key, arr_uses, same_place, local_used_for(dest_key), replacing_dest, here.gathered) {
                        Ok(ops) => {
                            for op in ops {
                                match op {
                                    Op::DropBlobFor { .. } => drop_blob_ops.push(op),
                                    other => use_blob_ops.push(other),
                                }
                            }
                        }
                        Err(lacks) => missing_bytes.extend(lacks),
                    }
                }
            } else if is_in_arriving {
                let same_place = view.get(dest_key).is_none_or(|r| r.place == vrow.place);
                match bind_key(dest_key, arr_uses, same_place, local_used_for(dest_key), replacing_dest, here.gathered) {
                    Ok(ops) => {
                        for op in ops {
                            match op {
                                Op::DropBlobFor { .. } => drop_blob_ops.push(op),
                                other => use_blob_ops.push(other),
                            }
                        }
                    }
                    Err(lacks) => missing_bytes.extend(lacks),
                }
            }
        };

        if let Some((win_id, win_row)) = new_live {
            let replacing = held.is_some() && held.as_ref() != Some(win_row);
            handle_version_blobs(&c.key, win_id, win_row, replacing);
        }
        for (vid, vrow) in &new_beside {
            let vb_key = version_beside_key(&c.key, *vid);
            let replacing = view.get(&vb_key).is_some();
            handle_version_blobs(&vb_key, *vid, vrow, replacing);
        }
    }
    if !missing_bytes.is_empty() {
        missing_bytes.sort();
        missing_bytes.dedup();
        return waits_for_bytes(missing_bytes, lacking);
    }

    let mut taken = Taken::unchanged();
    let mut live_changed = false;
    let mut lineage_changed = false;

    // 2. Apply live row (or lift delete mark if joined.deletes is empty).
    if joined.deletes.is_empty() {
        if let Some((mk, mrow)) = delete_mark_row_here(view, &c.key) {
            taken.batch = taken
                .batch
                .expect(mk.clone(), Expected::Version(mrow.version()))
                .delete(mk);
            live_changed = true;
        }
        if let Some((win_id, win_row)) = new_live {
            let local_src: Option<&RowKey> = if local_live_id == Some(win_id) {
                Some(&c.key)
            } else {
                local_beside_map.get(&win_id).map(|(k, _)| k)
            };
            if held.as_ref() != Some(win_row) {
                taken.batch = expect_as_now(taken.batch, view, &c.key);
                taken.carried.push(Op::Put { key: c.key.clone(), row: win_row.clone() });
                live_changed = true;
            }
            let standing = version_standing(local_src, arriving.versions.contains_key(&win_id));
            let arr_lin = arriving_lineage_for(&c.with, &c.key, Some(arr_main_id), win_id);
            let (t, lc) =
                place_lineage(view, taken, &c.key, local_src, arr_lin, standing, cuts);
            taken = t;
            lineage_changed |= lc;
            let arr_h = arriving_holders_for(&c.with, &c.key, Some(arr_main_id), win_id);
            let (t, hc) = place_holders(view, taken, &c.key, local_src, arr_h, standing);
            taken = t;
            lineage_changed |= hc;
        }
    }

    // 3. Apply surviving versions beside.
    let kept_beside_ids: BTreeSet<VersionId> = new_beside.iter().map(|(id, _)| *id).collect();
    for (vid, vrow) in &new_beside {
        let (vb_key, vb_outer) = version_beside_row(&c.key, vrow);
        let local_src: Option<&RowKey> = if local_live_id == Some(*vid) {
            Some(&c.key)
        } else {
            local_beside_map.get(vid).map(|(k, _)| k)
        };
        if view.get(&vb_key).as_ref() != Some(&vb_outer) {
            taken.batch = expect_as_now(taken.batch, view, &vb_key);
            taken.carried.push(Op::Put { key: vb_key.clone(), row: vb_outer });
        }
        let standing = version_standing(local_src, arriving.versions.contains_key(vid));
        let arr_lin = arriving_lineage_for(&c.with, &c.key, Some(arr_main_id), *vid);
        let (t, _) = place_lineage(view, taken, &vb_key, local_src, arr_lin, standing, cuts);
        taken = t;
        let arr_h = arriving_holders_for(&c.with, &c.key, Some(arr_main_id), *vid);
        let (t, _) = place_holders(view, taken, &vb_key, local_src, arr_h, standing);
        taken = t;
    }

    // Remove superseded local versions beside (and their lineage & holders).
    for (old_vb_key, old_vid, _) in &local_beside {
        if !kept_beside_ids.contains(old_vid) {
            if let Some(old_row) = view.get(old_vb_key) {
                taken.batch = taken
                    .batch
                    .expect(old_vb_key.clone(), Expected::Version(old_row.version()))
                    .delete(old_vb_key.clone());
            }
            let lk = lineage_key(old_vb_key);
            if let Some(lr) = view.get(&lk) {
                taken.batch = taken
                    .batch
                    .expect(lk.clone(), Expected::Version(lr.version()))
                    .delete(lk);
            }
            let hk = holders_key(old_vb_key);
            if let Some(hr) = view.get(&hk) {
                taken.batch = taken
                    .batch
                    .expect(hk.clone(), Expected::Version(hr.version()))
                    .delete(hk);
            }
        }
    }

    // Take any on-the-way holders lists (of sources of lineages) carried in c.with.
    for (k, r) in &c.with {
        if k.table == TABLE_HOLDERS
            && let Some(about) = core_memory::row_of_holders_key(k)
            && about != c.key
            && parse_version_beside_key(&about).is_none()
        {
            taken = take_list_on_the_way(view, taken, k, r);
        }
    }

    // Put blob uses BEFORE drops so moved blobs stay referenced throughout the commit.
    if !use_blob_ops.is_empty() && !live_changed && held.is_some()
        && use_blob_ops.iter().any(|op| matches!(op, Op::UseBlobFor { key, .. } if *key == c.key))
    {
        taken.batch = expect_as_now(taken.batch, view, &c.key);
    }
    taken.carried.extend(use_blob_ops);
    taken.carried.extend(drop_blob_ops);

    // 4. Write or omit replica.versions_seen.
    let vs = joined.to_versions_seen();
    let sk = seen_key(&c.key);
    let existing_seen = view.get(&sk);
    let implicit =
        kind.is_some() && vs.is_implicit_for(new_live.map(|(_, r)| r), !new_beside.is_empty());
    if implicit {
        if let Some(old) = existing_seen {
            taken.batch = taken
                .batch
                .expect(sk.clone(), Expected::Version(old.version()))
                .delete(sk);
        }
    } else if existing_seen
        .as_ref()
        .and_then(|r| r.read_in_form::<VersionsSeen>().ok())
        .as_ref()
        != Some(&vs)
    {
        let seen_place = new_live
            .map(|(_, r)| r.place)
            .or_else(|| existing_seen.as_ref().map(|r| r.place))
            .unwrap_or(c.row.place);
        taken.batch =
            expect_as_now(taken.batch, view, &sk).put(seen_draft(&c.key, seen_place, &vs));
    }

    if joined.deletes.is_empty() && new_live.is_some() {
        taken = drop_stale_thin_index(view, taken, &c.key);
    }
    let to = if taken.is_empty() { AS::Unchanged } else { AS::Applied };
    ARRIVAL_LIFE.go(AS::Arrives, AM::TakeIn, to)?;
    taken.outcome = if to == AS::Applied { Outcome::Applied } else { Outcome::Unchanged };
    Ok(with_index(view, taken, kind, &c.key, live_changed || lineage_changed, h))
}

#[allow(clippy::too_many_arguments)]
fn take_both_stand_delete_mark(
    view: &dyn View,
    m: &MarkUnit,
    marked: &RowKey,
    mark: &AnyMark,
    arrived: Option<core_memory::Arrived>,
    h: &Handed<'_>,
    cuts: Cuts<'_>,
    bytes: Option<&BytesHere<'_>>,
    used_beside: Option<&BTreeMap<RowKey, Vec<BlobHash>>>,
    lacking: &mut Vec<CarriedUse>,
) -> Result<Taken, Refusal> {
    let held = view.get(marked);
    let local_live_id = held.as_ref().map(VersionId::of_row);
    let local_beside: Vec<(RowKey, VersionId, Row)> = read_beside(view, marked);
    let local_beside_map: BTreeMap<VersionId, (RowKey, Row)> = local_beside
        .iter()
        .map(|(k, vid, r)| (*vid, (k.clone(), r.clone())))
        .collect();
    validate_both_stand_holders(
        view,
        marked,
        &m.with,
        None,
        local_live_id,
        &local_beside_map,
        h.kinds,
    )?;
    let local = read_local_state(view, marked);
    let arriving = arriving_state_from_mark(m, marked);
    let joined = join_states(&local, &arriving, |place| h.sender_carries.carries(place, false));
    let (new_live, new_beside) = winner_and_beside(&joined);

    // Check large bytes for any surviving live or version beside before writing anything.
    let mut use_blob_ops: Vec<Op> = Vec::new();
    let mut drop_blob_ops: Vec<Op> = Vec::new();
    let mut missing_bytes: Vec<CarriedUse> = Vec::new();
    if let Some(here) = bytes {
        let local_used_for = |storage: &RowKey| -> &[BlobHash] {
            if *storage == *marked {
                here.used
            } else {
                used_beside.and_then(|u| u.get(storage)).map_or(&[], Vec::as_slice)
            }
        };
        let mut handle_version_blobs = |dest_key: &RowKey, vid: VersionId, vrow: &Row, replacing_dest: bool| {
            let local_src: Option<&RowKey> = if local_live_id == Some(vid) {
                Some(marked)
            } else {
                local_beside_map.get(&vid).map(|(k, _)| k)
            };
            let arr_uses = arriving_uses_for(None, &[], &m.beside_uses, marked, vid);
            let is_in_arriving = arriving.versions.contains_key(&vid);
            if let Some(src_key) = local_src {
                if src_key != dest_key {
                    for hash in local_used_for(src_key) {
                        use_blob_ops.push(Op::UseBlobFor { key: dest_key.clone(), hash: *hash });
                    }
                    if *dest_key == *marked {
                        let moved: BTreeSet<BlobHash> =
                            local_used_for(src_key).iter().copied().collect();
                        for old_hash in here.used {
                            if !moved.contains(old_hash) {
                                drop_blob_ops.push(Op::DropBlobFor {
                                    key: marked.clone(),
                                    hash: *old_hash,
                                });
                            }
                        }
                    }
                }
            } else if is_in_arriving {
                let same_place = view.get(dest_key).is_none_or(|r| r.place == vrow.place);
                match bind_key(dest_key, arr_uses, same_place, local_used_for(dest_key), replacing_dest, here.gathered) {
                    Ok(ops) => {
                        for op in ops {
                            match op {
                                Op::DropBlobFor { .. } => drop_blob_ops.push(op),
                                other => use_blob_ops.push(other),
                            }
                        }
                    }
                    Err(lacks) => missing_bytes.extend(lacks),
                }
            }
        };
        if let Some((win_id, win_row)) = new_live {
            let replacing = held.is_some() && held.as_ref() != Some(win_row);
            handle_version_blobs(marked, win_id, win_row, replacing);
        }
        for (vid, vrow) in &new_beside {
            let vb_key = version_beside_key(marked, *vid);
            let replacing = view.get(&vb_key).is_some();
            handle_version_blobs(&vb_key, *vid, vrow, replacing);
        }
    }
    if !missing_bytes.is_empty() {
        missing_bytes.sort();
        missing_bytes.dedup();
        return waits_for_bytes(missing_bytes, lacking);
    }

    let mut taken = Taken::unchanged();
    let mut live_changed = false;
    let mut lineage_changed = false;

    if !joined.deletes.is_empty() {
        match view.get(&m.key) {
            None => {
                taken.batch = taken.batch.expect(m.key.clone(), Expected::Absent);
                taken.carried.push(Op::Put { key: m.key.clone(), row: m.mark.clone() });
            }
            Some(held_mark) => {
                if let Merged::Take(row) = merge_rows(MergeRule::StrongerMark, &m.key, &held_mark, &m.mark)? {
                    taken.batch = taken
                        .batch
                        .expect(m.key.clone(), Expected::Version(held_mark.version()));
                    taken.carried.push(Op::Put { key: m.key.clone(), row });
                }
            }
        }

        for (vid, vrow) in &new_beside {
            let (vb_key, vb_outer) = version_beside_row(marked, vrow);
            let local_src: Option<&RowKey> = if local_live_id == Some(*vid) {
                Some(marked)
            } else {
                local_beside_map.get(vid).map(|(k, _)| k)
            };
            if view.get(&vb_key).as_ref() != Some(&vb_outer) {
                taken.batch = expect_as_now(taken.batch, view, &vb_key);
                taken.carried.push(Op::Put { key: vb_key.clone(), row: vb_outer });
            }
            let standing = version_standing(local_src, arriving.versions.contains_key(vid));
            let arr_lin = arriving_lineage_for(&m.with, marked, None, *vid);
            let (t, _) = place_lineage(view, taken, &vb_key, local_src, arr_lin, standing, cuts);
            taken = t;
            let arr_h = arriving_holders_for(&m.with, marked, None, *vid);
            let (t, _) = place_holders(view, taken, &vb_key, local_src, arr_h, standing);
            taken = t;
        }
        taken.carried.extend(use_blob_ops);
        taken.carried.extend(drop_blob_ops);

        let mut thin_targets = vec![marked.clone()];
        match (mark, arrived) {
            (AnyMark::Memory(_), Some(a)) => {
                thin_targets.extend(a.reach.iter().map(|r| r.key.clone()));
                taken.batch = taken.batch.and(a.batch);
            }
            _ => {
                if held.is_some() {
                    let mut removal = Removal::new(view);
                    removal.remove(marked);
                    taken.batch = taken.batch.and(removal.finish());
                    let hk = holders_key(marked);
                    if let Some(hrow) = view.get(&hk) {
                        taken.batch = taken
                            .batch
                            .expect(hk.clone(), Expected::Version(hrow.version()))
                            .delete(hk);
                    }
                }
            }
        }
        for target in thin_targets {
            let idx = crate::thin_index::thin_index_key(&target);
            if let Some(held_idx) = view.get(&idx) {
                taken.batch = taken
                    .batch
                    .expect(idx.clone(), Expected::Version(held_idx.version()))
                    .delete(idx);
            }
        }
    } else {
        // Stale delete mark: local state already lifted it, but an arriving version beside may still stand.
        if let Some((win_id, win_row)) = new_live {
            let local_src: Option<&RowKey> = if local_live_id == Some(win_id) {
                Some(marked)
            } else {
                local_beside_map.get(&win_id).map(|(k, _)| k)
            };
            if held.as_ref() != Some(win_row) {
                taken.batch = expect_as_now(taken.batch, view, marked);
                taken.carried.push(Op::Put { key: marked.clone(), row: win_row.clone() });
                live_changed = true;
            }
            let standing = version_standing(local_src, arriving.versions.contains_key(&win_id));
            let arr_lin = arriving_lineage_for(&m.with, marked, None, win_id);
            let (t, lc) =
                place_lineage(view, taken, marked, local_src, arr_lin, standing, cuts);
            taken = t;
            lineage_changed |= lc;
            let arr_h = arriving_holders_for(&m.with, marked, None, win_id);
            let (t, hc) = place_holders(view, taken, marked, local_src, arr_h, standing);
            taken = t;
            lineage_changed |= hc;
        }
        for (vid, vrow) in &new_beside {
            let (vb_key, vb_outer) = version_beside_row(marked, vrow);
            let local_src: Option<&RowKey> = if local_live_id == Some(*vid) {
                Some(marked)
            } else {
                local_beside_map.get(vid).map(|(k, _)| k)
            };
            if view.get(&vb_key).as_ref() != Some(&vb_outer) {
                taken.batch = expect_as_now(taken.batch, view, &vb_key);
                taken.carried.push(Op::Put { key: vb_key.clone(), row: vb_outer });
            }
            let standing = version_standing(local_src, arriving.versions.contains_key(vid));
            let arr_lin = arriving_lineage_for(&m.with, marked, None, *vid);
            let (t, _) = place_lineage(view, taken, &vb_key, local_src, arr_lin, standing, cuts);
            taken = t;
            let arr_h = arriving_holders_for(&m.with, marked, None, *vid);
            let (t, _) = place_holders(view, taken, &vb_key, local_src, arr_h, standing);
            taken = t;
        }
        taken.carried.extend(use_blob_ops);
        taken.carried.extend(drop_blob_ops);
    }

    let kept_beside_ids: BTreeSet<VersionId> = new_beside.iter().map(|(id, _)| *id).collect();
    for (old_vb_key, old_vid, _) in &local_beside {
        if !kept_beside_ids.contains(old_vid) {
            if let Some(old_row) = view.get(old_vb_key) {
                taken.batch = taken
                    .batch
                    .expect(old_vb_key.clone(), Expected::Version(old_row.version()))
                    .delete(old_vb_key.clone());
            }
            let lk = lineage_key(old_vb_key);
            if let Some(lr) = view.get(&lk) {
                taken.batch = taken
                    .batch
                    .expect(lk.clone(), Expected::Version(lr.version()))
                    .delete(lk);
            }
            let hk = holders_key(old_vb_key);
            if let Some(hr) = view.get(&hk) {
                taken.batch = taken
                    .batch
                    .expect(hk.clone(), Expected::Version(hr.version()))
                    .delete(hk);
            }
        }
    }

    // Take any on-the-way holders lists (of sources of version_beside lineages) carried in m.with.
    for (k, r) in &m.with {
        if k.table == TABLE_HOLDERS
            && let Some(about) = core_memory::row_of_holders_key(k)
            && about != *marked
            && parse_version_beside_key(&about).is_none()
        {
            taken = take_list_on_the_way(view, taken, k, r);
        }
    }

    let vs = joined.to_versions_seen();
    let sk = seen_key(marked);
    let existing_seen = view.get(&sk);
    let live_kind = new_live.and_then(|(_, r)| h.kinds.get(&r.kind));
    let implicit = joined.deletes.is_empty()
        && live_kind.is_some()
        && vs.is_implicit_for(new_live.map(|(_, r)| r), !new_beside.is_empty());
    if implicit {
        if let Some(old) = existing_seen {
            taken.batch = taken
                .batch
                .expect(sk.clone(), Expected::Version(old.version()))
                .delete(sk);
        }
    } else if existing_seen
        .as_ref()
        .and_then(|r| r.read_in_form::<VersionsSeen>().ok())
        .as_ref()
        != Some(&vs)
    {
        let seen_place = new_live
            .map(|(_, r)| r.place)
            .or_else(|| existing_seen.as_ref().map(|r| r.place))
            .unwrap_or(m.mark.place);
        taken.batch =
            expect_as_now(taken.batch, view, &sk).put(seen_draft(marked, seen_place, &vs));
    }

    let to = if taken.is_empty() { AS::Unchanged } else { AS::Applied };
    ARRIVAL_LIFE.go(AS::Arrives, AM::TakeIn, to)?;
    taken.outcome = if to == AS::Applied { Outcome::Applied } else { Outcome::Unchanged };
    if joined.deletes.is_empty() {
        Ok(with_index(view, taken, live_kind, marked, live_changed || lineage_changed, h))
    } else {
        Ok(taken)
    }
}
