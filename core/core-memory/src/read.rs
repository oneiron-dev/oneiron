//! The scoped read (step 2, 4.1 and R4): by id, by kind, by place and by time, and one plain
//! search. Each is handed the reader's [`ScopeValue`] and narrows BEFORE any cut or count: a count
//! never includes a row the reader may not see, and a withheld row gives no hint that it exists
//! (it reads exactly as a row that was never written).

use crate::stored::Body;
use crate::index::{self, Hit, Query};
use crate::life::PresenceState;
use crate::holders::held_admits;
use crate::kept_readers::{Rosters, roster_admits, sources_admit};
use crate::lineage::{admits, lineage_held};
use crate::marks::{presence, presence_and_lineage_of_given};
use crate::moves::claim_row;
use crate::shapes::{ClaimBody, ClaimId, RecordBody, RecordId, TABLE_CLAIM, TABLE_DOCUMENT, claim_key, is_content_table, level_of, record_key};
use crate::{EntityBody, EntityId, TABLE_ENTITY};
use core_base::register::Name;
use core_base::fingerprint::Id;
use core_rows::scope::{Moment, Place, Window};
use core_scope::ScopeValue;
use core_rows::store::{KindDecl, ROWS_A_LOOK, Row, RowKey, View};

pub use core_rows::memory::{Filter, Found, Seen, WordCorpusStats};

/// True when `scope` may be shown this row: it is shown (not archived, deleted or erased), the
/// row's own place, moment and level are admitted, and so is every source. A sealed row goes to
/// the reader rule at the sealed band ([`admits`]): the Owner's scope opens it, no other does.
fn shows(view: &dyn View, rosters: &Rosters<'_>, scope: &ScopeValue, key: &RowKey, row: &Row) -> bool {
    shows_at(view, rosters, scope, key, row, false)
}

/// [`shows`], and with `ignoring_archive` the same rule for a row that carries an archive mark.
fn shows_at(view: &dyn View, rosters: &Rosters<'_>, scope: &ScopeValue, key: &RowKey, row: &Row, ignoring_archive: bool) -> bool {
    shows_by(view, key, row, ignoring_archive, &|level, lineage, holders| admits(scope, row, level, lineage) && held_admits(scope, row, level, lineage, holders) && roster_admits(rosters, scope, key, row, lineage) && readers_field_admits(view, scope, row))
}

/// The row's own readers field (the served floor, decision D1), judged by Scope's one judge
/// (`core_scope::row_readers::field_admits`) BESIDE today's walk of holders lists: the narrower holds (D9's first
/// step). The reader's person is the reader of `own`: a person reads as themself; an agent's or a pack's own id is in
/// no named set and on no roster, so it passes no named or roster term (it fails closed until the Gate hands the person
/// an agent acts for). A roster term reads the room's or thread's row keyed by its id. An absent field adds no term.
/// It can NOT admit a reader the place, moment, band, sources or holders lists of the row do not.
pub fn readers_field_admits(view: &dyn View, own: &ScopeValue, row: &Row) -> bool {
    let on_roster = |of: Id, person: Id, written: Moment| {
        let body = |table| view.get(&RowKey::by_id(table, of)).map(|r| r.body);
        let (room, thread) = (body(core_scope::TABLE_ROOM), body(core_scope::TABLE_THREAD));
        core_scope::row_readers::member_now_or_at(of, room.as_deref(), thread.as_deref(), person, written)
    };
    let at = core_scope::row_readers::HeldAt { place: row.place, written: row.stamp.when };
    core_scope::row_readers::field_admits(own, Some(own.reader), row.readers.as_ref(), at, &on_roster)
}

/// [`readers_field_admits`] for a reader on the way of an act its CALLER started (a pack's own Grant in a port call
/// or a filler act): the terms that name people are judged against `caller`, the act's first caller, who keeps its
/// name through every pack on the way; the band against `own` (`core_scope::row_readers::field_admits_as`). With
/// `caller` the reader itself it is [`readers_field_admits`]. It skips no term.
pub fn readers_field_admits_as(view: &dyn View, own: &ScopeValue, caller: &ScopeValue, row: &Row) -> bool {
    let on_roster = |of: Id, person: Id, written: Moment| {
        let body = |table| view.get(&RowKey::by_id(table, of)).map(|r| r.body);
        let (room, thread) = (body(core_scope::TABLE_ROOM), body(core_scope::TABLE_THREAD));
        core_scope::row_readers::member_now_or_at(of, room.as_deref(), thread.as_deref(), person, written)
    };
    let at = core_scope::row_readers::HeldAt { place: row.place, written: row.stamp.when };
    core_scope::row_readers::field_admits_as(own, caller, row.readers.as_ref(), at, &on_roster)
}

/// [`readers_field_admits`] for a PACK's own Grant in its OWN act (a job under its own Grant, nobody on its way) over
/// a row of its own pack's kind: every term but those that name people
/// (`core_scope::row_readers::field_admits_acting_for_its_holder`). The Gate asks it only so (`NarrowedView`).
pub fn readers_field_admits_acting_for_its_holder(own: &ScopeValue, row: &Row) -> bool {
    let at = core_scope::row_readers::HeldAt { place: row.place, written: row.stamp.when };
    core_scope::row_readers::field_admits_acting_for_its_holder(own, row.readers.as_ref(), at)
}

/// THE test of one content row for a read: its table, its presence, its level, and then `admitted`, the judgement
/// of the reader over the row's level, its lineage and every holders list on the row's way (`crate::holders::on_the_way`:
/// its own, a claim's subject's, each source's; empty for a row nothing held reaches). Every read of Memory's ends
/// here, and a document's read through the entity it is given.
fn shows_by(view: &dyn View, key: &RowKey, row: &Row, ignoring_archive: bool, admitted: &dyn Fn(u8, &crate::lineage::Held, &[core_rows::memory::Holders]) -> bool) -> bool {
    if !is_content_table(&key.table) || key.table == TABLE_DOCUMENT {
        return false;
    }
    let (state, Some(lineage)) = presence_and_lineage_of_given(view, key) else {
        return false;
    };
    match state {
        Some(PresenceState::Shown) => {}
        Some(PresenceState::Archived) if ignoring_archive => {}
        // A seal does not lift an archive mark: a sealed row that is archived stays out of every read.
        Some(PresenceState::Sealed) if ignoring_archive || !crate::marks::is_archived(view, key) => {}
        _ => return false,
    }
    let Some(level) = level_of(view, key, row) else { return false };
    let holders = crate::holders::on_the_way(view, key, Some(row), &lineage);
    admitted(level, &lineage, &holders)
}

/// Reads one row by its key, through the reader's scope. `None` when it is not there and when the
/// reader may not see it: the two are one answer.
pub fn read_row(view: &dyn View, scope: &ScopeValue, key: &RowKey) -> Option<Row> {
    row_with_rosters(view, &Rosters::of(view, scope.reader), scope, key, false)
}

fn row_with_rosters(
    view: &dyn View,
    rosters: &Rosters<'_>,
    scope: &ScopeValue,
    key: &RowKey,
    ignoring_archive: bool,
) -> Option<Row> {
    let row = view.get(key)?;
    shows_at(view, rosters, scope, key, &row, ignoring_archive).then_some(row)
}

/// [`read_row`] for ONE reader's own value, with one thing more: a row that its WRITER stamped at the sealed band
/// is given to that writer ("a sealed row is sealed from everyone else": the person whose row it is opens it, and
/// the Owner). The Gate asks it once for EVERY reader an answer reaches, each with that reader's own value, never
/// with a value met into one: a met value keeps the caller's name, and this rule reads that name. It can NOT
/// reach: a sealed row of another person; a row sealed by its lineage (a source redacted, erased or dropped: the
/// Owner alone opens it, or no one); a row whose place or moment the reader does not reach, or one of whose
/// sources does not admit the reader; a row written by a pack or a machine that acted for the person; an archived,
/// deleted or erased row; an edit of a document; an index entry (a search does not find the row).
pub fn read_row_by_one_reader(view: &dyn View, own: &ScopeValue, key: &RowKey) -> Option<Row> {
    let rosters = Rosters::of(view, own.reader);
    one_reader(view, &rosters, own, key, HoldersOf::Itself)
}

/// [`read_row_by_one_reader`] for a reader on the way of an act its CALLER started (a pack's own Grant in a port
/// call or a filler act): the holders lists and the readers field's terms that name people are judged against
/// `caller`, the value of the act's first caller, who keeps its name through every pack on the way; every other
/// term against `own`. So the writer of a held row is given it through any pack on her act's way and another member
/// is not. The Gate asks it only so (`NarrowedView`); it skips no term.
pub fn read_row_for_its_caller(view: &dyn View, own: &ScopeValue, caller: &ScopeValue, key: &RowKey) -> Option<Row> {
    let rosters = Rosters::of(view, caller.reader);
    one_reader(view, &rosters, own, key, HoldersOf::Caller(caller))
}

/// [`read_row_by_one_reader`] for a PACK's own Grant in its OWN act (a job under its own Grant, with nobody on its
/// way) over a row of its own pack's kind: every term but the holders lists, which name people and never a pack.
/// The Gate asks it only so (`NarrowedView`).
pub fn read_row_acting_for_its_holder(view: &dyn View, own: &ScopeValue, key: &RowKey) -> Option<Row> {
    let rosters = Rosters::of(view, own.reader);
    one_reader(view, &rosters, own, key, HoldersOf::OwnJob)
}

/// Against whom one reader's holders term is judged.
#[derive(Clone, Copy)]
enum HoldersOf<'a> {
    /// The reader itself.
    Itself,
    /// The act's first caller (a pack's Grant on the way of a person's act).
    Caller(&'a ScopeValue),
    /// Nobody: a pack's own job over a row of its own kind.
    OwnJob,
}

fn one_reader(
    view: &dyn View,
    rosters: &Rosters<'_>,
    own: &ScopeValue,
    key: &RowKey,
    of: HoldersOf<'_>,
) -> Option<Row> {
    one_reader_at(view, rosters, own, key, of, false)
}

fn one_reader_at(
    view: &dyn View,
    rosters: &Rosters<'_>,
    own: &ScopeValue,
    key: &RowKey,
    of: HoldersOf<'_>,
    ignoring_archive: bool,
) -> Option<Row> {
    let row = view.get(key)?;
    let roster_who = match of {
        HoldersOf::Caller(caller) => caller,
        HoldersOf::Itself | HoldersOf::OwnJob => own,
    };
    shows_by(view, key, &row, ignoring_archive, &|level, lineage, holders| {
        crate::lineage::admits_one_reader(own, &row, level, lineage)
            && roster_admits(rosters, roster_who, key, &row, lineage)
            && match of {
                HoldersOf::Itself => {
                    held_admits(own, &row, level, lineage, holders)
                        && readers_field_admits(view, own, &row)
                }
                HoldersOf::Caller(caller) => {
                    crate::holders::held_admits_as(own, caller, &row, level, lineage, holders)
                        && readers_field_admits_as(view, own, caller, &row)
                }
                HoldersOf::OwnJob => readers_field_admits_acting_for_its_holder(own, &row),
            }
    })
    .then_some(row)
}

/// THE read of a write's target (piece 0 of the row only named holders read: a row a caller is not shown is a row
/// that caller cannot write, by any path). The row at `key` as ONE reader's own value `own` is shown it, by the judge
/// of every read ([`read_row_by_one_reader`]; with `ignoring_archive`, the same with the archive mark ignored, for
/// a restore and a put over an archived row). A row withheld answers the word of a row that is not there
/// (`memory.no_such_row`), and its caller writes nothing. Every write verb of Memory's own asks it before it writes;
/// a pack's body's moves are handed the act's view, which gives a row only where this judge shows it. A row of
/// a table that is not Memory's content (a pack's plain table, a notion's row) is given as it stands: its own
/// notion and the act's place judge it. It can NOT tell a withheld row from an absent one, and opens no row a read
/// does not.
pub fn write_target(view: &dyn View, own: &ScopeValue, key: &RowKey, ignoring_archive: bool) -> Result<Row, core_base::register::Refusal> {
    let absent = || core_base::register::Refusal::new(crate::words::NO_SUCH_ROW, "no such row");
    let row = view.get(key).ok_or_else(absent)?;
    // The Owner passes the write-side judge for every write move on every row (PERSONBAND-OWNER-READ).
    if core_scope::reader::owner_access(own, &row.place, row.stamp.when) {
        return Ok(row);
    }
    let rosters = Rosters::of(view, own.reader);
    let shown = match key.table {
        ref table if !is_content_table(table) => readers_field_admits(view, own, &row),
        ref table if *table == TABLE_DOCUMENT => {
            given_edit_shown(view, &rosters, own, key, &row) && readers_field_admits(view, own, &row)
        }
        _ => shows_by(view, key, &row, ignoring_archive, &|level, lineage, holders| {
            crate::lineage::admits_one_reader(own, &row, level, lineage)
                && held_admits(own, &row, level, lineage, holders)
                && roster_admits(&rosters, own, key, &row, lineage)
                && readers_field_admits(view, own, &row)
        }),
    };
    shown.then_some(row).ok_or_else(absent)
}

/// The erase's read of its target: [`write_target`] with the archive mark ignored (the Owner's erase reaches every
/// row, a held row he does not hold included). A row not there, and a row of Memory's content that no read shows
/// any more (deleted, its erase begun), pass to the erase as before. It can NOT give the erase a row another reader
/// is shown and this one is not.
pub fn erase_target(view: &dyn View, own: &ScopeValue, key: &RowKey) -> Result<(), core_base::register::Refusal> {
    let readable_now = matches!(presence(view, key), Some(PresenceState::Shown | PresenceState::Archived | PresenceState::Sealed));
    if view.get(key).is_some() && is_content_table(&key.table) && readable_now { write_target(view, own, key, true).map(|_| ()) } else { Ok(()) }
}

/// "Would this reader be given the row but for its archive?" [`read_row`] with ONE thing ignored, the archive
/// mark: the row is judged by the same rule (its place, moment and level, every source, a seal at the sealed
/// band) as if it were not archived, and given as it stands. For the core's judgement of an ARCHIVED row (what a
/// pack is told of it), and for a pack's archived reads and restore of a row of its own kind (`ScopedMemory`, the
/// Gate's door), for every reader of the act. It can NOT reach: a row that is deleted or erased at any
/// stage of its erase, an edit of a document, a side row, or a row the scope does not admit; it lifts no mark.
pub fn read_row_ignoring_archive(view: &dyn View, scope: &ScopeValue, key: &RowKey) -> Option<Row> {
    row_with_rosters(view, &Rosters::of(view, scope.reader), scope, key, true)
}

/// [`read_row_ignoring_archive`] for a pack's Grant on the way of a caller's act
/// (matches [`read_row_for_its_caller`] with the archive mark ignored).
pub fn read_row_ignoring_archive_for_its_caller(
    view: &dyn View,
    own: &ScopeValue,
    caller: &ScopeValue,
    key: &RowKey,
) -> Option<Row> {
    let rosters = Rosters::of(view, caller.reader);
    one_reader_at(view, &rosters, own, key, HoldersOf::Caller(caller), true)
}

/// [`read_row_ignoring_archive`] for a pack's own Grant in its own act over a row of its own pack's
/// kind (matches [`read_row_acting_for_its_holder`] with the archive mark ignored).
pub fn read_row_ignoring_archive_acting_for_its_holder(
    view: &dyn View,
    own: &ScopeValue,
    key: &RowKey,
) -> Option<Row> {
    let rosters = Rosters::of(view, own.reader);
    one_reader_at(view, &rosters, own, key, HoldersOf::OwnJob, true)
}

/// The rows of a table the filter selects and the reader may see, in key order, cut at `limit`
/// (0: no cut). The narrowing comes first; the cut after it.
// CHOICE[C71]: the core narrows before any cut, count or score; a pack ranks only what it is handed.
pub fn read_rows(view: &dyn View, scope: &ScopeValue, table: &Name, filter: &Filter, limit: usize) -> Vec<Seen> {
    read_page(view, scope, table, filter, None, limit).0
}

/// Where a paged read stands: the table, and the key of the last row given. The one cursor of
/// Memory's reads. It names a row its reader was shown and nothing else, and a caller hands it
/// back as it got it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cursor {
    table: Name,
    after: Vec<u8>,
}

/// One page of [`read_rows`]: at most `limit` rows (0: no cut) after `after` (`None`: from the
/// start), and the cursor of the next page when this reader has a further row. The narrowing comes
/// before the cut: a page is never short because of rows the reader may not see, and no cursor
/// names such a row. A cursor of another table gives an empty page.
pub fn read_page(view: &dyn View, scope: &ScopeValue, table: &Name, filter: &Filter, after: Option<&Cursor>, limit: usize) -> (Vec<Seen>, Option<Cursor>) {
    if after.is_some_and(|cursor| cursor.table != *table) {
        return (Vec::new(), None);
    }
    let cut = if limit == 0 { usize::MAX } else { limit };
    let mut seen: Vec<Seen> =
        scoped_rows(view, scope, table, filter, after, cut.saturating_add(1)).collect();
    let more = seen.len() > cut;
    seen.truncate(cut);
    let next = seen.last().filter(|_| more).map(|last| Cursor { table: table.clone(), after: last.key.key.clone() });
    (seen, next)
}

/// The rows of Memory's tables by kind (job oneiron-engine-perf-build-opus-20261229): each row of `memory.entity` filed
/// under its kind's name, kept beside the rows by the store the Gate opens (`core_store::WriteHandle::keep_index`), so
/// that a read of one kind (the vault's ten projects, its people, its tasks) reads the rows of that kind and not every
/// note of the table. No row, stored form or peer's copy carries it.
pub const ENTITY_BY_KIND: core_rows::store::RowIndex =
    core_rows::store::RowIndex { name: Name::new("memory.entity_by_kind"), table: TABLE_ENTITY, keys: filed_by_kind };

/// The rows of `memory.record` by kind, as [`ENTITY_BY_KIND`] files the entities.
pub const RECORD_BY_KIND: core_rows::store::RowIndex = core_rows::store::RowIndex {
    name: Name::new("memory.record_by_kind"),
    table: crate::shapes::TABLE_RECORD,
    keys: filed_by_kind,
};

/// A row is filed under its kind's name alone; rows of one kind follow each other in the order of their keys.
fn filed_by_kind(row: &Row) -> std::collections::BTreeSet<Vec<u8>> {
    std::collections::BTreeSet::from([row.kind.as_str().as_bytes().to_vec()])
}

/// The index of `table` by kind, where Memory keeps one.
pub fn by_kind(table: &Name) -> Option<core_rows::store::RowIndex> {
    [ENTITY_BY_KIND, RECORD_BY_KIND].into_iter().find(|index| index.table == *table)
}

/// One kind's walk of an index by kind ([`matching_rows`]): the rows of its next lot, and where the next lot starts.
struct KindWalk {
    filed: Vec<u8>,
    next: Vec<u8>,
    lot: std::collections::VecDeque<(Vec<u8>, Row)>,
    ended: bool,
}

/// Only a missing index permits a table scan. A deadline ends the whole merge.
enum Refill {
    Ready,
    PastDeadline,
    NoIndex,
}

impl KindWalk {
    /// Reads the next lot of this kind's entries when the last is used up: as many as the page still wants (and one
    /// more), at most [`ROWS_A_LOOK`], as a walk of the table asks.
    fn refill(
        &mut self,
        view: &dyn View,
        index: &core_rows::store::RowIndex,
        left: usize,
    ) -> Refill {
        if !self.lot.is_empty() || self.ended {
            return Refill::Ready;
        }
        let end = [self.filed.as_slice(), &[0]].concat();
        let asked = left.saturating_add(1).min(ROWS_A_LOOK);
        if view.past_deadline() {
            self.ended = true;
            return Refill::PastDeadline;
        }
        let Some(lot) = view.indexed_entries(index, (&self.filed, &self.next), Some(&end), asked)
        else {
            return Refill::NoIndex;
        };
        self.ended = lot.len() < asked;
        if let Some((_, last, _)) = lot.last() {
            self.next = [last.as_slice(), &[0]].concat();
        }
        self.lot.extend(lot.into_iter().map(|(_, key, row)| (key, row)));
        Refill::Ready
    }
}

/// The walks of [`matching_rows`] by kind, each with its first lot read: one for each kind of the filter, from just
/// after `after`. `None`: Memory keeps no index of `table` by kind, or the view keeps none.
fn kind_walks(view: &dyn View, table: &Name, filter: &Filter, after: Option<&[u8]>, left: usize) -> Option<(core_rows::store::RowIndex, Vec<KindWalk>)> {
    let index = by_kind(table)?;
    let next = after.map(|key| [key, &[0]].concat()).unwrap_or_default();
    let mut walks = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for kind in &filter.kinds {
        if !seen.insert(kind) {
            continue;
        }
        let mut walk = KindWalk { filed: kind.as_str().as_bytes().to_vec(), next: next.clone(), lot: Default::default(), ended: false };
        match walk.refill(view, &index, left) {
            Refill::Ready => walks.push(walk),
            Refill::PastDeadline => return Some((index, Vec::new())),
            Refill::NoIndex => return None,
        }
    }
    Some((index, walks))
}

/// A page's rows by one of the two walks of [`matching_rows`].
enum Matching<A, B> {
    ByKind(A),
    Scanned(B),
}

impl<A: Iterator<Item = Seen>, B: Iterator<Item = Seen>> Iterator for Matching<A, B> {
    type Item = Seen;
    fn next(&mut self) -> Option<Seen> {
        match self {
            Matching::ByKind(rows) => rows.next(),
            Matching::Scanned(rows) => rows.next(),
        }
    }
}

/// Walk a page without retaining earlier batches. Only a matching row spends a place on the
/// page, but the next range starts past the last key *read*, even if none were shown. A read of some kinds of a table
/// Memory keeps an index by kind of ([`ENTITY_BY_KIND`], [`RECORD_BY_KIND`]) walks that index for each kind, the walks
/// merged by row key (a row has one kind, so none comes twice): the same rows in the same order as the walk of the
/// table, without reading the rows of other kinds (job oneiron-engine-perf-build-opus-20261229).
pub(crate) fn matching_rows(
    view: &dyn View,
    table: &Name,
    filter: &Filter,
    prefix: &[u8],
    after: Option<&[u8]>,
    limit: usize,
    shown: impl Fn(&RowKey, &Row) -> bool,
) -> impl Iterator<Item = Seen> {
    let mut left = if limit == 0 { usize::MAX } else { limit };
    let walks = (prefix.is_empty() && !filter.kinds.is_empty()).then(|| kind_walks(view, table, filter, after, left)).flatten();
    match walks {
        Some((index, mut walks)) => {
            let (table, filter) = (table.clone(), filter.clone());
            Matching::ByKind(std::iter::from_fn(move || {
                while left > 0 {
                    for walk in walks.iter_mut() {
                        match walk.refill(view, &index, left) {
                            Refill::Ready => {}
                            Refill::PastDeadline => {
                                // A later next() must not drain the other kinds out of order.
                                left = 0;
                                return None;
                            }
                            Refill::NoIndex => return None,
                        }
                    }
                    let walk = walks.iter_mut().filter(|walk| !walk.lot.is_empty()).min_by(|a, b| a.lot[0].0.cmp(&b.lot[0].0))?;
                    let (bytes, row) = walk.lot.pop_front()?;
                    if !filter.selects(&row) {
                        continue;
                    }
                    let key = RowKey::new(table.clone(), bytes);
                    if shown(&key, &row) {
                        left -= 1;
                        return Some(Seen { key, row });
                    }
                }
                None
            }))
        }
        None => Matching::Scanned(matching_rows_scanned(view, table, filter, prefix, after, limit, shown)),
    }
}

/// [`matching_rows`] by a walk of the table itself.
fn matching_rows_scanned(
    view: &dyn View,
    table: &Name,
    filter: &Filter,
    prefix: &[u8],
    after: Option<&[u8]>,
    limit: usize,
    shown: impl Fn(&RowKey, &Row) -> bool,
) -> impl Iterator<Item = Seen> {
    // Range starts are inclusive. Appending zero skips just this key, not its extensions.
    let past = |key: &[u8]| [key, &[0]].concat();
    let mut from = Some(match after {
        Some(key) if key >= prefix => past(key),
        _ => prefix.to_vec(),
    });
    let mut left = if limit == 0 { usize::MAX } else { limit };
    let mut rows = Vec::new().into_iter();
    std::iter::from_fn(move || {
        while left > 0 {
            if rows.as_slice().is_empty() {
                let asked = left.min(ROWS_A_LOOK);
                let start = from.take()?;
                if view.past_deadline() {
                    return None;
                }
                let batch = view.scan_range(table, &start, None, asked);
                if batch.len() == asked {
                    from = batch.last().map(|(key, _)| past(key));
                }
                rows = batch.into_iter();
            }
            let (bytes, row) = rows.next()?;
            if !bytes.starts_with(prefix) {
                return None;
            }
            if !filter.selects(&row) {
                continue;
            }
            let key = RowKey::new(table.clone(), bytes);
            if shown(&key, &row) {
                left -= 1;
                return Some(Seen { key, row });
            }
        }
        None
    })
}

fn scoped_rows(
    view: &dyn View,
    scope: &ScopeValue,
    table: &Name,
    filter: &Filter,
    after: Option<&Cursor>,
    limit: usize,
) -> impl Iterator<Item = Seen> {
    let rosters = Rosters::of(view, scope.reader);
    let after = after.map(|cursor| cursor.after.as_slice());
    matching_rows(view, table, filter, b"", after, limit, move |key, row| {
        shows(view, &rosters, scope, key, row)
    })
}

/// How many rows of a table the filter selects and the reader may see. The rows are weighed for the count, none is
/// handed (`View::weighs`).
pub fn count_rows(view: &dyn View, scope: &ScopeValue, table: &Name, filter: &Filter) -> usize {
    view.weighs(true);
    let count = scoped_rows(view, scope, table, filter, None, 0).count();
    view.weighs(false);
    count
}

/// The rows of one kind the reader may see.
pub fn read_by_kind(view: &dyn View, scope: &ScopeValue, kind: &KindDecl, limit: usize) -> Vec<Seen> {
    read_rows(view, scope, &kind.table, &Filter { kinds: vec![kind.name.clone()], ..Filter::default() }, limit)
}

/// The rows of a table inside a place that the reader may see.
pub fn read_by_place(view: &dyn View, scope: &ScopeValue, table: &Name, place: Place, limit: usize) -> Vec<Seen> {
    read_rows(view, scope, table, &Filter { inside: Some(place), ..Filter::default() }, limit)
}

/// The rows of a table written in a window that the reader may see.
pub fn read_by_time(view: &dyn View, scope: &ScopeValue, table: &Name, written: Window, limit: usize) -> Vec<Seen> {
    read_rows(view, scope, table, &Filter { written, ..Filter::default() }, limit)
}

/// Reads a record through the reader's scope.
pub fn read_record(view: &dyn View, scope: &ScopeValue, id: RecordId) -> Option<(Row, RecordBody)> {
    let row = read_row(view, scope, &record_key(id))?;
    let body = row.body::<RecordBody>()?;
    Some((row, body))
}

/// Reads an entity through the reader's scope (beside the fixed [`crate::read_entity`], which
/// leaves the narrowing to the view the Gate gives).
pub fn read_entity_seen(view: &dyn View, scope: &ScopeValue, id: EntityId) -> Option<(Row, EntityBody)> {
    let row = read_row(view, scope, &RowKey::by_id(TABLE_ENTITY, id.0))?;
    let body = row.body::<EntityBody>()?;
    Some((row, body))
}

/// Reads a claim through the reader's scope.
pub fn read_claim(view: &dyn View, scope: &ScopeValue, subject: EntityId, id: ClaimId) -> Option<(Row, ClaimBody)> {
    let key = claim_key(subject, id);
    read_row(view, scope, &key)?;
    claim_row(view, &key)
}

/// Every claim about an entity the reader may see, replaced and withdrawn ones included: the old
/// beliefs stay readable as history.
pub fn claims_about(view: &dyn View, scope: &ScopeValue, subject: EntityId) -> Vec<(ClaimId, ClaimBody)> {
    let rosters = Rosters::of(view, scope.reader);
    view.scan(&TABLE_CLAIM, &subject.0.to_stored())
        .into_iter()
        .filter_map(|(k, row)| {
            let key = RowKey::new(TABLE_CLAIM, k.clone());
            if !shows(view, &rosters, scope, &key, &row) {
                return None;
            }
            Some((core_rows::memory::claim_of_key(&key)?.1, row.body::<ClaimBody>()?))
        })
        .collect()
}

/// The claims about an entity that the vault believed at `at`, through the reader's scope: belief
/// over time. The instant asked is capped at the trusted present, the moment the reader's scope was
/// made (`scope.at`): a claim believed only from a later moment is not given as believed, whatever
/// instant a caller names. Replaced and withdrawn claims are given for the instants they stood at.
pub fn believed_about(view: &dyn View, scope: &ScopeValue, subject: EntityId, at: core_rows::scope::Moment) -> Vec<(ClaimId, ClaimBody)> {
    let at = at.min(scope.at);
    claims_about(view, scope, subject).into_iter().filter(|(_, claim)| claim.believed_at(at)).collect()
}

/// How the chain of replacements that starts at a claim ends for a reader.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChainEnd {
    /// The last claim of the chain names no successor and none names it.
    Last,
    /// A claim names a successor that the reader is given no claim for: the chain is broken there.
    Broken,
    /// Two claims replace the same one (two machines replaced it apart), or the links run in a
    /// circle: which claim stands is not decided by the links.
    Ambiguous,
}

/// The chain of replacements from one claim on, through the reader's scope: the claims in order,
/// the first included, and how the chain ends. A broken or ambiguous chain is reported, never
/// walked past: the claims given are those up to the fault.
pub fn succession(view: &dyn View, scope: &ScopeValue, subject: EntityId, from: ClaimId) -> (Vec<ClaimId>, ChainEnd) {
    let claims: std::collections::BTreeMap<ClaimId, ClaimBody> = claims_about(view, scope, subject).into_iter().collect();
    let mut chain = Vec::new();
    let mut at = from;
    loop {
        let Some(claim) = claims.get(&at) else { return (chain, ChainEnd::Broken) };
        if chain.contains(&at) {
            return (chain, ChainEnd::Ambiguous);
        }
        chain.push(at);
        let mut next: Vec<ClaimId> = claims.iter().filter(|(_, c)| c.supersedes == Some(at)).map(|(id, _)| *id).collect();
        next.extend(claim.replaced_by.filter(|named| !next.contains(named)));
        match next.as_slice() {
            [] => return (chain, ChainEnd::Last),
            [one] => at = *one,
            _ => return (chain, ChainEnd::Ambiguous),
        }
    }
}

/// True when `scope` is shown one edit of a document: its entity is shown, and the edit's own sources admit
/// the reader. The one rule of an edit, for [`read_document`] and for a body's write of the document.
pub(crate) fn edit_shown(view: &dyn View, scope: &ScopeValue, key: &RowKey) -> bool {
    let rosters = Rosters::of(view, scope.reader);
    view.get(key).is_some_and(|row| given_edit_shown(view, &rosters, scope, key, &row))
}

fn given_edit_shown(
    view: &dyn View,
    rosters: &Rosters<'_>,
    scope: &ScopeValue,
    key: &RowKey,
    row: &Row,
) -> bool {
    let Some(entity) = crate::keys::entity_of_document_row(key, row) else {
        return false;
    };
    row_with_rosters(view, rosters, scope, &crate::entity_key(entity), false)
        .and_then(|given| given.body::<EntityBody>())
        .is_some_and(|body| edit_admits(rosters, scope, row, body.level, &lineage_held(view, key)))
}

/// The rule of one edit once its entity is shown: the edit is judged at the entity's level, with its own sources.
fn edit_admits(
    rosters: &Rosters<'_>,
    scope: &ScopeValue,
    edit: &Row,
    level: u8,
    lineage: &crate::lineage::Held,
) -> bool {
    admits(scope, edit, level, lineage) && sources_admit(rosters, scope, edit, lineage)
}

/// The text document of an entity, through the reader's scope: shown only when the entity is,
/// and when every edit's sources admit the reader (one hidden edit withholds the document).
pub fn read_document(view: &dyn View, scope: &ScopeValue, entity: EntityId) -> Option<String> {
    let rosters = Rosters::of(view, scope.reader);
    let key = crate::entity_key(entity);
    let given = row_with_rosters(view, &rosters, scope, &key, false);
    document_where(view, entity, given, &|edit, level, lineage| {
        edit_admits(&rosters, scope, edit, level, lineage)
    })
}

/// THE fold of a document for a read: the entity as the reader was given it (`None`: not given), then every edit
/// and text operation, each judged by `admitted` at the entity's level with the edit's own lineage; one edit that is not
/// admitted withholds the document whole.
fn document_where(view: &dyn View, entity: EntityId, given: Option<Row>, admitted: &dyn Fn(&Row, u8, &crate::lineage::Held) -> bool) -> Option<String> {
    let (body, raw) = document_admitted_rows(view, entity, given, admitted)?;
    // An erased operation leaves the head missing: the old door answers that too, never an empty text.
    crate::text_ops::read_text_at_with_entity(
        view,
        core_rows::document::DocumentId::head(entity),
        None,
        &body,
        Some(raw),
    )
}

/// The judgement of [`document_where`] alone, with no fold: `Some` where the entity is given and every edit and
/// text operation of its document admits the reader, returning the decoded entity body and raw `memory.document` scan
/// so callers reuse the single scan without re-scanning `TABLE_DOCUMENT`.
type DocumentAdmittedRows = (EntityBody, Vec<(Vec<u8>, Row)>);

fn document_admitted_rows(
    view: &dyn View,
    entity: EntityId,
    given: Option<Row>,
    admitted: &dyn Fn(&Row, u8, &crate::lineage::Held) -> bool,
) -> Option<DocumentAdmittedRows> {
    if !view.document_admitted(entity) {
        return None;
    }
    let body = given?.body::<EntityBody>()?;
    let level = body.level;
    let raw = view.scan(&TABLE_DOCUMENT, &entity.0.to_stored());
    let ok = raw.iter().all(|(k, row)| {
        let key = RowKey::new(TABLE_DOCUMENT, k.clone());
        let is_doc_row = crate::text_ops::op_of_key(&key).is_some()
            || crate::layout_ops::layout_op_of_key(&key).is_some()
            || (crate::keys::document_key_parts(&key).is_some()
                && row.body::<crate::shapes::DocumentEdit>().is_some());
        !is_doc_row || admitted(row, level, &lineage_held(view, &key))
    });
    ok.then_some((body, raw))
}

/// The judgement of [`document_where`] alone, with no fold: `Some` where the entity is given and every edit and
/// text operation of its document admits the reader.
fn document_admitted(view: &dyn View, entity: EntityId, given: Option<Row>, admitted: &dyn Fn(&Row, u8, &crate::lineage::Held) -> bool) -> Option<()> {
    document_admitted_rows(view, entity, given, admitted).map(|_| ())
}

/// Need G37: the document `document` at `at` (`None`: its line as it stands), through the reader's scope: given
/// only where [`read_document`] gives the entity's document (every edit and operation of it admits the reader), and
/// `None` where the version is missing (an operation of it erased, not of this entity, or not here).
pub fn read_document_at(view: &dyn View, scope: &ScopeValue, document: core_rows::document::DocumentId, at: Option<&core_rows::document::Version>) -> Option<core_rows::document::DocumentRead> {
    // Judged without the head's fold: a version that does not hold an erased operation reads, as through every door.
    let rosters = Rosters::of(view, scope.reader);
    let key = crate::entity_key(document.entity);
    let given = row_with_rosters(view, &rosters, scope, &key, false);
    let (body, raw) = document_admitted_rows(view, document.entity, given, &|edit, level, lineage| {
        edit_admits(&rosters, scope, edit, level, lineage)
    })?;
    crate::text_ops::read_at_with_entity(view, document, at, &body, Some(raw))
}

/// [`read_document`] with the archive mark ignored, as [`read_row_ignoring_archive`] is to [`read_row`]: the
/// document of an ARCHIVED entity the reader would be given but for its archive. It can NOT reach more than those
/// two reads: one edit not shown withholds the document whole.
pub fn read_document_ignoring_archive(view: &dyn View, scope: &ScopeValue, entity: EntityId) -> Option<String> {
    let rosters = Rosters::of(view, scope.reader);
    let key = crate::entity_key(entity);
    let given = row_with_rosters(view, &rosters, scope, &key, true);
    document_where(view, entity, given, &|edit, level, lineage| {
        edit_admits(&rosters, scope, edit, level, lineage)
    })
}

/// [`read_document_ignoring_archive`] for a pack's Grant on the way of a caller's act
/// (matches [`read_document_for_its_caller`] with the archive mark ignored).
pub fn read_document_ignoring_archive_for_its_caller(
    view: &dyn View,
    own: &ScopeValue,
    caller: &ScopeValue,
    entity: EntityId,
) -> Option<String> {
    document_by_one_reader_at(view, own, entity, HoldersOf::Caller(caller), true)
}

/// [`read_document_ignoring_archive`] for a pack's own Grant in its own act over an entity of its
/// own pack's kind (matches [`read_document_acting_for_its_holder`] with the archive mark ignored).
pub fn read_document_ignoring_archive_acting_for_its_holder(
    view: &dyn View,
    own: &ScopeValue,
    entity: EntityId,
) -> Option<String> {
    document_by_one_reader_at(view, own, entity, HoldersOf::OwnJob, true)
}

/// [`read_document`] for ONE reader's own value, as [`read_row_by_one_reader`] is to [`read_row`]: the document of
/// an entity that reader is given, a sealed entity of their own writing included, where every edit admits them.
/// It can NOT reach more than that read: an edit of a sealed entity that ANOTHER person wrote withholds the
/// document whole, also from the entity's writer.
pub fn read_document_by_one_reader(view: &dyn View, own: &ScopeValue, entity: EntityId) -> Option<String> {
    document_by_one_reader(view, own, entity, HoldersOf::Itself)
}

/// [`read_document_by_one_reader`] as [`read_row_for_its_caller`] is to [`read_row_by_one_reader`].
pub fn read_document_for_its_caller(view: &dyn View, own: &ScopeValue, caller: &ScopeValue, entity: EntityId) -> Option<String> {
    document_by_one_reader(view, own, entity, HoldersOf::Caller(caller))
}

/// [`read_document_by_one_reader`] as [`read_row_acting_for_its_holder`] is to [`read_row_by_one_reader`].
pub fn read_document_acting_for_its_holder(view: &dyn View, own: &ScopeValue, entity: EntityId) -> Option<String> {
    document_by_one_reader(view, own, entity, HoldersOf::OwnJob)
}

/// The words ONE VERSION of an entity's row was put with: the text the row names (`EntityBody::text_version`), as `view`
/// gives that row, read at the named version and not as the document's line stands, whatever text was put after it.
/// Given only where EVERY one of `readers`, each with its own value, is given the document whole
/// ([`read_document_by_one_reader`]'s rule). `None` too where the row names no text, and where an operation of that
/// text is erased or not on this machine. The document's rows are scanned once.
pub fn read_named_text_by_each_reader(
    view: &dyn View,
    readers: &[ScopeValue],
    entity: EntityId,
) -> Option<String> {
    let view = &crate::text_ops::scanned_once(view, entity);
    let key = crate::entity_key(entity);
    let named = view.get(&key)?.body::<EntityBody>()?.text_version?;
    let given = |own: &ScopeValue| document_given_to_one_reader(view, own, entity);
    if readers.is_empty() || !readers.iter().all(given) {
        return None;
    }
    let head = core_rows::document::DocumentId::head(entity);
    crate::text_ops::read_text_at(view, head, Some(&named))
}

/// True where [`read_document_by_one_reader`]'s rule gives this ONE reader the document whole, judged with no fold: also
/// a document that has no head to read, since an operation of it was erased. What the Gate asks for one version of a row
/// of a document, handed as if it stood at the row's key.
pub fn document_given_to_one_reader(view: &dyn View, own: &ScopeValue, entity: EntityId) -> bool {
    let rosters = Rosters::of(view, own.reader);
    let given = one_reader(view, &rosters, own, &crate::entity_key(entity), HoldersOf::Itself);
    document_admitted(view, entity, given, &|edit, level, lineage| {
        edit_admits_one_reader(&rosters, own, own, edit, level, lineage)
    })
    .is_some()
}

/// The rule of one edit for ONE reader's own value, the edit's sources judged against `roster_who`.
fn edit_admits_one_reader(
    rosters: &Rosters<'_>,
    own: &ScopeValue,
    roster_who: &ScopeValue,
    edit: &Row,
    level: u8,
    lineage: &crate::lineage::Held,
) -> bool {
    crate::lineage::admits_one_reader(own, edit, level, lineage)
        && sources_admit(rosters, roster_who, edit, lineage)
}

fn document_by_one_reader(
    view: &dyn View,
    own: &ScopeValue,
    entity: EntityId,
    of: HoldersOf<'_>,
) -> Option<String> {
    document_by_one_reader_at(view, own, entity, of, false)
}

fn document_by_one_reader_at(
    view: &dyn View,
    own: &ScopeValue,
    entity: EntityId,
    of: HoldersOf<'_>,
    ignoring_archive: bool,
) -> Option<String> {
    let roster_who = match of {
        HoldersOf::Caller(caller) => caller,
        HoldersOf::Itself | HoldersOf::OwnJob => own,
    };
    let rosters = Rosters::of(view, roster_who.reader);
    let given = one_reader_at(
        view,
        &rosters,
        own,
        &crate::entity_key(entity),
        of,
        ignoring_archive,
    );
    document_where(view, entity, given, &|edit, level, lineage| {
        edit_admits_one_reader(&rosters, own, roster_who, edit, level, lineage)
    })
}

/// The one plain search (DESIGN.md 3.5; ARCH-0004 `#one-search`). The index kernels narrow by
/// the same rule as a read before any count, score or cut (every entry carries its row's own
/// marks and its sources'; the index holds only rows that are shown), so they are handed the
/// query's cut (0: no cut). Every hit is read back through the scoped read as a second guard, and
/// so is its row's own place where the query names places. Every row it reads is weighed
/// (`View::weighs`); a hit it returns is handed whole (`View::returns`), one it read and dropped is
/// no use of its row (objective 52).
// TRIAL[memory-5]: since the second pass the index narrows exactly, derived rows included, and is handed the cut; the read back drops nothing in a store kept by Memory's moves.
// OPEN[S1-Q2]: under answer B the indexes and this search leave the core, and the narrowing before the cut cannot stay here.
pub fn plain_search(view: &dyn View, scope: &ScopeValue, query: &Query) -> Vec<Found> {
    let cut = Query { limit: if query.limit == 0 { usize::MAX } else { query.limit }, ..query.clone() };
    view.weighs(true);
    let mut found = narrow_hits(view, scope, index::search(view, scope, &cut), query.limit);
    found.retain(|one| one.row.place.is_inside_one_of(&query.inside));
    view.weighs(false);
    for one in &found {
        view.returns(&one.hit.row);
    }
    found
}

/// Visibility-narrowed corpus document count and per-term document frequencies for `scope`,
/// narrowed further to `inside` when non-empty. Every index row it reads is weighed, never
/// handed whole (`View::weighs`).
pub fn word_corpus_stats(
    view: &dyn View,
    scope: &ScopeValue,
    tables: &[Name],
    inside: &[Place],
    terms: &[String],
) -> WordCorpusStats {
    view.weighs(true);
    let stats = index::corpus_stats(view, scope, tables, inside, terms);
    view.weighs(false);
    stats
}

/// The most rows asked for together ahead of their reads ([`View::ahead`]): one turn of [`read_back`].
const AHEAD_MOST: usize = 64;
/// The rows of a turn once a reader has kept as many items as it was expected to and reads on (a reader it hands
/// them to passed some over): as many as a view over files asks the disk for together.
const AHEAD_PAST_EXPECTED: usize = 8;

/// What the reader of one item made of it ([`read_back`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HitRead {
    /// Read and kept, or handed on: one item fewer is expected.
    Kept,
    /// Read and passed over: the reader is not given its row, or the row lies outside the places asked for.
    Dropped,
    /// No more are read: the reader has enough, or the act has spent its time.
    Enough,
}

/// How far [`read_back`] reads the items of a question: what holds between two of its reads. Every caller says which of
/// the two; there is no default, so a call that says neither does not compile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HowFar {
    /// While the act has time. [`read_back`] itself asks the view for the time before each item
    /// ([`View::has_time_for`], with the items it has read for this question so far): on a no it reads no more and
    /// takes no more, and the reader answers with what it was given by then.
    WhileTheActHasTime,
    /// To the last item, whatever the time: the answer is used as a whole (a body builds its writes on the rows of a
    /// scan), or the reader asks for the time by a rule of its own.
    Whole,
}

/// The one way the rows a question reads whole are read, by every reader of a question's bodies (objective 52, piece
/// A2 and its fix-hold): the hits it reads back, and the entries it judges by the rows they stand for. `items` hands
/// them in their order to the sink it is given until the sink says false; `row_of` names the row each is read by
/// (`None`: it reads none whole); `read` reads them in turns. Before each turn the rows of all its items are asked for
/// together ([`View::ahead`]), so that a view over files opens the packed pieces of their bodies eight at a time.
/// `how_far` says whether it reads them while the act has time or to the last one.
///
/// `limit` is how many items the reader is expected to keep (0: every one). A turn holds the next of them still
/// expected, at most 64 (`AHEAD_MOST`), and the turns go on until the reader has enough (it says so,
/// [`HitRead::Enough`]) or no item is left; a reader that reads on past `limit` (a reader it hands them to passed some
/// over) reads the rest eight at a time. So a turn holds fewer than eight items only where fewer are expected or left.
pub fn read_back<T>(
    view: &dyn View,
    how_far: HowFar,
    limit: usize,
    items: impl FnOnce(&mut dyn FnMut(T) -> bool),
    row_of: impl Fn(&T) -> Option<RowKey>,
    read: impl FnMut(T) -> HitRead,
) {
    let expected = if limit == 0 { usize::MAX } else { limit };
    let mut turns = Turns {
        view,
        how_far,
        row_of,
        reader: read,
        expected,
        looked: 0,
        kept: 0,
        enough: false,
        turn: Vec::new(),
    };
    items(&mut |item: T| turns.take(item));
    if !turns.enough {
        turns.read_turn();
    }
}

/// The row a hit is read by in [`read_back`]: the row it is a hit of.
pub fn row_of_hit(hit: &Hit) -> Option<RowKey> {
    Some(hit.row.clone())
}

/// The items of a list handed in their order to [`read_back`]'s sink, until it wants no more.
pub fn in_order<T>(items: Vec<T>) -> impl FnOnce(&mut dyn FnMut(T) -> bool) {
    move |take: &mut dyn FnMut(T) -> bool| {
        for item in items {
            if !take(item) {
                return;
            }
        }
    }
}

/// The items of one question taken in turns ([`read_back`]).
struct Turns<'v, T, R, F> {
    view: &'v dyn View,
    how_far: HowFar,
    row_of: R,
    reader: F,
    /// How many items the reader is expected to keep.
    expected: usize,
    /// How many items it has read for this question so far, over all its turns.
    looked: usize,
    kept: usize,
    /// The reader said it has enough, or the act's time is over: no item is taken or read any more.
    enough: bool,
    /// The items taken since the last turn was read.
    turn: Vec<T>,
}

impl<T, R: Fn(&T) -> Option<RowKey>, F: FnMut(T) -> HitRead> Turns<'_, T, R, F> {
    /// Takes the next item into the turn, and reads the turn once it holds as many items as are still expected, at
    /// most [`AHEAD_MOST`] ([`AHEAD_PAST_EXPECTED`] once as many were kept as were expected). False: no more are taken.
    fn take(&mut self, item: T) -> bool {
        if self.enough {
            return false;
        }
        self.turn.push(item);
        let left = self.expected.saturating_sub(self.kept);
        let most = if left == 0 { AHEAD_PAST_EXPECTED } else { left.min(AHEAD_MOST) };
        if self.turn.len() >= most {
            self.read_turn();
        }
        !self.enough
    }

    /// Asks for the rows of the turn's items together, then reads the items in their order until the reader has
    /// enough or, where they are read while the act has time, its time is over.
    fn read_turn(&mut self) {
        let turn = std::mem::take(&mut self.turn);
        let rows: Vec<RowKey> = turn.iter().filter_map(&self.row_of).collect();
        if !rows.is_empty() {
            self.view.ahead(&rows);
        }
        for item in turn {
            if self.how_far == HowFar::WhileTheActHasTime && !self.view.has_time_for(self.looked) {
                self.enough = true;
                return;
            }
            self.looked += 1;
            match (self.reader)(item) {
                HitRead::Kept => self.kept += 1,
                HitRead::Dropped => {}
                HitRead::Enough => {
                    self.enough = true;
                    return;
                }
            }
        }
    }
}

/// Reads hits back through the reader's scope ([`read_back`]), then cuts at `limit` (0: no cut). Past the act's
/// deadline the best of them alone ([`HowFar::WhileTheActHasTime`]).
pub fn narrow_hits(view: &dyn View, scope: &ScopeValue, hits: Vec<Hit>, limit: usize) -> Vec<Found> {
    let rosters = Rosters::of(view, scope.reader);
    let mut found = Vec::new();
    read_back(view, HowFar::WhileTheActHasTime, limit, in_order(hits), row_of_hit, |hit: Hit| {
        let row = view.get(&hit.row).filter(|row| shows(view, &rosters, scope, &hit.row, row));
        let Some(row) = row else {
            return HitRead::Dropped;
        };
        found.push(Found { hit, row });
        if found.len() == limit { HitRead::Enough } else { HitRead::Kept }
    });
    found
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod scoped_reads {
    use super::*;
    use crate::lineage::{Lineage, SealCause, SourceMark, lineage_draft, lineage_key};
    use crate::marks::archive_draft;
    use crate::shapes::{KIND_DOCUMENT_EDIT, KIND_LINEAGE};
    use crate::{DocumentEdit, Source, Writer, WriterClass, document_key, entity_draft, entity_key};
    use core_base::fingerprint::Purpose;
    use core_rows::conversation::{ConversationId, TurnId, turn_key};
    use core_rows::scope::level;
    use core_rows::store::{Batch, Change, Draft, ReaderRule, Stamp};
    use core_scope::reader::{Proved, reader_scope};
    use core_scope::roles::RoomRoles;
    use core_scope::room::RoomRoster;
    use core_scope::{Actor, ActorKind, KIND_ROOM_ROSTER, TABLE_ROOM};
    use core_store::Store;
    use std::cell::{Cell, RefCell};
    use std::collections::BTreeMap;

    const HELD: Name = Name::new("test.held");

    struct CountingView<'a> {
        inner: &'a dyn View,
        gets: RefCell<BTreeMap<RowKey, usize>>,
        room_scans: Cell<usize>,
    }

    impl View for CountingView<'_> {
        fn get(&self, key: &RowKey) -> Option<Row> {
            *self.gets.borrow_mut().entry(key.clone()).or_default() += 1;
            self.inner.get(key)
        }

        fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
            if *table == TABLE_ROOM {
                self.room_scans.set(self.room_scans.get() + 1);
            }
            self.inner.scan(table, prefix)
        }

        fn seq(&self) -> u64 {
            self.inner.seq()
        }

        fn kind_of(&self, kind: &Name) -> Option<ReaderRule> {
            (*kind == HELD).then_some(ReaderRule::Holders).or_else(|| self.inner.kind_of(kind))
        }
    }

    #[test]
    fn shows_by_avoids_self_reget_and_duplicate_lineage_reads_and_hoists_document_rosters() {
        let id = |s: &str| Id::of(Purpose::new("test.memory.judge"), &[s.as_bytes()]);
        let place = Place::whole_world(id("world"));
        let maker = Actor { who: id("member"), kind: ActorKind::Human };
        let room = RoomRoster::make_at(place, RoomRoles::shipped(), &maker, Moment(1))
            .unwrap()
            .roster;
        let sights = room.sights_of(&maker.who);
        let member = reader_scope(maker.who, Moment(3), Proved::Sights(&sights));
        let owner = reader_scope(id("owner"), Moment(3), Proved::Owner { worlds: &[place.world] });
        let stamp = Stamp {
            who: maker.who,
            when: Moment(2),
            basis: id("act"),
            machine: id("machine"),
        };
        let note = EntityBody::new(Name::new("test.note"), "note");
        let origins = ["normal", "archived", "sealed", "both", "bad"];
        let [normal, archived, sealed, both, unreadable] =
            origins.map(|origin| crate::entity_id(&note.kind, origin.as_bytes()));
        let held = crate::entity_id(&HELD, b"held");
        let mut batch = Batch::new().put(entity_draft(held, place, &EntityBody::new(HELD, "held")));
        for entity in [normal, archived, sealed, both, unreadable] {
            batch = batch.put(entity_draft(entity, place, &note));
        }
        let mut redacted = Lineage::default();
        redacted.seal(SealCause::SourceRedacted);
        let damaged = lineage_key(&entity_key(unreadable));
        batch = batch
            .put(archive_draft(&entity_key(archived), place, stamp.when))
            .put(archive_draft(&entity_key(both), place, stamp.when))
            .put(lineage_draft(&entity_key(sealed), place, &redacted))
            .put(lineage_draft(&entity_key(both), place, &redacted))
            .put(Draft::new(damaged, KIND_LINEAGE, place, Vec::new()));

        // Both edits cite a turn no longer here. Its marked place makes each ask the room roster.
        let room_key = RowKey::by_id(TABLE_ROOM, room.room());
        batch = batch.put(Draft::new(room_key, KIND_ROOM_ROSTER, place, room.to_bytes()));
        let turn = turn_key(ConversationId::of(&[b"chat"]), TurnId::of(&[b"turn"]));
        let mark = SourceMark::Seen { place, written: stamp.when, level: level::PRIVATE };
        let mut from_turn = Lineage::default();
        from_turn.written_from.insert(turn.clone());
        from_turn.sources.insert(turn, mark);
        for (number, insert) in [(1, "a"), (2, "b")] {
            let key = document_key(normal, number, maker.who);
            let edit = DocumentEdit {
                entity: normal,
                offset: number as usize - 1,
                remove: 0,
                insert: insert.into(),
                writer: Writer { id: maker.who, class: WriterClass::Human },
                source: Source::UserStated,
                follows: (number == 2).then_some(1),
            };
            batch = batch
                .put(lineage_draft(&key, place, &from_turn))
                .put(crate::stored::draft(key, KIND_DOCUMENT_EDIT, place, &edit));
        }
        let (store, mut handle) = Store::open_in_memory();
        handle.apply(Change::from_batch(batch, &stamp)).unwrap();
        let snapshot = store.snapshot();
        let view = CountingView {
            inner: &snapshot,
            gets: RefCell::default(),
            room_scans: Cell::new(0),
        };
        let key = entity_key(normal);
        assert!(read_row(&view, &member, &key).is_some());
        assert_eq!(view.gets.borrow()[&key], 1);
        assert_eq!(view.gets.borrow()[&lineage_key(&key)], 1);

        for entity in [held, sealed] {
            assert!(read_row(&view, &member, &entity_key(entity)).is_none());
            assert!(read_row(&view, &owner, &entity_key(entity)).is_some());
        }
        assert!(read_row(&view, &member, &entity_key(archived)).is_none());
        assert!(read_row_ignoring_archive(&view, &member, &entity_key(archived)).is_some());
        assert!(read_row(&view, &owner, &entity_key(both)).is_none());
        assert!(read_row_ignoring_archive(&view, &owner, &entity_key(both)).is_some());
        assert!(read_row_ignoring_archive(&view, &member, &entity_key(both)).is_none());
        assert!(read_row(&view, &member, &entity_key(unreadable)).is_none());
        assert!(read_row(&view, &owner, &entity_key(unreadable)).is_none());

        view.room_scans.set(0);
        assert_eq!(read_document(&view, &member, normal).as_deref(), Some("ab"));
        for number in [1, 2] {
            let edit = document_key(normal, number, maker.who);
            assert_eq!(view.gets.borrow()[&lineage_key(&edit)], 1);
        }
        assert_eq!(view.room_scans.get(), 1);
        let outsider = ScopeValue { reader: id("outsider"), ..member };
        assert!(read_document(&view, &outsider, normal).is_none());
    }

    #[test]
    fn kind_walks_deduplicates_repeated_kinds_in_filter() {
        use crate::shapes::{TABLE_RECORD, record_id};
        use core_rows::scope::Window;
        use std::collections::BTreeSet;

        let id = |s: &str| Id::of(Purpose::new("test.memory.kind_dedup"), &[s.as_bytes()]);
        let place = Place::whole_world(id("world"));
        let owner = reader_scope(
            id("owner"),
            Moment(3),
            Proved::Owner {
                worlds: &[place.world],
            },
        );
        let stamp = Stamp {
            who: id("writer"),
            when: Moment(2),
            basis: id("act"),
            machine: id("machine"),
        };
        let k1 = Name::new("test.note");
        let k2 = Name::new("test.other");
        let r1 = Name::new("test.rec");

        let e1 = crate::entity_id(&k1, b"first");
        let e2 = crate::entity_id(&k1, b"second");
        let e3 = crate::entity_id(&k2, b"third");
        let rec = record_id(&r1, b"rec-one");
        let rec_body = RecordBody {
            text: "hello".into(),
            fields: BTreeMap::new(),
            writer: Writer {
                id: stamp.who,
                class: WriterClass::Human,
            },
            source: Source::UserStated,
            level: level::PUBLIC,
            occurred: None,
        };

        let batch = Batch::new()
            .put(entity_draft(e1, place, &EntityBody::new(k1.clone(), "one")))
            .put(entity_draft(e2, place, &EntityBody::new(k1.clone(), "two")))
            .put(entity_draft(
                e3,
                place,
                &EntityBody::new(k2.clone(), "three"),
            ))
            .put(crate::stored::draft(
                record_key(rec),
                r1.clone(),
                place,
                &rec_body,
            ));

        let (store, mut handle) = Store::open_in_memory();
        handle.keep_index(ENTITY_BY_KIND);
        handle.keep_index(RECORD_BY_KIND);
        handle.apply(Change::from_batch(batch, &stamp)).unwrap();
        let snapshot = store.snapshot();

        assert!(
            snapshot
                .indexed_entries(&ENTITY_BY_KIND, (k1.as_str().as_bytes(), b""), None, 8)
                .is_some(),
            "test exercises the indexed kind_walks path"
        );

        let repeated = Filter {
            kinds: vec![k1.clone(), k1.clone(), k2.clone(), k1.clone()],
            inside: None,
            written: Window::ALWAYS,
        };
        let distinct = Filter {
            kinds: vec![k1.clone(), k2.clone()],
            inside: None,
            written: Window::ALWAYS,
        };

        let got: Vec<RowKey> = read_rows(&snapshot, &owner, &TABLE_ENTITY, &repeated, 0)
            .into_iter()
            .map(|seen| seen.key)
            .collect();
        let expected: Vec<RowKey> = read_rows(&snapshot, &owner, &TABLE_ENTITY, &distinct, 0)
            .into_iter()
            .map(|seen| seen.key)
            .collect();
        assert_eq!(got.len(), 3);
        assert_eq!(got.iter().collect::<BTreeSet<_>>().len(), 3);
        assert_eq!(got, expected);

        let limited: Vec<RowKey> = matching_rows(
            &snapshot,
            &TABLE_ENTITY,
            &Filter {
                kinds: vec![k1.clone(), k1.clone()],
                inside: None,
                written: Window::ALWAYS,
            },
            b"",
            None,
            2,
            |_, _| true,
        )
        .map(|seen| seen.key)
        .collect();
        assert_eq!(limited.len(), 2);
        assert_eq!(limited.iter().collect::<BTreeSet<_>>().len(), 2);

        let recs: Vec<RowKey> = read_rows(
            &snapshot,
            &owner,
            &TABLE_RECORD,
            &Filter {
                kinds: vec![r1.clone(), r1.clone()],
                inside: None,
                written: Window::ALWAYS,
            },
            0,
        )
        .into_iter()
        .map(|seen| seen.key)
        .collect();
        assert_eq!(recs, vec![record_key(rec)]);
    }

    #[test]
    fn read_row_and_document_ignoring_archive_honor_caller_and_own_job_and_fail_closed() {
        use crate::holders::holders_key;
        use crate::marks::{Mark, mark_key};
        use crate::shapes::KIND_DELETE_MARK;
        use core_rows::memory::{Holders, KIND_HOLDERS};
        use core_rows::readers::Readers;
        use core_rows::scope::Sight;

        let id = |s: &str| Id::of(Purpose::new("test.memory.archived_held"), &[s.as_bytes()]);
        let place = Place::whole_world(id("world"));
        let other_place = Place::whole_world(id("other-world"));
        let writer = Actor { who: id("writer"), kind: ActorKind::Human };
        let other = Actor { who: id("other"), kind: ActorKind::Human };
        let pack_id = id("pack");

        let room = RoomRoster::make_at(place, RoomRoles::shipped(), &writer, Moment(1))
            .unwrap()
            .roster;
        let writer_sights = room.sights_of(&writer.who);
        let writer_scope = reader_scope(writer.who, Moment(10), Proved::Sights(&writer_sights));
        let other_scope = ScopeValue {
            reader: other.who,
            ..writer_scope.clone()
        };
        let owner_scope =
            reader_scope(id("owner"), Moment(10), Proved::Owner { worlds: &[place.world] });
        let pack_scope = ScopeValue {
            reader: pack_id,
            at: Moment(10),
            sights: vec![Sight {
                place,
                window: Window::ALWAYS,
                floor: level::PRIVATE,
            }],
        };
        let pack_other_world = ScopeValue {
            reader: pack_id,
            at: Moment(10),
            sights: vec![Sight {
                place: other_place,
                window: Window::ALWAYS,
                floor: level::PRIVATE,
            }],
        };
        let stamp = Stamp {
            who: writer.who,
            when: Moment(2),
            basis: id("act"),
            machine: id("machine"),
        };

        let make_held = |label: &str| -> EntityBody {
            let mut body = EntityBody::new(HELD, label);
            body.level = level::PRIVATE;
            body
        };
        let [
            archived_held,
            withheld_edit,
            roster_edit,
            deleted_held,
            sealed_archived,
            missing_doc,
        ] = [
            "archived_held",
            "withheld_edit",
            "roster_edit",
            "deleted_held",
            "sealed_archived",
            "missing_doc",
        ]
        .map(|origin| crate::entity_id(&HELD, origin.as_bytes()));

        let mut batch = Batch::new();
        let room_key = RowKey::by_id(TABLE_ROOM, room.room());
        batch = batch.put(Draft::new(room_key, KIND_ROOM_ROSTER, place, room.to_bytes()));

        let writer_readers = Some(Readers::named([writer.who]));
        for (entity, label) in [
            (archived_held, "archived held"),
            (withheld_edit, "withheld edit"),
            (roster_edit, "roster edit"),
            (deleted_held, "deleted held"),
            (sealed_archived, "sealed archived"),
            (missing_doc, "missing doc"),
        ] {
            let ekey = entity_key(entity);
            batch = batch
                .put(
                    entity_draft(entity, place, &make_held(label))
                        .with_readers(writer_readers.clone()),
                )
                .put(
                    crate::stored::draft(
                        holders_key(&ekey),
                        KIND_HOLDERS,
                        place,
                        &Holders::of_writer(writer.who),
                    )
                    .with_readers(writer_readers.clone()),
                )
                .put(archive_draft(&ekey, place, stamp.when));
        }

        let put_edit = |batch: Batch,
                        entity: EntityId,
                        number: u64,
                        offset: usize,
                        insert: &str,
                        follows: Option<u64>,
                        lin: Option<&Lineage>|
         -> Batch {
            let dkey = document_key(entity, number, writer.who);
            let edit = DocumentEdit {
                entity,
                offset,
                remove: 0,
                insert: insert.into(),
                writer: Writer {
                    id: writer.who,
                    class: WriterClass::Human,
                },
                source: Source::UserStated,
                follows,
            };
            let batch = batch.put(crate::stored::draft(
                dkey.clone(),
                KIND_DOCUMENT_EDIT,
                place,
                &edit,
            ));
            match lin {
                Some(lineage) => batch.put(lineage_draft(&dkey, place, lineage)),
                None => batch,
            }
        };

        // 1. Clean archived held entity + document.
        batch = put_edit(batch, archived_held, 1, 0, "private archived body", None, None);

        // 2. Archived held entity with a second edit citing an out-of-place source.
        let outside_src = entity_key(crate::entity_id(&HELD, b"outside"));
        let mut outside_lin = Lineage::default();
        outside_lin.written_from.insert(outside_src.clone());
        outside_lin.sources.insert(
            outside_src,
            SourceMark::Seen {
                place: other_place,
                written: stamp.when,
                level: level::PRIVATE,
            },
        );
        batch = put_edit(batch, withheld_edit, 1, 0, "clean ", None, None);
        batch = put_edit(
            batch,
            withheld_edit,
            2,
            6,
            "secret",
            Some(1),
            Some(&outside_lin),
        );

        // 3. Archived held entity whose edit cites a room turn
        // (writer is on roster; pack/other are not).
        let turn = turn_key(ConversationId::of(&[b"chat"]), TurnId::of(&[b"turn"]));
        let mut from_turn = Lineage::default();
        from_turn.written_from.insert(turn.clone());
        from_turn.sources.insert(
            turn,
            SourceMark::Seen {
                place,
                written: stamp.when,
                level: level::PRIVATE,
            },
        );
        batch = put_edit(batch, roster_edit, 1, 0, "room words", None, Some(&from_turn));

        // 4. Deleted held entity (must fail closed even with ignoring_archive).
        batch = put_edit(batch, deleted_held, 1, 0, "deleted body", None, None).put(
            crate::stored::draft(
                mark_key(&entity_key(deleted_held)),
                KIND_DELETE_MARK,
                place,
                &Mark::Deleted {
                    at: stamp.when,
                    by_retention: false,
                    parts: Vec::new(),
                    kind: Some(HELD),
                },
            ),
        );

        // 5. Sealed + archived held entity
        // (pack must never open sealed rows under Caller or OwnJob).
        let mut redacted = Lineage::default();
        redacted.seal(SealCause::SourceRedacted);
        batch = put_edit(batch, sealed_archived, 1, 0, "sealed body", None, None).put(
            lineage_draft(&entity_key(sealed_archived), place, &redacted),
        );

        // 6. Archived held entity with an unreadable edit lineage (must withhold document whole).
        let broken_edit_key = document_key(missing_doc, 1, writer.who);
        batch = put_edit(batch, missing_doc, 1, 0, "unreadable edit", None, None).put(
            Draft::new(
                lineage_key(&broken_edit_key),
                KIND_LINEAGE,
                place,
                Vec::new(),
            ),
        );

        let (store, mut handle) = Store::open_in_memory();
        handle.apply(Change::from_batch(batch, &stamp)).unwrap();
        let snapshot = store.snapshot();
        let view = CountingView {
            inner: &snapshot,
            gets: RefCell::default(),
            room_scans: Cell::new(0),
        };

        // --- Archived held entity with readable document ---
        let ah_key = entity_key(archived_held);
        assert!(read_row(&view, &writer_scope, &ah_key).is_none());
        assert!(read_document(&view, &writer_scope, archived_held).is_none());

        // Plain `ignoring_archive` (`Itself`): writer and owner read; other and pack fail closed.
        assert!(read_row_ignoring_archive(&view, &writer_scope, &ah_key).is_some());
        assert!(read_row_ignoring_archive(&view, &owner_scope, &ah_key).is_some());
        assert!(read_row_ignoring_archive(&view, &other_scope, &ah_key).is_none());
        assert!(read_row_ignoring_archive(&view, &pack_scope, &ah_key).is_none());
        assert_eq!(
            read_document_ignoring_archive(&view, &writer_scope, archived_held).as_deref(),
            Some("private archived body")
        );
        assert_eq!(
            read_document_ignoring_archive(&view, &owner_scope, archived_held).as_deref(),
            Some("private archived body")
        );
        assert!(read_document_ignoring_archive(&view, &other_scope, archived_held).is_none());
        assert!(read_document_ignoring_archive(&view, &pack_scope, archived_held).is_none());

        // `Caller`: pack acting for writer/owner reads;
        // pack for non-holder or out-of-place pack fails closed.
        assert!(
            read_row_ignoring_archive_for_its_caller(&view, &pack_scope, &writer_scope, &ah_key)
                .is_some()
        );
        assert!(
            read_row_ignoring_archive_for_its_caller(&view, &pack_scope, &owner_scope, &ah_key)
                .is_some()
        );
        assert!(
            read_row_ignoring_archive_for_its_caller(&view, &pack_scope, &other_scope, &ah_key)
                .is_none()
        );
        assert!(
            read_row_ignoring_archive_for_its_caller(
                &view,
                &pack_other_world,
                &writer_scope,
                &ah_key
            )
            .is_none()
        );
        assert_eq!(
            read_document_ignoring_archive_for_its_caller(
                &view,
                &pack_scope,
                &writer_scope,
                archived_held
            )
            .as_deref(),
            Some("private archived body")
        );
        assert_eq!(
            read_document_ignoring_archive_for_its_caller(
                &view,
                &pack_scope,
                &owner_scope,
                archived_held
            )
            .as_deref(),
            Some("private archived body")
        );
        assert!(
            read_document_ignoring_archive_for_its_caller(
                &view,
                &pack_scope,
                &other_scope,
                archived_held
            )
            .is_none()
        );
        assert!(
            read_document_ignoring_archive_for_its_caller(
                &view,
                &pack_other_world,
                &writer_scope,
                archived_held
            )
            .is_none()
        );

        // `OwnJob`: pack in-place reads; out-of-place pack still fails closed.
        assert!(
            read_row_ignoring_archive_acting_for_its_holder(&view, &pack_scope, &ah_key).is_some()
        );
        assert!(
            read_row_ignoring_archive_acting_for_its_holder(&view, &pack_other_world, &ah_key)
                .is_none()
        );
        assert_eq!(
            read_document_ignoring_archive_acting_for_its_holder(&view, &pack_scope, archived_held)
                .as_deref(),
            Some("private archived body")
        );
        assert!(
            read_document_ignoring_archive_acting_for_its_holder(
                &view,
                &pack_other_world,
                archived_held
            )
            .is_none()
        );

        // --- Withheld edit withholds the document whole under Caller and OwnJob ---
        let we_key = entity_key(withheld_edit);
        assert!(
            read_row_ignoring_archive_for_its_caller(&view, &pack_scope, &writer_scope, &we_key)
                .is_some()
        );
        assert!(
            read_row_ignoring_archive_acting_for_its_holder(&view, &pack_scope, &we_key).is_some()
        );
        assert!(
            read_document_ignoring_archive_for_its_caller(
                &view,
                &pack_scope,
                &writer_scope,
                withheld_edit
            )
            .is_none()
        );
        assert!(
            read_document_ignoring_archive_acting_for_its_holder(&view, &pack_scope, withheld_edit)
                .is_none()
        );

        // --- Edit citing room turn honors caller roster under Caller, fails under OwnJob ---
        assert_eq!(
            read_document_ignoring_archive_for_its_caller(
                &view,
                &pack_scope,
                &writer_scope,
                roster_edit
            )
            .as_deref(),
            Some("room words")
        );
        assert!(
            read_document_ignoring_archive_for_its_caller(
                &view,
                &pack_scope,
                &other_scope,
                roster_edit
            )
            .is_none()
        );
        assert!(
            read_document_ignoring_archive_acting_for_its_holder(&view, &pack_scope, roster_edit)
                .is_none()
        );

        // --- Deleted row fails closed everywhere ---
        let del_key = entity_key(deleted_held);
        assert!(read_row_ignoring_archive(&view, &owner_scope, &del_key).is_none());
        assert!(
            read_row_ignoring_archive_for_its_caller(&view, &pack_scope, &writer_scope, &del_key)
                .is_none()
        );
        assert!(
            read_row_ignoring_archive_acting_for_its_holder(&view, &pack_scope, &del_key).is_none()
        );
        assert!(
            read_document_ignoring_archive_for_its_caller(
                &view,
                &pack_scope,
                &writer_scope,
                deleted_held
            )
            .is_none()
        );
        assert!(
            read_document_ignoring_archive_acting_for_its_holder(&view, &pack_scope, deleted_held)
                .is_none()
        );

        // --- Sealed + archived row stays sealed from pack under Caller and OwnJob ---
        let sa_key = entity_key(sealed_archived);
        assert!(read_row_ignoring_archive(&view, &owner_scope, &sa_key).is_some());
        assert_eq!(
            read_document_ignoring_archive(&view, &owner_scope, sealed_archived).as_deref(),
            Some("sealed body")
        );
        assert!(
            read_row_ignoring_archive_for_its_caller(&view, &pack_scope, &writer_scope, &sa_key)
                .is_none()
        );
        assert!(
            read_row_ignoring_archive_for_its_caller(&view, &pack_scope, &owner_scope, &sa_key)
                .is_none()
        );
        assert!(
            read_row_ignoring_archive_acting_for_its_holder(&view, &pack_scope, &sa_key).is_none()
        );
        assert!(
            read_document_ignoring_archive_for_its_caller(
                &view,
                &pack_scope,
                &writer_scope,
                sealed_archived
            )
            .is_none()
        );
        assert!(
            read_document_ignoring_archive_acting_for_its_holder(
                &view,
                &pack_scope,
                sealed_archived
            )
            .is_none()
        );

        // --- Unreadable edit lineage withholds archived document whole ---
        let md_key = entity_key(missing_doc);
        assert!(
            read_row_ignoring_archive_for_its_caller(&view, &pack_scope, &writer_scope, &md_key)
                .is_some()
        );
        assert!(
            read_row_ignoring_archive_acting_for_its_holder(&view, &pack_scope, &md_key).is_some()
        );
        assert!(
            read_document_ignoring_archive_for_its_caller(
                &view,
                &pack_scope,
                &writer_scope,
                missing_doc
            )
            .is_none()
        );
        assert!(
            read_document_ignoring_archive_acting_for_its_holder(&view, &pack_scope, missing_doc)
                .is_none()
        );
    }
}
