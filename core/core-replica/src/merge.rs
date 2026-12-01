//! How two copies agree on a row changed on both: the decision today's code hides in a CRDT
//! library (Loro). For the trial build it is a small explicit rule per shape, said here:
//!
//! - an immutable row (a record of a pack's own table, a signed act) merges by identity: one
//!   identity, one content. An exact repeat changes nothing. Two contents under one identity are
//!   never merged: the content with the smaller id stands on every machine, the other is set
//!   aside for a person (RP-10). That id is of the kind, the place and the body, never the stamp
//!   ([`crate::copies::travelling_version`]): one content put twice has one place in the order,
//!   and between its two stamps the later stands, as a repeat;
//! - a row written in place (an entity's fields, an edge's weight, a plain table, and Memory's
//!   records and claims, see below) by the later stamp: the later recording moment, then the
//!   machine id, then the version, so that every machine picks the same row;
//! - a roster (a room's, a private thread's) has no rule here: every machine makes it from counted
//!   acts by Scope's signed fold, and [`crate::receive`] refuses a roster row that arrives;
//! - a mark: the stronger mark stands (redacted, then deleted, then erased); two erase marks of
//!   one row join their sets. A delete mark and an erase mark outrank any change that arrives
//!   later: that is [`crate::receive`]'s check before any merge (RP-3, ME-4).
//!
//! Every rule is a join: it gives the same row whichever row is held and whichever arrives, and
//! the same row again when one of them arrives twice (RP-2). The stamp of a merged row is the
//! later of the two, so the row is the same on every machine, stamp included.

use crate::{TABLE_DELETE_MARK, words};
use core_base::fingerprint::Id;
use core_memory::PresenceState;
use core_memory::marks::{EraseCase, Mark};
use core_rows::memory::TABLE_RECORD;
use core_memory::shapes::TABLE_MARK;
use core_base::register::{Name, Refusal};
use core_rows::store::{KindDecl, Row, RowKey, Shape};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::BTreeSet;

/// The rule by which two copies of one row agree.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MergeRule {
    /// Immutable: one identity, one content (RP-10 for two contents).
    ByIdentity,
    /// Written in place: the later stamp stands.
    LaterStamp,
    /// A mark: the stronger stands; two erase marks join.
    StrongerMark,
}

/// What two copies of one row come to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Merged {
    /// The row held here is what both come to: nothing is written.
    Keep,
    /// This row is written, stamp included.
    Take(Row),
    /// Two contents under one identity: `stands` is the live row, `aside` is set aside for a person.
    SetAside { stands: Row, aside: Row },
}

/// The merge rule of a kind (step 2's "a small explicit rule per shape"). A machine that has the
/// kind's declaration uses it; one that has not uses the rule the unit carries.
// TRIAL[replica-2]: the rule is data here, by shape and by a short list of tables, because `KindDecl` has no field for it.
pub fn rule_for(kind: Option<&KindDecl>, table: &Name, carried: MergeRule) -> MergeRule {
    if *table == TABLE_MARK || *table == TABLE_DELETE_MARK {
        return MergeRule::StrongerMark;
    }
    // TRIAL[replica-3]: Memory rewrites a record (a redaction) and a claim (a close, an approval) in place, so "by identity" would set aside every close; both merge by the later stamp.
    if *table == TABLE_RECORD {
        return MergeRule::LaterStamp;
    }
    match kind.map(|k| k.shape) {
        Some(Shape::Record) => MergeRule::ByIdentity,
        Some(Shape::Claim | Shape::Entity { .. } | Shape::Table) => MergeRule::LaterStamp,
        None => carried,
    }
}

/// The order of the later stamp: the recording moment, then the machine, then the version.
pub(crate) fn later(a: &Row, b: &Row) -> Ordering {
    (a.stamp.when, a.stamp.machine, a.version()).cmp(&(b.stamp.when, b.stamp.machine, b.version()))
}

fn later_of<'a>(a: &'a Row, b: &'a Row) -> &'a Row {
    if later(a, b) == Ordering::Less { b } else { a }
}

fn take_unless_same(held: &Row, result: Row) -> Merged {
    if &result == held { Merged::Keep } else { Merged::Take(result) }
}

/// The merge of the row held here and the row that arrives under the key `key`, by `rule`.
pub fn merge_rows(rule: MergeRule, key: &RowKey, held: &Row, arriving: &Row) -> Result<Merged, Refusal> {
    if held == arriving {
        return Ok(Merged::Keep);
    }
    Ok(match rule {
        MergeRule::LaterStamp => take_unless_same(held, later_of(held, arriving).clone()),
        MergeRule::ByIdentity => {
            if same_content(held, &arriving.kind, &arriving.place, &arriving.body) {
                // The same content under one identity, written twice: the later stamp, as a repeat.
                take_unless_same(held, later_of(held, arriving).clone())
            } else if crate::copies::travelling_version(held) <= crate::copies::travelling_version(arriving) {
                Merged::SetAside { stands: held.clone(), aside: arriving.clone() }
            } else {
                Merged::SetAside { stands: arriving.clone(), aside: held.clone() }
            }
        }
        MergeRule::StrongerMark => take_unless_same(held, stronger_mark(&key.table, held, arriving)?),
    })
}

/// A mark of either table, as one value with a strength.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum AnyMark {
    Memory(Mark),
    /// Replica's delete mark of a row outside Memory's tables.
    Replica(DeleteMark),
}

/// Replica's delete mark: the row is removed from the live vault and never made again by a
/// later arrival (RP-3). It holds the moment only: never the row's content or kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeleteMark {
    pub at: core_rows::scope::Moment,
}

impl AnyMark {
    pub(crate) fn read(row: &Row, table: &Name) -> Option<AnyMark> {
        if *table == TABLE_MARK {
            row.read::<Mark>().map(AnyMark::Memory)
        } else if *table == TABLE_DELETE_MARK {
            row.read_in_form::<DeleteMark>().ok().map(AnyMark::Replica)
        } else {
            None
        }
    }
    /// Memory's own order of its marks (`Mark::strength`, third pass); Replica's delete mark is as
    /// strong as Memory's delete.
    pub(crate) fn strength(&self) -> u8 {
        const DELETE: u8 = 2;
        match self {
            AnyMark::Memory(m) => m.strength(),
            AnyMark::Replica(_) => DELETE,
        }
    }
    /// The name of the marked row's kind, where the mark keeps one (Memory's delete and erase).
    fn kept_kind(&self) -> Option<&Name> {
        match self {
            AnyMark::Memory(m) => m.kept_kind(),
            AnyMark::Replica(_) => None,
        }
    }
    /// True when the mark keeps the row from coming back (a delete or an erase).
    pub(crate) fn keeps_out(&self) -> bool {
        self.strength() >= 2
    }
    pub(crate) fn is_erase(&self) -> bool {
        self.strength() == 3
    }
}

fn join_cases(a: Option<EraseCase>, b: Option<EraseCase>) -> Option<EraseCase> {
    match (a, b) {
        (None, x) | (x, None) => x,
        (Some(a), Some(b)) => {
            // The asked row stays first; the rest of the reach in key order, once each.
            let first = a.reach.first().cloned().or_else(|| b.reach.first().cloned());
            let rest: BTreeSet<_> = a.reach.iter().chain(b.reach.iter()).filter(|k| Some(*k) != first.as_ref()).cloned().collect();
            let reach = first.into_iter().chain(rest).collect();
            let confirmed: BTreeSet<Id> = a.confirmed.union(&b.confirmed).copied().collect();
            let never_confirmed: BTreeSet<Id> = a.never_confirmed.union(&b.never_confirmed).copied().collect();
            Some(EraseCase { reach, confirmed, never_confirmed })
        }
    }
}

fn not_a_mark() -> Refusal {
    Refusal::new(words::NOT_A_MARK, "a row of a mark's table that does not read as a mark")
}

/// `row` (a mark of Memory's) keeping `kept` as the name of its row's kind; untouched, bytes and all,
/// when it keeps that name already or `kept` is none.
fn keeping_kind(row: Row, kept: Option<Name>) -> Row {
    let Some(mut mark) = kept.as_ref().and_then(|_| row.read::<Mark>()) else { return row };
    match &mut mark {
        Mark::Deleted { kind, .. } | Mark::Erased { kind, .. } if *kind != kept => *kind = kept,
        _ => return row,
    }
    Row { body: postcard::to_allocvec(&mark).expect("a mark encodes"), ..row }
}

/// The stronger of two marks of one row; two erase marks of one row join: the earlier moment,
/// the further stage, the union of the reach and of the confirmations. The name of the row's kind
/// is joined in every arm: a mark that keeps none takes the other's (a delete's kind is kept by the
/// erase that replaces it), and of two names that differ the greater stands, on every machine.
fn stronger_mark(table: &Name, held: &Row, arriving: &Row) -> Result<Row, Refusal> {
    let (a, b) = (AnyMark::read(held, table).ok_or_else(not_a_mark)?, AnyMark::read(arriving, table).ok_or_else(not_a_mark)?);
    let kept = a.kept_kind().max(b.kept_kind()).cloned();
    Ok(keeping_kind(stronger_of(a, b, held, arriving), kept))
}

fn stronger_of(a: AnyMark, b: AnyMark, held: &Row, arriving: &Row) -> Row {
    let base = later_of(held, arriving).clone();
    match a.strength().cmp(&b.strength()) {
        Ordering::Greater => return held.clone(),
        Ordering::Less => return arriving.clone(),
        Ordering::Equal => {}
    }
    let (
        AnyMark::Memory(Mark::Erased { at: at_a, case: case_a, stage: st_a, detail: d_a, kind }),
        AnyMark::Memory(Mark::Erased { at: at_b, case: case_b, stage: st_b, detail: d_b, .. }),
    ) = (a, b)
    else {
        return base;
    };
    if case_a != case_b {
        // Two erases reached one row: the one asked for the smaller key keeps it, on every machine.
        return if case_a <= case_b { held.clone() } else { arriving.clone() };
    }
    let stage = if PresenceState::erase_order(st_a) >= PresenceState::erase_order(st_b) { st_a } else { st_b };
    let merged = Mark::Erased { at: at_a.min(at_b), case: case_a, stage, detail: join_cases(d_a, d_b), kind };
    let body = postcard::to_allocvec(&merged).expect("a mark encodes");
    Row { body, ..base }
}

/// Deletes a row outside Memory's tables, with Replica's delete mark in the same batch: the mark
/// travels and keeps the row from coming back (RP-3). A row of Memory's tables is deleted by
/// Memory's own move, which writes Memory's mark. The mark sits at the whole of the row's world.
// TRIAL[replica-5]: a body's `Want::Delete` writes no mark, so a delete of a row that travels would not travel and a late copy would bring it back; the Gate must use this move (or join its mark) for every such delete.
pub fn mark_delete(view: &dyn core_rows::store::View, key: &RowKey, at: core_rows::scope::Moment) -> Result<core_rows::store::Batch, Refusal> {
    use core_rows::store::Batch;
    if is_memory_table(&key.table) {
        return Err(Refusal::new(words::NOT_A_MARK, "a row of Memory's tables is deleted by Memory's own move"));
    }
    let Some(row) = view.get(key) else {
        return Ok(Batch::new());
    };
    let batch = delete_mark_beside(view, key, &row, at, Batch::new());
    let mut removal = crate::reach::Removal::new(view);
    removal.remove(key);
    Ok(batch.and(removal.finish()))
}

/// `batch` with Replica's delete mark of `key` (held as `row`) put in, unless this store or the
/// batch already holds one. The mark sits at the whole of the row's world.
fn delete_mark_beside(view: &dyn core_rows::store::View, key: &RowKey, row: &Row, at: core_rows::scope::Moment, batch: core_rows::store::Batch) -> core_rows::store::Batch {
    use core_rows::store::{Expected, Want};
    let mark_key = crate::unit::mark_key_in(TABLE_DELETE_MARK, key);
    let in_batch = batch.wants.iter().any(|w| matches!(w, Want::Put(d) if d.key == mark_key));
    if in_batch || view.get(&mark_key).is_some() {
        return batch;
    }
    let place = core_rows::scope::Place::whole_world(row.place.world);
    batch.expect(mark_key.clone(), Expected::Absent).put(crate::draft_in_form(mark_key, crate::KIND_DELETE_MARK, place, &DeleteMark { at }))
}

/// A body's batch with Replica's delete mark joined for every plain delete in it of a row this store
/// holds whose kind travels, outside Memory's tables (Memory writes its own mark): the Gate's commit
/// door calls it on a body's batch, so the delete travels and a late copy does not bring the row back
/// (RP-3). The delete itself and its expectation stay as the body wrote them. A row of a kind that
/// stays on one machine gets no mark; an unknown kind travels. A row the same batch puts again after
/// its delete stands when the batch has landed (new large bytes for a row are given that way): it
/// gets no mark, which would keep it out on every machine.
///
/// REFUSED, with [`words::RECORD_CONTENT_CHANGED`] and nothing of the batch to apply: a batch whose
/// LAST want about a key is a put that gives a row held here ANOTHER content (kind, place or body),
/// where the kind travels and is joined by identity. A plain put over the record and a delete
/// followed by a put are judged alike: what stands when the batch has landed is what counts. On the
/// next machine the two contents would meet as two payloads under one identity: one is set aside and
/// the other stands, which may be the old one, on its writer too (RP-10). The same content put again
/// passes, and so does any content of a kind joined by its later stamp (a plain row): there the
/// later row stands. A row that arrives from another machine is never judged here: it lands by
/// [`crate::receive`], not as a body's want.
pub fn with_delete_marks(
    view: &dyn core_rows::store::View,
    kinds: &core_base::register::Register<core_rows::store::KindDecl>,
    batch: core_rows::store::Batch,
    at: core_rows::scope::Moment,
) -> Result<core_rows::store::Batch, Refusal> {
    use core_rows::store::Want;
    fn key_of(w: &Want) -> Option<&RowKey> {
        match w {
            Want::Put(d) => Some(&d.key),
            Want::Delete(key) => Some(key),
            Want::Owe { .. } => None,
        }
    }
    // The last want about each key: what stands at that key when the batch has landed. One pass over the batch.
    let last: std::collections::BTreeMap<&RowKey, usize> = batch.wants.iter().enumerate().filter_map(|(at, w)| Some((key_of(w)?, at))).collect();
    let is_last = |(at, w): &(usize, &Want)| key_of(w).is_some_and(|key| last[key] == *at);
    let mut deleted = Vec::new();
    for (_, want) in batch.wants.iter().enumerate().filter(is_last) {
        match want {
            Want::Put(put) if record_content_changed(view, kinds, put) => {
                let why = format!(
                    "the batch puts another content over a record of the table {} that stands; a record's content does not change: write a new record under a new identity, or keep content that changes in a plain row",
                    put.key.table.as_str()
                );
                return Err(Refusal::new(words::RECORD_CONTENT_CHANGED, why));
            }
            Want::Delete(key) => deleted.push(key.clone()),
            _ => {}
        }
    }
    let mut batch = batch;
    for key in deleted {
        if is_memory_table(&key.table) || crate::reach::is_mark_table(&key) {
            continue;
        }
        let Some(row) = view.get(&key) else { continue };
        if kinds.get(&row.kind).is_some_and(|d| !d.travels()) {
            continue;
        }
        batch = delete_mark_beside(view, &key, &row, at, batch);
    }
    Ok(batch)
}

/// True when `put` gives another content to a row held here, and either kind (the held row's, the
/// new one's) travels and is joined by identity.
fn record_content_changed(view: &dyn core_rows::store::View, kinds: &core_base::register::Register<KindDecl>, put: &core_rows::store::Draft) -> bool {
    let Some(held) = view.get(&put.key) else { return false };
    let joined_by_identity = |kind: &Name| {
        let decl = kinds.get(kind);
        decl.is_some_and(|d| d.travels()) && rule_for(decl, &put.key.table, MergeRule::LaterStamp) == MergeRule::ByIdentity
    };
    !same_content(&held, &put.kind, &put.place, &put.body) && (joined_by_identity(&held.kind) || joined_by_identity(&put.kind))
}

/// True when `row` holds this content: the kind, the place and the body. Never the stamp.
pub(crate) fn same_content(row: &Row, kind: &Name, place: &core_rows::scope::Place, body: &[u8]) -> bool {
    row.kind == *kind && row.place == *place && row.body == body
}

/// Memory's tables, whose rows are deleted and erased by Memory's own moves.
pub(crate) fn is_memory_table(table: &Name) -> bool {
    table.is_under(&Name::new("memory"))
}
