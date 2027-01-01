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

    /// Whether [`Self::document`] gives a live document, for a caller that wants none of its words.
    fn gives_document(&self, entity: EntityId) -> bool {
        self.document_rows(entity, false)
            .is_some_and(|(body, raw)| crate::text_ops::head_reads(self.view, entity, &body, raw))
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

/// Whether [`read_document_by_one_reader`] gives the document: the same judgement, with no text made.
pub fn document_reads_by_one_reader(view: &dyn View, own: &ScopeValue, entity: EntityId) -> bool {
    Reader::new(view, own, Audience::Individual).gives_document(entity)
}

/// Whether [`read_document_for_its_caller`] gives the document.
pub fn document_reads_for_its_caller(
    view: &dyn View,
    own: &ScopeValue,
    caller: &ScopeValue,
    entity: EntityId,
) -> bool {
    Reader::new(view, own, Audience::Caller(caller)).gives_document(entity)
}

/// Whether [`read_document_acting_for_its_holder`] gives the document.
pub fn document_reads_acting_for_its_holder(
    view: &dyn View,
    own: &ScopeValue,
    entity: EntityId,
) -> bool {
    Reader::new(view, own, Audience::OwnJob).gives_document(entity)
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
