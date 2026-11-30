//! The scoped read (step 2, 4.1 and R4): by id, by kind, by place and by time, and one plain
//! search. Each is handed the reader's [`ScopeValue`] and narrows BEFORE any cut or count: a count
//! never includes a row the reader may not see, and a withheld row gives no hint that it exists
//! (it reads exactly as a row that was never written).

use crate::index::{self, Hit, Query};
use crate::life::PresenceState;
use crate::lineage::{admits, lineage_of};
use crate::marks::presence;
use crate::moves::{claim_row, document_edits, splice};
use crate::shapes::{ClaimBody, ClaimId, RecordBody, RecordId, TABLE_CLAIM, TABLE_DOCUMENT, claim_key, is_content_table, level_of, record_key};
use crate::{EntityBody, EntityId, TABLE_ENTITY};
use core_base::register::Name;
use core_rows::scope::{Place, Window};
use core_scope::ScopeValue;
use core_rows::store::{KindDecl, Row, RowKey, View};

/// A row the reader may see.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seen {
    pub key: RowKey,
    pub row: Row,
}

/// True when `scope` may be shown this row: it is shown (not archived, deleted, erased or
/// sealed), the row's own place, moment and level are admitted, and so is every source.
fn shows(view: &dyn View, scope: &ScopeValue, key: &RowKey, row: &Row) -> bool {
    if !is_content_table(&key.table) || key.table == TABLE_DOCUMENT {
        return false;
    }
    if presence(view, key) != Some(PresenceState::Shown) {
        return false;
    }
    let Some(level) = level_of(view, key, row) else { return false };
    admits(scope, row, level, lineage_of(view, key).as_ref())
}

/// Reads one row by its key, through the reader's scope. `None` when it is not there and when the
/// reader may not see it: the two are one answer.
pub fn read_row(view: &dyn View, scope: &ScopeValue, key: &RowKey) -> Option<Row> {
    let row = view.get(key)?;
    shows(view, scope, key, &row).then_some(row)
}

/// What a read by kind, place and time selects. Every part is optional; an empty filter selects
/// every row of the table.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Filter {
    /// Only rows of these kinds; empty means every kind.
    pub kinds: Vec<Name>,
    /// Only rows that sit inside this place.
    pub inside: Option<Place>,
    /// Only rows written in this window (the recording clock).
    pub written: Window,
}

impl Filter {
    pub(crate) fn selects(&self, row: &Row) -> bool {
        (self.kinds.is_empty() || self.kinds.contains(&row.kind))
            && self.inside.is_none_or(|p| row.place.is_inside(&p))
            && self.written.contains(row.stamp.when)
    }
}

/// The rows of a table the filter selects and the reader may see, in key order, cut at `limit`
/// (0: no cut). The narrowing comes first; the cut after it.
// CHOICE[C71]: the core narrows before any cut, count or score; a pack ranks only what it is handed.
pub fn read_rows(view: &dyn View, scope: &ScopeValue, table: &Name, filter: &Filter, limit: usize) -> Vec<Seen> {
    let seen = view
        .scan(table, b"")
        .into_iter()
        .map(|(k, row)| (RowKey::new(table.clone(), k), row))
        .filter(|(key, row)| filter.selects(row) && shows(view, scope, key, row))
        .map(|(key, row)| Seen { key, row });
    if limit == 0 { seen.collect() } else { seen.take(limit).collect() }
}

/// How many rows of a table the filter selects and the reader may see.
pub fn count_rows(view: &dyn View, scope: &ScopeValue, table: &Name, filter: &Filter) -> usize {
    read_rows(view, scope, table, filter, 0).len()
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
    let body = row.read::<RecordBody>()?;
    Some((row, body))
}

/// Reads an entity through the reader's scope (beside the fixed [`crate::read_entity`], which
/// leaves the narrowing to the view the Gate gives).
pub fn read_entity_seen(view: &dyn View, scope: &ScopeValue, id: EntityId) -> Option<(Row, EntityBody)> {
    let row = read_row(view, scope, &RowKey::by_id(TABLE_ENTITY, id.0))?;
    let body = row.read::<EntityBody>()?;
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
    view.scan(&TABLE_CLAIM, &subject.0.to_stored())
        .into_iter()
        .filter_map(|(k, row)| {
            let key = RowKey::new(TABLE_CLAIM, k.clone());
            if !shows(view, scope, &key, &row) {
                return None;
            }
            let id = core_base::fingerprint::Id::from_stored(k.get(33..)?)?;
            Some((ClaimId(id), row.read::<ClaimBody>()?))
        })
        .collect()
}

/// The text document of an entity, through the reader's scope: shown only when the entity is,
/// and when every edit's sources admit the reader (one hidden edit withholds the document).
pub fn read_document(view: &dyn View, scope: &ScopeValue, entity: EntityId) -> Option<String> {
    let (_, body) = read_entity_seen(view, scope, entity)?;
    let mut text = String::new();
    for (key, edit_row, edit) in document_edits(view, entity) {
        if !admits(scope, &edit_row, body.level, lineage_of(view, &key).as_ref()) {
            return None;
        }
        text = splice(&text, edit.offset, edit.remove, &edit.insert);
    }
    Some(text)
}

/// A hit of the plain search, read back through the reader's scope.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub hit: Hit,
    pub row: Row,
}

/// The one plain search (DESIGN.md 3.5; ARCH-0004 `#one-search`). The index kernels narrow by
/// the same rule as a read before any count, score or cut (every entry carries its row's own
/// marks and its sources'; the index holds only rows that are shown), so they are handed the
/// query's cut (0: no cut). Every hit is read back through the scoped read as a second guard.
// TRIAL[memory-5]: since the second pass the index narrows exactly, derived rows included, and is handed the cut; the read back drops nothing in a store kept by Memory's moves.
// OPEN[S1-Q2]: under answer B the indexes and this search leave the core, and the narrowing before the cut cannot stay here.
pub fn plain_search(view: &dyn View, scope: &ScopeValue, query: &Query) -> Vec<Found> {
    let cut = Query { limit: if query.limit == 0 { usize::MAX } else { query.limit }, ..query.clone() };
    narrow_hits(view, scope, index::search(view, scope, &cut), query.limit)
}

/// Reads hits back through the reader's scope, then cuts at `limit` (0: no cut).
pub fn narrow_hits(view: &dyn View, scope: &ScopeValue, hits: Vec<Hit>, limit: usize) -> Vec<Found> {
    let found = hits.into_iter().filter_map(|hit| read_row(view, scope, &hit.row).map(|row| Found { hit, row }));
    if limit == 0 { found.collect() } else { found.take(limit).collect() }
}
