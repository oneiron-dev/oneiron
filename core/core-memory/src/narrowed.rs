//! The read door for a body behind a view the Gate narrowed (third pass; notes-2, verbs-a-1,
//! gate-g3-25, gate-g3-27). The same reads as `crate::read` and the one plain search, with no
//! [`core_scope::ScopeValue`]: they TRUST THE VIEW to have dropped what the reader may not see.
//!
//! **Hand these only a view the Gate narrowed** (G3's `NarrowedView` for a pack's body). That view
//! gives a content row only where every reader passes Memory's own read (`crate::read_row`), a
//! side row only where the row it is about is given, and, for the search to be exact, an index
//! row only where [`crate::index::entry_admitted`] admits it for every reader. What goes wrong
//! otherwise:
//! - handed the whole view (a core body's, or the Store's snapshot), these doors show the reader
//!   every row the store holds and count every row in every score, as if it could see the whole
//!   vault. The only rule still kept is a row's presence: an archived, deleted, erasing or sealed
//!   row is withheld, the Owner included, because that is no reader's scope;
//! - handed a view that narrows rows but gives every index row, the search returns only rows the
//!   reader may see (each hit is read back through the view), but rows it may not see still count
//!   in every word's frequency and in the corpus, so they move every score and every rank (#9980,
//!   #10215): a leak of what exists;
//! - handed a view that gives no index row (G3 as built, gate-g3-27), the search finds nothing.

//!
//! Card T13 decided the other way round, and [`scoped`] is that door: a body is handed the
//! reader's scope SEALED ([`ReaderScope`]) and Memory's reads and search take it with the query,
//! so every row and every index entry is admitted by that one value, whatever the view gives. The
//! functions of this module's root that take no scope stay until the pack contract hands the
//! sealed value over (`MemoryCalls`), then go.

// TRIAL[join-T13]: the view-trusting reads below stay only until `MemoryCalls` takes the sealed scope; then `scoped` is this module and they go (with `index::search_narrowed`, `graph_walk_narrowed` and `Narrowing::View`).

use crate::stored::Body;
use crate::body_moves::SideRows;
use crate::index::{self, Hit, Query};
use crate::life::PresenceState;
use crate::marks::presence_of_given;
use crate::moves::claim_row;
use core_rows::document::{DocumentId, DocumentRead, TextChange, Version};
use core_rows::layout::{CutWritten, DocumentCut, DocumentEdits};
use crate::read::{
    Filter, Found, HitRead, HowFar, Seen, WordCorpusStats, in_order, read_back, row_of_hit,
};
use crate::shapes::{ClaimBody, ClaimId, RecordBody, RecordId, TABLE_CLAIM, TABLE_DOCUMENT, claim_key, is_content_table, level_of, record_key};
use crate::{EntityBody, EntityId, TABLE_ENTITY};
use core_base::fingerprint::Id;
use core_base::register::Name;
use core_rows::scope::{Moment, Place, ScopeValue, Sight, Window, level};
use core_rows::store::{KindDecl, Row, RowKey, View};

pub use core_rows::scope::ReaderScope;

/// What Memory seals into a [`ReaderScope`]: the value the Gate made, under a type no other crate can name. So a
/// `ReaderScope` that Memory did not seal opens here as nothing, and no holder reads a sight out of one.
struct Sealed(ScopeValue);

/// The scope Memory sealed into `reader`; `None` for a value made anywhere else, which admits no row.
fn opened(reader: &ReaderScope) -> Option<&ScopeValue> {
    reader.held::<Sealed>().map(|sealed| &sealed.0)
}

/// Memory's two moves on the seam's sealed scope. The Gate (which names this crate; a pack cannot) seals the
/// reader it made from proved facts; anyone who holds a sealed scope may ask for less of it.
pub trait ScopeSeal {
    /// Seals the value the Gate made (`core_scope::reader::reader_scope`, met with everyone the answer reaches).
    fn sealed(made_by_the_gate: ScopeValue) -> Self;
    /// Less of this scope: only rows inside `place`, written at or after `from`. It is the meet of the two
    /// (Scope's `met_into_one`), so asking for a wider place or an earlier start changes nothing.
    fn less(&self, place: Place, from: Option<Moment>) -> Self;
}

impl ScopeSeal for ReaderScope {
    fn sealed(made_by_the_gate: ScopeValue) -> ReaderScope {
        ReaderScope::holding(Sealed(made_by_the_gate))
    }
    fn less(&self, place: Place, from: Option<Moment>) -> ReaderScope {
        let Some(scope) = opened(self) else { return self.clone() };
        let asked = Sight { place, window: Window { from, until: None }, floor: level::SEALED };
        let asked = ScopeValue { reader: scope.reader, at: scope.at, sights: vec![asked] };
        ReaderScope::holding(Sealed(core_scope::reader::met_into_one(scope, &[asked])))
    }
}

/// Memory's reads and its one search for a body, by the reader's sealed scope: the scoped read
/// (`crate::read`) and the one search, asked with the value the Gate sealed. Two readers at one
/// place with different sight get different rows, hits, scores and counts from the same body.
// CHOICE[T13]: a body's read and search are admitted by the sealed scope the Gate filled, never by a scope the body built.
pub mod scoped {
    use super::{ReaderScope, opened};
    use crate::index::{Narrowing, Query};
    use crate::read::{self, Filter, Found, Seen, WordCorpusStats};
    use core_base::fingerprint::Id;
    use core_base::register::Name;
    use core_rows::scope::Place;
    use core_rows::store::{Row, RowKey, View};

    pub fn read_row(view: &dyn View, reader: &ReaderScope, key: &RowKey) -> Option<Row> {
        read::read_row(view, opened(reader)?, key)
    }
    /// The stored vector of the row at `key`, and its space. Where [`read_row`] does not give its reader the row there is
    /// none, as for a row that has no vector.
    pub fn stored_vector(
        view: &dyn View,
        reader: &ReaderScope,
        key: &RowKey,
    ) -> Option<(Vec<f32>, Id)> {
        let scope = opened(reader)?;
        read::read_row(view, scope, key)?;
        crate::index::vector_held(view, Narrowing::Scope(scope), key)
    }
    pub fn read_rows(view: &dyn View, reader: &ReaderScope, table: &Name, filter: &Filter, limit: usize) -> Vec<Seen> {
        opened(reader).map(|scope| read::read_rows(view, scope, table, filter, limit)).unwrap_or_default()
    }
    pub fn count_rows(view: &dyn View, reader: &ReaderScope, table: &Name, filter: &Filter) -> usize {
        opened(reader).map_or(0, |scope| read::count_rows(view, scope, table, filter))
    }
    pub fn plain_search(view: &dyn View, reader: &ReaderScope, query: &Query) -> Vec<Found> {
        opened(reader).map(|scope| read::plain_search(view, scope, query)).unwrap_or_default()
    }
    pub fn word_corpus_stats(
        view: &dyn View,
        reader: &ReaderScope,
        tables: &[Name],
        inside: &[Place],
        terms: &[String],
    ) -> WordCorpusStats {
        opened(reader)
            .map(|scope| read::word_corpus_stats(view, scope, tables, inside, terms))
            .unwrap_or_default()
    }
    pub fn graph_walk(
        view: &dyn View,
        reader: &ReaderScope,
        seeds: &[Id],
        steps: u32,
    ) -> Vec<(Id, f32)> {
        graph_walk_inside(view, reader, &[], seeds, steps)
    }
    /// [`graph_walk`] over the rows inside one of `inside` alone (empty: wherever the reader reads).
    pub fn graph_walk_inside(
        view: &dyn View,
        reader: &ReaderScope,
        inside: &[Place],
        seeds: &[Id],
        steps: u32,
    ) -> Vec<(Id, f32)> {
        opened(reader)
            .map(|scope| crate::index::graph_walk_shown(view, scope, inside, seeds, steps))
            .unwrap_or_default()
    }
}

/// True when the view gave this row and it is shown here (not archived, deleted, erased or
/// sealed). Whether the reader may see it is the view's.
fn shown(view: &dyn View, key: &RowKey, row: &Row) -> bool {
    is_content_table(&key.table)
        && key.table != TABLE_DOCUMENT
        && presence_of_given(view, key) == Some(PresenceState::Shown)
        && level_of(view, key, row).is_some()
}

/// One row by its key, as the narrowed view gives it. `None` when it is not there, when the view
/// withholds it, and when it is not shown: the three are one answer.
pub fn read_row(view: &dyn View, key: &RowKey) -> Option<Row> {
    let row = view.get(key)?;
    shown(view, key, &row).then_some(row)
}

/// The stored vector of the row at `key`, and the space it was made in. Where [`read_row`] does not give the row there is
/// none, as for a row that has no vector: a vector tells of its row's words.
pub fn stored_vector(view: &dyn View, key: &RowKey) -> Option<(Vec<f32>, Id)> {
    read_row(view, key)?;
    index::vector_held(view, index::Narrowing::View, key)
}

/// The rows of a table the filter selects, as the view gives them, in key order, cut at `limit`
/// (0: no cut). The view narrowed before this cut.
pub fn read_rows(view: &dyn View, table: &Name, filter: &Filter, limit: usize) -> Vec<Seen> {
    read_rows_after(view, table, filter, b"", None, limit)
}

/// One page of [`read_rows`]: the rows whose key starts with `prefix` and sorts after `after` (`None`: from the
/// first), at most `limit` (0: no cut). Each range asks for at most the places still open on the page.
pub fn read_rows_after(view: &dyn View, table: &Name, filter: &Filter, prefix: &[u8], after: Option<&[u8]>, limit: usize) -> Vec<Seen> {
    crate::read::matching_rows(view, table, filter, prefix, after, limit, |key, row| {
        shown(view, key, row)
    })
    .collect()
}

/// Row hole-list-index: one page of the newest entity rows at a place by the order the index upkeep keeps
/// ([`index::newest_rows`]): an entry `admit` refuses is not read; a row `read` does not give is skipped and made up for.
pub fn newest(view: &dyn View, at: &core_rows::memory::Newest, after: Option<&[u8]>, limit: usize, admit: &dyn Fn(&index::IndexedRow) -> bool, read: &dyn Fn(&RowKey) -> Option<Row>) -> (Vec<Seen>, Option<Vec<u8>>) {
    let (rows, next) = index::newest_rows(
        view,
        &at.place,
        &at.facet,
        at.edited,
        None,
        after,
        limit,
        admit,
        read,
    );
    (rows.into_iter().map(|(key, row)| Seen { key, row }).collect(), next)
}

/// How many rows of a table the filter selects, as the view gives them. The rows are weighed for the count, none is
/// handed (`View::weighs`).
pub fn count_rows(view: &dyn View, table: &Name, filter: &Filter) -> usize {
    view.weighs(true);
    let count = crate::read::matching_rows(view, table, filter, b"", None, 0, |key, row| {
        shown(view, key, row)
    })
    .count();
    view.weighs(false);
    count
}

/// The rows of one kind.
pub fn read_by_kind(view: &dyn View, kind: &KindDecl, limit: usize) -> Vec<Seen> {
    read_rows(view, &kind.table, &Filter { kinds: vec![kind.name.clone()], ..Filter::default() }, limit)
}

/// The rows of a table inside a place.
pub fn read_by_place(view: &dyn View, table: &Name, place: Place, limit: usize) -> Vec<Seen> {
    read_rows(view, table, &Filter { inside: Some(place), ..Filter::default() }, limit)
}

/// The rows of a table written in a window.
pub fn read_by_time(view: &dyn View, table: &Name, written: Window, limit: usize) -> Vec<Seen> {
    read_rows(view, table, &Filter { written, ..Filter::default() }, limit)
}

/// A record.
pub fn read_record(view: &dyn View, id: RecordId) -> Option<(Row, RecordBody)> {
    let row = read_row(view, &record_key(id))?;
    let body = row.body::<RecordBody>()?;
    Some((row, body))
}

/// An entity.
pub fn read_entity_seen(view: &dyn View, id: EntityId) -> Option<(Row, EntityBody)> {
    let row = read_row(view, &RowKey::by_id(TABLE_ENTITY, id.0))?;
    let body = row.body::<EntityBody>()?;
    Some((row, body))
}

/// A claim.
pub fn read_claim(view: &dyn View, subject: EntityId, id: ClaimId) -> Option<(Row, ClaimBody)> {
    let key = claim_key(subject, id);
    read_row(view, &key)?;
    claim_row(view, &key)
}

/// Every claim about an entity the view gives, replaced and withdrawn ones included.
pub fn claims_about(view: &dyn View, subject: EntityId) -> Vec<(ClaimId, ClaimBody)> {
    view.scan(&TABLE_CLAIM, &subject.0.to_stored())
        .into_iter()
        .filter_map(|(k, row)| {
            let key = RowKey::new(TABLE_CLAIM, k.clone());
            if !shown(view, &key, &row) {
                return None;
            }
            Some((core_rows::memory::claim_of_key(&key)?.1, row.body::<ClaimBody>()?))
        })
        .collect()
}

/// The text document of an entity the view gives: the edits it gives, folded in order. The
/// Gate's view gives every edit of a document or none (a reader who may not see one edit and its
/// sources is given none, `crate::read_document`), so a withheld document reads as an entity with
/// no document, as a row never written.
pub fn read_document(view: &dyn View, entity: EntityId) -> Option<String> {
    read_document_scanned(view, entity, None)
}

/// [`read_document`] reusing an optional prior `memory.document` prefix scan.
pub fn read_document_scanned(
    view: &dyn View,
    entity: EntityId,
    scanned: Option<Vec<(Vec<u8>, Row)>>,
) -> Option<String> {
    let (_, body) = read_entity_seen(view, entity)?;
    crate::text_ops::read_text_at_with_entity(
        view,
        DocumentId::head(entity),
        None,
        &body,
        scanned,
    )
}

/// [`NarrowedMemory::read_at`] reusing an optional prior `memory.document` prefix scan.
pub fn read_at_scanned(
    view: &dyn View,
    document: DocumentId,
    at: Option<&Version>,
    scanned: Option<Vec<(Vec<u8>, Row)>>,
) -> Option<DocumentRead> {
    let (_, body) = read_entity_seen(view, document.entity)?;
    crate::text_ops::read_at_with_entity(view, document, at, &body, scanned)
}

/// The one plain search over the index rows the view gives (`crate::index::search_narrowed`),
/// each hit read back through the view, and by its row's own place where the query names places.
/// Exact only under the rule of this module's head. Every row it reads is weighed (`View::weighs`); a hit it returns is
/// handed whole (`View::returns`), one it read and dropped is no use of its row.
// OPEN[S1-Q2]: under answer B the indexes and this search leave the core, and a pack's ranking would read only rows, never counts.
pub fn plain_search(view: &dyn View, query: &Query) -> Vec<Found> {
    let cut = Query { limit: if query.limit == 0 { usize::MAX } else { query.limit }, ..query.clone() };
    view.weighs(true);
    let hits = index::search_narrowed(view, &cut);
    let mut found = Vec::new();
    read_back(view, HowFar::WhileTheActHasTime, query.limit, in_order(hits), row_of_hit, |hit: Hit| {
        let row = read_row(view, &hit.row).filter(|row| row.place.is_inside_one_of(&query.inside));
        let Some(row) = row else {
            return HitRead::Dropped;
        };
        found.push(Found { hit, row });
        if found.len() == query.limit { HitRead::Enough } else { HitRead::Kept }
    });
    view.weighs(false);
    for one in &found {
        view.returns(&one.hit.row);
    }
    found
}

/// Visibility-narrowed corpus document count and per-term document frequencies over the index
/// rows the view gives (`crate::index::corpus_stats_narrowed`), narrowed further to `inside`
/// when non-empty. Every index row it reads is weighed (`View::weighs`), matching [`plain_search`].
pub fn word_corpus_stats(
    view: &dyn View,
    tables: &[Name],
    inside: &[Place],
    terms: &[String],
) -> WordCorpusStats {
    view.weighs(true);
    let stats = index::corpus_stats_narrowed(view, tables, inside, terms);
    view.weighs(false);
    stats
}

/// [`plain_search`] handed to `each` hit by hit, each row read back only when it is its turn, until `each` answers
/// false (row hole-list-index: a find cut at a count reads the rows that decide it, not every hit's); the rows of each
/// turn are asked for ahead together ([`read_back`]). A hit handed to `each` is returned whole (`View::returns`), and
/// what `each` reads is its own read, not weighed.
pub fn search_each(view: &dyn View, query: &Query, each: &mut dyn FnMut(Found) -> bool) {
    let cut = Query { limit: if query.limit == 0 { usize::MAX } else { query.limit }, ..query.clone() };
    let mut given = 0usize;
    view.weighs(true);
    let hits = index::search_narrowed(view, &cut);
    read_back(view, HowFar::WhileTheActHasTime, query.limit, in_order(hits), row_of_hit, |hit: Hit| {
        let Some(row) = read_row(view, &hit.row) else { return HitRead::Dropped };
        if !row.place.is_inside_one_of(&query.inside) {
            return HitRead::Dropped;
        }
        given += 1;
        view.returns(&hit.row);
        view.weighs(false);
        let more = each(Found { hit, row });
        view.weighs(true);
        if more && given < cut.limit { HitRead::Kept } else { HitRead::Enough }
    });
    view.weighs(false);
}

/// A walk of the graph over the edge entries the view gives (`crate::index::graph_walk_narrowed`), across edges and
/// over entities whose own rows it gives too: a row the view withholds is neither stood on nor crossed.
pub fn graph_walk(view: &dyn View, seeds: &[Id], steps: u32) -> Vec<(Id, f32)> {
    graph_walk_inside(view, &[], seeds, steps)
}

/// [`graph_walk`] over the rows inside one of `inside` alone (empty: wherever the view gives rows).
pub fn graph_walk_inside(
    view: &dyn View,
    inside: &[Place],
    seeds: &[Id],
    steps: u32,
) -> Vec<(Id, f32)> {
    index::graph_walk_narrowed(view, inside, seeds, steps)
}

/// What a pack's body may ask of Memory for ONE call, by the reader's sealed scope: the Gate makes
/// one per call (`ScopedMemory::for_reader`) and hands it to the body as `&dyn MemoryCalls`. The
/// body holds no scope at all: every read and the search go through [`scoped`] with the value
/// sealed in here, and the two record moves are Memory's own, as in [`NarrowedMemory`].
// CHOICE[T13]: until `ActContext` carries the sealed value (seam-1), it travels inside the `MemoryCalls` the Gate hands over; the contract's signatures stay as they are.
pub struct ScopedMemory<'a> {
    reader: ReaderScope,
    /// Memory's side rows, and the ONE pack this door was made for.
    side: Option<(SideRows<'a>, Name)>,
}

impl<'a> ScopedMemory<'a> {
    /// A door that was handed no side rows: every read and every move of Memory's own rows, and it refuses
    /// `put_table_row` (`memory.side_rows_not_handed`).
    pub fn for_reader(reader: ReaderScope) -> ScopedMemory<'a> {
        ScopedMemory { reader, side: None }
    }
    /// The door for the body of ONE pack, which may put rows of that pack's plain tables (the tables under
    /// `pack`, its name): `side` is the Gate's whole view, from which the move reads the mark and the lineage of
    /// the row's own key and the erase marks of the keys it hangs on. A kind whose table is not under `pack` is
    /// refused before anything is read, and of what is read through `side` the body is answered one word and
    /// no byte (`crate::body_moves::put_table_row`).
    /// That refusal reads the table's NAME on a kind the body hands in: it is a first refusal and not the
    /// judgement of whose kind it is. A kind of a pack whose name begins with this pack's and a dot (`a.b` beside
    /// `a`) passes it. The Gate's commit check, which asks the register who declared the kind, stays the judge of
    /// every batch this door answers.
    pub fn for_reader_with_side_rows(reader: ReaderScope, side: SideRows<'a>, pack: Name) -> ScopedMemory<'a> {
        ScopedMemory { reader, side: Some((side, pack)) }
    }
}

impl ScopedMemory<'_> {
    /// True when this door's reader is shown the row at `key`: a row by the scoped read, one edit of a document
    /// by the rule of `read_document` for one edit.
    fn shows(&self, view: &dyn View, key: &RowKey) -> bool {
        if key.table == TABLE_DOCUMENT {
            opened(&self.reader).is_some_and(|scope| crate::read::edit_shown(view, scope, key))
        } else {
            scoped::read_row(view, &self.reader, key).is_some()
        }
    }

    /// True when this door's reader is shown the row at `key` over the body's view AND over the whole view `side`
    /// (the view is the body's to hand in). A row of a pack's plain table is judged with no kind in hand, since
    /// this door holds no register: by the strictest rule a kind declares, its own place and moment at the band of
    /// a plain row and every source of its lineage. The Gate's door judges such a row by its kind's own rule.
    fn gives(&self, view: &dyn View, side: &dyn View, key: &RowKey) -> bool {
        if is_content_table(&key.table) {
            return self.shows(view, key) && self.shows(side, key);
        }
        let plain = |row: &Row| crate::shapes::is_taken_by_key(&key.table) && view.get(key).as_ref() == Some(row);
        let admitted = |row: &Row| {
            let lineage = crate::lineage::lineage_held(side, key);
            opened(&self.reader).is_some_and(|scope| crate::lineage::admits(scope, row, level::UNSTAMPED, &lineage) && crate::kept_readers::roster_admits(&crate::kept_readers::Rosters::of(side, scope.reader), scope, key, row, &lineage))
        };
        side.get(key).is_some_and(|row| plain(&row) && admitted(&row))
    }
    /// The ARCHIVED row at `key` of this door's pack's own kind that its reader would be given but for the archive,
    /// judged over the whole view (`side`: the body's view gives no archived row); `None` for a door handed no side rows.
    fn archived_of_own_kind(&self, key: &RowKey) -> Option<(SideRows<'_>, &core_scope::ScopeValue)> {
        let (side, pack) = self.side.as_ref()?;
        let scope = opened(&self.reader)?;
        let row = crate::read::read_row_ignoring_archive(side.0, scope, key)?;
        (crate::marks::is_archived(side.0, key) && row.kind.is_under(pack)).then_some((*side, scope))
    }
    /// The two puts of a row of a plain table through this door: `batch` is `None` for `put_table_row`, and for
    /// `put_table_row_in_batch` what the body has so far.
    fn table_row(&self, view: &dyn View, kind: &KindDecl, cx: &crate::WriteContext, row: core_rows::store::Draft, written_from: &[RowKey], batch: Option<&core_rows::store::Batch>) -> Result<core_rows::store::Batch, core_base::register::Refusal> {
        let (side, pack) = self.side.as_ref().ok_or_else(side_rows_not_handed)?;
        if !kind.table.is_under(pack) {
            return Err(core_base::register::Refusal::new(crate::words::WRONG_SHAPE, format!("the kind {} is not a kind of the pack {pack}, and this door was made for that pack", kind.name)));
        }
        // A row counts as shown only when the reader's sealed scope also admits it over the whole view: the
        // view is the body's to hand in, and what this move reads in the side rows must not follow a view of its making.
        // The row that stands at the key is judged the same way, by the rule of its kind: the body's view giving
        // its very bytes does not make it a row this reader is shown.
        let key = row.key.clone();
        let stands_shown = |stands: &Row| opened(&self.reader).is_some_and(|scope| crate::lineage::plain_row_shown_to(side.0, kind, &key, stands, [scope]));
        // An erased row at the key is answered the erase's word only where it was of this pack's kinds and this
        // reader would have been shown it whenever it was written and however it was stamped (`could_see_erased`).
        let could_see = |erased: Option<&Name>, place: &Place| opened(&self.reader).is_some_and(|scope| crate::body_moves::could_see_erased(scope, pack, erased, place));
        match batch {
            None => crate::body_moves::put_table_row_over(view, *side, &|key| self.shows(view, key) && self.shows(side.0, key), &stands_shown, &could_see, kind, cx, row, written_from),
            Some(batch) => {
                let sees_reading = |place: &Place, at: Moment, band: u8| opened(&self.reader).is_some_and(|scope| core_scope::ScopeValueRules::admits(scope, place, at, band));
                crate::source_in_batch::put_table_row_in_batch_judged(view, *side, &|key| self.gives(view, side.0, key), &stands_shown, &could_see, &sees_reading, &|kind| kind.is_under(pack), kind, cx, row, written_from, batch)
            }
        }
    }
}

/// True when the narrowed view gives the row at `key` and it is shown. An edit of a document is asked only by a
/// write that carries a document, which this door refuses ([`no_document_through_a_trusted_view`]).
fn given(view: &dyn View, key: &RowKey) -> bool {
    read_row(view, key).is_some()
}

fn side_rows_not_handed() -> core_base::register::Refusal {
    core_base::register::Refusal::new(crate::words::SIDE_ROWS_NOT_HANDED, "this door was handed no side rows of Memory's, so it cannot know whether the row was erased or deleted")
}

/// Refuses a write that carries a document through the door that trusts the body's view: the Gate's view gives
/// every edit of a document or none, so through it a document the reader is not shown reads as empty, and
/// this door cannot tell the two apart. `ScopedMemory` judges each edit by its reader and makes the write.
fn no_document_through_a_trusted_view(new: &crate::NewEntity) -> Result<(), core_base::register::Refusal> {
    if new.document.is_none() {
        return Ok(());
    }
    Err(no_write_on_a_document())
}

/// The refusal of every write of a text document through the door that trusts the body's view: a document whose
/// rows the view withholds reads there as an empty one, and a write on it would land on the hidden head.
fn no_write_on_a_document() -> core_base::register::Refusal {
    core_base::register::Refusal::new(crate::words::SIDE_ROWS_NOT_HANDED, "this door trusts the body's view and cannot know whether the document has an edit its reader is not shown")
}

impl core_rows::memory::MemoryCalls for ScopedMemory<'_> {
    fn put_record(&self, view: &dyn View, kind: &KindDecl, cx: &crate::WriteContext, new: crate::NewRecord) -> Result<(RecordId, core_rows::store::Batch), core_base::register::Refusal> {
        crate::moves::put_record(view, kind, cx, new)
    }
    fn archive(&self, view: &dyn View, cx: &crate::WriteContext, key: &RowKey) -> Result<core_rows::store::Batch, core_base::register::Refusal> {
        crate::moves::archive(view, cx, key)
    }
    fn put_entity(&self, view: &dyn View, kind: &KindDecl, cx: &crate::WriteContext, new: crate::NewEntity) -> Result<(crate::EntityId, core_rows::store::Batch), core_base::register::Refusal> {
        self.put_entity_with_claims(view, kind, cx, new, Vec::new()).map(|(id, _, batch)| (id, batch))
    }
    fn put_entity_with_claims(&self, view: &dyn View, kind: &KindDecl, cx: &crate::WriteContext, new: crate::NewEntity, claims: Vec<(&KindDecl, crate::NewClaim)>) -> Result<(crate::EntityId, Vec<crate::ClaimId>, core_rows::store::Batch), core_base::register::Refusal> {
        // The entity's mark is read through the side rows where this door holds them: the body's view gives no mark
        // of a row that does not stand (ENTRES-N6).
        // A door made for one pack also takes a row of that pack's own plain table as a source, read as
        // `put_table_row_in_batch` reads one that stands (need SI-ENTITY-FROM-OWN-ROW).
        let Some((side, pack)) = self.side.as_ref() else {
            return crate::body_moves::put_entity_with_claims_over(view, SideRows(view), &|key| self.shows(view, key), kind, cx, new, claims);
        };
        let sees_reading = |place: &Place, at: Moment, band: u8| opened(&self.reader).is_some_and(|scope| core_scope::ScopeValueRules::admits(scope, place, at, band));
        crate::source_in_batch::put_entity_with_claims_from_own_rows(view, *side, &|key| self.gives(view, side.0, key), &|_, _| true, &sees_reading, &|kind| kind.is_under(pack), &crate::moves::admits_none, kind, cx, new, claims)
    }
    fn state_claim(&self, view: &dyn View, kind: &KindDecl, cx: &crate::WriteContext, new: crate::NewClaim) -> Result<(crate::ClaimId, core_rows::store::Batch), core_base::register::Refusal> {
        crate::body_moves::state_claim_from_shown(view, &|key| self.shows(view, key), kind, cx, new)
    }
    fn state_claim_about_record(&self, view: &dyn View, kind: &KindDecl, cx: &crate::WriteContext, record: &RowKey, new: crate::NewClaim) -> Result<(crate::ClaimId, core_rows::store::Batch), core_base::register::Refusal> {
        crate::body_moves::state_claim_about_record(view, SideRows(view), &|key| self.shows(view, key), &|_, _| true, &crate::moves::admits_none, kind, cx, record, new)
    }
    fn put_table_row(&self, view: &dyn View, kind: &KindDecl, cx: &crate::WriteContext, row: core_rows::store::Draft, written_from: &[RowKey]) -> Result<core_rows::store::Batch, core_base::register::Refusal> {
        self.table_row(view, kind, cx, row, written_from, None)
    }
    /// A source the batch puts, or one in a plain table, is taken where its kind's name sits under the pack's: this
    /// door holds no register, so it cannot refuse a kind read by its subject and the Owner as the Gate's door does.
    fn put_table_row_in_batch(&self, view: &dyn View, kind: &KindDecl, cx: &crate::WriteContext, row: core_rows::store::Draft, written_from: &[RowKey], batch: &core_rows::store::Batch) -> Result<core_rows::store::Batch, core_base::register::Refusal> {
        self.table_row(view, kind, cx, row, written_from, Some(batch))
    }
    /// An edge of this door's pack's kind between two entities of its kinds, read as `put_table_row_in_batch` reads a source.
    fn put_edge_in_batch(&self, view: &dyn View, kind: &KindDecl, cx: &crate::WriteContext, new: crate::NewEdge, batch: &core_rows::store::Batch) -> Result<core_rows::store::Batch, core_base::register::Refusal> {
        let (side, pack) = self.side.as_ref().ok_or_else(side_rows_not_handed)?;
        if !kind.name.is_under(pack) {
            return Err(core_base::register::Refusal::new(crate::words::WRONG_SHAPE, format!("the kind {} is not a kind of the pack {pack}, and this door was made for that pack", kind.name)));
        }
        let sees_reading = |place: &Place, at: Moment, band: u8| opened(&self.reader).is_some_and(|scope| core_scope::ScopeValueRules::admits(scope, place, at, band));
        crate::source_in_batch::put_edge_in_batch(view, *side, &|key| self.gives(view, side.0, key), &sees_reading, &|kind| kind.is_under(pack), kind, cx, new, batch)
    }
    fn accept_claim(&self, view: &dyn View, kind: &KindDecl, cx: &crate::WriteContext, subject: crate::EntityId, id: crate::ClaimId) -> Result<core_rows::store::Batch, core_base::register::Refusal> {
        crate::body_moves::accept_claim_shown(view, &|key| self.shows(view, key), kind, cx, subject, id)
    }
    fn withdraw_claim(&self, view: &dyn View, cx: &crate::WriteContext, key: &RowKey) -> Result<core_rows::store::Batch, core_base::register::Refusal> {
        crate::body_moves::withdraw_claim_shown(view, &|key| self.shows(view, key), cx, key)
    }
    /// For a row of the ONE pack this door was made for (its kind's name sits under the pack's), by the side rows
    /// the door was handed; `None` from a door that was handed none.
    fn sources_seen(&self, view: &dyn View, row: &RowKey) -> Option<core_rows::memory::SourcesSeen> {
        let (side, pack) = self.side.as_ref()?;
        side.0.get(row).filter(|stands| stands.kind.is_under(pack))?;
        crate::body_moves::sources_seen(*side, &|key| self.shows(view, key) && self.shows(side.0, key), opened(&self.reader), row)
    }
    /// By the side rows the door was handed; `None` from a door that was handed none.
    fn sources_of(&self, view: &dyn View, row: &RowKey) -> Option<core_rows::memory::SourcesOf> {
        let (side, _) = self.side.as_ref()?;
        crate::body_moves::sources_of(*side, &|key| self.gives(view, side.0, key), row)
    }
    /// Of the ONE pack this door was made for (a kind whose name sits under the pack's); empty from a door that
    /// was handed no side rows.
    fn rows_written_from(&self, view: &dyn View, source: &RowKey) -> Vec<RowKey> {
        let Some((side, pack)) = self.side.as_ref() else { return Vec::new() };
        crate::body_moves::rows_written_from(*side, &|key| self.gives(view, side.0, key), &|kind| kind.is_under(pack), source)
    }
    fn read_document(&self, view: &dyn View, entity: crate::EntityId) -> Option<String> {
        opened(&self.reader).and_then(|scope| crate::read::read_document(view, scope, entity))
    }
    fn read_at(&self, view: &dyn View, document: DocumentId, at: Option<&Version>) -> Option<DocumentRead> {
        opened(&self.reader).and_then(|scope| crate::read::read_document_at(view, scope, document, at))
    }
    /// Given only where this door's reader is given the head of the document whole.
    fn document_edited(&self, view: &dyn View, entity: crate::EntityId) -> Option<(Moment, core_base::fingerprint::Id)> {
        self.read_at(view, DocumentId::head(entity), None)?;
        crate::moves::document_edited(view, entity)
    }
    /// Row m3-notes-reads-flat-in-old-vault (q111): one read of the head, and its newest stamp where it reads.
    fn head_edited(&self, view: &dyn View, entity: crate::EntityId) -> (Option<Version>, Option<(Moment, core_base::fingerprint::Id)>) {
        match self.read_at(view, DocumentId::head(entity), None) {
            Some(read) => (Some(read.version), crate::moves::document_edited(view, entity)),
            None => (None, None),
        }
    }
    /// Given only where this door's reader is given the document at `at` whole.
    fn cursor_offset(&self, view: &dyn View, document: DocumentId, at: Option<&Version>, cursor: &core_rows::document::TextCursor) -> Option<usize> {
        self.read_at(view, document, at)?;
        crate::text_ops::cursor_offset(view, document, at, cursor)
    }
    /// Each write is made only where this door's reader is given the document whole.
    #[allow(clippy::too_many_arguments)]
    fn edit(&self, view: &dyn View, kind: &KindDecl, cx: &crate::WriteContext, document: DocumentId, at: &Version, changes: Vec<TextChange>, source: crate::Source, written_from: &[RowKey]) -> Result<(Version, core_rows::store::Batch), core_base::register::Refusal> {
        self.read_at(view, document, None).ok_or_else(crate::text_ops::missing)?;
        if !written_from.iter().all(|key| self.shows(view, key)) {
            return Err(crate::body_moves::not_shown());
        }
        crate::moves::edit_text(view, kind, cx, document, at, changes, source, written_from)
    }
    fn fork_at(&self, view: &dyn View, kind: &KindDecl, cx: &crate::WriteContext, document: DocumentId, at: &Version) -> Result<(DocumentId, core_rows::store::Batch), core_base::register::Refusal> {
        self.read_at(view, document, Some(at)).ok_or_else(crate::text_ops::missing)?;
        crate::moves::fork_document(view, kind, cx, document, at)
    }
    /// Made only where this door's reader is given `at` whole and every source named.
    #[allow(clippy::too_many_arguments)]
    fn fork_at_and_edit(&self, view: &dyn View, kind: &KindDecl, cx: &crate::WriteContext, document: DocumentId, at: &Version, changes: Vec<TextChange>, source: crate::Source, written_from: &[RowKey]) -> Result<(DocumentId, Version, core_rows::store::Batch), core_base::register::Refusal> {
        self.read_at(view, document, Some(at)).ok_or_else(crate::text_ops::missing)?;
        if !written_from.iter().all(|key| self.shows(view, key)) {
            return Err(crate::body_moves::not_shown());
        }
        crate::moves::fork_and_edit(view, kind, cx, document, at, changes, source, written_from)
    }
    fn import(&self, view: &dyn View, kind: &KindDecl, cx: &crate::WriteContext, into: DocumentId, from: DocumentId, at: &Version) -> Result<(Version, core_rows::store::Batch), core_base::register::Refusal> {
        self.read_at(view, from, Some(at)).ok_or_else(crate::text_ops::missing)?;
        self.read_at(view, into, None).ok_or_else(crate::text_ops::missing)?;
        crate::moves::import_document(view, kind, cx, into, from, at)
    }
    fn import_batch(
        &self,
        view: &dyn View,
        cx: &crate::WriteContext,
        steps: Vec<core_rows::memory::ImportStep>,
    ) -> Result<(core_rows::memory::Imported, core_rows::store::Batch), core_base::register::Refusal> {
        use core_rows::memory::{ImportAction, Imported};
        use core_rows::store::{Batch, Stamp, Want};
        use std::collections::BTreeSet;
        let who = cx.writer.id;
        let stamp = Stamp { who, when: cx.at, basis: who, machine: who };
        let mut batch = Batch::new();
        let mut written = BTreeSet::new();
        let mut destinations = BTreeSet::new();
        let mut cuts = Vec::with_capacity(steps.len());
        for step in steps {
            self.read_at(view, step.into, None).ok_or_else(crate::text_ops::missing)?;
            if let ImportAction::Edit { written_from, .. } = &step.action
                && !written_from.iter().all(|key| self.shows(view, key))
            {
                return Err(crate::body_moves::not_shown());
            }
            destinations.insert(step.into);
            let over = crate::word_band::BatchView {
                view, batch: &batch, stamp: &stamp, use_draft_wb_stamp: false,
            };
            let (cut, mut wrote) = crate::text_ops::import_step(&over, cx, step)?;
            cuts.push(cut);
            wrote.expects.retain(|e| !written.contains(&e.key));
            written.extend(wrote.wants.iter().filter_map(|want| match want {
                Want::Put(d) => Some(d.key.clone()),
                Want::Delete(key) => Some(key.clone()),
                Want::Owe { .. } => None,
            }));
            batch = batch.and(wrote);
        }
        let over = crate::word_band::BatchView {
            view, batch: &batch, stamp: &stamp, use_draft_wb_stamp: false,
        };
        let text = crate::text_ops::imported_text(&over, destinations)?;
        Ok((Imported { cuts, text }, batch))
    }
    /// Read only where this door's reader is given the document whole: its entity and every row of it, the layout's
    /// included (one hidden row withholds it all).
    fn read_layout(&self, view: &dyn View, kind: &KindDecl, document: DocumentId, at: Option<&Version>, text_at: Option<&Version>) -> Result<core_rows::layout::LayoutRead, core_base::register::Refusal> {
        self.read_at(view, document, None).ok_or_else(crate::text_ops::missing)?;
        crate::layout_ops::read_layout(view, kind, document, at, text_at)
    }
    /// Made only where this door's reader is given the document whole, and every source named.
    #[allow(clippy::too_many_arguments)]
    fn edit_layout(&self, view: &dyn View, kind: &KindDecl, cx: &crate::WriteContext, document: DocumentId, at: &Version, changes: Vec<core_rows::layout::LayoutChange>, source: crate::Source, written_from: &[RowKey]) -> Result<(Version, core_rows::store::Batch), core_base::register::Refusal> {
        self.read_at(view, document, None).ok_or_else(crate::text_ops::missing)?;
        if !written_from.iter().all(|key| self.shows(view, key)) {
            return Err(crate::body_moves::not_shown());
        }
        crate::layout_ops::edit_layout(view, kind, cx, document, at, changes, source, written_from)
    }
    /// Of this door's pack's kinds alone, its sources read as `put_table_row_in_batch` reads them; a line that stands,
    /// only where this door's reader is given the document whole.
    #[allow(clippy::too_many_arguments)]
    fn edit_layout_in_batch(&self, view: &dyn View, kind: &KindDecl, cx: &crate::WriteContext, on: core_rows::memory::LayoutOn, changes: Vec<core_rows::layout::LayoutChange>, source: crate::Source, written_from: &[RowKey], batch: &core_rows::store::Batch) -> Result<(DocumentId, Version, core_rows::store::Batch), core_base::register::Refusal> {
        let (side, pack) = self.side.as_ref().ok_or_else(side_rows_not_handed)?;
        if !kind.name.is_under(pack) {
            let why = format!(
                "the kind {} is not a kind of the pack {pack}, and this door was made for that pack",
                kind.name
            );
            return Err(core_base::register::Refusal::new(crate::words::WRONG_SHAPE, why));
        }
        if let core_rows::memory::LayoutOn::Line(document, _) = &on {
            self.read_at(view, *document, None).ok_or_else(crate::text_ops::missing)?;
        }
        let sees_reading = |place: &Place, at: Moment, band: u8| {
            let scope = opened(&self.reader);
            scope.is_some_and(|scope| core_scope::ScopeValueRules::admits(scope, place, at, band))
        };
        let shown = |key: &RowKey| self.gives(view, side.0, key);
        let judged = crate::layout_ops::InBatch {
            side: *side,
            shown: &shown,
            could_see: &|_, _| false,
            sees_reading: &sees_reading,
            own_kind: &|kind| kind.is_under(pack),
        };
        crate::layout_ops::edit_layout_in_batch(view, &judged, kind, cx, on, changes, source, written_from, batch)
    }
    /// The version alone is given where the layout would be: to a reader given the document whole. A kind without a
    /// layout is answered from its declaration, and no row is read.
    fn layout_now(&self, view: &dyn View, kind: &KindDecl, document: DocumentId) -> Result<Option<Version>, core_base::register::Refusal> {
        if kind.document_layout.is_none() {
            return Ok(None);
        }
        self.read_at(view, document, None).ok_or_else(crate::text_ops::missing)?;
        crate::layout_ops::layout_now(view, kind, document)
    }
    /// Both lines are read by this door's reader first, as `import` is made.
    fn import_layout(&self, view: &dyn View, kind: &KindDecl, cx: &crate::WriteContext, into: DocumentId, from: DocumentId, at: &DocumentCut) -> Result<(DocumentCut, core_rows::store::Batch), core_base::register::Refusal> {
        self.read_at(view, from, Some(&at.text)).ok_or_else(crate::text_ops::missing)?;
        self.read_at(view, into, None).ok_or_else(crate::text_ops::missing)?;
        crate::layout_ops::import_cut(view, kind, cx, into, from, at)
    }
    /// Made only where this door's reader is given the cut whole and every source named.
    #[allow(clippy::too_many_arguments)]
    fn fork_at_cut(&self, view: &dyn View, kind: &KindDecl, cx: &crate::WriteContext, document: DocumentId, at: &DocumentCut, edits: DocumentEdits, source: crate::Source, written_from: &[RowKey]) -> Result<(DocumentId, CutWritten, core_rows::store::Batch), core_base::register::Refusal> {
        self.read_at(view, document, Some(&at.text)).ok_or_else(crate::text_ops::missing)?;
        if !written_from.iter().all(|key| self.shows(view, key)) {
            return Err(crate::body_moves::not_shown());
        }
        crate::layout_ops::fork_cut(view, kind, cx, document, at, edits, source, written_from)
    }
    /// Made only where this door's reader is given the document whole, and every source named.
    #[allow(clippy::too_many_arguments)]
    fn edit_cut(&self, view: &dyn View, kind: &KindDecl, cx: &crate::WriteContext, document: DocumentId, at: &DocumentCut, edits: DocumentEdits, source: crate::Source, written_from: &[RowKey]) -> Result<(CutWritten, core_rows::store::Batch), core_base::register::Refusal> {
        self.read_at(view, document, None).ok_or_else(crate::text_ops::missing)?;
        if !written_from.iter().all(|key| self.shows(view, key)) {
            return Err(crate::body_moves::not_shown());
        }
        crate::layout_ops::edit_cut(view, kind, cx, document, at, edits, source, written_from)
    }
    /// Made only where this door's reader is given the document whole: what comes back is written from its own rows.
    #[allow(clippy::too_many_arguments)]
    fn take_back(&self, view: &dyn View, kind: &KindDecl, cx: &crate::WriteContext, document: DocumentId, before: &DocumentCut, after: &DocumentCut, source: crate::Source) -> Result<(DocumentCut, core_rows::store::Batch), core_base::register::Refusal> {
        self.read_at(view, document, None).ok_or_else(crate::text_ops::missing)?;
        crate::layout_ops::take_back(view, kind, cx, document, before, after, source)
    }
    /// Made only where this door's reader is given the cut whole.
    fn freeze_cut(&self, view: &dyn View, kind: &KindDecl, cx: &crate::WriteContext, document: DocumentId, at: &DocumentCut) -> Result<(DocumentCut, core_rows::store::Batch), core_base::register::Refusal> {
        self.read_at(view, document, Some(&at.text)).ok_or_else(crate::text_ops::missing)?;
        crate::layout_ops::freeze(view, kind, cx, document, at)
    }
    fn restore(&self, _view: &dyn View, _cx: &crate::WriteContext, key: &RowKey) -> Result<core_rows::store::Batch, core_base::register::Refusal> {
        let (side, _) = self.archived_of_own_kind(key).ok_or_else(|| core_base::register::Refusal::new(crate::words::NOT_SHOWN, "no archived row of this pack's kind that this reader is shown stands at this key"))?;
        crate::moves::restore(side.0, key)
    }
    fn read_archived_row(&self, _view: &dyn View, key: &RowKey) -> Option<Row> {
        let (side, _) = self.archived_of_own_kind(key)?;
        side.0.get(key)
    }
    fn read_archived_document(&self, _view: &dyn View, entity: crate::EntityId) -> Option<String> {
        let (side, scope) = self.archived_of_own_kind(&crate::entity_key(entity))?;
        crate::read::read_document_ignoring_archive(side.0, scope, entity)
    }
    fn read_row(&self, view: &dyn View, key: &RowKey) -> Option<Row> {
        scoped::read_row(view, &self.reader, key)
    }
    fn stored_vector(&self, view: &dyn View, key: &RowKey) -> Option<(Vec<f32>, Id)> {
        scoped::stored_vector(view, &self.reader, key)
    }
    fn read_rows(&self, view: &dyn View, table: &Name, filter: &Filter, limit: usize) -> Vec<Seen> {
        scoped::read_rows(view, &self.reader, table, filter, limit)
    }
    fn plain_search(&self, view: &dyn View, query: &Query) -> Vec<Found> {
        scoped::plain_search(view, &self.reader, query)
    }
    fn word_corpus_stats(
        &self,
        view: &dyn View,
        tables: &[Name],
        inside: &[Place],
        terms: &[String],
    ) -> Option<WordCorpusStats> {
        Some(scoped::word_corpus_stats(view, &self.reader, tables, inside, terms))
    }
    fn graph_walk(&self, view: &dyn View, seeds: &[Id], steps: u32) -> Vec<(Id, f32)> {
        scoped::graph_walk(view, &self.reader, seeds, steps)
    }
    fn graph_walk_inside(
        &self,
        view: &dyn View,
        inside: &[Place],
        seeds: &[Id],
        steps: u32,
    ) -> Vec<(Id, f32)> {
        scoped::graph_walk_inside(view, &self.reader, inside, seeds, steps)
    }
    fn newest(&self, view: &dyn View, at: &core_rows::memory::Newest, after: Option<&[u8]>, limit: usize) -> Option<(Vec<Seen>, Option<Vec<u8>>)> {
        let scope = opened(&self.reader).filter(|_| index::order_kept())?;
        Some(newest(view, at, after, limit, &|of| of.admitted(scope), &|key| scoped::read_row(view, &self.reader, key)))
    }
}

/// What a pack's body may ask of Memory, as the pack contract hands it over (`core_rows::memory::MemoryCalls`):
/// the reads of this module and the two record moves a pack may propose. The rules are Memory's and run here;
/// the body gets the batch back and answers with it.
// CHOICE[T14]: a pack asks Memory for a record's put and its archive; Memory's own code makes the index, mark and lineage rows of the batch, never the pack's.
pub struct NarrowedMemory;

impl core_rows::memory::MemoryCalls for NarrowedMemory {
    fn put_record(&self, view: &dyn View, kind: &KindDecl, cx: &crate::WriteContext, new: crate::NewRecord) -> Result<(RecordId, core_rows::store::Batch), core_base::register::Refusal> {
        crate::moves::put_record(view, kind, cx, new)
    }
    fn archive(&self, view: &dyn View, cx: &crate::WriteContext, key: &RowKey) -> Result<core_rows::store::Batch, core_base::register::Refusal> {
        crate::moves::archive(view, cx, key)
    }
    fn put_entity(&self, view: &dyn View, kind: &KindDecl, cx: &crate::WriteContext, new: crate::NewEntity) -> Result<(crate::EntityId, core_rows::store::Batch), core_base::register::Refusal> {
        no_document_through_a_trusted_view(&new)?;
        crate::body_moves::put_entity_with_document(view, &|key| given(view, key), kind, cx, new)
    }
    fn put_entity_with_claims(&self, view: &dyn View, kind: &KindDecl, cx: &crate::WriteContext, new: crate::NewEntity, claims: Vec<(&KindDecl, crate::NewClaim)>) -> Result<(crate::EntityId, Vec<crate::ClaimId>, core_rows::store::Batch), core_base::register::Refusal> {
        no_document_through_a_trusted_view(&new)?;
        crate::body_moves::put_entity_with_claims(view, &|key| given(view, key), kind, cx, new, claims)
    }
    fn state_claim(&self, view: &dyn View, kind: &KindDecl, cx: &crate::WriteContext, new: crate::NewClaim) -> Result<(crate::ClaimId, core_rows::store::Batch), core_base::register::Refusal> {
        crate::body_moves::state_claim_from_shown(view, &|key| given(view, key), kind, cx, new)
    }
    /// Refused: this door trusts the body's view, which gives no side row of a plain row.
    fn put_table_row(&self, _: &dyn View, _: &KindDecl, _: &crate::WriteContext, _: core_rows::store::Draft, _: &[RowKey]) -> Result<core_rows::store::Batch, core_base::register::Refusal> {
        Err(side_rows_not_handed())
    }
    /// The document as the trusted view gives it: a view that withholds an edit must withhold them all (the
    /// Gate's does), or a withheld document reads here as a shorter one.
    fn read_document(&self, view: &dyn View, entity: crate::EntityId) -> Option<String> {
        read_document(view, entity)
    }
    /// As the trusted view gives the document: the Gate's gives every row of it or none.
    fn read_at(&self, view: &dyn View, document: DocumentId, at: Option<&Version>) -> Option<DocumentRead> {
        read_at_scanned(view, document, at, None)
    }
    /// As the trusted view gives the document, as [`Self::read_at`].
    fn document_edited(&self, view: &dyn View, entity: crate::EntityId) -> Option<(Moment, core_base::fingerprint::Id)> {
        read_entity_seen(view, entity)?;
        crate::text_ops::document_edited_scanned(view, entity, None)
    }
    /// Row m3-notes-reads-flat-in-old-vault (q111): the two reads above over one scan of the document's rows.
    fn head_edited(&self, view: &dyn View, entity: crate::EntityId) -> (Option<Version>, Option<(Moment, core_base::fingerprint::Id)>) {
        if read_entity_seen(view, entity).is_none() {
            return (None, None);
        }
        crate::text_ops::head_edited(view, entity)
    }
    /// Refused (`memory.side_rows_not_handed`), as a put that carries a document is: through this door a document
    /// whose rows the view withholds reads as an empty one. `ScopedMemory` judges the reader and makes the write.
    #[allow(clippy::too_many_arguments)]
    fn edit(&self, _: &dyn View, _: &KindDecl, _: &crate::WriteContext, _: DocumentId, _: &Version, _: Vec<TextChange>, _: crate::Source, _: &[RowKey]) -> Result<(Version, core_rows::store::Batch), core_base::register::Refusal> {
        Err(no_write_on_a_document())
    }
    /// Refused, as `MemoryCalls::edit` is through this door.
    fn fork_at(&self, _: &dyn View, _: &KindDecl, _: &crate::WriteContext, _: DocumentId, _: &Version) -> Result<(DocumentId, core_rows::store::Batch), core_base::register::Refusal> {
        Err(no_write_on_a_document())
    }
    /// Refused, as `MemoryCalls::edit` is through this door.
    fn import(&self, _: &dyn View, _: &KindDecl, _: &crate::WriteContext, _: DocumentId, _: DocumentId, _: &Version) -> Result<(Version, core_rows::store::Batch), core_base::register::Refusal> {
        Err(no_write_on_a_document())
    }
    /// The layout as the trusted view gives the document, as [`Self::read_at`].
    fn read_layout(&self, view: &dyn View, kind: &KindDecl, document: DocumentId, at: Option<&Version>, text_at: Option<&Version>) -> Result<core_rows::layout::LayoutRead, core_base::register::Refusal> {
        read_entity_seen(view, document.entity).ok_or_else(crate::text_ops::missing)?;
        crate::layout_ops::read_layout(view, kind, document, at, text_at)
    }
    /// As [`Self::read_layout`]; a kind without a layout is answered from its declaration.
    fn layout_now(&self, view: &dyn View, kind: &KindDecl, document: DocumentId) -> Result<Option<Version>, core_base::register::Refusal> {
        if kind.document_layout.is_none() {
            return Ok(None);
        }
        read_entity_seen(view, document.entity).ok_or_else(crate::text_ops::missing)?;
        crate::layout_ops::layout_now(view, kind, document)
    }
    /// Refused, as `MemoryCalls::edit` is through this door; so is every write of a layout below.
    #[allow(clippy::too_many_arguments)]
    fn fork_at_and_edit(&self, _: &dyn View, _: &KindDecl, _: &crate::WriteContext, _: DocumentId, _: &Version, _: Vec<TextChange>, _: crate::Source, _: &[RowKey]) -> Result<(DocumentId, Version, core_rows::store::Batch), core_base::register::Refusal> {
        Err(no_write_on_a_document())
    }
    #[allow(clippy::too_many_arguments)]
    fn edit_layout(&self, _: &dyn View, _: &KindDecl, _: &crate::WriteContext, _: DocumentId, _: &Version, _: Vec<core_rows::layout::LayoutChange>, _: crate::Source, _: &[RowKey]) -> Result<(Version, core_rows::store::Batch), core_base::register::Refusal> {
        Err(no_write_on_a_document())
    }
    #[allow(clippy::too_many_arguments)]
    fn edit_layout_in_batch(&self, _: &dyn View, _: &KindDecl, _: &crate::WriteContext, _: core_rows::memory::LayoutOn, _: Vec<core_rows::layout::LayoutChange>, _: crate::Source, _: &[RowKey], _: &core_rows::store::Batch) -> Result<(DocumentId, Version, core_rows::store::Batch), core_base::register::Refusal> {
        Err(no_write_on_a_document())
    }
    fn import_layout(&self, _: &dyn View, _: &KindDecl, _: &crate::WriteContext, _: DocumentId, _: DocumentId, _: &DocumentCut) -> Result<(DocumentCut, core_rows::store::Batch), core_base::register::Refusal> {
        Err(no_write_on_a_document())
    }
    #[allow(clippy::too_many_arguments)]
    fn fork_at_cut(&self, _: &dyn View, _: &KindDecl, _: &crate::WriteContext, _: DocumentId, _: &DocumentCut, _: DocumentEdits, _: crate::Source, _: &[RowKey]) -> Result<(DocumentId, CutWritten, core_rows::store::Batch), core_base::register::Refusal> {
        Err(no_write_on_a_document())
    }
    #[allow(clippy::too_many_arguments)]
    fn edit_cut(&self, _: &dyn View, _: &KindDecl, _: &crate::WriteContext, _: DocumentId, _: &DocumentCut, _: DocumentEdits, _: crate::Source, _: &[RowKey]) -> Result<(CutWritten, core_rows::store::Batch), core_base::register::Refusal> {
        Err(no_write_on_a_document())
    }
    #[allow(clippy::too_many_arguments)]
    fn take_back(&self, _: &dyn View, _: &KindDecl, _: &crate::WriteContext, _: DocumentId, _: &DocumentCut, _: &DocumentCut, _: crate::Source) -> Result<(DocumentCut, core_rows::store::Batch), core_base::register::Refusal> {
        Err(no_write_on_a_document())
    }
    fn freeze_cut(&self, _: &dyn View, _: &KindDecl, _: &crate::WriteContext, _: DocumentId, _: &DocumentCut) -> Result<(DocumentCut, core_rows::store::Batch), core_base::register::Refusal> {
        Err(no_write_on_a_document())
    }
    fn read_row(&self, view: &dyn View, key: &RowKey) -> Option<Row> {
        read_row(view, key)
    }
    fn stored_vector(&self, view: &dyn View, key: &RowKey) -> Option<(Vec<f32>, Id)> {
        stored_vector(view, key)
    }
    fn read_rows(&self, view: &dyn View, table: &Name, filter: &Filter, limit: usize) -> Vec<Seen> {
        read_rows(view, table, filter, limit)
    }
    fn read_rows_after(&self, view: &dyn View, table: &Name, filter: &Filter, prefix: &[u8], after: Option<&[u8]>, limit: usize) -> Vec<Seen> {
        read_rows_after(view, table, filter, prefix, after, limit)
    }
    fn plain_search(&self, view: &dyn View, query: &Query) -> Vec<Found> {
        plain_search(view, query)
    }
    fn search_each(&self, view: &dyn View, query: &Query, each: &mut dyn FnMut(Found) -> bool) {
        search_each(view, query, each)
    }
    fn word_corpus_stats(
        &self,
        view: &dyn View,
        tables: &[Name],
        inside: &[Place],
        terms: &[String],
    ) -> Option<WordCorpusStats> {
        Some(word_corpus_stats(view, tables, inside, terms))
    }
    fn graph_walk(&self, view: &dyn View, seeds: &[Id], steps: u32) -> Vec<(Id, f32)> {
        graph_walk(view, seeds, steps)
    }
    fn graph_walk_inside(
        &self,
        view: &dyn View,
        inside: &[Place],
        seeds: &[Id],
        steps: u32,
    ) -> Vec<(Id, f32)> {
        graph_walk_inside(view, inside, seeds, steps)
    }
    fn newest(&self, view: &dyn View, at: &core_rows::memory::Newest, after: Option<&[u8]>, limit: usize) -> Option<(Vec<Seen>, Option<Vec<u8>>)> {
        index::order_kept().then(|| newest(view, at, after, limit, &|_| true, &|key| read_row(view, key)))
    }
}
