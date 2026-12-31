//! Row hole-list-index: the order of an entity table's rows by time, kept by the upkeep when a row is written,
//! edited or taken out, so that "the newest N at a place" reads N entries and N rows, whatever the vault holds.
//!
//! An entry is keyed so that one range read from a prefix gives the newest first:
//! `place ++ [0 by first version | 1 by newest version] ++ facet ++ 0 ++ (u64::MAX - moment) ++ encoded row key`.
//! A row has entries under every place that holds its own (an axis it names, or that axis whole: at most eight), so
//! a read at a place reaches every row inside it, as `Filter::inside` selects them; and under its facets: none (""),
//! the entity's field `kind` (a note's kind), so a list of one kind reads that kind alone, its row's kind, and each
//! line of its field `tags` (row m3-notes-reads-flat-in-old-vault: a list of one tag reads that tag alone). Each entry carries
//! the [`IndexedRow`] (the reader's cut comes before any row is read); the per-row list of entry keys
//! ([`TABLE_ORDER_ROW`]) is how an edit or an erase reaches them from the row key alone (ME-8).

use super::{IndexDoc, IndexedRow, encode_row_key};
use core_base::register::Name;
use core_rows::memory::TABLE_ENTITY;
use core_rows::scope::{Axis, Moment, Place};
use core_rows::store::{ROWS_A_LOOK, Row, RowKey, View};
use serde::{Deserialize, Serialize};

/// The entries of the order (kind of the same name).
pub const TABLE_ORDER: Name = Name::new("memory.index.order");
/// Per row: the keys of its entries in [`TABLE_ORDER`]. The row at the empty key says the order was built for
/// every entity row this machine held at an open ([`order_owed`]).
pub const TABLE_ORDER_ROW: Name = Name::new("memory.index.order.row");
/// The field of an entity body that is its second facet.
pub const ORDER_FACET_FIELD: &str = "kind";
/// The field of an entity body whose lines are facets too (a note's tags, one a line).
pub const ORDER_TAGS_FIELD: &str = "tags";
/// What the row at [`order_built_key`] holds: the issue of the order this machine built at an open. `true` (read as
/// 1) was the order of the kind facets alone; 2 files each tag too (row m3-notes-reads-flat-in-old-vault), so a vault
/// built at 1 is filed again once, at its next open, and a list of one tag reads every note that has it; 3 files each
/// held row by its writer too (row m3-notes-find-flat-in-old-vault, [`facet_of_writer`]).
/// Issue 4 also files a document head for each entity.
pub const ORDER_BUILT: u8 = 4;

/// Whether this program keeps the order (row hole-list-edited-index): always, but in a program made to stand for one
/// from before the order ([`keep_no_order`]).
static KEPT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// Makes this program one from before the order (the example `oneiron_before_order` of hosts/home, the OLD program
/// of tools/m2/list_edited_index.sh): no entry is filed, an open writes nothing of it, and Memory answers no order (a
/// list reads every note, as it did then). Never called by a shipped program.
pub fn keep_no_order() {
    KEPT.store(false, std::sync::atomic::Ordering::Relaxed);
}

/// Whether this program keeps the order ([`keep_no_order`]).
pub fn order_kept() -> bool {
    KEPT.load(std::sync::atomic::Ordering::Relaxed)
}

/// The facets an entity is filed under beside "": its field `kind` (a note's kind), its row's kind as
/// [`facet_of_row_kind`] spells it (a held kind's rows, read by their holders, are paged by it), and each line of its
/// field `tags` as [`facet_of_tag`] spells it.
pub fn facets_of(body: &crate::EntityBody) -> Vec<String> {
    let tags = body.fields.get(ORDER_TAGS_FIELD).into_iter().flat_map(|tags| tags.split('\n')).filter(|tag| !tag.is_empty()).map(facet_of_tag);
    let mut facets: Vec<String> = body.fields.get(ORDER_FACET_FIELD).filter(|f| !f.is_empty() && !f.starts_with('\u{1}')).cloned().into_iter().chain([facet_of_row_kind(&body.kind)]).collect();
    for tag in tags {
        if !facets.contains(&tag) {
            facets.push(tag);
        }
    }
    facets
}

/// The facet of every entity row of one kind.
pub fn facet_of_row_kind(kind: &Name) -> String {
    format!("\u{1}{kind}")
}

/// The facet of every entity row with one tag (a line of its field `tags`).
pub fn facet_of_tag(tag: &str) -> String {
    format!("\u{2}{tag}")
}

/// The facet of every row of one held kind (read only by its holders, `ReaderRule::Holders`) that one writer wrote:
/// the proved writer of the act that wrote the row as it stands (its stamp's `who`). Row
/// m3-notes-find-flat-in-old-vault: a find of a writer's own held notes reads that writer's rows alone, not every held
/// row of the place with a judgement of each.
pub fn facet_of_writer(kind: &Name, writer: &core_base::fingerprint::Id) -> String {
    format!("\u{3}{kind}\u{3}{}", writer.to_hex())
}

/// [`facet_of_writer`] added to `doc`'s facets where its row is `held` (its kind is read by its holders alone,
/// `ReaderRule::Holders`, or a holders list stands for it).
pub fn file_held_by_writer(doc: &mut IndexDoc, kind: &Name, held: bool, writer: &core_base::fingerprint::Id) {
    if held {
        let facet = facet_of_writer(kind, writer);
        if !doc.facets.contains(&facet) {
            doc.facets.push(facet);
        }
    }
}

/// What [`TABLE_ORDER_ROW`] holds of one row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrderEntries {
    pub of: IndexedRow,
    pub keys: Vec<Vec<u8>>,
}

/// The first bytes of every entry at `place`, in one order, of one facet ("" for every row).
pub fn order_prefix(place: &Place, edited: bool, facet: &str) -> Vec<u8> {
    let mut out = postcard::to_allocvec(place).unwrap_or_default();
    out.push(u8::from(edited));
    out.extend_from_slice(facet.as_bytes());
    out.push(0);
    out
}

/// Every place that holds `place`: each named axis as it is or whole.
fn places_holding(place: &Place) -> Vec<Place> {
    let mut out = vec![*place];
    for axis in 0..3 {
        let get = |p: &Place| match axis { 0 => p.facet, 1 => p.relationship, _ => p.project };
        let wider: Vec<Place> = out.iter().filter(|p| get(p) != Axis::Whole).map(|p| {
            let mut w = *p;
            match axis { 0 => w.facet = Axis::Whole, 1 => w.relationship = Axis::Whole, _ => w.project = Axis::Whole }
            w
        }).collect();
        out.extend(wider);
    }
    out
}

/// The keys of a row's entries, when it is a row the order keeps (an entity's).
pub(super) fn order_keys(doc: &IndexDoc) -> Vec<Vec<u8>> {
    if doc.row.table != TABLE_ENTITY || !order_kept() {
        return Vec::new();
    }
    let encoded = encode_row_key(&doc.row);
    let edited = doc.edited.unwrap_or(doc.written).max(doc.written);
    let facets: Vec<&str> = std::iter::once("").chain(doc.facets.iter().map(String::as_str).filter(|f| !f.is_empty() && !f.contains('\0'))).collect();
    let mut keys = Vec::new();
    for place in places_holding(&doc.place) {
        for (by_edit, at) in [(false, doc.written), (true, edited)] {
            for facet in &facets {
                let mut key = order_prefix(&place, by_edit, facet);
                key.extend_from_slice(&(u64::MAX - at.0).to_be_bytes());
                key.extend_from_slice(&encoded);
                keys.push(key);
            }
        }
    }
    keys
}

/// The row key an entry names: the bytes after its prefix and its moment.
fn row_of(entry: &[u8], prefix: &[u8]) -> Option<RowKey> {
    super::decode_row_key(entry.get(prefix.len() + 8..)?)
}

/// One page of the newest rows at `place`: from the entry after `after` (an entry key a page gave), the rows that
/// `admit` lets through by their entry and that `read` gives, at most `limit`, newest first; with the key of the
/// last entry read, from which the next page goes on (`None`: no entry is left). With `since`, the entries from before
/// that moment are none of the page's, and none of them is read. Past the act's deadline the page ends where it is; its
/// first entries are read whatever the time ([`View::has_time_for`]), so the next page always goes on past them.
#[allow(clippy::too_many_arguments)]
pub fn newest_rows(
    view: &dyn View,
    place: &Place,
    facet: &str,
    edited: bool,
    since: Option<Moment>,
    after: Option<&[u8]>,
    limit: usize,
    admit: &dyn Fn(&IndexedRow) -> bool,
    read: &dyn Fn(&RowKey) -> Option<Row>,
) -> (Vec<(RowKey, Row)>, Option<Vec<u8>>) {
    let (entries, next) = newest_entries(view, place, facet, edited, since, after, limit, admit, read);
    (entries.into_iter().map(|(_, key, row)| (key, row)).collect(), next)
}

/// [`newest_rows`], each row with its POSITION in the order: its entry's key after the prefix of the place, the order
/// and the facet, that is `(u64::MAX - moment)` and the encoded row key (job oneiron-engine-perf-build-opus-20261229).
/// Positions of one place and order compare alike whatever their facet, so pages of two facets merge into the one
/// order the facet of every row ("") gives them in.
#[allow(clippy::too_many_arguments)]
pub fn newest_entries(
    view: &dyn View,
    place: &Place,
    facet: &str,
    edited: bool,
    since: Option<Moment>,
    after: Option<&[u8]>,
    limit: usize,
    admit: &dyn Fn(&IndexedRow) -> bool,
    read: &dyn Fn(&RowKey) -> Option<Row>,
) -> (Vec<(Vec<u8>, RowKey, Row)>, Option<Vec<u8>>) {
    let prefix = order_prefix(place, edited, facet);
    // The terminating NUL bounds every page, even when `after` advances within the facet.
    let mut end = prefix.clone();
    end[prefix.len() - 1] = 1;
    if let Some(before) = since.and_then(|since| since.0.checked_sub(1)) {
        end = [prefix.as_slice(), &(u64::MAX - before).to_be_bytes()].concat();
    }
    let next_key = |key: &[u8]| [key, &[0]].concat();
    let mut from = after.map(next_key).filter(|past| past.as_slice() > prefix.as_slice()).unwrap_or_else(|| prefix.clone());
    let mut page = Vec::new();
    let mut last: Option<Vec<u8>> = None;
    let want = limit.max(1);
    let mut looked = 0;
    loop {
        let asked = (want - page.len()).clamp(8, ROWS_A_LOOK);
        let entries = view.scan_range(&TABLE_ORDER, &from, Some(&end), asked);
        let ended = entries.len() < asked;
        let mut out_of_prefix = false;
        for (key, entry) in entries {
            if !key.starts_with(&prefix) {
                out_of_prefix = true;
                break;
            }
            if !view.has_time_for(looked) {
                return (page, last);
            }
            looked += 1;
            last = Some(key.clone());
            let admitted = crate::stored::Body::body::<IndexedRow>(&entry).is_some_and(|of| admit(&of));
            if let (true, Some(row_key)) = (admitted, row_of(&key, &prefix))
                && let Some(row) = read(&row_key)
            {
                page.push((key[prefix.len()..].to_vec(), row_key, row));
                if page.len() >= want {
                    return (page, last);
                }
            }
        }
        if ended || out_of_prefix {
            return (page, None);
        }
        match &last {
            Some(key) => from = next_key(key),
            None => return (page, None),
        }
    }
}

/// The key of the row that says the order was built at an open.
pub fn order_built_key() -> RowKey {
    RowKey::new(TABLE_ORDER_ROW, b"")
}

/// Once per machine, at an open (the Gate's upkeep): a vault that holds entity rows from before the order was
/// kept gets their entries in this same batch (row hole-list-edited-index: so its first list after the upgrade is
/// answered from the whole order, as it was by a read of every note; the entries are those the upkeep files for
/// each row as it stands, held rows included), and the row that says so is written. Nothing is trimmed. A vault
/// whose order was built at an older issue ([`ORDER_BUILT`]: before the tags were facets) is filed again the same
/// way, once. Over a vault that has the row at this issue, or in a program that keeps no order: nothing.
pub fn order_owed(view: &dyn View, world: core_base::fingerprint::Id) -> core_rows::store::Batch {
    let batch = core_rows::store::Batch::new();
    let built = view.get(&order_built_key()).map(|row| crate::stored::Body::body::<u8>(&row).unwrap_or(1));
    if !order_kept() || built.is_some_and(|issue| issue >= ORDER_BUILT) {
        return batch;
    }
    let mut ix = super::Upkeep::new(view);
    for (key, _) in view.scan(&TABLE_ENTITY, b"") {
        let entity = RowKey::new(TABLE_ENTITY, key);
        if let Some((_, doc, _)) = crate::indexing::stored_doc(view, &entity) {
            ix.order(&doc).refresh_head(view, &entity);
        }
    }
    batch.and(ix.finish()).put(crate::stored::draft(order_built_key(), TABLE_ORDER_ROW, Place::whole_world(world), &ORDER_BUILT))
}
