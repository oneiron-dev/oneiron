//! Reads apply scope before any cut, score or count. A withheld row must be indistinguishable
//! from an absent one.

use crate::holders::{held_admits_as, on_the_way};
use crate::index::{self, Hit, Query};
use crate::kept_readers::{Rosters, roster_admits, sources_admit};
use crate::life::PresenceState;
use crate::lineage::{Held, admits, admits_one_reader, lineage_held};
use crate::marks::{presence, presence_and_lineage_of_given};
use crate::moves::no_such_row;
use crate::shapes::{
    ClaimBody, ClaimId, RecordBody, RecordId, TABLE_CLAIM, TABLE_DOCUMENT, claim_key,
    is_content_table, level_of, record_key,
};
use crate::stored::Body;
use crate::{EntityBody, EntityId, TABLE_ENTITY};
use core_base::fingerprint::Id;
use core_base::register::Name;
use core_rows::scope::{Moment, Place, Window};
use core_rows::store::{KindDecl, ROWS_A_LOOK, Row, RowKey, View};
use core_scope::{
    ScopeValue,
    row_readers::{self, HeldAt},
};

pub use core_rows::memory::{Filter, Found, Seen, WordCorpusStats};

fn membership(view: &dyn View) -> impl Fn(Id, Id, Moment) -> bool {
    move |of, person, written| {
        let body = |table| view.get(&RowKey::by_id(table, of)).map(|r| r.body);
        let room = body(core_scope::TABLE_ROOM);
        let thread = body(core_scope::TABLE_THREAD);
        row_readers::member_now_or_at(of, room.as_deref(), thread.as_deref(), person, written)
    }
}

fn held_at(row: &Row) -> HeldAt {
    HeldAt {
        place: row.place,
        written: row.stamp.when,
    }
}

/// The readers field adds restrictions to the band, lineage and holders checks. A missing
/// field adds none. A named or roster term requires a person.
pub fn readers_field_admits(view: &dyn View, own: &ScopeValue, row: &Row) -> bool {
    row_readers::field_admits(
        own,
        Some(own.reader),
        row.readers.as_ref(),
        held_at(row),
        &membership(view),
    )
}

/// A pack acting for a caller keeps its own band. The first caller supplies the identity
/// for named and roster terms through the entire call chain.
pub fn readers_field_admits_as(
    view: &dyn View,
    own: &ScopeValue,
    caller: &ScopeValue,
    row: &Row,
) -> bool {
    row_readers::field_admits_as(
        own,
        caller,
        row.readers.as_ref(),
        held_at(row),
        &membership(view),
    )
}

/// Only for the Gate's check of a pack's own job on a row of its own kind.
/// Terms naming people do not apply, but band restrictions still do.
pub fn readers_field_admits_acting_for_its_holder(own: &ScopeValue, row: &Row) -> bool {
    row_readers::field_admits_acting_for_its_holder(own, row.readers.as_ref(), held_at(row))
}

#[derive(Clone, Copy)]
enum Audience<'a> {
    /// A scope may be the meet of several readers. It cannot use the writer exception.
    Scoped,
    Individual,
    Caller(&'a ScopeValue),
    OwnJob,
}

/// Bind the roster cache to the same identity for the row and every edit or source.
/// A caller never supplies the pack's sight or band.
struct Reader<'a> {
    view: &'a dyn View,
    own: &'a ScopeValue,
    audience: Audience<'a>,
    person: &'a ScopeValue,
    rosters: Rosters<'a>,
}

impl<'a> Reader<'a> {
    fn new(view: &'a dyn View, own: &'a ScopeValue, audience: Audience<'a>) -> Self {
        let person = match audience {
            Audience::Caller(caller) => caller,
            _ => own,
        };
        Self {
            view,
            own,
            audience,
            person,
            rosters: Rosters::of(view, person.reader),
        }
    }

    fn admits(&self, row: &Row, level: u8, lineage: &Held) -> bool {
        match self.audience {
            Audience::Scoped => admits(self.own, row, level, lineage),
            _ => admits_one_reader(self.own, row, level, lineage),
        }
    }

    fn shows(&self, key: &RowKey, row: &Row, ignoring_archive: bool) -> bool {
        if !is_content_table(&key.table) || key.table == TABLE_DOCUMENT {
            return false;
        }
        let (state, Some(lineage)) = presence_and_lineage_of_given(self.view, key) else {
            return false;
        };
        match state {
            Some(PresenceState::Shown) => {}
            Some(PresenceState::Archived) if ignoring_archive => {}
            // A seal does not lift an archive mark.
            Some(PresenceState::Sealed)
                if ignoring_archive || !crate::marks::is_archived(self.view, key) => {}
            _ => return false,
        }
        let Some(level) = level_of(self.view, key, row) else {
            return false;
        };
        let holders = on_the_way(self.view, key, Some(row), &lineage);
        if !self.admits(row, level, &lineage) {
            return false;
        }
        let roster = || roster_admits(&self.rosters, self.person, key, row, &lineage);
        let held = || held_admits_as(self.own, self.person, row, level, &lineage, &holders);
        match self.audience {
            Audience::Scoped | Audience::Individual => {
                held() && roster() && readers_field_admits(self.view, self.own, row)
            }
            Audience::Caller(caller) => {
                roster() && held() && readers_field_admits_as(self.view, self.own, caller, row)
            }
            Audience::OwnJob => {
                roster() && readers_field_admits_acting_for_its_holder(self.own, row)
            }
        }
    }

    fn row(&self, key: &RowKey, ignoring_archive: bool) -> Option<Row> {
        let row = self.view.get(key)?;
        self.shows(key, &row, ignoring_archive).then_some(row)
    }
}

/// A withheld row and a missing one both return `None`.
pub fn read_row(view: &dyn View, scope: &ScopeValue, key: &RowKey) -> Option<Row> {
    Reader::new(view, scope, Audience::Scoped).row(key, false)
}

/// A writer may open their own row stamped at the sealed band. A lineage seal,
/// an archive, an inadmissible source, place or time still bars the row.
/// The Gate must ask separately for each reader, never with their scopes met.
pub fn read_row_by_one_reader(view: &dyn View, own: &ScopeValue, key: &RowKey) -> Option<Row> {
    Reader::new(view, own, Audience::Individual).row(key, false)
}

/// A pack on a caller's act. Holders, rosters and named readers use the first caller.
pub fn read_row_for_its_caller(
    view: &dyn View,
    own: &ScopeValue,
    caller: &ScopeValue,
    key: &RowKey,
) -> Option<Row> {
    Reader::new(view, own, Audience::Caller(caller)).row(key, false)
}

/// A pack's own job reading a row of its own kind, with no caller on the way.
pub fn read_row_acting_for_its_holder(
    view: &dyn View,
    own: &ScopeValue,
    key: &RowKey,
) -> Option<Row> {
    Reader::new(view, own, Audience::OwnJob).row(key, false)
}

/// Check a write against the same visibility rules as a read. The Owner may write
/// every row. Non-Memory rows still require the act's place and their own notion's checks.
pub fn write_target(
    view: &dyn View,
    own: &ScopeValue,
    key: &RowKey,
    ignoring_archive: bool,
) -> Result<Row, core_base::register::Refusal> {
    let row = view.get(key).ok_or_else(no_such_row)?;
    if core_scope::reader::owner_access(own, &row.place, row.stamp.when) {
        return Ok(row);
    }
    let shown = if !is_content_table(&key.table) {
        readers_field_admits(view, own, &row)
    } else if key.table == TABLE_DOCUMENT {
        Reader::new(view, own, Audience::Scoped).shows_edit(key, &row)
            && readers_field_admits(view, own, &row)
    } else {
        Reader::new(view, own, Audience::Individual).shows(key, &row, ignoring_archive)
    };
    shown.then_some(row).ok_or_else(no_such_row)
}

/// An erase may proceed on an absent row or a row already past the readable stages.
pub fn erase_target(
    view: &dyn View,
    own: &ScopeValue,
    key: &RowKey,
) -> Result<(), core_base::register::Refusal> {
    let readable_now = matches!(
        presence(view, key),
        Some(PresenceState::Shown | PresenceState::Archived | PresenceState::Sealed)
    );
    if view.get(key).is_some() && is_content_table(&key.table) && readable_now {
        write_target(view, own, key, true)?;
    }
    Ok(())
}

/// For restore and archived reads. Only the archive mark is ignored.
pub fn read_row_ignoring_archive(view: &dyn View, scope: &ScopeValue, key: &RowKey) -> Option<Row> {
    Reader::new(view, scope, Audience::Scoped).row(key, true)
}

/// [`read_row_for_its_caller`] ignoring only the archive mark.
pub fn read_row_ignoring_archive_for_its_caller(
    view: &dyn View,
    own: &ScopeValue,
    caller: &ScopeValue,
    key: &RowKey,
) -> Option<Row> {
    Reader::new(view, own, Audience::Caller(caller)).row(key, true)
}

/// [`read_row_acting_for_its_holder`] ignoring only the archive mark.
pub fn read_row_ignoring_archive_acting_for_its_holder(
    view: &dyn View,
    own: &ScopeValue,
    key: &RowKey,
) -> Option<Row> {
    Reader::new(view, own, Audience::OwnJob).row(key, true)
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

fn scoped_rows<'read>(
    view: &'read dyn View,
    scope: &'read ScopeValue,
    table: &Name,
    filter: &Filter,
    after: Option<&Cursor>,
    limit: usize,
) -> impl Iterator<Item = Seen> {
    let reader = Reader::new(view, scope, Audience::Scoped);
    let after = after.map(|cursor| cursor.after.as_slice());
    matching_rows(view, table, filter, b"", after, limit, move |key, row| {
        reader.shows(key, row, false)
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
    let row = read_row(view, scope, &key)?;
    let body = row.body::<ClaimBody>()?;
    Some((row, body))
}

/// Every claim about an entity the reader may see, replaced and withdrawn ones included: the old
/// beliefs stay readable as history.
pub fn claims_about(view: &dyn View, scope: &ScopeValue, subject: EntityId) -> Vec<(ClaimId, ClaimBody)> {
    let reader = Reader::new(view, scope, Audience::Scoped);
    view.scan(&TABLE_CLAIM, &subject.0.to_stored())
        .into_iter()
        .filter_map(|(k, row)| {
            let key = RowKey::new(TABLE_CLAIM, k);
            if !reader.shows(&key, &row, false) {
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

/// An edit is visible only through its entity and with its own sources admitted.
pub(crate) fn edit_shown(view: &dyn View, scope: &ScopeValue, key: &RowKey) -> bool {
    view.get(key)
        .is_some_and(|row| Reader::new(view, scope, Audience::Scoped).shows_edit(key, &row))
}

type DocumentRows = (EntityBody, Vec<(Vec<u8>, Row)>);

impl Reader<'_> {
    fn shows_edit(&self, key: &RowKey, edit: &Row) -> bool {
        let Some(entity) = crate::keys::entity_of_document_row(key, edit) else {
            return false;
        };
        self.row(&crate::entity_key(entity), false)
            .and_then(|row| row.body::<EntityBody>())
            .is_some_and(|body| self.edit_admitted(key, edit, body.level))
    }

    fn edit_admitted(&self, key: &RowKey, edit: &Row, level: u8) -> bool {
        let lineage = lineage_held(self.view, key);
        self.admits(edit, level, &lineage)
            && sources_admit(&self.rosters, self.person, edit, &lineage)
    }

    /// One hidden operation withholds the whole document. Pass the checked scan to the
    /// fold so it cannot see a different set of operations or pay for a second scan.
    fn document_rows(&self, entity: EntityId, ignoring_archive: bool) -> Option<DocumentRows> {
        let given = self.row(&crate::entity_key(entity), ignoring_archive);
        if !self.view.document_admitted(entity) {
            return None;
        }
        let body = given?.body::<EntityBody>()?;
        let raw = self.view.scan(&TABLE_DOCUMENT, &entity.0.to_stored());
        for (k, row) in &raw {
            let key = RowKey::new(TABLE_DOCUMENT, k.clone());
            if crate::keys::in_document(&key, row) && !self.edit_admitted(&key, row, body.level) {
                return None;
            }
        }
        Some((body, raw))
    }

    fn document(&self, entity: EntityId, ignoring_archive: bool) -> Option<String> {
        let (body, raw) = self.document_rows(entity, ignoring_archive)?;
        crate::text_ops::read_text_at_with_entity(
            self.view,
            core_rows::document::DocumentId::head(entity),
            None,
            &body,
            Some(raw),
        )
    }
}

/// Read the head only if the entity and every edit admit the reader.
pub fn read_document(view: &dyn View, scope: &ScopeValue, entity: EntityId) -> Option<String> {
    Reader::new(view, scope, Audience::Scoped).document(entity, false)
}

/// A past version may remain readable when the head includes an erased operation.
/// Check the whole document's visibility without requiring its head to fold.
pub fn read_document_at(
    view: &dyn View,
    scope: &ScopeValue,
    document: core_rows::document::DocumentId,
    at: Option<&core_rows::document::Version>,
) -> Option<core_rows::document::DocumentRead> {
    let (body, raw) =
        Reader::new(view, scope, Audience::Scoped).document_rows(document.entity, false)?;
    crate::text_ops::read_at_with_entity(view, document, at, &body, Some(raw))
}

/// [`read_document`] ignoring only the archive mark.
pub fn read_document_ignoring_archive(
    view: &dyn View,
    scope: &ScopeValue,
    entity: EntityId,
) -> Option<String> {
    Reader::new(view, scope, Audience::Scoped).document(entity, true)
}

/// [`read_document_for_its_caller`] ignoring only the archive mark.
pub fn read_document_ignoring_archive_for_its_caller(
    view: &dyn View,
    own: &ScopeValue,
    caller: &ScopeValue,
    entity: EntityId,
) -> Option<String> {
    Reader::new(view, own, Audience::Caller(caller)).document(entity, true)
}

/// [`read_document_acting_for_its_holder`] ignoring only the archive mark.
pub fn read_document_ignoring_archive_acting_for_its_holder(
    view: &dyn View,
    own: &ScopeValue,
    entity: EntityId,
) -> Option<String> {
    Reader::new(view, own, Audience::OwnJob).document(entity, true)
}

/// A writer can read a sealed entity of their own, but an edit written by another
/// person can still withhold the document.
pub fn read_document_by_one_reader(
    view: &dyn View,
    own: &ScopeValue,
    entity: EntityId,
) -> Option<String> {
    Reader::new(view, own, Audience::Individual).document(entity, false)
}

/// [`read_document_by_one_reader`] as [`read_row_for_its_caller`] is to [`read_row_by_one_reader`].
pub fn read_document_for_its_caller(
    view: &dyn View,
    own: &ScopeValue,
    caller: &ScopeValue,
    entity: EntityId,
) -> Option<String> {
    Reader::new(view, own, Audience::Caller(caller)).document(entity, false)
}

/// [`read_document_by_one_reader`] as [`read_row_acting_for_its_holder`] is to [`read_row_by_one_reader`].
pub fn read_document_acting_for_its_holder(
    view: &dyn View,
    own: &ScopeValue,
    entity: EntityId,
) -> Option<String> {
    Reader::new(view, own, Audience::OwnJob).document(entity, false)
}

/// Read the version pinned by this entity row, even if the head has moved.
/// Every reader must see the entire document. Missing pins, erased
/// operations and incomplete replicas give the same result as a withheld row.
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

/// The visibility check alone, including when the head no longer folds.
pub fn document_given_to_one_reader(view: &dyn View, own: &ScopeValue, entity: EntityId) -> bool {
    Reader::new(view, own, Audience::Individual)
        .document_rows(entity, false)
        .is_some()
}

/// The one plain search (DESIGN.md 3.5; ARCH-0004 `#one-search`). The index kernels narrow by
/// the same rule as a read before any count, score or cut (every entry carries its row's own
/// marks and its sources'; the index holds only rows that are shown), so they are handed the
/// query's cut (0: no cut). Every hit is read back through the scoped read as a second guard, and
/// so is its row's own place where the query names places. Every row it reads is weighed
/// (`View::weighs`); a hit it returns is handed whole (`View::returns`), one it read and dropped is
/// no use of its row (objective 52).
// TRIAL[memory-5]: the index must narrow derived rows before applying the cut.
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
    let reader = Reader::new(view, scope, Audience::Scoped);
    let mut found = Vec::new();
    read_back(view, HowFar::WhileTheActHasTime, limit, in_order(hits), row_of_hit, |hit: Hit| {
        let row = reader.row(&hit.row, false);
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
