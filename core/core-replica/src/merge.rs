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
    /// Written apart: every version nobody has seen and replaced stands beside the later one.
    BothStand,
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
pub fn rule_for(kind: Option<&KindDecl>, table: &Name, carried: MergeRule) -> MergeRule {
    if *table == TABLE_MARK || *table == TABLE_DELETE_MARK {
        return MergeRule::StrongerMark;
    }
    // TRIAL[replica-3]: Memory rewrites a record (a redaction) and a claim (a close, an approval) in place, so "by identity" would set aside every close; a record merges by the later stamp, and of a claim both versions stand.
    if *table == TABLE_RECORD {
        return MergeRule::LaterStamp;
    }
    match kind {
        Some(k) if k.written_apart == core_rows::store::WrittenApart::BothStand => MergeRule::BothStand,
        Some(k) if k.shape == Shape::Record => MergeRule::ByIdentity,
        Some(_) => MergeRule::LaterStamp,
        None => carried,
    }
}

/// The order of the later stamp: the recording moment, then the machine, then the version.
pub fn later(a: &Row, b: &Row) -> Ordering {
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
        MergeRule::LaterStamp | MergeRule::BothStand => take_unless_same(held, later_of(held, arriving).clone()),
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

/// Replica's delete mark of a row outside Memory's tables. It holds the moment and how it is ordered
/// against a row at its key: never the row's kind, its place below the world, its body or a hash of them.
/// Its own key is made of the row's key, so it keeps that key until the row's erase takes the mark with it
/// (`reach::delete_mark_an_erase_takes`); a mark of a row never written again is never dropped.
///
/// `by_stamp` false (every mark stored with no such field, and [`mark_delete`]'s): the row is removed
/// and never made again by a later arrival, for good (RP-3).
///
/// `by_stamp` true (a body's delete of a row whose kind is joined by its later stamp,
/// [`deletes_that_travel`]): the mark and a row at its key are ORDERED BY THEIR STAMPS. A row stamped at
/// or before `at` is gone on every machine; a row written again under the key AFTER `at` stands on every
/// machine, whichever of the two arrives first ([`DeleteMark::keeps_out`]). It never orders an erase: a
/// row an erase mark of Memory's keeps out stays out whatever is written later.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeleteMark {
    /// The later of the delete's recording moment and the stamp's moment of the row it took out.
    pub at: core_rows::scope::Moment,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub by_stamp: bool,
}

impl DeleteMark {
    /// True when this mark keeps a row with the stamp `stamp` out of its key: always for a mark for
    /// good; for a mark ordered by stamps, a row stamped at or before the mark's moment (a tie goes to
    /// the delete). It reads the two values alone, so every machine and every way in answers alike.
    pub fn keeps_out(&self, stamp: &core_rows::store::Stamp) -> bool {
        !self.by_stamp || stamp.when <= self.at
    }
    /// The order of two marks of one key: a mark for good over one ordered by stamps; of two ordered
    /// by stamps the later moment. Equal: the later stamp of the two mark rows decides, as for any mark.
    pub(crate) fn rank(&self) -> (bool, core_rows::scope::Moment) {
        (!self.by_stamp, if self.by_stamp { self.at } else { core_rows::scope::Moment(0) })
    }
}

impl AnyMark {
    pub(crate) fn read(row: &Row, table: &Name) -> Option<AnyMark> {
        if *table == TABLE_MARK {
            row.read::<Mark>().map(AnyMark::Memory)
        } else if *table == TABLE_DELETE_MARK {
            // The one reading of Replica's mark (`reach::delete_mark_of`): a row of its table that does not read keeps
            // its key out for good, as its presence always did, on every path that reads a mark.
            Some(AnyMark::Replica(crate::reach::delete_mark_of(row)))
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
    // Two delete marks of Replica's for one key ([`DeleteMark::rank`]): one mark stands, the same on every machine.
    if let (AnyMark::Replica(x), AnyMark::Replica(y)) = (&a, &b) {
        return match x.rank().cmp(&y.rank()) {
            Ordering::Greater => held.clone(),
            Ordering::Less => arriving.clone(),
            Ordering::Equal => base,
        };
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
/// travels and keeps the row from coming back, for good (RP-3; it is handed no kinds, so its mark is
/// never one ordered by stamps). A row of Memory's tables is deleted by Memory's own move, which writes
/// Memory's mark. The mark sits at the whole of the row's world.
pub fn mark_delete(view: &dyn core_rows::store::View, key: &RowKey, at: core_rows::scope::Moment) -> Result<core_rows::store::Batch, Refusal> {
    use core_rows::store::Batch;
    if is_memory_table(&key.table) {
        return Err(Refusal::new(words::NOT_A_MARK, "a row of Memory's tables is deleted by Memory's own move"));
    }
    let Some(row) = view.get(key) else {
        return Ok(Batch::new());
    };
    let batch = delete_mark_beside(view, key, &row, DeleteMark { at, by_stamp: false }, Batch::new());
    let mut removal = crate::reach::Removal::new(view);
    removal.remove(key);
    Ok(batch.and(removal.finish()))
}

/// `batch` with Replica's delete mark `mark` of `key` (held as `row`) put in. A batch that holds a mark
/// of the key already gets no second. A mark that stands here from an earlier delete of the key is
/// replaced only by one that outranks it ([`DeleteMark::rank`]: the row was written again after it and is
/// deleted again), so one mark stands for a key. The mark sits at the whole of the row's world.
fn delete_mark_beside(view: &dyn core_rows::store::View, key: &RowKey, row: &Row, mark: DeleteMark, batch: core_rows::store::Batch) -> core_rows::store::Batch {
    use core_rows::store::Expected;
    let mark_key = crate::unit::mark_key_in(TABLE_DELETE_MARK, key);
    let place = core_rows::scope::Place::whole_world(row.place.world);
    let draft = crate::draft_in_form(mark_key.clone(), crate::KIND_DELETE_MARK, place, &mark);
    match view.get(&mark_key) {
        None => batch.expect(mark_key, Expected::Absent).put(draft),
        Some(held) if held.read_in_form::<DeleteMark>().is_ok_and(|h| h.rank() < mark.rank()) => batch.expect(mark_key, Expected::Version(held.version())).put(draft),
        Some(_) => batch,
    }
}

/// The least moment a commit that applies `batch` may stamp its rows with: `at`, or one past the delete mark ordered by
/// stamps that stands here at a key the batch puts a row under, or one past the row held at such a key where the
/// row's kind travels and is joined by its later stamp, whichever is latest. EVERY commit is stamped from it (the
/// Gate's one commit function calls it, whatever door made the batch: an act, a tick, an open, an arrival). Stamped
/// earlier, a row written again after its delete (in the same millisecond, or on a machine whose clock is behind the
/// one that deleted) would be ordered before the mark and taken away on every machine; and of two copies of a row
/// joined by the later stamp, the write this machine makes last would not be the one that stands (fo-replica-29).
/// It reads values alone: the marks and rows `view` holds and the kinds' declarations.
pub fn stamp_from(
    view: &dyn core_rows::store::View,
    kinds: &core_base::register::Register<core_rows::store::KindDecl>,
    batch: &core_rows::store::Batch,
    at: core_rows::scope::Moment,
) -> core_rows::scope::Moment {
    use core_rows::scope::Moment;
    let past = |m: Moment| Moment(m.0.saturating_add(1));
    let mut from = at;
    for want in &batch.wants {
        match want {
            core_rows::store::Want::Put(put) => {
                if let Some(mark) = crate::reach::delete_mark_here(view, &put.key).filter(|m| m.by_stamp) {
                    from = from.max(past(mark.at));
                }
                let decl = kinds.get(&put.kind);
                let rule = rule_for(decl, &put.key.table, MergeRule::LaterStamp);
                if decl.is_none_or(|d| d.travels()) && matches!(rule, MergeRule::LaterStamp | MergeRule::BothStand) {
                    if let Some(held) = view.get(&put.key) {
                        from = from.max(past(held.stamp.when));
                    }
                    if rule == MergeRule::BothStand {
                        from = from.max(crate::versions_beside::next_moment(view, &put.key, from));
                    }
                }
                // A delete mark of a BothStand row also advances strictly past everything seen on that key,
                // so a machine never writes and deletes one key at the same moment.
                if put.key.table == TABLE_MARK || put.key.table == TABLE_DELETE_MARK {
                    if let Some(marked) = crate::unit::marked_by(&put.key) {
                        let held_decl = view.get(&marked).and_then(|r| kinds.get(&r.kind));
                        if held_decl.is_some_and(|d| d.written_apart == core_rows::store::WrittenApart::BothStand)
                            || view.get(&crate::versions_beside::seen_key(&marked)).is_some()
                        {
                            from = from.max(
                                crate::versions_beside::next_moment(view, &marked, from),
                            );
                        }
                    }
                }
            }
            core_rows::store::Want::Delete(key) => {
                let held_decl = view.get(key).and_then(|r| kinds.get(&r.kind));
                if held_decl.is_some_and(|d| d.written_apart == core_rows::store::WrittenApart::BothStand)
                    || view.get(&crate::versions_beside::seen_key(key)).is_some()
                {
                    from = from.max(crate::versions_beside::next_moment(view, key, from));
                }
            }
            core_rows::store::Want::Owe { .. } => {}
        }
    }
    from
}

/// The ONE call of the Gate's commit door for a body's batch: the batch with Replica's delete mark
/// joined for every plain delete in it of a row this store holds whose kind travels, outside Memory's
/// tables (Memory writes its own mark) and the tables only the core's own moves take out. The commit
/// that applies it is stamped from [`stamp_from`], as every commit is. `view` is the Store's whole
/// snapshot, never an act's narrowed view; `at` is the recording moment of the commit.
///
/// THE DELETE THAT TRAVELS. The mark of a row whose kind is KNOWN here to be joined by its later stamp
/// (a plain row, an entity) is ordered by stamps ([`DeleteMark`]): the row is gone on every machine, and
/// a row written again later under the same key stands on every machine. Its moment is
/// the later of `at` and the stamp of the row deleted, so it covers the row it saw on a machine whose
/// clock is behind. The mark of a row whose kind is joined by identity (a record of a pack's own table),
/// or whose kind is not known here, keeps the key out for good. Beside each mark the batch takes out the
/// row's lineage, archive mark and index entries, as the mark does on a peer; an erase mark of Memory's in
/// the batch takes Replica's delete mark of its row with it. The delete itself and its expectation stay as the body wrote them. A
/// row of a kind that stays on one machine gets no mark. A row the same batch puts again after its
/// delete stands when the batch has landed (new large bytes for a row are given that way): no mark.
///
/// REFUSED, with nothing of the batch to apply, by what stands when the batch has landed (the LAST
/// want about a key):
/// - [`words::RECORD_CONTENT_CHANGED`]: a put that gives a row held here ANOTHER content (kind, place
///   or body), where the kind travels and is joined by identity, by a plain put or a delete followed by
///   a put. On the next machine the two contents would meet as two payloads under one identity (RP-10).
///   The same content put again passes, and so does any content of a kind joined by its later stamp;
/// - [`words::KEY_DELETED_FOR_GOOD`]: a put of a kind that travels under a key whose delete mark for
///   good stands here. The row would stand on this machine alone until the mark comes back and takes it.
///
/// A row that arrives from another machine is never judged here: it lands by [`crate::receive`].
pub fn deletes_that_travel(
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
            Want::Put(put)
                if kinds.get(&put.kind).is_none_or(|d| d.travels()) && crate::reach::delete_mark_here(view, &put.key).is_some_and(|m| !m.by_stamp) =>
            {
                let why = format!(
                    "the batch puts a row under a key of the table {} that was deleted for good; a deleted record's key is not used again: write the row under a new key, or keep content that is deleted and written again in a plain row",
                    put.key.table.as_str()
                );
                return Err(Refusal::new(words::KEY_DELETED_FOR_GOOD, why));
            }
            Want::Delete(key) => deleted.push(key.clone()),
            _ => {}
        }
    }
    let mut beside = crate::reach::Removal::new(view);
    // A row's erase in this batch takes Replica's delete mark of the row with it (`reach::delete_marks_erases_take`).
    let erased = crate::reach::delete_marks_erases_take(view, crate::reach::puts_of(&batch));
    let mut batch = batch.and(erased);
    for key in deleted {
        // A mark names content: none for a row of Memory's tables or of a table only the core's own moves take out,
        // which every peer refuses (`receive::take_mark`) at every exchange.
        if is_memory_table(&key.table) || crate::reach::is_mark_table(&key) || core_rows::store::core_only_table(&key.table).is_some() {
            continue;
        }
        let Some(row) = view.get(&key) else { continue };
        let decl = kinds.get(&row.kind);
        if decl.is_some_and(|d| !d.travels()) {
            continue;
        }
        // A batch that holds a mark of the key already is Replica's own move (`mark_delete`) or Memory's own delete
        // of the row (it writes Memory's mark, for good): its mark and its removal are whole, and it gets no second
        // of either (fo-replica-47).
        let marks = [crate::unit::mark_key_in(TABLE_DELETE_MARK, &key), core_memory::mark_key_of(&key)];
        if batch.wants.iter().any(|w| matches!(w, Want::Put(d) if marks.contains(&d.key))) {
            continue;
        }
        // Ordered by stamps only where the kind is KNOWN here to be joined by its later stamp. Of a kind not known
        // here the order is not guessed: on a machine that knows it as a record, two contents are not ordered by
        // stamps, so the key stays out for good (fo-replica-32).
        let by_stamp = decl.is_some()
            && matches!(
                rule_for(decl, &key.table, MergeRule::LaterStamp),
                MergeRule::LaterStamp | MergeRule::BothStand
            );
        batch = delete_mark_beside(view, &key, &row, DeleteMark { at: at.max(row.stamp.when), by_stamp }, batch);
        // ONE REMOVAL FOR BOTH SIDES (fo-replica-30): what the mark takes out beside the row on a peer that held it
        // (its lineage, its archive mark, its index entries) goes here too, so a row made again under the key
        // meets the same side rows on every machine.
        beside.remove_beside(&key);
    }
    Ok(batch.and(beside.finish()))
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
