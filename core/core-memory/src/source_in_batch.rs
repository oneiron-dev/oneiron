//! A row of a plain table written in the SAME batch as a source it names, or from a row of the calling pack's own
//! plain table (the fan-out's needs ADEF-NEW-4, CRIT-DERIVED-SOURCE, C-6, SKILL-N1, BCACHE-N6). Such a source is
//! read as the batch writes it: its place, the moment of the act, its band, and the sources its own lineage row
//! names. Nothing here judges a reader: the lineage made is judged where every lineage is (`crate::lineage`), and
//! an erase finds the row by that lineage, as it finds every derived row.

use crate::NewRecord;
use crate::body_moves::{IsShown, SideRows, not_shown, put_table_row_read};
use crate::lineage::{
    Held, SourceMark, UNNAMED, lineage_carried, lineage_held, lineage_key, lineage_read_with_bands,
};
use crate::marks::mark_key;
use crate::shapes::{
    KIND_LINEAGE, RecordId, TABLE_LINEAGE, WriteContext, is_content_table, level_of, record_id,
    record_key,
};
use crate::word_band::{
    BatchView, decode_lineage, has_caller_word_band, in_batch_plain_band, plain_band_level,
    plain_band_of,
};
use crate::words;
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_rows::scope::{Moment, Place, level};
use core_rows::store::{Batch, Draft, KindDecl, Row, RowKey, Stamp, View, Want};
use std::collections::{BTreeMap, BTreeSet};

/// The vault as the writer of a row reads its sources: the rows `known` beyond the body's view (a source the batch
/// puts, as it will stand; a source in a plain table; Memory's side rows of either), then the body's view.
pub(crate) struct Reading<'a> {
    view: &'a dyn View,
    known: BTreeMap<RowKey, Row>,
}

impl View for Reading<'_> {
    fn get(&self, key: &RowKey) -> Option<Row> {
        self.known.get(key).cloned().or_else(|| self.view.get(key))
    }
    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        let mut rows: BTreeMap<Vec<u8>, Row> = self.view.scan(table, prefix).into_iter().collect();
        rows.extend(
            self.known
                .iter()
                .filter(|(key, _)| key.table == *table && key.key.starts_with(prefix))
                .map(|(key, row)| (key.key.clone(), row.clone())),
        );
        rows.into_iter().collect()
    }
    fn seq(&self) -> u64 {
        self.view.seq()
    }
    fn indexed(
        &self,
        index: &core_rows::store::RowIndex,
        under: &[u8],
    ) -> Option<Vec<(Vec<u8>, Row)>> {
        let mut rows: BTreeMap<Vec<u8>, Row> =
            self.view.indexed(index, under)?.into_iter().collect();
        for (key, row) in &self.known {
            if key.table == index.table {
                rows.remove(&key.key);
                if (index.keys)(row).contains(under) {
                    rows.insert(key.key.clone(), row.clone());
                }
            }
        }
        Some(rows.into_iter().collect())
    }
}

/// [`crate::put_table_row`] for a row whose source is put by the SAME batch (`batch`: what the act's body has so
/// far), or is a row of the calling pack's own plain table. The answer is the row and its lineage, to join to
/// `batch`, so the two land in one commit.
///
/// A source `batch` puts is read from its draft there: its place, the moment of the act (`cx.at`, the moment its
/// stamp will carry), its band from its body, and the sources of the lineage row `batch` puts beside it; the last
/// put of a key in `batch` is the one read. A source in a plain table is read at the band every plain row is
/// judged at, with its own sources beside it, so an erase of a source of ITS reaches the row too.
/// `own_kind` is the door's: true for a kind the calling pack declared and whose rows a lineage can stand for
/// (a kind read by its subject and the Owner is not one: a source's reading carries no subject).
///
/// Refused, each with the one word of a source that is not shown unless said: a source `batch` does not put and
/// `shown` does not give; a source `batch` deletes, wherever in it; a source `batch` puts at a key where a row
/// stands that `shown` does not give; a source put by `batch`, or one in a plain table, of a kind `own_kind`
/// refuses (a plain row that stands: `memory.source_not_memory`, as before); a ring, where a source `batch` puts
/// is the row itself or is written from it; a source in a plain table whose own lineage names a row that `shown`
/// does not give, whatever `batch` puts there, or a reading of a row other than the one `view` gives (the sentence
/// says how many, and names none: the lineage answered would hand the body their keys, places, moments and bands).
/// Every other rule is [`crate::put_table_row`]'s.
#[allow(clippy::too_many_arguments)]
pub fn put_table_row_in_batch(
    view: &dyn View,
    side: SideRows<'_>,
    shown: IsShown<'_>,
    stands_shown: &dyn Fn(&Row) -> bool,
    own_kind: &dyn Fn(&Name) -> bool,
    kind: &KindDecl,
    cx: &WriteContext,
    row: Draft,
    written_from: &[RowKey],
    batch: &Batch,
) -> Result<Batch, Refusal> {
    put_table_row_in_batch_for(
        view,
        side,
        shown,
        stands_shown,
        &|_, _| true,
        own_kind,
        kind,
        cx,
        row,
        written_from,
        batch,
    )
}

/// A judgement of the reader of an act: true when it may be shown a row at that place, written at that moment, of
/// that band (`core_scope::ScopeValueRules::admits`, for every reader value of the act).
pub type SeesReading<'a> = &'a dyn Fn(&Place, Moment, u8) -> bool;

/// [`put_table_row_in_batch`] for a door that knows its reader's judged place: at a key an erase closed,
/// `could_see` decides between the erase's word and the one word (`crate::closed_by_a_mark_for`). It reaches
/// nothing more than [`put_table_row_in_batch`] does.
///
/// Neither form hands on the stored reading of an OLDER version of a source of a plain source (a root written again
/// in place since): that is [`put_table_row_in_batch_judged`]'s, which is handed the reader's judgement.
#[allow(clippy::too_many_arguments)]
pub fn put_table_row_in_batch_for(
    view: &dyn View,
    side: SideRows<'_>,
    shown: IsShown<'_>,
    stands_shown: &dyn Fn(&Row) -> bool,
    could_see: &dyn Fn(Option<&Name>, &Place) -> bool,
    own_kind: &dyn Fn(&Name) -> bool,
    kind: &KindDecl,
    cx: &WriteContext,
    row: Draft,
    written_from: &[RowKey],
    batch: &Batch,
) -> Result<Batch, Refusal> {
    put_table_row_in_batch_judged(
        view,
        side,
        shown,
        stands_shown,
        could_see,
        &|_, _, _| false,
        own_kind,
        kind,
        cx,
        row,
        written_from,
        batch,
    )
}

/// [`put_table_row_in_batch_for`] for a door that judges its reader (`sees_reading`): a source of a plain source
/// written again in place since the plain source read it is handed with that older reading (its place, moment and
/// band) only where `sees_reading` holds it, so a reader whose window opened later, or whose floor lies below the
/// old band, is answered the one word (MED 15 of the reading of c-memory-9). It reaches nothing more than
/// [`put_table_row_in_batch_for`] does.
#[allow(clippy::too_many_arguments)]
pub fn put_table_row_in_batch_judged(
    view: &dyn View,
    side: SideRows<'_>,
    shown: IsShown<'_>,
    stands_shown: &dyn Fn(&Row) -> bool,
    could_see: &dyn Fn(Option<&Name>, &Place) -> bool,
    sees_reading: SeesReading<'_>,
    own_kind: &dyn Fn(&Name) -> bool,
    kind: &KindDecl,
    cx: &WriteContext,
    row: Draft,
    written_from: &[RowKey],
    batch: &Batch,
) -> Result<Batch, Refusal> {
    let (reading, in_batch, plain) = read_in_batch(
        view,
        side,
        shown,
        sees_reading,
        own_kind,
        cx,
        &row.key,
        written_from,
        batch,
    )?;
    let taken = |key: &RowKey| in_batch.contains(key) || shown(key);
    put_table_row_read(
        view,
        side,
        &taken,
        stands_shown,
        could_see,
        kind,
        cx,
        row,
        written_from,
        &|| lineage_read_with_bands(&reading, written_from, &plain),
    )
}

/// [`put_record`](crate::put_record) for a record written FROM a row the SAME batch puts (`batch`: what the act's body
/// has so far), or from a row of the calling pack's own plain table (need CAL-N4: the kept text of an event as a
/// Record, put in one batch with the event). The answer is the record, its lineage and its index entries, to join to
/// `batch`. Each source is read as [`put_table_row_in_batch_judged`] reads it, and refused the same way: a source
/// `batch` does not put and `shown` does not give, one `batch` deletes, one of a kind `own_kind` refuses, a ring
/// (`memory.source_not_shown`). Every other rule is `put_record`'s. It can NOT reach: a row the reader is not shown,
/// a row of another pack's kind, a looser reading of a source than `batch` writes.
#[allow(clippy::too_many_arguments)]
pub fn put_record_in_batch(
    view: &dyn View,
    side: SideRows<'_>,
    shown: IsShown<'_>,
    sees_reading: SeesReading<'_>,
    own_kind: &dyn Fn(&Name) -> bool,
    kind: &KindDecl,
    cx: &WriteContext,
    new: NewRecord,
    batch: &Batch,
) -> Result<(RecordId, Batch), Refusal> {
    let key = record_key(record_id(&kind.name, &new.origin));
    let (reading, in_batch, plain) = read_in_batch(
        view,
        side,
        shown,
        sees_reading,
        own_kind,
        cx,
        &key,
        &new.written_from,
        batch,
    )?;
    if !new
        .written_from
        .iter()
        .all(|source| in_batch.contains(source) || shown(source))
    {
        return Err(not_shown());
    }
    crate::moves::put_record_read(view, kind, cx, new, &|written_from| {
        lineage_read_with_bands(&reading, written_from, &plain)
    })
}

/// [`crate::put_entity_with_claims_over`], without a claim, for an entity written FROM a row the SAME batch puts
/// (`batch`: what the act's body has so far): what a save says, beside the row that stands for that save (row
/// agent-saves-a-document-version). The answer is the entity, its lineage and its index entries, to join to `batch`.
/// Each source is read as [`put_table_row_in_batch_judged`] reads it, and refused the same way. Every other rule is the
/// entity door's.
#[allow(clippy::too_many_arguments)]
pub fn put_entity_in_batch(
    view: &dyn View,
    side: SideRows<'_>,
    shown: IsShown<'_>,
    could_see: &dyn Fn(Option<&Name>, &Place) -> bool,
    sees_reading: SeesReading<'_>,
    own_kind: &dyn Fn(&Name) -> bool,
    kind: &KindDecl,
    cx: &WriteContext,
    new: crate::NewEntity,
    batch: &Batch,
) -> Result<(crate::EntityId, Batch), Refusal> {
    let key = crate::entity_key(crate::entity_id(&kind.name, &new.origin));
    let (reading, in_batch, plain) = read_in_batch(
        view,
        side,
        shown,
        sees_reading,
        own_kind,
        cx,
        &key,
        &new.written_from,
        batch,
    )?;
    let given = |key: &RowKey| in_batch.contains(key) || shown(key);
    let put = crate::body_moves::entity_with_claims(
        view,
        side,
        None,
        &given,
        could_see,
        &crate::moves::admits_none,
        false,
        kind,
        cx,
        new,
        Vec::new(),
        &|from| lineage_read_with_bands(&reading, from, &plain),
    );
    put.map(|(id, _, batch)| (id, batch))
}

/// [`crate::put_entity_with_claims_admitted`] for an entity written FROM a row of the calling pack's own plain table
/// that stands (need SI-ENTITY-FROM-OWN-ROW: a document written from its import source row). Each source is read and
/// refused as [`put_table_row_in_batch_judged`] reads a source that stands: a plain one of a kind `own_kind` refuses
/// is `memory.source_not_memory`, one `shown` does not give is `memory.source_not_shown`. The entity's lineage names
/// the row at the band every plain row is judged at, with that row's own sources, so only the row's readers read the
/// entity and an erase of the row (or of a source of it) takes the entity. Every other rule is the entity door's.
/// It can NOT reach: a row the reader is not shown, a row of another pack's kind, a source the same act puts.
#[allow(clippy::too_many_arguments)]
pub fn put_entity_with_claims_from_own_rows(
    view: &dyn View,
    side: SideRows<'_>,
    shown: IsShown<'_>,
    could_see: &dyn Fn(Option<&Name>, &Place) -> bool,
    sees_reading: SeesReading<'_>,
    own_kind: &dyn Fn(&Name) -> bool,
    admits: crate::moves::AdmitsImport<'_>,
    kind: &KindDecl,
    cx: &WriteContext,
    new: crate::NewEntity,
    claims: Vec<(&KindDecl, crate::NewClaim)>,
) -> Result<(crate::EntityId, Vec<crate::ClaimId>, Batch), Refusal> {
    put_entity_with_claims_from_own_rows_holding_outside(
        view,
        side,
        shown,
        could_see,
        sees_reading,
        own_kind,
        admits,
        false,
        kind,
        cx,
        new,
        claims,
    )
}

/// [`put_entity_with_claims_from_own_rows`] with [`crate::KEY_HOLD_OUTSIDE_CLAIMS`] (`hold_outside`).
#[allow(clippy::too_many_arguments)]
pub fn put_entity_with_claims_from_own_rows_holding_outside(
    view: &dyn View,
    side: SideRows<'_>,
    shown: IsShown<'_>,
    could_see: &dyn Fn(Option<&Name>, &Place) -> bool,
    sees_reading: SeesReading<'_>,
    own_kind: &dyn Fn(&Name) -> bool,
    admits: crate::moves::AdmitsImport<'_>,
    hold_outside: bool,
    kind: &KindDecl,
    cx: &WriteContext,
    new: crate::NewEntity,
    claims: Vec<(&KindDecl, crate::NewClaim)>,
) -> Result<(crate::EntityId, Vec<crate::ClaimId>, Batch), Refusal> {
    let key = crate::entity_key(crate::entity_id(&kind.name, &new.origin));
    let (reading, _, plain) = read_in_batch(
        view,
        side,
        shown,
        sees_reading,
        own_kind,
        cx,
        &key,
        &new.written_from,
        &Batch::new(),
    )?;
    crate::body_moves::entity_with_claims(
        view,
        side,
        Some(side),
        shown,
        could_see,
        admits,
        hold_outside,
        kind,
        cx,
        new,
        claims,
        &|from| lineage_read_with_bands(&reading, from, &plain),
    )
}

/// [`crate::put_edge`] for an edge between two entities of the calling pack's own kinds that the SAME batch puts, or
/// that stand and `shown` gives (need SI-EDGE: a note's link to another note, imported with both). The edge is written
/// FROM both ends (and `new.written_from`), each read as [`put_table_row_in_batch_judged`] reads a source, so only a
/// reader of both ends reads the edge, and an erase of either end takes it. Refused `memory.source_not_shown`: an end
/// that is no entity of a kind `own_kind` holds, or one `batch` does not put and `shown` does not give; every other
/// refusal is a source's of [`put_table_row_in_batch_judged`], or `put_edge`'s. It can NOT reach: a row the reader is
/// not shown, an entity of another pack's kind, a looser reading of an end than `batch` writes.
#[allow(clippy::too_many_arguments)]
pub fn put_edge_in_batch(
    view: &dyn View,
    side: SideRows<'_>,
    shown: IsShown<'_>,
    sees_reading: SeesReading<'_>,
    own_kind: &dyn Fn(&Name) -> bool,
    kind: &KindDecl,
    cx: &WriteContext,
    mut new: crate::NewEdge,
    batch: &Batch,
) -> Result<Batch, Refusal> {
    let key = crate::edge_key(new.from, new.to, &new.relation);
    let ends = [crate::entity_key(new.from), crate::entity_key(new.to)];
    new.written_from = ends
        .iter()
        .chain(&new.written_from)
        .cloned()
        .collect::<BTreeSet<RowKey>>()
        .into_iter()
        .collect();
    let (reading, in_batch, plain) = read_in_batch(
        view,
        side,
        shown,
        sees_reading,
        own_kind,
        cx,
        &key,
        &new.written_from,
        batch,
    )?;
    let given = |source: &RowKey| in_batch.contains(source) || shown(source);
    if !new.written_from.iter().all(given)
        || !ends
            .iter()
            .all(|end| reading.get(end).is_some_and(|row| own_kind(&row.kind)))
    {
        return Err(not_shown());
    }
    crate::moves::put_edge_read(&reading, kind, cx, new, &|from| {
        lineage_read_with_bands(&reading, from, &plain)
    })
}

/// The reading of the sources of the row at `row` that `batch` puts beside it or that stand in the pack's own plain
/// table ([`put_table_row_in_batch_judged`] says what it takes and refuses): the reading, the sources `batch` puts,
/// and the plain sources.
#[allow(clippy::too_many_arguments)]
pub(crate) fn read_in_batch<'a>(
    view: &'a dyn View,
    side: SideRows<'_>,
    shown: IsShown<'_>,
    sees_reading: SeesReading<'_>,
    own_kind: &dyn Fn(&Name) -> bool,
    cx: &WriteContext,
    row: &RowKey,
    written_from: &[RowKey],
    batch: &Batch,
) -> Result<(Reading<'a>, BTreeSet<RowKey>, BTreeMap<RowKey, Option<u8>>), Refusal> {
    let put = |key: &RowKey| last_put(batch, key, cx.writer.id, cx.at);
    let mut reading = Reading {
        view,
        known: BTreeMap::new(),
    };
    let (mut in_batch, mut plain) = (BTreeSet::new(), BTreeMap::new());
    for source in written_from {
        if batch
            .wants
            .iter()
            .any(|want| matches!(want, Want::Delete(key) if key == source))
        {
            return Err(not_shown());
        }
        let is_plain = !is_content_table(&source.table);
        let stands = match put(source) {
            Some(written)
                if own_kind(&written.kind) && (side.0.get(source).is_none() || shown(source)) =>
            {
                in_batch.insert(source.clone());
                written
            }
            Some(_) => return Err(not_shown()),
            None if is_plain => side
                .0
                .get(source)
                .filter(|_| shown(source))
                .ok_or_else(not_shown)?,
            // A row of Memory's that stands is read through the body's view, as by `put_table_row`.
            None => continue,
        };
        if is_plain {
            if !own_kind(&stands.kind) || !crate::shapes::is_taken_by_key(&source.table) {
                return Err(Refusal::new(
                    words::SOURCE_NOT_MEMORY,
                    format!(
                        "a source in {} is no row of Memory and no row of the calling pack's own kind",
                        source.table
                    ),
                ));
            }
            let resolved = plain_source_band(
                side,
                batch,
                source,
                &stands,
                in_batch.contains(source),
                cx.at,
            );
            plain.insert(source.clone(), resolved);
        }
        // Memory's side rows of the source: those the batch puts beside a source it puts, else for a plain row (no
        // body's view gives a side row of one) those the vault holds.
        let put_beside = |side_key: &RowKey| put(side_key).filter(|_| in_batch.contains(source));
        let lkey = lineage_key(source);
        for side_key in [lkey.clone(), mark_key(source)] {
            if in_batch.contains(source)
                && side_key == lkey
                && crate::word_band::is_deleted_in_batch(batch, &side_key)
            {
                continue;
            }
            if let Some(side_row) =
                put_beside(&side_key).or_else(|| is_plain.then(|| side.0.get(&side_key)).flatten())
            {
                reading.known.insert(side_key, side_row);
            }
        }
        // A text operation has the band of its entity (`level_of`): one of an entity this batch puts too, at a key where
        // none stands, is read at the band the batch writes there.
        if let Some(entity) = crate::keys::entity_of_document_row(source, &stands) {
            let entity = crate::entity_key(entity);
            let put_too = side.0.get(&entity).is_none().then(|| put(&entity));
            if let Some(put_too) = put_too.flatten() {
                reading.known.insert(entity, put_too);
            }
        }
        reading.known.insert(source.clone(), stands);
    }
    let names_the_row = |source: &RowKey| {
        let carried = lineage_carried(&reading, source);
        *source == *row || carried.sources.contains_key(row) || carried.written_from.contains(row)
    };
    if in_batch.iter().any(names_the_row) {
        return Err(Refusal::new(
            words::SOURCE_NOT_SHOWN,
            "a source put by the same batch is the row itself or is written from it: two rows of one batch do not name each other",
        ));
    }
    // The lineage of a plain source is read from the WHOLE view, and the draft answered hands out every source of
    // it with its STORED reading (its place, moment and band). Each is handed only where the act's view shows that
    // row as the reading says, whatever the handed batch puts at its key (the batch is the body's choice): a plain
    // source shown without its own sources hands none of theirs. Of the rest the body is answered only how many.
    // A source written again in place since the reading (an entity's facts changed) counts as shown when the act's
    // view gives it now at that place and band AND the reader is judged to see the reading itself (`sees_reading`);
    // one deleted or erased stands no more and refuses.
    let handed_unshown = |source: &RowKey, (key, mark): &(RowKey, SourceMark)| {
        !in_batch_transitive_ok(
            &reading, side, shown, own_kind, batch, cx, &in_batch, source, key, mark,
        ) && (!shown(key)
            || (*mark != SourceMark::Unknown
                && !view
                    .get(key)
                    .is_some_and(|row| reads_now(view, side, key, &row, mark, sees_reading))))
    };
    let withheld = plain
        .keys()
        .flat_map(|source| {
            lineage_carried(&reading, source)
                .sources
                .into_iter()
                .filter(move |entry| handed_unshown(source, entry))
                .map(|(key, _)| key)
        })
        .collect::<BTreeSet<RowKey>>()
        .len();
    if withheld > 0 {
        return Err(Refusal::new(
            words::SOURCE_NOT_SHOWN,
            format!(
                "a source in a plain table was written from {withheld} row(s) this reader is not shown"
            ),
        ));
    }
    Ok((reading, in_batch, plain))
}

/// The row the last put of `key` in `batch` becomes. The Gate has not stamped the batch's rows yet: who and when
/// are handed in, and the two parts of a stamp that no reading of a source reads stand as the writer.
fn last_put(batch: &Batch, key: &RowKey, who: Id, when: Moment) -> Option<Row> {
    crate::word_band::last_put_draft(batch, key).map(|draft| {
        draft
            .clone()
            .stamped(&Stamp {
                who,
                when,
                basis: who,
                machine: who,
            })
            .1
    })
}

/// True when `mark` is a reading of `row`, the row at `source` written at `at`: its place, that moment, and a band
/// no lower than the row's (a plain row is judged at `level::UNSTAMPED`). `Unknown` is the reading of no row.
fn plain_source_band(
    side: SideRows<'_>,
    batch: &Batch,
    source: &RowKey,
    stands: &Row,
    in_batch: bool,
    at: Moment,
) -> Option<u8> {
    let plain_band = if in_batch {
        in_batch_plain_band(side.0, batch, source, at)
    } else {
        plain_band_of(side.0, source, stands)
    };
    plain_band_level(plain_band)
}

#[allow(clippy::too_many_arguments)]
fn in_batch_transitive_ok(
    reading: &Reading<'_>,
    side: SideRows<'_>,
    shown: IsShown<'_>,
    own_kind: &dyn Fn(&Name) -> bool,
    batch: &Batch,
    cx: &WriteContext,
    in_batch: &BTreeSet<RowKey>,
    source: &RowKey,
    key: &RowKey,
    mark: &SourceMark,
) -> bool {
    if !in_batch.contains(source)
        || batch
            .wants
            .iter()
            .any(|want| matches!(want, Want::Delete(k) if k == key))
        || (side.0.get(key).is_some() && !shown(key))
    {
        return false;
    }
    let Some(written) = last_put(batch, key, cx.writer.id, cx.at).filter(|w| own_kind(&w.kind))
    else {
        return false;
    };
    let SourceMark::Seen {
        place,
        written: at,
        level: read_band,
    } = mark
    else {
        return false;
    };
    let band = if is_content_table(&key.table) {
        let overlay_stamp = Stamp {
            who: cx.writer.id,
            when: cx.at,
            basis: cx.writer.id,
            machine: cx.writer.id,
        };
        let overlay = BatchView {
            view: reading,
            batch,
            stamp: &overlay_stamp,
            use_draft_wb_stamp: true,
        };
        level_of(&overlay, key, &written)
    } else {
        plain_band_level(in_batch_plain_band(side.0, batch, key, cx.at))
    };
    written.place == *place && cx.at == *at && band.is_some_and(|b| *read_band >= b)
}

fn plain_effective_band(side: Option<SideRows<'_>>, source: &RowKey, row: &Row) -> Option<u8> {
    match side {
        Some(side) => plain_band_level(plain_band_of(side.0, source, row)),
        None => Some(level::UNSTAMPED),
    }
}

fn is_reading_of(
    view: &dyn View,
    side: Option<SideRows<'_>>,
    source: &RowKey,
    row: &Row,
    at: Moment,
    mark: &SourceMark,
) -> bool {
    let SourceMark::Seen {
        place,
        written,
        level: read_band,
    } = mark
    else {
        return false;
    };
    let band = if is_content_table(&source.table) {
        level_of(view, source, row)
    } else {
        plain_effective_band(side, source, row)
    };
    row.place == *place && at == *written && band.is_some_and(|band| *read_band >= band)
}

/// True when `mark` reads the row that stands at `source` now: [`is_reading_of`] at the reading's own moment, for a
/// row written then, or written again in place since where the reader is judged to see the reading as it was
/// written (`sees_reading`: its place, its moment, its band). The place and the band are judged as they are too.
fn reads_now(
    view: &dyn View,
    side: SideRows<'_>,
    source: &RowKey,
    row: &Row,
    mark: &SourceMark,
    sees_reading: SeesReading<'_>,
) -> bool {
    let SourceMark::Seen {
        place,
        written,
        level: band,
    } = mark
    else {
        return false;
    };
    (row.stamp.when == *written
        || (row.stamp.when > *written && sees_reading(place, *written, *band)))
        && is_reading_of(view, Some(side), source, row, *written, mark)
}

/// The reading of a claim's sources where some are rows of the claiming pack's own plain table: an account the pack
/// keeps there, as pack-mail keeps `mail.account` (MED 14 of the reading of c-memory-9; need CAL-N1). Such a row is
/// taken only from `accounts` (the Gate's whole view; `None` takes none, as before) where it stands, is of a kind
/// under the claim kind's pack (the first segment of both names), sits in a table taken by key, and names no source
/// of its own (a row written from other rows is refused, so no lineage of it is dropped or handed out). It is read
/// as every plain row is (`level::UNSTAMPED`), with the mark that stands at it. It can NOT make a row of another
/// pack, a derived plain row, or a row the caller is not shown (the moves ask `shown` first) a claim's source.
pub(crate) fn claim_sources<'a>(
    view: &'a dyn View,
    accounts: Option<SideRows<'_>>,
    claim_kind: &Name,
    written_from: &[RowKey],
) -> Result<(Reading<'a>, BTreeSet<RowKey>), Refusal> {
    let mut reading = Reading {
        view,
        known: BTreeMap::new(),
    };
    let mut plain = BTreeSet::new();
    for source in written_from
        .iter()
        .filter(|source| !is_content_table(&source.table))
    {
        let account = |side: SideRows<'_>| {
            let row = side.0.get(source)?;
            let ground = is_ground_lineage(side.0, source);
            (crate::shapes::is_taken_by_key(&source.table)
                && row.kind.first_segment() == claim_kind.first_segment()
                && ground)
                .then_some(row)
        };
        let Some((side, row)) = accounts.and_then(|side| Some((side, account(side)?))) else {
            return Err(Refusal::new(
                words::SOURCE_NOT_MEMORY,
                format!(
                    "a source in {} is no row of Memory and no account row of the claiming pack",
                    source.table
                ),
            ));
        };
        for side_key in [lineage_key(source), mark_key(source)] {
            if let Some(side_row) = side.0.get(&side_key) {
                reading.known.insert(side_key, side_row);
            }
        }
        reading.known.insert(source.clone(), row);
        plain.insert(source.clone());
    }
    Ok((reading, plain))
}

/// For the Gate's commit check, over the batch an act ANSWERED with: every lineage row `batch` puts reads each
/// source that `batch` also puts as `batch` writes it (its place, the moment `written` that the Gate stamps, a band
/// no lower than its body's), or as the row that stands at that key in `view` reads (a row written from a source
/// that the same act writes again, as before this move). So a body that handed [`put_table_row_in_batch`] one
/// draft of a source and answers with another, or named another moment, lands no looser reading. A reading that is
/// unknown, and a lineage row that does not read, admit no one and pass.
fn is_ground_lineage(view: &dyn View, key: &RowKey) -> bool {
    match lineage_held(view, key) {
        Held::Ground => true,
        Held::Lineage(l) => l.written_from.is_empty() && l.sources.is_empty() && l.sealed.is_none(),
        Held::Unreadable => false,
    }
}

fn reject_caller_word_bands(batch: &Batch) -> Result<(), Refusal> {
    for want in &batch.wants {
        let Want::Put(draft) = want else { continue };
        if (draft.kind == KIND_LINEAGE || draft.key.table == TABLE_LINEAGE)
            && has_caller_word_band(&draft.body)
        {
            return Err(Refusal::new(
                words::MOVE_NOT_MADE,
                "a caller batch may not supply a Gate word band on a lineage row",
            ));
        }
    }
    Ok(())
}

pub fn sources_read_as_the_batch_writes(
    view: &dyn View,
    batch: &Batch,
    written: Moment,
) -> Result<(), Refusal> {
    reject_caller_word_bands(batch)?;
    let put = |key: &RowKey| last_put(batch, key, *UNNAMED, written);
    for want in &batch.wants {
        let Want::Put(draft) = want else { continue };
        let Some((lineage, _)) = (draft.kind == KIND_LINEAGE)
            .then(|| put(&draft.key))
            .flatten()
            .and_then(|row| decode_lineage(&row.body))
        else {
            continue;
        };
        for (source, mark) in &lineage.sources {
            let (Some(writes), SourceMark::Seen { .. }) = (put(source), mark) else {
                continue;
            };
            let as_written = if is_content_table(&source.table) {
                let overlay_stamp = Stamp {
                    who: *UNNAMED,
                    when: written,
                    basis: *UNNAMED,
                    machine: *UNNAMED,
                };
                let overlay = BatchView {
                    view,
                    batch,
                    stamp: &overlay_stamp,
                    use_draft_wb_stamp: true,
                };
                is_reading_of(&overlay, None, source, &writes, written, mark)
            } else if let SourceMark::Seen {
                place,
                written: mark_written,
                level: read_band,
            } = mark
            {
                let band = plain_band_level(in_batch_plain_band(view, batch, source, written));
                writes.place == *place
                    && written == *mark_written
                    && band.is_some_and(|b| *read_band >= b)
            } else {
                false
            };
            if !as_written
                && !view.get(source).is_some_and(|stands| {
                    is_reading_of(
                        view,
                        Some(SideRows(view)),
                        source,
                        &stands,
                        stands.stamp.when,
                        mark,
                    )
                })
            {
                return Err(Refusal::new(
                    words::SOURCE_NOT_SHOWN,
                    "a lineage row of this batch reads a source the batch puts, and not as the batch writes it",
                ));
            }
        }
    }
    Ok(())
}
