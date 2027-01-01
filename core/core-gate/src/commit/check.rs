//! The checks of a body's rows that the Store does not make (DESIGN.md 4.4 and 4.7; pack's notes,
//! "check that every batch from a pack's body touches only that pack's own kinds and tables";
//! memory's notes, memory-1 and memory-2).
//!
//! What "its own" means for a pack (pack-6, memory-2): a row of a kind the pack declared, in that
//! kind's table, which is under the pack's name or is Memory's table for the kind's shape; and,
//! the rows Memory's moves join to such a row of Memory's shape, in the same batch or already there:
//! its lineage row, its archive mark and its index entries, each naming that row by Memory's own
//! keys and bodies (J7-C). Nothing else of any notion.

use super::words::{KEPT_ROW_BELOW_ITS_READING, KEPT_ROW_BORN_ONCE, KEPT_ROW_OUTSIDE_ITS_READING, KIND_NOT_DECLARED, NO_KEEPER, NOT_THE_KEEPER, OUTSIDE_THE_PLACE, WRITER_MISMATCH};
use crate::words::{NOT_YOUR_TABLE, READ_WROTE};
use core_base::fingerprint::Id;
use core_rows::scope::Moment;
use core_memory::index::{INDEX_PREFIX, INDEX_TABLES, TABLE_COUNT, WORK_INDEX_OWED, WORK_VECTOR, decode_row_key, encode_row_key};
use core_memory::keys::{entity_of_document_key, row_of_archive_key, row_of_lineage_key};
use core_rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, RecordBody, TABLE_CLAIM, TABLE_RECORD};
use core_memory::shapes::{ClaimBody, DocumentEdit, EdgeBody, KIND_DOCUMENT_EDIT, TABLE_ARCHIVED, TABLE_DOCUMENT, TABLE_EDGE};
use core_memory::text_ops::{KIND_DOCUMENT_OP, OpRow, op_of_key};
use core_memory::layout_ops::{KIND_LAYOUT_OP, LayoutOpRow, layout_op_of_key};
use core_rows::memory::TABLE_ENTITY;
use core_pack_api::VerbDecl;
use core_pack::{CORE, CORE_PREFIXES, Tables};
use crate::view::MadeByMemory;
use core_base::register::{Name, Refusal, Register};
use core_rows::scope::Place;
use core_rows::store::{Batch, Draft, KindDecl, Op, ReaderRule, Row, RowKey, Shape, View, Want, key_in_parts};
use std::collections::BTreeSet;

/// The reader rules come from the Gate, even when Memory reads a proposed row.
pub(super) struct KindedView<'a> {
    pub inner: &'a dyn View,
    pub kinds: &'a Register<KindDecl>,
}

impl View for KindedView<'_> {
    fn get(&self, key: &RowKey) -> Option<Row> {
        self.inner.get(key)
    }

    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        self.inner.scan(table, prefix)
    }

    fn seq(&self) -> u64 {
        self.inner.seq()
    }

    fn kind_of(&self, kind: &Name) -> Option<ReaderRule> {
        self.kinds.get(kind).map(|decl| decl.readers)
    }
}

impl KindedView<'_> {
    /// Only live rows and their companion changes belong in the shared index.
    /// Versions retained beside them are private to replica reconciliation.
    pub(super) fn reindex(&self, key: &RowKey, live: &[Op], bound: &Batch) -> Batch {
        let mut after = core_gate_read::overlay::Overlay::new(self.inner);
        after.lay(live);
        for want in &bound.wants {
            if let Want::Delete(key) = want {
                after.lay(&[Op::Delete { key: key.clone() }]);
            }
        }
        let view = KindedView { inner: &after, kinds: self.kinds };
        core_memory::index_arrived(&view, key, self.kinds)
    }
}

/// Tables no body writes, the core's own bodies included: the Gate's (receipts, keys of calls, held
/// acts, intents) are made by the entries and this door; the Store's by `open`.
const NO_BODY_WRITES: &[Name] = &[Name::new("gate"), Name::new("store")];

use core_rows::memory::MEMORY;

fn refuse(word: Name, why: String) -> Result<(), Refusal> {
    Err(Refusal::new(word, why))
}

/// The notion whose tables only the core's verbs write, when `table` is one of them (every notion
/// but Memory, whose shape tables hold the packs' own rows).
fn core_only(table: &Name) -> Option<&'static Name> {
    CORE_PREFIXES.iter().find(|p| **p != MEMORY && table.is_under(p))
}

fn shape_table_fits(table: &Name, shape: &Shape) -> Option<bool> {
    if table == &TABLE_RECORD {
        Some(matches!(shape, Shape::Record))
    } else if table == &TABLE_CLAIM {
        Some(matches!(shape, Shape::Claim))
    } else if table == &TABLE_ENTITY {
        Some(matches!(shape, Shape::Entity { .. }))
    } else if table == &TABLE_EDGE {
        Some(matches!(shape, Shape::Table))
    } else {
        None
    }
}

fn is_index_table(table: &Name) -> bool {
    table.is_under(&INDEX_PREFIX) && INDEX_TABLES.contains(table)
}

/// Row hole-list-index: Memory's order of entity rows by time, where its move files a held row too (no view gives
/// an entry of a held row; Memory's own read of the order reads each row back through the reader's view).
fn is_order_table(table: &Name) -> bool {
    *table == core_memory::index::TABLE_ORDER
        || *table == core_memory::index::TABLE_ORDER_ROW
        || *table == core_memory::index::TABLE_DOC_HEAD
}

/// The tables of Memory's content that hold a kind the pack declared (of Memory's shape).
fn own_memory_tables(owner: &Name, power: &Name, tables: &Tables) -> BTreeSet<Name> {
    tables
        .kinds
        .iter()
        .filter(|k| {
            let admitted_content =
                matches!(k.what.shape, Shape::Record | Shape::Entity { document: Some(_) })
                    && k.what.admits_writer(owner, power);
            (&k.owner == owner || admitted_content)
                && shape_table_fits(&k.what.table, &k.what.shape) == Some(true)
        })
        .map(|k| k.what.table.clone())
        .collect()
}

/// The row an index entry's body says it indexes (every index table but the shared counts).
fn indexed_row_of(table: &Name, body: &[u8]) -> Option<RowKey> {
    use core_memory::index::{self as ix, EdgeEntry, Posting, RowEntries, TextEntry, WordDocument};
    let of = if table == &ix::TABLE_ROW {
        postcard::from_bytes::<RowEntries>(body).ok().map(|e| e.of)
    } else if table == &ix::TABLE_POSTING {
        postcard::from_bytes::<Posting>(body).ok().map(|e| e.of)
    } else if table == &ix::TABLE_DOCUMENT {
        postcard::from_bytes::<WordDocument>(body).ok().map(|e| e.of)
    } else if table == &ix::TABLE_EDGE {
        postcard::from_bytes::<EdgeEntry>(body).ok().map(|e| e.of)
    } else if table == &ix::TABLE_TEXT {
        postcard::from_bytes::<TextEntry>(body).ok().map(|e| e.of)
    } else if table == &ix::TABLE_VECTOR {
        ix::vector_entry_owner(body)
    } else if table == &ix::TABLE_ORDER {
        postcard::from_bytes::<ix::IndexedRow>(body).ok()
    } else if table == &ix::TABLE_DOC_HEAD {
        postcard::from_bytes::<ix::DocumentHeadSummary>(body)
            .ok()
            .map(|e| e.of)
    } else if table == &ix::TABLE_ORDER_ROW {
        postcard::from_bytes::<ix::OrderEntries>(body).ok().map(|e| e.of)
    } else {
        None
    };
    of.map(|of| of.row)
}

/// Memory's rows of a pack's batch that are not rows of the pack's own kinds, and the rows of
/// Memory's content they hang from, by Memory's own keys (`core_memory::keys`) and its index
/// bodies (J7-C, notes-17; gate-g5-5, gate-g5-12, gate-g5-13).
struct MemorySide<'a> {
    /// The pack's own rows of Memory's shapes put in this batch.
    own: BTreeSet<RowKey>,
    /// The rows put in this batch whose lineage row Memory's moves make beside them and that carry no index entry:
    /// a row of the pack's own plain table, and an edit of the document of an entity the batch hangs from.
    with_lineage: BTreeSet<&'a RowKey>,
    /// The rows of Memory's content the batch's archive marks name (put or taken back): the one
    /// move of Memory's that a pack's body makes for a row already there.
    named: BTreeSet<RowKey>,
    /// The legal suffixes of index deletes, built only for batches that delete an index entry.
    encoded: std::cell::OnceCell<BTreeSet<Vec<u8>>>,
    /// The entities whose document an edit of this batch replaces: one the batch does not put must be a row the
    /// act's own view gave (`check_side_rows_over`).
    edited: BTreeSet<RowKey>,
}

impl<'a> MemorySide<'a> {
    fn of(owner: &Name, power: &Name, batch: &'a Batch, tables: &Tables) -> Self {
        let mut own = BTreeSet::new();
        let mut named = BTreeSet::new();
        let mut with_lineage = BTreeSet::new();
        let mut edited = BTreeSet::new();
        for want in &batch.wants {
            match want {
                Want::Put(d) => {
                    let may_write = |k: &core_rows::store::KindDecl| {
                        let its_own = tables.kinds.owner_of(&d.kind) == Some(owner);
                        its_own || admitted_put(owner, power, k, tables)
                    };
                    let own_kind = tables.kinds.get(&d.kind);
                    let own_kind = own_kind.filter(|k| may_write(k) && k.table == d.key.table);
                    if own_kind.is_some_and(|k| shape_table_fits(&k.table, &k.shape) == Some(true))
                    {
                        own.insert(d.key.clone());
                    } else if own_kind.is_some_and(|k| {
                        k.shape == Shape::Table && shape_table_fits(&k.table, &k.shape).is_none()
                    }) {
                        with_lineage.insert(&d.key);
                    } else if let Some(entity) = Some(d).filter(|d| is_document_row(d)).and_then(|d| entity_of_document_key(&d.key)) {
                        // An edit of a document, and a text operation (need G37), hangs from its entity: a row of the
                        // pack's kind in this batch, or one already there, whose kind `check_side_rows_over` reads.
                        named.insert(RowKey::by_id(TABLE_ENTITY, entity.0));
                        edited.insert(RowKey::by_id(TABLE_ENTITY, entity.0));
                        with_lineage.insert(&d.key);
                    } else if d.key.table == TABLE_ARCHIVED {
                        named.extend(row_of_archive_key(&d.key));
                    }
                }
                Want::Delete(key) if key.table == TABLE_ARCHIVED => named.extend(row_of_archive_key(key)),
                _ => {}
            }
        }
        MemorySide { own, named, encoded: Default::default(), with_lineage, edited }
    }

    /// Every row the batch's Memory side rows may hang from.
    fn rows(&self) -> impl Iterator<Item = &RowKey> {
        self.own.iter().chain(&self.named)
    }

    /// An archive mark of a row this batch does not put is let through only for a row in a table
    /// that holds a kind the pack declared; its own kind is the store's to tell.
    // TRIAL[gate-j7c-2]: `check_batch` is handed no view, so the kind of a row already there (an archive's row) cannot be read: a row named but not put passes when its table holds one of the pack's kinds; `check_side_rows_over` reads the kind, and call.rs must call it.
    fn check(&self, owner: &Name, power: &Name, tables: &Tables) -> Result<(), Refusal> {
        let mine = std::cell::LazyCell::new(|| own_memory_tables(owner, power, tables));
        for row in self.named.iter().filter(|r| !self.own.contains(*r)) {
            if !(CONTENT_TABLES.contains(&row.table) && mine.contains(&row.table)) {
                return refuse(NOT_YOUR_TABLE, format!("the pack {owner} writes Memory's side rows only of rows of its own kinds; {} is not", row.table));
            }
        }
        Ok(())
    }

    /// A delete of an index entry: its key ends with the stored key of the row it indexes
    /// (`index::encode_row_key`), which must be one of the rows this batch's side rows hang from.
    /// No step in the shared counts: Memory has written none since the index's fourth pass (`index::TABLE_COUNT`),
    /// so no move holds one, and a count every pack's rows of one table share is no pack's to write (reading 2's MED
    /// of the third text-door run: an own record beside an admitted one moved the other pack's count).
    fn admits_index(&self, want: &Want) -> bool {
        let table = match want {
            Want::Put(d) => &d.key.table,
            Want::Delete(k) => &k.table,
            Want::Owe { .. } => return false,
        };
        if table == &TABLE_COUNT {
            return false;
        }
        match want {
            Want::Put(d) => indexed_row_of(table, &d.body).is_some_and(|r| self.own.contains(&r) || self.named.contains(&r)),
            Want::Delete(k) => {
                let suffixes = self.encoded.get_or_init(|| self.rows().map(encode_row_key).collect());
                (0..k.key.len()).any(|at| suffixes.contains(&k.key[at..]))
            }
            Want::Owe { .. } => false,
        }
    }

    /// The vector work of one of the rows the batch hangs from.
    fn admits_vector(&self, key: &[u8]) -> bool {
        decode_row_key(key).is_some_and(|r| self.own.contains(&r) || self.named.contains(&r))
    }
}

/// Memory's content tables, whose rows a side row may hang from.
const CONTENT_TABLES: [Name; 4] = [TABLE_RECORD, TABLE_CLAIM, TABLE_ENTITY, TABLE_EDGE];

/// The checks of a body's batch before the plan is built (`call.rs`):
/// - a read answers with an empty batch (`gate.read_wrote`; GA-8: a read never writes);
/// - every put names a declared kind and sits in that kind's table (`gate.kind_not_declared`,
///   `gate.not_your_table`); its place is carried by the type (`Draft::place`);
/// - no body writes the Gate's or the Store's tables;
/// - a pack's body writes only its own (above), deletes only in tables under its name, owes only
///   work under its name or the vector work of its own row of Memory's; it never writes a Grant, a
///   roster row, a receipt, a Setting value, a Schedule row, an ask, a Line's or a Run's row
///   (DESIGN.md 4.4), and destroys a row of Memory's only through the core's delete and erase;
/// - Memory's rows that Memory's moves make for a row of the pack's (its lineage, its archive mark,
///   its index entries and their counts) name, by Memory's keys and bodies, a row of the pack's
///   kind in the batch, or a row already there in a table of the pack's kinds (gate-j7c-2).
pub(crate) fn check_batch(owner: &Name, verb: &VerbDecl, batch: &Batch, tables: &Tables) -> Result<(), Refusal> {
    if !verb.is_write() {
        if !batch.wants.is_empty() || !batch.expects.is_empty() || !batch.uses.is_empty() {
            return refuse(READ_WROTE, format!("the read {} answered with rows to change", verb.name));
        }
        return Ok(());
    }
    // Need G3: a use binds large bytes to a row this SAME batch puts, which is checked below as a row the body may
    // write. That the bytes were staged by this very act is the call door's check (`call::write`), which holds them.
    if let Some(u) = batch.uses.iter().find(|u| !batch.wants.iter().any(|w| matches!(w, Want::Put(d) if d.key == u.key))) {
        return refuse(crate::call::words::LARGE_BYTES_USE_REFUSED, format!("{} binds large bytes to a row of {} that its batch does not put", verb.name, u.key.table));
    }
    let core = owner == &CORE;
    let side = MemorySide::of(owner, &verb.power, batch, tables);
    if !core {
        side.check(owner, &verb.power, tables)?;
    }

    for want in &batch.wants {
        match want {
            Want::Put(d) => check_put(owner, &verb.power, core, d, batch, tables, &side)?,
            Want::Delete(key) => {
                if let Some(p) = NO_BODY_WRITES.iter().find(|p| key.table.is_under(p)) {
                    return refuse(NOT_YOUR_TABLE, format!("no body deletes a row of {p}'s tables"));
                }
                if core || key.table.is_under(owner) {
                    continue;
                }
                if is_index_table(&key.table) && side.admits_index(want) {
                    continue;
                }
                // A restore takes the archive mark back, as an archive puts it: `side.check` and
                // `check_side_rows_over` judge the row it names to be of the pack's own kind.
                if key.table == TABLE_ARCHIVED && row_of_archive_key(key).is_some() {
                    continue;
                }
                if let Some(p) = core_only(&key.table) {
                    return refuse(NOT_YOUR_TABLE, format!("the pack {owner} may not delete a row of {p}'s tables"));
                }
                return refuse(
                    NOT_YOUR_TABLE,
                    format!("the pack {owner} deletes a row of {} only through the core's archive, delete and erase", key.table),
                );
            }
            Want::Owe { work, key } => {
                // The vector work of a row the batch hangs from, and the index work a restore owes for the row it shows again.
                if core || work.is_under(owner) || ((work == &WORK_VECTOR || work == &WORK_INDEX_OWED) && side.admits_vector(key)) {
                    continue;
                }
                return refuse(NOT_YOUR_TABLE, format!("the pack {owner} may not owe the work {work}"));
            }
        }
    }
    Ok(())
}

/// The places the act of a pack's body may write at.
#[derive(Clone, Copy)]
pub(crate) enum Within<'a> {
    /// The place the power was judged at: every row written sits inside it.
    Judged(&'a Place),
    /// For a pack's own job at the vault's level: the act's own place and the place of every row its view served
    /// in this act. It can NOT make a new row at a place it read nothing at, nor move a row there, nor delete a
    /// row there that its view did not give; it puts a row again where it stands.
    Read(&'a [Place]),
}

impl Within<'_> {
    fn holds(&self, place: &Place) -> bool {
        match self {
            Within::Judged(at) => place.is_inside(at),
            Within::Read(places) => places.iter().any(|at| place.is_inside(at)),
        }
    }
}

// Only a batch that takes a whole delete move needs a filtered copy.
fn by_hand_steps<'a>(batch: &'a Batch, made: &MadeByMemory) -> std::borrow::Cow<'a, Batch> {
    let mut steps = std::borrow::Cow::Borrowed(batch);
    if batch.wants.iter().any(|w| made.deleted_step(w, batch)) {
        steps.to_mut().wants.retain(|w| !made.deleted_step(w, batch));
    }
    steps
}

/// The same checks, and the kind of every row of Memory's content a side row names but the batch
/// does not put, read from `view` (the store before the commit): it must be a kind the pack
/// declared. For call.rs's `write`, in place of [`check_batch`], with the newest snapshot.
///
/// And for every put into a plain table of the pack's, whatever made the draft (a bare draft passes no move of
/// Memory's): a NEW row's key is in parts (`core_rows::store::key_in_parts`), so that what goes with a row by its
/// key is exact; no mark of Memory's keeps a row out of the key (`core_memory::kept_out_by_a_mark`); and a row
/// that stands there, of a kind with a reader rule, is one the act's own view gave (`given`). The last two answer
/// one word that does not say which. A bare DELETE of such a row is judged the same way
/// (`core_memory::delete_of_table_row`).
///
/// And the place ([`Within`]): the power was judged at ONE place, so every row a pack's body puts sits inside
/// the place its act was judged at, and so does the row that stands at the key of a put or of a delete (a put over
/// it would move it out of its place). Memory's side rows are held the same way: each sits at the place of its row.
/// A pack's own job at the vault's level (the default of a job) was judged for the whole vault under the pack's own
/// Grant: it is held to the places its act read. Only a body of the core's own is held to no place (the early
/// return below): its verbs write the vault's own rows, at the places their notions give them.
///
/// A refusal over a row that stands outside tells the caller that a row stands at that key (the same call at a
/// free key lands): its existence, nothing of its content.
///
/// And what only a move of Memory's makes (`made`, kept by the act's own view as its door to Memory answered):
/// an expectation is a question about a row, and the commit's answer tells whether the row stands, so a pack's
/// batch expects only at a key it writes, at a row the act's view gave, at a key of the pack's own tables, or as a
/// move of Memory's expected in this act (the move read that row itself; the body was handed the expectation and
/// learns nothing more from the commit). A row of Memory's claim or edge table is taken only as a move drafted it in
/// this act, byte for byte, in a batch that holds everything that move answered beside it
/// (`MadeByMemory::made_whole`): a draft by hand would choose its own approval, belief and writer's class, and a
/// move's draft taken out of its batch would land without its lineage row and its expectations.
///
/// A verb that writes at a place its caller names declares `PlaceFrom::Input`: the act is then judged there.
#[allow(clippy::too_many_arguments)]
/// `own_act`: the act is the owner pack's own (a job under its own Grant), whose steps at a held row of its own kind
/// are taken (`held_rows_as_memory_made`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn check_side_rows_over(view: &dyn View, within: Within, owner: &Name, verb: &VerbDecl, batch: &Batch, tables: &Tables, given: &dyn Fn(&RowKey) -> bool, made: &MadeByMemory, written: Moment, readers: &[crate::view::Reader], own_act: bool) -> Result<(), Refusal> {
    // Needs SHARE-PIECE-PURGE, CAL-N3, CE1-N2: the steps of a delete Memory made in this act for a row of the pack's
    // kinds its reader was shown (`MemoryCalls::delete_own_kind`, taken whole) are Memory's; the rest is checked here.
    let by_hand = &by_hand_steps(batch, made);
    check_batch(owner, verb, by_hand, tables)?;
    if owner == &CORE || !verb.is_write() {
        return Ok(());
    }
    held_rows_as_memory_made(view, batch, tables, readers.first(), own_act.then_some(owner))?;
    // A row written from a source the same batch puts (`put_table_row_in_batch`): the batch holds what the body
    // handed the move as the move read it, and every lineage row reads each source the batch puts as the batch
    // writes it, at the moment this commit stamps. Else the reading of that source rests on the body's word.
    if !made.handed_whole(batch) {
        return refuse(core_memory::words::SOURCE_NOT_SHOWN, format!("{} answered without a step it handed a move of Memory's that read its sources from it, or with another put at one of its keys: a row written from a source of the same batch lands only with that source as the move read it", verb.name));
    }
    core_memory::sources_read_as_the_batch_writes(view, batch, written)?;
    let written = |key: &RowKey| batch.wants.iter().any(|want| matches!(want, Want::Put(d) if d.key == *key) || matches!(want, Want::Delete(k) if k == key));
    if let Some(asked) = batch.expects.iter().find(|e| !(e.key.table.is_under(owner) || written(&e.key) || given(&e.key) || made.expects.contains(e))) {
        return refuse(NOT_YOUR_TABLE, format!("{} expects a row of {} that its batch does not write, its act's view did not give and no move of Memory's expected: a body asks the commit only about its own rows", verb.name, asked.key.table));
    }
    if let Some(drafted) = batch.wants.iter().find_map(|want| match want {
        Want::Put(d) if MadeByMemory::only_by_a_move(&d.key) && !made.made_whole(d, batch) => Some(d),
        _ => None,
    }) {
        return refuse(crate::words::NOT_MEMORYS_MOVE, format!("{} answered with a row of {} that no move of Memory's made in this act, or without the rows and the expectations that move answered beside it: a claim and an edge enter through Memory's moves (`state_claim`, `put_entity_with_claims`), which set their approval, belief and writer; answer with the move's whole batch", verb.name, drafted.key.table));
    }
    // A move's batch taken whole and then added to: no other step of the batch touches a key that move wrote.
    if let Some(Want::Put(Draft { key, .. }) | Want::Delete(key)) = made.touched_beside(batch) {
        return refuse(crate::words::NOT_MEMORYS_MOVE, format!("{} answered with a move of Memory's and, beside it, a step of its own at a key of {} that the move wrote: what a move wrote beside its claim (its lineage row, its index entries) stands as the move made it; answer with the move's batch and nothing else at its keys", verb.name, key.table));
    }
    // Nor a step by hand at a side row of a claim or an edge where the move wrote NO row: a person's accept and a
    // withdrawal read the claim's lineage and write none, and a lineage drafted there would say anew who may read it.
    let put_by_a_move: Vec<&RowKey> = batch.wants.iter().filter_map(|want| match want {
        Want::Put(d) if MadeByMemory::only_by_a_move(&d.key) => Some(&d.key),
        _ => None,
    }).collect();
    let beside_a_moves_row = |want: &Want| match want {
        Want::Put(Draft { key, .. }) | Want::Delete(key) if row_of_lineage_key(key).is_some_and(|row| MadeByMemory::only_by_a_move(&row)) => true,
        Want::Put(d) if is_index_table(&d.key.table) => indexed_row_of(&d.key.table, &d.body).is_some_and(|row| put_by_a_move.contains(&&row)),
        Want::Delete(key) if is_index_table(&key.table) => put_by_a_move.iter().any(|row| key.key.ends_with(&encode_row_key(row))),
        _ => false,
    };
    if let Some(Want::Put(Draft { key, .. }) | Want::Delete(key)) = batch.wants.iter().find(|want| beside_a_moves_row(want) && !made.made_step(want, batch)) {
        return refuse(crate::words::NOT_MEMORYS_MOVE, format!("{} answered with a step of its own in {} beside a claim or an edge: the lineage row and the index entries of a row of Memory's claim or edge table are written by the move that put or read that row, and by nothing else", verb.name, key.table));
    }
    for want in &by_hand.wants {
        let (key, new) = match want {
            Want::Put(d) => (&d.key, Some(d.place)),
            Want::Delete(key) => (key, None),
            Want::Owe { .. } => continue,
        };
        let stands = view.get(key).map(|row| row.place);
        // A job at the vault's level may put a row again where it stands: that neither moves a row nor makes one.
        // A delete is held like every other write of it: to a row its act's view gave, or to a place it read in.
        let in_place = matches!(within, Within::Read(_)) && match new {
            Some(_) => new == stands,
            None => given(key),
        };
        let stands_outside = !in_place && stands.is_some_and(|place| !within.holds(&place));
        if stands_outside && !given(key) {
            return refuse(core_memory::words::NOT_SHOWN, "no row can be made at this key by this reader".to_string());
        }
        if stands_outside || new.is_some_and(|place| !in_place && !within.holds(&place)) {
            let cure = match within {
                Within::Judged(_) => "outside the place its act was judged at; a verb that writes at a place its caller names reads its place from the input's frame, and is judged there",
                Within::Read(_) => "at a place its act read no row at; a job at the vault's level makes or deletes a row at its own place or where a row it read stands, and puts a row again where it stands",
            };
            return refuse(OUTSIDE_THE_PLACE, format!("{} answered with a row of {} to write {cure}", verb.name, key.table));
        }
    }
    let side = MemorySide::of(owner, &verb.power, by_hand, tables);
    for row in side.named.iter().filter(|r| !side.own.contains(*r)) {
        let kind = view.get(row).map(|r| r.kind);
        // Need DOCED-KIND: the document of another pack's entity whose kind admits this act's power.
        let admitted_document = side.edited.contains(row) && kind.as_ref().and_then(|k| tables.kinds.get(k)).is_some_and(|k| matches!(k.shape, Shape::Entity { document: Some(_) }) && k.admits_writer(owner, &verb.power));
        if kind.as_ref().and_then(|k| tables.kinds.owner_of(k)) != Some(owner) && !admitted_document {
            let whose = kind.as_ref().and_then(|k| tables.kinds.owner_of(k)).map_or("nobody", |n| n.as_str());
            return refuse(NOT_YOUR_TABLE, format!("the pack {owner} writes Memory's side rows only of rows of its own kinds; that row is {whose}'s"));
        }
    }
    // Need DOCED-KIND, at the root: a row of ANOTHER pack's kind that this act may write (an entity whose document, a
    // record, its kind's `writer_admission` admits) enters only by the move of Memory's that the door admitted for it,
    // as that move made it. Every step that names such a row (its put, a row of its document, a lineage row, an index
    // entry or a count of its table, an archive mark, owed work) is a step of such a move, which the batch holds whole
    // (`MadeByMemory::admitted_step`). An archive mark, a seal, a level change or a delete of another pack's row is no
    // admitted move's step, whatever stands beside it.
    // A row is another's when ANY kind at its key is not the pack's own: a kind the batch puts there or the kind of the
    // row that stands there (the third run's HIGH). A put of the pack's own kind over another pack's row names that
    // row, so the put itself, and its archive mark, level and seal beside it, is taken only as an admitted step.
    let theirs: Vec<&RowKey> = side.rows().filter(|row| {
        let put = by_hand.wants.iter().filter_map(|w| match w {
            Want::Put(d) if d.key == **row => Some(d.kind.clone()),
            _ => None,
        });
        let kinds: Vec<Name> = put.chain(view.get(row).map(|r| r.kind)).collect();
        kinds.is_empty() || kinds.iter().any(|k| tables.kinds.owner_of(k) != Some(owner))
    }).collect();
    if let Some(step) = by_hand.wants.iter().find(|step| theirs.iter().any(|row| names_row(step, row)) && !made.admitted_step(step, batch)) {
        let table = match step { Want::Put(d) => &d.key.table, Want::Delete(key) => &key.table, Want::Owe { work, .. } => work };
        return refuse(NOT_YOUR_TABLE, format!("{} answered with a step in {table} about a row of another pack's kind that no move of Memory's admitted for this act made: another pack's row is written only by the move its kind admits (an edit, a fork or an import of its document, a record put), whole; its archive, seal, level and delete are that pack's", verb.name));
    }
    // A body replaces a document whole: an edit for an entity this batch does not put is taken only for an entity the
    // act's own view gave, whatever made the draft (Memory's door asks the same of its own edits).
    if side.edited.iter().any(|entity| !side.own.contains(entity) && !given(entity)) {
        return refuse(core_memory::words::NOT_SHOWN, "no document can be written at this entity by this reader".to_string());
    }
    // The rows this batch puts a lineage row for: Memory's moves make one beside every plain row written from a source.
    let with_sources: BTreeSet<RowKey> = by_hand.wants.iter().filter_map(|w| match w {
        Want::Put(l) if l.kind == KIND_LINEAGE => row_of_lineage_key(&l.key),
        _ => None,
    }).collect();
    for want in &by_hand.wants {
        // A bare delete passes no move of Memory's either: a row that stands, of a kind with a reader rule, is
        // deleted only where the act's own view gave it (Memory's judgement, the one word of a put at that key).
        if let Want::Delete(key) = want {
            core_memory::delete_of_table_row(core_memory::SideRows(view), given, &tables.kinds, key)?;
            // An archive mark is taken back only by Memory's restore kept in this act (it judged every reader), whole.
            let restored = made.moves.iter().any(|m| m.wants.contains(want) && MadeByMemory::holds_whole(m, batch));
            if key.table == TABLE_ARCHIVED && !restored {
                return refuse(NOT_YOUR_TABLE, format!("{} takes an archive mark back by hand: only Memory's restore does", verb.name));
            }
        }
        let Want::Put(d) = want else { continue };
        // A key an erase closed stays closed for good, for a row of Memory's content too (an entity, a record, a
        // claim, an edge), whether a move of Memory's drafted it over the act's view (which gives no mark of a row
        // that does not stand) or the body did. The erase's word only where the erased row was of the pack's own
        // kinds (the kind its mark keeps: the shared tables do not prove it) and every reader of the act could have
        // been shown it at the place its mark keeps (`view::erase_word_seen`); else the one word.
        let could_see = |kind: Option<&Name>, place: &Place| kind.and_then(|kind| tables.kinds.owner_of(kind)) == Some(owner) && crate::view::erase_word_seen(readers, owner, kind, place);
        if core_memory::shapes::is_content_table(&d.key.table) && d.key.table != core_memory::shapes::TABLE_DOCUMENT {
            // A put over a row of another owner's kind replaces that row (commit/hook.rs `values_leaving` reads it as
            // the row leaving): taken only as a step of a move the door admitted for that row, held whole, whatever
            // kind the put names and whether or not `MemorySide` counted the put as the pack's own.
            if view.get(&d.key).is_some_and(|row| tables.kinds.owner_of(&row.kind) != Some(owner)) && !made.admitted_step(want, batch) {
                return refuse(NOT_YOUR_TABLE, format!("{} answered with a row of {} at a key where another pack's row stands: that row is written only by the move its kind admits, whole", verb.name, d.key.table));
            }
            if let Some(closed) = core_memory::closed_by_a_mark_for(core_memory::SideRows(view), &d.key, &could_see) {
                return Err(closed);
            }
        }
        let Some(kind) = tables.kinds.get(&d.kind).filter(|k| k.shape == Shape::Table && !k.table.is_under(&MEMORY)) else { continue };
        let stands = view.get(&d.key).is_some();
        if !stands && !key_in_parts(&d.key.key) {
            return refuse(core_memory::words::WRONG_SHAPE, format!("a new row of {} has a key that starts with a stored id and is not whole stored ids, then parts that each begin with '/'", d.kind));
        }
        if let Some(closed) = core_memory::closed_by_a_mark_for(core_memory::SideRows(view), &d.key, &could_see) {
            return Err(closed);
        }
        if stands && !kind.readers.is_undeclared() && !given(&d.key) {
            return refuse(core_memory::words::NOT_SHOWN, "no row can be made at this key by this reader".to_string());
        }
        // A kind read by the readers of its sources: a new row with no lineage row beside it would be shown to every
        // reader of its place. A bare draft passes no move of Memory's, so the check asks it here.
        if !stands && kind.readers == core_rows::store::ReaderRule::ReadersOfSources && !with_sources.contains(&d.key) {
            return refuse(core_memory::words::NO_SOURCE_NAMED, format!("a new row of {} is read by the readers of its sources: it is put with the lineage row Memory's move makes beside it", d.kind));
        }
    }
    Ok(())
}

/// True when `step` names `row` of Memory's content: a step at its key, at its archive mark, at a row of its document
/// (an entity's), at the lineage row of it or of such a row, an index entry of it, or owed work for it. (A count is no
/// body's step at all: `MemorySide::admits_index`.)
fn names_row(step: &Want, row: &RowKey) -> bool {
    let of_row = |key: &RowKey| key == row || entity_of_document_key(key).is_some_and(|e| RowKey::by_id(TABLE_ENTITY, e.0) == *row);
    let at = |key: &RowKey| of_row(key) || row_of_archive_key(key).as_ref() == Some(row) || row_of_lineage_key(key).is_some_and(|of| of_row(&of));
    match step {
        Want::Put(d) => at(&d.key) || (is_index_table(&d.key.table) && indexed_row_of(&d.key.table, &d.body).as_ref() == Some(row)),
        Want::Delete(key) => at(key) || (is_index_table(&key.table) && key.key.ends_with(&encode_row_key(row))),
        Want::Owe { key, .. } => decode_row_key(key).as_ref() == Some(row),
    }
}

/// Need DOCED-KIND: true when `kind`, of the shape `shape`, is another pack's kind whose `writer_admission` admits an
/// act of `owner` judged on `power` (`KindDecl::admits_writer`).
fn admitted(owner: &Name, power: &Name, kind: &core_rows::store::KindDecl, shape: Shape) -> bool {
    kind.shape == shape && kind.admits_writer(owner, power)
}

/// True when a put of a row of `kind`, another pack's, may stand in an act of `owner` at all: a record of a kind that
/// admits the act, and (row shipped-text-behind-the-vault-fork) the entity that keeps the branches of a text that pack
/// ships ([`core_pack::Tables::texts`]). No other entity of another pack's: its facts are that pack's to write. The put is
/// taken only as a step of the move the door made for this act (`check_side_rows_over`), and the door puts such an entity
/// only as the first branch of the text, on the words the pin in force declares.
fn admitted_put(owner: &Name, power: &Name, kind: &core_rows::store::KindDecl, tables: &Tables) -> bool {
    let of_a_text = Shape::Entity { document: Some(core_rows::store::DocumentForm::Text) };
    admitted(owner, power, kind, Shape::Record) || (tables.texts.of_kind(&kind.name).is_some() && admitted(owner, power, kind, of_a_text))
}

/// Need G50: a put of a kind a keeper port keeps (`KindDecl::keeper_port`: a conversation, a session, a turn, a
/// message), taken only from the body of the ONE pack that fills the port (`Tables::keeper_of`, resolved by its pin
/// from the declarations in force; the call door runs a pack's body only at the pin in force), as the row's birth (the
/// batch expects its key absent), whose body reads as its kind's form at the key that form names
/// (`core_rows::conversation::fits_its_form`: a turn's key hangs on its conversation's, so its erase reaches it). The
/// core's own bodies are refused too: no generic writer of the core's writes these kinds. Erase and receive do not pass here
/// and stay the core's. It can NOT admit the keeper to any other kind (each kind names its port), a delete, an
/// archive mark, a lineage row or an index entry of a kept row (`check_put` takes none of them as the keeper's own).
fn check_kept_put(owner: &Name, port: &core_rows::store::KeeperPort, d: &Draft, batch: &Batch, tables: &Tables) -> Result<(), Refusal> {
    let Some(keeper) = tables.keeper_of(&port.port) else {
        return refuse(NO_KEEPER, format!("no pack in force fills the keeper port {}: the kind {} stays unwritten", port.port, d.kind));
    };
    if &keeper.name != owner {
        return refuse(NOT_THE_KEEPER, format!("a row of {} is written only by {}, the pack that fills {}; {owner} does not", d.kind, keeper.name, port.port));
    }
    let born = batch.expects.iter().any(|e| e.key == d.key && e.is == core_rows::store::Expected::Absent);
    let puts_here = batch.wants.iter().filter(|want| matches!(want, Want::Put(other) if other.key == d.key)).count();
    if port.operation != core_rows::conversation::OPERATION_CREATE_ONCE || !born || puts_here > 1 {
        return refuse(KEPT_ROW_BORN_ONCE, format!("a row of {} is born once: its put expects its key absent, and it is never rewritten", d.kind));
    }
    if !core_rows::conversation::fits_its_form(&d.key, &d.body) {
        return refuse(core_memory::words::WRONG_SHAPE, format!("a row of {} is its kind's stored form with names at the key that form names (core_rows::conversation), and this one is not", d.kind));
    }
    Ok(())
}

/// Need G50, what the keeper's put needs of the act around it (the commit's view and what the act was served):
/// - a row of the four kinds is stamped at or above the strictest band its act was served (`shown`, each row its own
///   view gave and every source of its words, AND `sources`, what the acts it called read and handed back), so a turn
///   is never stamped lower than what the act that wrote it read ([`KEPT_ROW_BELOW_ITS_READING`]); sources that are
///   unproved admit only a put stamped SEALED;
/// - its place sits inside the place of every room's or private thread's roster that holds a row the act was served
///   (`view`'s rosters), so a turn of a thread's words is never written at the room's place or at home
///   ([`KEPT_ROW_OUTSIDE_ITS_READING`]);
/// - its act was served (`served`: the keys its own view gave and those its inner acts were given) no row that is
///   given to the Owner alone because the roster it needs is not folded here
///   (`core_memory::kept_readers::given_to_the_owner_alone`): absence never opens, so a turn that arrived before its
///   thread's roster is never copied anywhere until that roster stands ([`KEPT_ROW_OUTSIDE_ITS_READING`]);
/// - its conversation names the room or thread whose roster holds its place, a roster folded here
///   (`core_rows::conversation::ConversationBody::within`), so no machine judges it by place and band before that
///   roster arrives ([`KEPT_ROW_OUTSIDE_ITS_READING`]);
/// - the session, the turn followed and a message's turn it names stand under its own conversation, or are put in the
///   same batch (`core_rows::conversation::names_under_its_conversation`; else `memory.wrong_shape`).
///
/// The act's judged place and bound destination audience for [`check_kept_rows_over`].
/// `destination` is `Some` only when the verb declared `ShownTo::Input { .. }` (never
/// `ShownTo::Caller`), carrying the bound destination roster and audience readers that narrowed
/// the act's view.
pub(crate) struct KeptAct<'a> {
    pub(crate) place: Place,
    pub(crate) destination: Option<(
        &'a core_scope::Roster,
        &'a [core_gate_read::view::Reader],
    )>,
    pub(crate) people: Option<&'a core_people::PeoplePart>,
}

/// It can NOT judge a row of another table, nor a reading no view served (a row the body was handed in its input is
/// the caller's word, judged where the caller read it).
pub(crate) fn check_kept_rows_over(
    view: &dyn View,
    act: &KeptAct<'_>,
    batch: &Batch,
    shown: &[core_scope::audience::Shown],
    sources: &core_scope::reader::Sources,
    served: &[&RowKey],
) -> Result<(), Refusal> {
    use core_scope::reader::Sources;
    let inner: &[core_scope::reader::Source] = match sources {
        Sources::Proved(inner) => inner,
        Sources::Unproved => &[],
    };
    let read = || shown.iter().chain(inner.iter().map(|s| &s.shown));
    let strictest = read().map(|s| s.level).max();
    // The places of every room's and thread's roster, read once and only for an act that puts a kept row.
    let rosters = std::cell::OnceCell::new();
    let rosters = || -> &Vec<Place> { rosters.get_or_init(|| roster_places(view)) };
    let put_here = |key: &RowKey| batch.wants.iter().any(|want| matches!(want, Want::Put(d) if d.key == *key));
    let owner_alone = std::cell::OnceCell::new();
    let owner_alone = || owner_alone.get_or_init(|| served.iter().find(|key| core_memory::kept_readers::given_to_the_owner_alone(view, key)).map(|key| key.table.clone())).as_ref();
    // The conversation a kept put hangs on, as this batch puts it or as it stands: where the put belongs.
    let within = |key: &RowKey| -> Option<Option<core_rows::conversation::Within>> {
        let conversation = core_rows::conversation::conversation_of(key)?;
        let put = batch.wants.iter().find_map(|want| match want {
            Want::Put(d) if d.key == conversation => Some(d.body.clone()),
            _ => None,
        });
        core_rows::conversation::within_of(&put.or_else(|| view.get(&conversation).map(|row| row.body))?)
    };
    for want in &batch.wants {
        let Want::Put(d) = want else { continue };
        let Some(stamped) = core_rows::conversation::stamped_level(&d.key.table, &d.body) else { continue };
        if matches!(sources, Sources::Unproved) && stamped != core_rows::scope::level::SEALED {
            return refuse(KEPT_ROW_BELOW_ITS_READING, format!("a row of {} is stamped at band {stamped}, and what its act was handed by an inner call is unproved: only a sealed row is taken", d.kind));
        }
        if let Some(read) = strictest.filter(|read| stamped < *read) {
            return refuse(KEPT_ROW_BELOW_ITS_READING, format!("a row of {} is stamped at band {stamped}, below band {read}, the strictest its act read", d.kind));
        }
        let anchor_read = std::cell::OnceCell::new();
        let anchor_ok = |s: &core_scope::audience::Shown, roster: &Place| -> bool {
            let Some((room_place, anchor_shown)) =
                anchor_read.get_or_init(|| private_thread_anchor_read(view, act, batch, d))
            else {
                return false;
            };
            // `sources` carries `view.sources()` joined with inner calls, so require the anchor
            // to have been served directly on this act's own `shown` view (never inner-only).
            let served_directly = shown
                .iter()
                .any(|direct| direct.row == *anchor_shown && direct.place == *room_place);
            served_directly
                && s.place == *room_place
                && s.row == *anchor_shown
                && room_place.is_inside(roster)
        };
        if let Some(roster) = read()
            .flat_map(|s| {
                rosters()
                    .iter()
                    .filter(move |at| s.place.is_inside(at))
                    .map(move |at| (s, at))
            })
            .find(|(s, at)| !d.place.is_inside(at) && !anchor_ok(s, at))
            .map(|(_, at)| at)
        {
            return refuse(
                KEPT_ROW_OUTSIDE_ITS_READING,
                format!(
                    "a row of {} is put outside the place {roster:?} of a roster that holds a row its act read",
                    d.kind
                ),
            );
        }
        if let Some(table) = owner_alone() {
            return refuse(KEPT_ROW_OUTSIDE_ITS_READING, format!("a row of {} is put by an act that was served a row of {table} whose room's or thread's roster is not folded here: that row is the Owner's alone until it is", d.kind));
        }
        if let Some(missing) = core_rows::conversation::names_under_its_conversation(&d.key, &d.body).into_iter().find(|key| !put_here(key) && view.get(key).is_none()) {
            return refuse(core_memory::words::WRONG_SHAPE, format!("a row of {} names a row of {} that does not stand under its own conversation", d.kind, missing.table));
        }
        match within(&d.key) {
            Some(Some(named)) if view.get(&core_memory::kept_readers::roster_key(named)).is_none() => {
                return refuse(KEPT_ROW_OUTSIDE_ITS_READING, format!("a row of {} names a room or thread whose roster is not folded here", d.kind));
            }
            Some(None) if rosters().iter().any(|at| d.place.is_inside(at)) => {
                return refuse(KEPT_ROW_OUTSIDE_ITS_READING, format!("a row of {} sits at the place of a room's or thread's roster, and its conversation names no room and no thread", d.kind));
            }
            // Absence never opens: a put whose conversation neither stands here nor is put with it says nowhere it belongs.
            None => return refuse(KEPT_ROW_OUTSIDE_ITS_READING, format!("a row of {} hangs on a conversation that does not stand here and is not put with it", d.kind)),
            Some(_) => {}
        }
    }
    Ok(())
}

/// Need G50 (TALK-N10): the one trunk turn row a kept put at a private thread's place may have
/// read from its own room's place without failing the place floor (`check_kept_rows_over`).
///
/// Holds a private thread's place inside its room's place for THAT put's own single trunk anchor
/// turn alone — only when the act itself was judged at the thread's exact place
/// (`act.place == *thread.place() == row.place == d.place`) and bound `ShownTo::Input` to that
/// thread's live destination audience (never at a sub-place inside or parent place enclosing the
/// thread, never under `ShownTo::Caller`, never for a conversation put, never for any
/// message/sibling turn/plain row, never for an inner call's source, never for another room, and
/// never in the reverse direction).
fn private_thread_anchor_read(
    view: &dyn View,
    act: &KeptAct<'_>,
    batch: &Batch,
    d: &Draft,
) -> Option<(Place, Id)> {
    use core_rows::conversation::{
        ConversationBody, TABLE_MESSAGE, TABLE_SESSION, TABLE_TURN,
        TurnBody, Within, conversation_key, conversation_of, turn_key,
    };
    if ![TABLE_SESSION, TABLE_TURN, TABLE_MESSAGE].contains(&d.key.table) {
        return None;
    }
    if d.place != act.place {
        return None;
    }
    let (bound_destination, bound_readers) = act.destination?;
    if bound_readers.is_empty() {
        return None;
    }
    let conv_key = conversation_of(&d.key)?;
    let conv_row = view.get(&conv_key)?;
    let conv_body = conv_row.read_in_form::<ConversationBody>().ok()?;
    let Some(Within::Room(room_id)) = conv_body.within else {
        return None;
    };
    let room_row = view.get(&RowKey::by_id(core_scope::TABLE_ROOM, room_id))?;
    let room_roster = core_scope::room::RoomRoster::from_bytes(&room_row.body).ok()?;
    let room_place = *room_roster.place();
    if room_row.place != room_place || d.place.stricter(&room_place).is_some() {
        return None;
    }
    let mut matched_threads = Vec::new();
    for (_, row) in view.scan(&core_scope::TABLE_THREAD, b"") {
        if room_place.is_inside(&row.place) {
            return None;
        }
        if d.place.is_inside(&row.place) {
            let Ok(thread) = core_scope::thread::PrivateThread::from_bytes(&row.body) else {
                return None;
            };
            if row.place != act.place || *thread.place() != act.place || thread.room() != room_id {
                return None;
            }
            matched_threads.push(thread);
        }
    }
    let expected_destination = core_scope::thread::destination_at(&matched_threads, &act.place)?;
    if bound_destination.of != expected_destination.of {
        return None;
    }
    for member in &expected_destination.members {
        let is_out = act.people.is_some_and(|p| {
            p.standing(&core_people::PersonId(member.who)) == Some(core_people::Standing::Out)
        });
        if !is_out
            && (bound_destination.member(&member.who).is_none()
                || !bound_readers.iter().any(|r| r.id() == member.who))
        {
            return None;
        }
    }
    let (conv_id, anchor_id) = draft_thread_anchor(view, batch, d)?;
    if conversation_key(conv_id) != conv_key {
        return None;
    }
    let anchor_key = turn_key(conv_id, anchor_id);
    let anchor_row = view.get(&anchor_key)?;
    if anchor_row.place != room_place {
        return None;
    }
    let anchor_body = anchor_row.read_in_form::<TurnBody>().ok()?;
    if anchor_body.conversation != conv_id || anchor_body.thread.is_some() {
        return None;
    }
    Some((room_place, crate::view::shown_id(&anchor_key)))
}

/// The `(conversation, anchor_turn)` named by a kept put `d` (`session`, `turn`, or `message`) in
/// a private thread at `d.place`. Returns `None` for any non-thread or ambiguous put.
fn draft_thread_anchor(
    view: &dyn View,
    batch: &Batch,
    d: &Draft,
) -> Option<(
    core_rows::conversation::ConversationId,
    core_rows::conversation::TurnId,
)> {
    use core_rows::conversation::{
        MessageBody, SessionBody, TABLE_MESSAGE, TABLE_TURN, TurnBody, turn_key,
    };
    if d.key.table == TABLE_TURN {
        let turn = core_rows::form::decode::<TurnBody>(&d.body).ok()?;
        return Some((turn.conversation, turn.thread?));
    }
    if d.key.table == TABLE_MESSAGE {
        let msg = core_rows::form::decode::<MessageBody>(&d.body).ok()?;
        let t_key = turn_key(msg.conversation, msg.turn);
        let turn_body = batch
            .wants
            .iter()
            .find_map(|want| match want {
                Want::Put(other) if other.key == t_key && other.place == d.place => {
                    core_rows::form::decode::<TurnBody>(&other.body).ok()
                }
                _ => None,
            })
            .or_else(|| {
                view.get(&t_key)
                    .filter(|r| r.place == d.place)
                    .and_then(|r| r.read_in_form::<TurnBody>().ok())
            })?;
        return Some((msg.conversation, turn_body.thread?));
    }
    let sess = core_rows::form::decode::<SessionBody>(&d.body).ok()?;
    let sess_id = d.key.key.get(33..).and_then(Id::from_stored)?;
    let mut anchors = batch.wants.iter().filter_map(|want| match want {
        Want::Put(other) if other.key.table == TABLE_TURN && other.place == d.place => {
            let turn = core_rows::form::decode::<TurnBody>(&other.body).ok()?;
            (turn.conversation == sess.conversation && turn.session.0 == sess_id)
                .then_some(turn.thread?)
        }
        _ => None,
    });
    let first = anchors.next()?;
    (!anchors.any(|other| other != first)).then_some((sess.conversation, first))
}

/// The places of every room's and private thread's roster row `view` holds, the rooms first and each table in key
/// order: what [`check_kept_rows_over`] judges a kept put's place by. They are a function of those two tables alone,
/// so they are kept beside the store (`View::kept_from`) until a row of either is put or removed (row
/// m3-go-post-finds-its-room-by-key: each post's commit read every room and thread of the vault again); a view that
/// keeps nothing, or a moment at which either table changed since, reads both tables as before.
fn roster_places(view: &dyn View) -> Vec<Place> {
    const WHAT: &[u8] = b"gate.commit.roster_places";
    let tables = [core_scope::TABLE_ROOM, core_scope::TABLE_THREAD];
    if let Some(kept) = view
        .kept_from(WHAT, &tables)
        .and_then(|bytes| postcard::from_bytes::<Vec<Place>>(&bytes).ok())
    {
        return kept;
    }
    let places: Vec<Place> = tables
        .iter()
        .flat_map(|table| view.scan(table, b""))
        .map(|(_, row)| row.place)
        .collect();
    if let Ok(bytes) = postcard::to_allocvec(&places) {
        view.keep_from(WHAT, &tables, &bytes);
    }
    places
}

fn check_put(owner: &Name, power: &Name, core: bool, d: &Draft, batch: &Batch, tables: &Tables, side: &MemorySide<'_>) -> Result<(), Refusal> {
    let Some(kind) = tables.kinds.get(&d.kind) else {
        return refuse(KIND_NOT_DECLARED, format!("no declaration in force declares the kind {}", d.kind));
    };
    if kind.table != d.key.table {
        return refuse(NOT_YOUR_TABLE, format!("a row of the kind {} sits in {}, not in {}", d.kind, kind.table, d.key.table));
    }
    if let Some(p) = NO_BODY_WRITES.iter().find(|p| d.key.table.is_under(p)) {
        return refuse(NOT_YOUR_TABLE, format!("no body writes a row of {p}'s tables"));
    }
    if let Some(port) = &kind.keeper_port {
        return check_kept_put(owner, port, d, batch, tables);
    }
    if core {
        return Ok(());
    }
    if let Some(p) = core_only(&d.key.table) {
        return refuse(NOT_YOUR_TABLE, format!("only the core's verb for it writes {p}'s tables (DESIGN.md 4.4)"));
    }
    // A record of another pack's kind that admits this act (need DOCED-KIND) is taken as the pack's own record, and so
    // is the entity that keeps the branches of a text that pack ships.
    if tables.kinds.owner_of(&d.kind) == Some(owner) || admitted_put(owner, power, kind, tables) {
        return match shape_table_fits(&kind.table, &kind.shape) {
            Some(false) => refuse(NOT_YOUR_TABLE, format!("the kind {} does not have the shape of {}", d.kind, kind.table)),
            _ => Ok(()),
        };
    }
    // Memory's side rows of a row of the pack's, named by Memory's keys: its lineage, of a row of
    // the pack's put in this batch; its archive mark (`side.check` judged the row it names); its
    // index entries, named by their bodies. Not the mark of a delete or an erase (DESIGN.md 4.4).
    // TRIAL[gate-g5-5]: whether an index entry is the one Memory's upkeep would make (its terms, its length, a count's numbers) cannot be told from the batch; it passes when it names a row the batch hangs from.
    // An edit of the document of an entity of the pack's kind (`MemorySide::of` named the entity, `side.check` and
    // `check_side_rows_over` judge it), and the lineage row of a plain row or of such an edit put in this batch.
    let side_row = (d.kind == KIND_LINEAGE && row_of_lineage_key(&d.key).is_some_and(|r| side.own.contains(&r) || side.with_lineage.contains(&r)))
        || (d.kind == KIND_ARCHIVE_MARK && row_of_archive_key(&d.key).is_some())
        || (is_document_row(d) && side.with_lineage.contains(&d.key))
        || (d.kind == core_rows::memory::KIND_HOLDERS && core_memory::row_of_holders_key(&d.key).is_some_and(|r| side.own.contains(&r)));
    // Need TASK-ABOUT-READ: a bind's row, taken only as Memory's move made it in this act (`check_side_rows_over`).
    let bind = d.kind == core_memory::KIND_GOES_WITH && d.key.table == core_memory::TABLE_GOES_WITH;
    if side_row || bind || (is_index_table(&d.key.table) && side.admits_index(&Want::Put(d.clone()))) {
        return Ok(());
    }
    // TRIAL[gate-g5-12]: Memory's own edge kind (`memory.edge`), delete and erase marks are kinds
    // of Memory's own, so a pack cannot write them even through Memory's moves.
    refuse(
        NOT_YOUR_TABLE,
        format!("the pack {owner} writes only kinds it declared; {} is {}'s", d.kind, tables.kinds.owner_of(&d.kind).map_or("nobody", |n| n.as_str())),
    )
}

/// The rows of a pack's batch that the row only named holders read guards (`ReaderRule::Holders`), taken only as
/// Memory's move makes them (`core_memory::holders`): a put at `memory.holders` is a FIRST list (expected absent)
/// whose body is exactly the act's actor alone (`Holders::of_writer`), beside the birth (expected absent) in the same
/// batch of the row it names, whose kind declares `Holders`; a put that gives birth to a row of such a kind carries
/// that list (a pack body's raw draft of its held kind is refused); no index entry of a held row enters (Memory
/// writes none) but its entries in Memory's order by time, which no view gives. A bare delete at `memory.holders` is refused by [`check_batch`] (Memory's tables are the core's).
/// A step (a put or a delete) at a held row that STANDS, or at its side row or document row
/// (`core_memory::row_named_by`), is taken only where the act's CALLER is shown that row by the one judge (a holder,
/// or the Owner through `core_scope::reader::owner_access`): else it is refused with the word and the line a raw
/// draft of the held kind at a key where no row stands gets, so the refusal tells no one that the row is there.
/// No step of a body enters the Owner's access log (`memory.owner_access`): no read or write leaves a record there any
/// more, and the records a standing vault holds are no body's to write, rewrite or delete.
/// A pack's OWN act (`own_pack`: a job under its own Grant) takes its steps at a held row of a kind of its own (an
/// archive mark its retention sets on a diary): its body was given that row by the view's same rule.
/// It can NOT tell a list a later move (a give) writes: such a move is the core's and passes the early return.
fn held_rows_as_memory_made(view: &dyn View, batch: &Batch, tables: &Tables, caller: Option<&crate::view::Reader>, own_pack: Option<&Name>) -> Result<(), Refusal> {
    use core_memory::{holders_key, row_of_holders_key};
    use core_rows::memory::{Holders, TABLE_HOLDERS};
    let actor = caller.map(crate::view::Reader::id);
    let held_kind = |kind: &Name| tables.kinds.get(kind).is_some_and(|k| k.readers == core_rows::store::ReaderRule::Holders);
    let not_shown = |row: &RowKey| {
        let Some(stands) = view.get(row) else { return false };
        let worlds = std::collections::BTreeSet::from([stands.place.world]);
        let its_own = own_pack.is_some_and(|pack| tables.kinds.owner_of(&stands.kind) == Some(pack));
        core_memory::is_held(view, row) && !its_own && !caller.is_some_and(|caller| core_memory::shown_ignoring_archive(view, &caller.value_over(&worlds), row))
    };
    let unborn = |kind: &Name| format!("a row of {kind}, whose kind its holders read, is born only with its holders list, as Memory's move makes it");
    for want in &batch.wants {
        let (key, kind) = match want {
            Want::Put(d) => (&d.key, Some(d.kind.clone())),
            Want::Delete(key) => (key, None),
            Want::Owe { .. } => continue,
        };
        if key.table == core_rows::memory::TABLE_OWNER_ACCESS {
            let log = core_rows::memory::TABLE_OWNER_ACCESS;
            return refuse(NOT_YOUR_TABLE, format!("no body writes {log}"));
        }
        let row = core_memory::row_named_by(key);
        if row.table != TABLE_HOLDERS && not_shown(&row) {
            let kind = kind.or_else(|| view.get(&row).map(|stands| stands.kind)).unwrap_or(core_rows::memory::KIND_HOLDERS);
            return refuse(NOT_YOUR_TABLE, unborn(&kind));
        }
    }
    let expected_absent = |key: &RowKey| batch.expects.iter().any(|e| e.key == *key && e.is == core_rows::store::Expected::Absent);
    let put_at = |key: &RowKey| batch.wants.iter().find_map(|w| match w {
        Want::Put(d) if d.key == *key => Some(d),
        _ => None,
    });
    let held = |row: &RowKey| view.get(&holders_key(row)).is_some() || put_at(&holders_key(row)).is_some();
    for want in &batch.wants {
        let Want::Put(d) = want else { continue };
        if d.key.table == TABLE_HOLDERS {
            let born = row_of_holders_key(&d.key).and_then(|row| put_at(&row)).is_some_and(|row| held_kind(&row.kind) && expected_absent(&row.key));
            let the_actor_alone = actor.is_some_and(|actor| core_memory::stored::read_whole::<Holders>(&d.body) == Some(Holders::of_writer(actor)));
            if !(born && the_actor_alone && expected_absent(&d.key)) {
                return refuse(NOT_YOUR_TABLE, "a holders row enters only as Memory's move makes it: the first list, the act's actor alone, beside the birth of its row".into());
            }
        } else if held_kind(&d.kind) && !held(&d.key) {
            return refuse(NOT_YOUR_TABLE, unborn(&d.kind));
        } else if is_index_table(&d.key.table) && !is_order_table(&d.key.table) && indexed_row_of(&d.key.table, &d.body).is_some_and(|row| held(&row)) {
            return refuse(NOT_YOUR_TABLE, "a row its holders read has no entry in a shared index".into());
        }
    }
    Ok(())
}

/// A row of a document a pack's batch may hold beside its entity: an old-door edit, or a text operation (need G37) or
/// a layout operation (need G48) at an operation's key (each enters only as Memory's move made it,
/// `MadeByMemory::only_by_a_move`).
fn is_document_row(d: &Draft) -> bool {
    let operation = (d.kind == KIND_DOCUMENT_OP && op_of_key(&d.key).is_some()) || (d.kind == KIND_LAYOUT_OP && layout_op_of_key(&d.key).is_some());
    d.key.table == TABLE_DOCUMENT && (d.kind == KIND_DOCUMENT_EDIT || operation)
}

/// The writer a row of Memory's names, for the tables whose bodies carry one, each row read whole by its OWN form: a
/// row of a document by its key (an old-door edit, a text operation of need G37, a layout operation of need G48; any
/// other key there reads as no row of Memory's).
fn writer_of(key: &RowKey, body: &[u8]) -> Option<Option<Id>> {
    use core_memory::stored::read_whole;
    let read = |w: Option<core_rows::memory::Writer>| Some(w.map(|w| w.id));
    let table = &key.table;
    if table == &TABLE_DOCUMENT {
        return if op_of_key(key).is_some() {
            read(read_whole::<OpRow>(body).map(|b| b.writer))
        } else if layout_op_of_key(key).is_some() {
            read(read_whole::<LayoutOpRow>(body).map(|b| b.writer))
        } else if core_memory::keys::document_key_parts(key).is_some() {
            read(read_whole::<DocumentEdit>(body).map(|b| b.writer))
        } else {
            Some(None)
        };
    }
    if table == &TABLE_RECORD {
        read(read_whole::<RecordBody>(body).map(|b| b.writer))
    } else if table == &TABLE_CLAIM {
        read(read_whole::<ClaimBody>(body).map(|b| b.writer))
    } else if table == &TABLE_EDGE {
        read(read_whole::<EdgeBody>(body).map(|b| b.writer))
    } else {
        None
    }
}

/// True when `batch` (or the store before it) holds Memory's erase mark for the row at `key`: the
/// erase has begun, and its first commit empties the row's body (step 3, 1.5; ME-5).
fn erase_begun(before: &dyn View, batch: &Batch, key: &RowKey) -> bool {
    let mark_key = core_memory::mark_key_of(key);
    let in_batch = batch.wants.iter().any(|w| {
        matches!(w, Want::Put(m) if m.key == mark_key
            && matches!(postcard::from_bytes::<core_memory::Mark>(&m.body), Ok(core_memory::Mark::Erased { .. })))
    });
    in_batch || matches!(core_memory::mark_of(before, key), Some(core_memory::Mark::Erased { .. }))
}

/// Memory keeps who wrote a row in its body (memory-1); the Gate checks it against the stamp. A
/// new row names the act's proved actor; a row written again in place keeps the writer it had (a
/// claim closed in place by another person stays the first writer's statement).
///
/// An EMPTIED body is no statement of anyone: it is the first step of Memory's own erase, whose
/// writer is the one its mark is stamped with, the act's actor. It passes when the erase's mark
/// for the same row is in the batch or in the store, and the row held a body before.
// TRIAL[gate-j3-5]: G5's check read every body of a writer-carrying table as a statement and refused Memory's own erase (gate-g7r-15); an erased row's words are no one's (ME-5), so an emptied body under the erase's mark passes.
pub(super) fn check_writers(before: &dyn View, batch: &Batch, who: &Id) -> Result<(), Refusal> {
    for want in &batch.wants {
        let Want::Put(d) = want else { continue };
        if d.body.is_empty()
            && writer_of(&d.key, &d.body).is_some()
            && before.get(&d.key).is_some_and(|old| !old.body.is_empty())
            && erase_begun(before, batch, &d.key)
        {
            continue;
        }
        let Some(new) = writer_of(&d.key, &d.body) else { continue };
        let Some(new) = new else {
            return refuse(WRITER_MISMATCH, format!("a row of {} does not read as Memory's", d.key.table));
        };
        if &new == who {
            continue;
        }
        let kept = before.get(&d.key).and_then(|old| writer_of(&d.key, &old.body)).flatten();
        if kept != Some(new) {
            return refuse(WRITER_MISMATCH, format!("a row of {} names a writer that is not the act's actor", d.key.table));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    //! J7-C: a pack's archive through Memory's own move, and the side rows a pack may not forge
    //! (notes-17; gate-g5-5, gate-g5-12, gate-g5-13).
    use super::*;
    use core_checkin::classes;
    use core_base::fingerprint::Purpose;
    use core_memory::index::{self as ix};
    use core_rows::memory::{NewRecord, Source, WriteContext, Writer, WriterClass};
    use core_pack_api::{BodyForm, Declaration, Undo, Version};
    use core_pack::put_together;
    use core_rows::scope::{Moment, level};
    use core_rows::store::{Change, Indexed, KindDecl, Shape, Stamp};
    use core_store::{Store, WriteHandle};

    const P: Purpose = Purpose::new("test.gate.check");
    const NOTES: Name = Name::new("notes");
    const MAIL: Name = Name::new("mail");
    const NOTE: Name = Name::new("notes.note");
    const LETTER: Name = Name::new("mail.letter");

    fn id(s: &str) -> Id {
        Id::of(P, &[s.as_bytes()])
    }

    /// A pack with one record kind of Memory's shape, indexed by words.
    fn pack(name: Name, kind: Name) -> Declaration {
        let mut d = Declaration::new(name, Version::new(1, 0, 0));
        d.body = BodyForm::Compiled;
        let mut k = KindDecl::new(kind, TABLE_RECORD, Shape::Record);
        k.indexed = Indexed { words: true, vector: false, graph: false };
        d.kinds = vec![k];
        d
    }

    fn tables() -> Tables {
        let mut core = core_pack::declaration_part();
        core.kinds.extend(core_memory::kinds());
        let mut plain = Declaration::new(Name::new("plain"), Version::new(1, 0, 0));
        plain.kinds = vec![KindDecl::new(Name::new("plain.row"), Name::new("plain.row"), Shape::Table)];
        put_together(&core, &[pack(NOTES, NOTE), pack(MAIL, LETTER), plain]).expect("the test build puts together")
    }

    fn write_verb() -> VerbDecl {
        VerbDecl::write(Name::new("x.write"), Name::new("x.in"), Name::new("x.out"), classes::REVERSIBLE_WORK, Undo::OneWay, &[])
    }

    fn cx() -> WriteContext {
        WriteContext { writer: Writer { id: id("ann"), class: WriterClass::Human }, at: Moment(50) }
    }

    fn apply(w: &mut WriteHandle, batch: Batch) -> Result<(), Refusal> {
        let stamp = Stamp { who: id("ann"), when: Moment(50), basis: id("receipt"), machine: id("this machine") };
        w.apply(Change::from_batch(batch, &stamp)).map(|_| ())
    }

    /// A store with a note of the notes pack and a letter of the mail pack, both put through
    /// Memory's `put_record` and applied.
    fn store(t: &Tables) -> (Store, WriteHandle, RowKey, RowKey) {
        let (store, mut w) = Store::open_in_memory();
        w.set_kinds(&t.kinds).expect("the kinds are set");
        let put = |w: &mut WriteHandle, kind: &Name, text: &str, origin: &str| {
            let k = t.kinds.get(kind).expect("declared").clone();
            let new = NewRecord {
                place: Place::whole_world(id("home")),
                text: text.into(),
                fields: Default::default(),
                source: Source::UserStated,
                level: level::PRIVATE,
                written_from: Vec::new(),
                origin: origin.as_bytes().to_vec(),
                occurred: None,
            };
            let (rid, batch) = core_memory::put_record(&store.snapshot(), &k, &cx(), new).expect("Memory's move");
            apply(w, batch).expect("the record lands");
            core_rows::memory::record_key(rid)
        };
        let note = put(&mut w, &NOTE, "the harbour note", "n1");
        let letter = put(&mut w, &LETTER, "the harbour letter", "l1");
        (store, w, note, letter)
    }

    #[test]
    fn a_packs_archive_through_memorys_move_passes_and_lands() {
        let t = tables();
        let (store, mut w, note, _) = store(&t);
        let batch = core_memory::archive(&store.snapshot(), &cx(), &note).expect("Memory's archive");
        // Its list takes its postings and its word document with it: they follow from it.
        assert!(batch.wants.iter().any(|w| matches!(w, Want::Delete(k) if k.table == ix::TABLE_ROW)), "its index entries go");
        check_batch(&NOTES, &write_verb(), &batch, &t).expect("the archive mark and the index upkeep of its own note");
        check_side_rows_over(&store.snapshot(), Within::Judged(&Place::whole_world(id("home"))), &NOTES, &write_verb(), &batch, &t, &|_| true, &Default::default(), Moment(50), &[], false).expect("and its kind, read from the store");
        apply(&mut w, batch).expect("the archive lands");
        assert!(core_memory::is_archived(&store.snapshot(), &note));
        let of_note = |table: &Name| store.snapshot().scan(table, b"").into_iter().filter(|(k, _)| k.ends_with(&encode_row_key(&note))).count();
        assert_eq!((of_note(&ix::TABLE_ROW), of_note(&ix::TABLE_POSTING), of_note(&ix::TABLE_DOCUMENT)), (0, 0, 0), "none of its words stays");
    }

    #[test]
    fn a_vector_draft_must_name_the_packs_row_in_either_format() {
        use ix::{GraphVectorIndex, VectorEncoding, VectorIndex};

        let tables = tables();
        let (store, _w, note, letter) = store(&tables);
        let view = store.snapshot();
        let place = view.get(&note).unwrap().place;
        let entry = ix::VectorEntry {
            of: ix::IndexedRow::of(&ix::IndexDoc::new(note.clone(), place, cx().at, 0)),
            vector: vec![0.25, -0.5],
            text: ix::text_fingerprint("the harbour note"),
            space: ix::unnamed_space(),
        };
        let key = ix::vector_key(&encode_row_key(&note));
        let legacy = core_memory::stored::draft(key.clone(), ix::TABLE_VECTOR, place, &entry);
        let tagged = |encoding| {
            let batch = GraphVectorIndex::new(&view).upsert(entry.clone(), encoding);
            batch.wants.into_iter().find_map(|want| match want {
                Want::Put(d) if d.key == key => Some(d),
                _ => None,
            }).unwrap()
        };
        for draft in [legacy, tagged(VectorEncoding::F16), tagged(VectorEncoding::F32)] {
            let check = |owner: &Name, row: &RowKey| {
                let held = view.get(row).unwrap();
                let own = Draft::new(row.clone(), held.kind, held.place, held.body);
                let batch = Batch::new().put(own).put(draft.clone());
                check_batch(owner, &write_verb(), &batch, &tables)
            };
            check(&NOTES, &note).expect("a vector of the named row");
            assert_eq!(check(&MAIL, &letter).unwrap_err().word, NOT_YOUR_TABLE);
        }
    }

    #[test]
    fn a_forged_side_row_is_refused() {
        let t = tables();
        let (store, _w, note, letter) = store(&t);
        let snap = store.snapshot();
        let refused = |r: Result<(), Refusal>| assert_eq!(r.expect_err("refused").word, NOT_YOUR_TABLE);

        // Archiving another pack's row: its kind is read from the store.
        let theirs = core_memory::archive(&snap, &cx(), &letter).expect("Memory's archive");
        refused(check_side_rows_over(&snap, Within::Judged(&Place::whole_world(id("home"))), &NOTES, &write_verb(), &theirs, &t, &|_| true, &Default::default(), Moment(50), &[], false));
        // A pack with no kind in Memory's record table cannot archive there at all, view or not.
        refused(check_batch(&Name::new("plain"), &write_verb(), &theirs, &t));

        // A delete or erase mark is the core's verbs' to write.
        let mark = Draft::of(core_memory::mark_key_of(&note), core_memory::shapes::KIND_DELETE_MARK, Place::whole_world(id("home")), &0u8);
        refused(check_batch(&NOTES, &write_verb(), &Batch::new().put(mark), &t));

        // A lineage row of a row already there, alone (Memory's moves join it beside the row).
        let lineage = Draft::of(core_memory::lineage_key(&note), KIND_LINEAGE, Place::whole_world(id("home")), &0u8);
        refused(check_batch(&NOTES, &write_verb(), &Batch::new().put(lineage), &t));

        // The own note's archive with the letter's index entries taken out beside it: its list, or a posting by hand.
        let letters = core_memory::index::remove_entries(&snap, &letter);
        let list = letters.wants.iter().filter(|w| matches!(w, Want::Delete(k) if k.table == ix::TABLE_ROW));
        let postings = snap.scan(&ix::TABLE_POSTING, b"").into_iter().map(|(k, _)| k).filter(|k| k.ends_with(&encode_row_key(&letter)));
        let postings: Vec<Want> = postings.map(|k| Want::Delete(RowKey::new(ix::TABLE_POSTING, k))).collect();
        assert!(!postings.is_empty(), "the letter has postings");
        for taken in [list.cloned().collect::<Vec<Want>>(), postings] {
            let mut mixed = core_memory::archive(&snap, &cx(), &note).expect("Memory's archive");
            mixed.wants.extend(taken);
            refused(check_batch(&NOTES, &write_verb(), &mixed, &t));
        }

        // A posting put by hand that names the letter, beside the archive of the note.
        let posting = snap
            .scan(&ix::TABLE_POSTING, b"")
            .into_iter()
            .find(|(k, _)| k.ends_with(&encode_row_key(&letter)))
            .expect("the letter has a posting");
        let forged = Draft::of(RowKey::new(ix::TABLE_POSTING, posting.0), ix::TABLE_POSTING, posting.1.place, &postcard::from_bytes::<ix::Posting>(&posting.1.body).expect("a posting"));
        let batch = core_memory::archive(&snap, &cx(), &note).expect("Memory's archive").put(forged);
        refused(check_batch(&NOTES, &write_verb(), &batch, &t));

        // A count of a table the batch names no row of.
        let count = ix::WordCount { table: TABLE_CLAIM, place: Place::whole_world(id("home")), level: 1, sources: Vec::new(), documents: 9, length: 9 };
        let key = RowKey::new(ix::TABLE_COUNT, ix::partition_key(&TABLE_CLAIM, &count.place, 1));
        let batch = core_memory::archive(&snap, &cx(), &note).expect("Memory's archive").put(Draft::of(key, ix::TABLE_COUNT, count.place, &count));
        refused(check_batch(&NOTES, &write_verb(), &batch, &t));
    }

    // Guards against erased content being put again at its key by a hand-drafted row.
    #[test]
    fn a_hand_drafted_put_at_an_erased_key_is_refused() {
        let t = tables();
        let (store, mut w, note, _) = store(&t);
        let home = Place::whole_world(id("home"));
        let original = store.snapshot().get(&note).expect("the note");
        let (_, erased_batch) = core_memory::erase_taken(&store.snapshot(), &cx(), &note).expect("the erase is taken");
        apply(&mut w, erased_batch).expect("the erase lands");
        let snap = store.snapshot();
        assert!(snap.get(&note).is_none(), "the erased row is gone");
        assert!(matches!(core_memory::mark_of(&snap, &note), Some(core_memory::Mark::Erased { .. })), "its key is closed by an erase mark");
        let resurrect = Draft { key: note.clone(), kind: NOTE, place: home.clone(), body: original.body.clone(), readers: None };
        let readers = [crate::view::Reader::Everything { reader: id("ann"), at: Moment(50) }];
        let refusal = check_side_rows_over(&snap, Within::Judged(&home), &NOTES, &write_verb(), &Batch::new().put(resurrect), &t, &|_| true, &Default::default(), Moment(50), &readers, false)
            .expect_err("a hand-drafted put at the erased key is refused");
        assert_eq!(refusal.word, core_memory::words::ROW_ERASED, "refused for the closed key, not for its shape or table");
        let fresh = Draft { key: RowKey::new(TABLE_RECORD, b"fresh".to_vec()), kind: NOTE, place: home.clone(), body: original.body.clone(), readers: None };
        check_side_rows_over(&snap, Within::Judged(&home), &NOTES, &write_verb(), &Batch::new().put(fresh), &t, &|_| true, &Default::default(), Moment(50), &readers, false).expect("a hand-drafted put at an open key passes");
    }

    fn edge_pack(name: Name, node: Name, edge: Name, edge_shape: Shape) -> Declaration {
        let mut d = Declaration::new(name, Version::new(1, 0, 0));
        d.body = BodyForm::Compiled;
        let entity = KindDecl::new(node, TABLE_ENTITY, Shape::Entity { document: None });
        let mut edge_kind = KindDecl::new(edge, TABLE_EDGE, edge_shape);
        edge_kind.indexed = Indexed {
            words: false,
            vector: false,
            graph: true,
        };
        d.kinds = vec![entity, edge_kind];
        d
    }

    #[test]
    fn a_packs_edge_kind_passes_put_weight_and_archive_with_graph_index() {
        let graph = Name::new("graph");
        let node = Name::new("graph.node");
        let edge = Name::new("graph.edge");
        let decl = edge_pack(graph.clone(), node.clone(), edge.clone(), Shape::Table);
        core_pack::validate(&decl).expect("a pack edge kind in TABLE_EDGE validates");

        let mut core = core_pack::declaration_part();
        core.kinds.extend(core_memory::kinds());
        let t = put_together(&core, &[decl]).expect("puts together");
        let (store, mut w) = Store::open_in_memory();
        w.set_kinds(&t.kinds).expect("kinds set");
        let place = Place::whole_world(id("home"));

        let node_decl = t.kinds.get(&node).expect("node kind").clone();
        let edge_decl = t.kinds.get(&edge).expect("edge kind").clone();
        let a = core_rows::memory::entity_id(&node, b"a");
        let b = core_rows::memory::entity_id(&node, b"b");
        for (eid, label) in [(a, "A"), (b, "B")] {
            let body = core_rows::memory::EntityBody::new(node.clone(), label);
            let put = core_memory::put_entity(
                &store.snapshot(),
                &node_decl,
                &cx(),
                eid,
                place,
                &body,
                &[],
            )
            .expect("entity batch");
            apply(&mut w, put).expect("entity lands");
        }

        let new = core_rows::memory::NewEdge {
            from: a,
            to: b,
            relation: Name::new("graph.calls"),
            weight: 1.5,
            place,
            level: level::PRIVATE,
            written_from: Vec::new(),
        };
        let put_edge = core_memory::put_edge(&store.snapshot(), &edge_decl, &cx(), new)
            .expect("edge batch");
        assert!(
            put_edge
                .wants
                .iter()
                .any(|w| matches!(w, Want::Put(d) if d.key.table == ix::TABLE_EDGE)),
            "edge put carries memory.index.graph.edge entries"
        );
        assert!(
            put_edge
                .wants
                .iter()
                .any(|w| matches!(w, Want::Put(d) if d.key.table == ix::TABLE_ROW)),
            "edge put carries memory.index.row entry"
        );
        check_batch(&graph, &write_verb(), &put_edge, &t).expect("pack edge put passes");
        apply(&mut w, put_edge).expect("edge lands");

        let ekey = core_rows::memory::edge_key(a, b, &Name::new("graph.calls"));
        let weighted =
            core_memory::set_edge_weight(&store.snapshot(), &edge_decl, &cx(), &ekey, 2.5)
                .expect("weight update batch");
        check_batch(&graph, &write_verb(), &weighted, &t).expect("set_edge_weight passes");
        apply(&mut w, weighted).expect("weight lands");

        let archived = core_memory::archive(&store.snapshot(), &cx(), &ekey).expect("archive");
        assert!(
            archived
                .wants
                .iter()
                .any(|w| matches!(w, Want::Delete(k) if k.table == ix::TABLE_EDGE)),
            "archive deletes memory.index.graph.edge entries"
        );
        check_batch(&graph, &write_verb(), &archived, &t).expect("archive passes check_batch");
        check_side_rows_over(
            &store.snapshot(),
            Within::Judged(&place),
            &graph,
            &write_verb(),
            &archived,
            &t,
            &|_| true,
            &Default::default(),
            Moment(50),
            &[],
            false,
        )
        .expect("archive passes check_side_rows_over");
        apply(&mut w, archived).expect("archive lands");
        assert!(core_memory::is_archived(&store.snapshot(), &ekey));
    }

    #[test]
    fn edge_graph_index_ownership_and_shape_boundaries_hold() {
        let graph = Name::new("graph");
        let other = Name::new("other");
        let bad = Name::new("bad");
        let plain = Name::new("plain");
        let node = Name::new("graph.node");
        let edge = Name::new("graph.edge");
        let mut graph_decl = edge_pack(graph.clone(), node.clone(), edge.clone(), Shape::Table);
        // Even if writer_admission names another pack on an edge kind, edges are never admitted.
        graph_decl.kinds[1].writer_admission = vec![other.clone()];
        let other_decl = edge_pack(
            other.clone(),
            Name::new("other.node"),
            Name::new("other.edge"),
            Shape::Table,
        );
        let bad_decl = edge_pack(
            bad.clone(),
            Name::new("bad.node"),
            Name::new("bad.edge"),
            Shape::Record,
        );
        let mut plain_decl = Declaration::new(plain.clone(), Version::new(1, 0, 0));
        plain_decl.body = BodyForm::Compiled;
        plain_decl.kinds = vec![KindDecl::new(
            Name::new("plain.row"),
            Name::new("plain.row"),
            Shape::Table,
        )];

        let mut core = core_pack::declaration_part();
        core.kinds.extend(core_memory::kinds());
        let t = put_together(&core, &[graph_decl, other_decl, bad_decl, plain_decl])
            .expect("puts together");
        let (store, mut w) = Store::open_in_memory();
        w.set_kinds(&t.kinds).expect("kinds set");
        let place = Place::whole_world(id("home"));
        let refused = |r: Result<(), Refusal>| {
            assert_eq!(r.expect_err("refused").word, NOT_YOUR_TABLE);
        };

        let node_decl = t.kinds.get(&node).expect("node kind").clone();
        let edge_decl = t.kinds.get(&edge).expect("edge kind").clone();
        let a = core_rows::memory::entity_id(&node, b"a");
        let b = core_rows::memory::entity_id(&node, b"b");
        for (eid, label) in [(a, "A"), (b, "B")] {
            let body = core_rows::memory::EntityBody::new(node.clone(), label);
            let put = core_memory::put_entity(
                &store.snapshot(),
                &node_decl,
                &cx(),
                eid,
                place,
                &body,
                &[],
            )
            .expect("entity");
            apply(&mut w, put).expect("entity lands");
        }
        let rel = Name::new("graph.calls");
        let new = core_rows::memory::NewEdge {
            from: a,
            to: b,
            relation: rel.clone(),
            weight: 1.0,
            place,
            level: level::PRIVATE,
            written_from: Vec::new(),
        };
        let put_edge = core_memory::put_edge(&store.snapshot(), &edge_decl, &cx(), new)
            .expect("edge");
        apply(&mut w, put_edge).expect("edge lands");
        let snap = store.snapshot();
        let ekey = core_rows::memory::edge_key(a, b, &rel);

        // 1. Mismatched shape (Shape::Record in TABLE_EDGE) is refused for put and archive.
        let bad_draft = Draft::of(ekey.clone(), Name::new("bad.edge"), place, &0u8);
        refused(check_batch(&bad, &write_verb(), &Batch::new().put(bad_draft), &t));
        let arch = core_memory::archive(&snap, &cx(), &ekey).expect("archive");
        refused(check_batch(&bad, &write_verb(), &arch, &t));

        // 2. Memory's own KIND_EDGE, delete mark, and erase mark stay refused (TRIAL[gate-g5-12]).
        let mem_edge = Draft::of(ekey.clone(), core_memory::shapes::KIND_EDGE, place, &0u8);
        refused(check_batch(&graph, &write_verb(), &Batch::new().put(mem_edge), &t));
        let del_mark = Draft::of(
            core_memory::mark_key_of(&ekey),
            core_memory::shapes::KIND_DELETE_MARK,
            place,
            &0u8,
        );
        refused(check_batch(&graph, &write_verb(), &Batch::new().put(del_mark), &t));
        let erase_mark = Draft::of(
            core_memory::mark_key_of(&ekey),
            core_memory::shapes::KIND_ERASE_MARK,
            place,
            &0u8,
        );
        refused(check_batch(&graph, &write_verb(), &Batch::new().put(erase_mark), &t));

        // 3. Another pack (even with its own TABLE_EDGE kind and writer_admission) cannot archive
        //    or forge/delete graph index entries of graph's edge.
        let other_verb = VerbDecl::write(
            Name::new("other.write"),
            Name::new("other.in"),
            Name::new("other.out"),
            classes::REVERSIBLE_WORK,
            Undo::OneWay,
            &[],
        );
        refused(check_side_rows_over(
            &snap,
            Within::Judged(&place),
            &other,
            &other_verb,
            &arch,
            &t,
            &|_| true,
            &Default::default(),
            Moment(50),
            &[],
            false,
        ));
        let (ix_key, ix_row) = snap
            .scan(&ix::TABLE_EDGE, b"")
            .into_iter()
            .next()
            .expect("graph edge index entry");
        let forged_ix = Draft::of(
            RowKey::new(ix::TABLE_EDGE, ix_key.clone()),
            ix::TABLE_EDGE,
            ix_row.place,
            &postcard::from_bytes::<ix::EdgeEntry>(&ix_row.body).expect("edge entry"),
        );
        refused(check_batch(&other, &other_verb, &Batch::new().put(forged_ix), &t));
        let del_ix = Batch::new().delete(RowKey::new(ix::TABLE_EDGE, ix_key));
        refused(check_batch(&other, &other_verb, &del_ix, &t));

        // 4. TABLE_COUNT is never admitted, even beside a pack's own edge.
        let count = ix::WordCount {
            table: TABLE_EDGE,
            place,
            level: 1,
            sources: Vec::new(),
            documents: 1,
            length: 1,
        };
        let ckey = RowKey::new(ix::TABLE_COUNT, ix::partition_key(&TABLE_EDGE, &place, 1));
        let with_count = core_memory::archive(&snap, &cx(), &ekey)
            .expect("archive")
            .put(Draft::of(ckey, ix::TABLE_COUNT, place, &count));
        refused(check_batch(&graph, &write_verb(), &with_count, &t));

        // 5. Plain table (Shape::Table outside TABLE_EDGE) cannot write graph index entries.
        let prow = RowKey::new(Name::new("plain.row"), b"r1".to_vec());
        let plain_entry = ix::EdgeEntry {
            of: ix::IndexedRow {
                row: prow.clone(),
                place,
                written: Moment(50),
                level: level::PRIVATE,
                sources: Vec::new(),
            },
            node: a.0,
            other: b.0,
            weight: 1.0,
            outward: true,
        };
        let plain_batch = Batch::new()
            .put(Draft::of(prow.clone(), Name::new("plain.row"), place, &1u8))
            .put(Draft::of(
                ix::edge_key(&a.0, &b.0, true, &encode_row_key(&prow)),
                ix::TABLE_EDGE,
                place,
                &plain_entry,
            ));
        refused(check_batch(&plain, &write_verb(), &plain_batch, &t));
    }

    // Guards against a second body overwriting standing conversation or turn words.
    #[test]
    fn a_kept_row_is_born_once_and_never_rewritten() {
        use core_rows::conversation::{ConversationId, PORT_CONVERSATION_KEEPER, SessionId, TABLE_TURN, TurnBody, TurnId, turn_key};
        use core_rows::store::Expected;
        let mut core = core_pack::declaration_part();
        core.kinds.extend(core_memory::kinds());
        core.ports_offered.push(core_pack_api::PortDecl::new(PORT_CONVERSATION_KEEPER, TABLE_TURN, TABLE_TURN));
        let keeper = Name::new("keeper");
        let mut filler = Declaration::new(keeper.clone(), Version::new(1, 0, 0));
        filler.body = BodyForm::Compiled;
        filler.ports_filled = vec![PORT_CONVERSATION_KEEPER];
        let t = put_together(&core, &[filler]).expect("one keeper fills the port");
        let conversation = ConversationId::of(&[b"a conversation"]);
        let turn = TurnBody { conversation, session: SessionId::of(&[b"s"]), author: id("ana"), at: Moment(1), follows: None, thread: None, text: "the words".into(), level: level::PRIVATE, kept: Vec::new() };
        let key = turn_key(conversation, TurnId::of(&[b"t"]));
        let draft = Draft::in_form(key.clone(), TABLE_TURN, Place::whole_world(id("home")), &turn).expect("a form encodes");
        check_batch(&keeper, &write_verb(), &Batch::new().expect(key.clone(), Expected::Absent).put(draft.clone()), &t).expect("a kept row born once");
        let refusal = check_batch(&keeper, &write_verb(), &Batch::new().put(draft.clone()), &t).expect_err("a standing kept row rewritten");
        assert_eq!(refusal.word, KEPT_ROW_BORN_ONCE);
        let refusal = check_batch(&keeper, &write_verb(), &Batch::new().expect(key, Expected::Absent).put(draft.clone()).put(draft), &t).expect_err("a kept row put twice");
        assert_eq!(refusal.word, KEPT_ROW_BORN_ONCE);
    }

    #[test]
    fn core_memory_edge_put_and_reweight_batches_pass_commit_checks() {
        let t = tables();
        let (store, mut w) = Store::open_in_memory();
        w.set_kinds(&t.kinds).expect("the kinds are set");
        let place = Place::whole_world(id("home"));
        let contact_decl = t.kinds.get(&core_memory::KIND_CONTACT).unwrap().clone();
        let edge_decl = t
            .kinds
            .get(&core_memory::shapes::KIND_EDGE)
            .unwrap()
            .clone();
        let a = core_memory::entity_id(&core_memory::KIND_CONTACT, b"a");
        let b = core_memory::entity_id(&core_memory::KIND_CONTACT, b"b");
        for (eid, label) in [(a, "alpha"), (b, "beta")] {
            let body = core_rows::memory::EntityBody::new(core_memory::KIND_CONTACT, label);
            let batch = core_memory::put_entity(
                &store.snapshot(),
                &contact_decl,
                &cx(),
                eid,
                place,
                &body,
                &[],
            )
            .expect("entity batch");
            apply(&mut w, batch).expect("entity lands");
        }

        let put_verb = crate::core_body::all()
            .into_iter()
            .find(|v| v.decl.name == crate::core_body::part_a::memory::PUT_EDGE)
            .expect("memory.put_edge is a core verb")
            .decl;
        let reweight_verb = crate::core_body::all()
            .into_iter()
            .find(|v| v.decl.name == crate::core_body::part_a::memory::SET_EDGE_WEIGHT)
            .expect("memory.set_edge_weight is a core verb")
            .decl;

        let new = core_rows::memory::NewEdge {
            from: a,
            to: b,
            relation: Name::new("home.links"),
            weight: 1.0,
            place,
            level: level::PRIVATE,
            written_from: Vec::new(),
        };
        let put_batch = core_memory::put_edge(&store.snapshot(), &edge_decl, &cx(), new)
            .expect("core edge batch");
        assert!(
            put_batch
                .wants
                .iter()
                .any(|want| matches!(want, Want::Put(d) if d.key.table == ix::TABLE_EDGE)),
            "core edge put carries memory.index.graph.edge entries"
        );
        check_batch(&CORE, &put_verb, &put_batch, &t).expect("core edge put passes check_batch");
        check_side_rows_over(
            &store.snapshot(),
            Within::Judged(&place),
            &CORE,
            &put_verb,
            &put_batch,
            &t,
            &|_| true,
            &Default::default(),
            Moment(50),
            &[],
            false,
        )
        .expect("core edge put passes check_side_rows_over");
        check_writers(&store.snapshot(), &put_batch, &id("ann")).expect("writer matches actor");
        assert_eq!(
            check_batch(&NOTES, &write_verb(), &put_batch, &t)
                .unwrap_err()
                .word,
            NOT_YOUR_TABLE
        );
        apply(&mut w, put_batch).expect("core edge lands");

        // Second writer reweights in place: EdgeBody keeps original writer ann and passes check_writers.
        let ekey = core_rows::memory::edge_key(a, b, &Name::new("home.links"));
        let bob_cx = WriteContext {
            writer: Writer {
                id: id("bob"),
                class: WriterClass::Human,
            },
            at: Moment(60),
        };
        let reweight_batch =
            core_memory::set_edge_weight(&store.snapshot(), &edge_decl, &bob_cx, &ekey, 3.5)
                .expect("reweight batch");
        check_batch(&CORE, &reweight_verb, &reweight_batch, &t)
            .expect("core reweight passes check_batch");
        check_writers(&store.snapshot(), &reweight_batch, &id("bob"))
            .expect("in-place reweight keeping original writer passes check_writers");
        let bob_stamp = Stamp {
            who: id("bob"),
            when: Moment(60),
            basis: id("reweight-receipt"),
            machine: id("this machine"),
        };
        w.apply(Change::from_batch(reweight_batch, &bob_stamp))
            .expect("reweight lands");
    }
}

#[cfg(test)]
#[path = "kept_floor_tests.rs"]
mod kept_floor_tests;
