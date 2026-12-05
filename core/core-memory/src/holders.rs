//! The holders of a held row (`ReaderRule::Holders`; the row only named holders read, NOTE-N9 and its family): the
//! side row that names them, written by Memory's move at the row's birth (its writer alone), read beside the row by
//! the one judge of a read ([`crate::read`]), taken out with the row, and left by an erased person.

use crate::lineage::{Held, band_and_sources, shown};
use crate::stored::Body;
use crate::shapes::{key_bytes, key_from_bytes};
use core_base::fingerprint::Id;
use core_rows::memory::{Holder, Holders, KIND_HOLDERS, TABLE_HOLDERS};
use core_rows::scope::Place;
use core_rows::store::{Batch, Expected, KindDecl, ReaderRule, Row, RowKey, View};
use core_scope::ScopeValue;
use core_scope::reader::Asked;

/// The key of a row's holders row: the row's own key under [`TABLE_HOLDERS`], as its lineage row is keyed.
pub fn holders_key(row: &RowKey) -> RowKey {
    RowKey::new(TABLE_HOLDERS, key_bytes(row))
}

/// The row a holders row is about, from its key: the inverse of [`holders_key`] (fails closed).
pub fn row_of_holders_key(key: &RowKey) -> Option<RowKey> {
    let row = (key.table == TABLE_HOLDERS).then(|| key_from_bytes(&key.key)).flatten()?;
    (holders_key(&row) == *key).then_some(row)
}

/// The holders of the row at `key` as `view` holds them: `None` for a row that is not held. A holders row that does
/// not read answers a list of nobody, read by nobody (it fails closed, never open).
pub fn holders_of(view: &dyn View, key: &RowKey) -> Option<Holders> {
    let stands = view.get(&holders_key(key))?;
    Some(stands.body::<Holders>().unwrap_or(Holders { named: Vec::new() }))
}

/// The holders row of a row BORN now (`key`, written at `place` by `writer`) of a kind that declares
/// `ReaderRule::Holders`: its writer alone, in the row's own batch, expected absent. A kind with any other rule adds
/// nothing. A rewrite of a row that stands never writes it: only a give changes a list (a later run).
pub(crate) fn with_holders_at_birth(batch: Batch, kind: &KindDecl, writer: Id, key: &RowKey, place: Place) -> Batch {
    let ReaderRule::Holders = kind.readers else { return batch };
    let at = holders_key(key);
    batch.expect(at.clone(), Expected::Absent).put(crate::stored::draft(at, KIND_HOLDERS, place, &Holders::of_writer(writer)))
}

/// Every holders list on a row's way to a reader: the row's own, the subject entity's of a claim (a claim about a
/// held entity says something of it), and each source's of its lineage (a row written from a held row carries its
/// words). Empty for a row nothing held reaches; one more read per source only for a row with a lineage.
pub(crate) fn on_the_way(view: &dyn View, key: &RowKey, lineage: &Held) -> Vec<Holders> {
    let subject = core_rows::memory::claim_of_key(key).map(|(entity, _)| crate::entity_key(entity));
    let sources = match lineage {
        Held::Lineage(lineage) => lineage.sources.keys().cloned().collect(),
        Held::Ground | Held::Unreadable => Vec::new(),
    };
    // A row of a kind that declares `Holders` with no list stands held by no member (the Owner alone), never open.
    let held_by_its_kind = |on: &RowKey| view.get(on).filter(|row| view.kind_of(&row.kind) == Some(ReaderRule::Holders)).map(|_| Holders { named: Vec::new() });
    std::iter::once(key.clone()).chain(subject).chain(sources).filter_map(|on| holders_of(view, &on).or_else(|| held_by_its_kind(&on))).collect()
}

/// The holders rule beside the band, for ONE reader's own value (`scope`): true where every holders list on the
/// row's way ([`on_the_way`]) admits the reader by Scope's judge (`core_scope::reader::held_row_readable`) at the
/// row's place, moment and sources; true for a row no list reaches. It narrows what the band admits; it never
/// widens it.
pub(crate) fn held_admits(scope: &ScopeValue, row: &Row, level: u8, lineage: &Held, on_the_way: &[Holders]) -> bool {
    let (level, sources) = band_and_sources(level, lineage);
    let asked = Asked { row: shown(row.place, row.stamp.when, level), sources, body: () };
    on_the_way.iter().all(|holders| core_scope::reader::held_row_readable(scope, holders, &asked))
}

/// The erase of a person: every holders list that names them, written again without them, in the erase's commit.
/// A row whose last person holder went is read by nobody, or by the Owner alone where its kind said so. It scans
/// the holders table once.
pub fn holders_without(view: &dyn View, person: Id) -> Batch {
    let gone = Holder::Person(person);
    let mut batch = Batch::new();
    for (key, row) in view.scan(&TABLE_HOLDERS, b"") {
        let Some(mut holders) = row.body::<Holders>().filter(|holders| holders.named.contains(&gone)) else { continue };
        holders.named.retain(|holder| *holder != gone);
        let key = RowKey::new(TABLE_HOLDERS, key);
        batch = batch.expect(key.clone(), Expected::Version(row.version())).put(crate::stored::draft(key, KIND_HOLDERS, row.place, &holders));
    }
    batch
}

/// True when the row at `key`, or the held row it is a side row or a document row of, is HELD (a holders row stands
/// for it) and the one judge of a read withholds that row from `own` (one reader's own value): what a receipt line,
/// a list of keys or any other answer that names a row must leave out (the key of a held row tells that it exists).
/// False for a key that hangs on no held row, and for a held row no longer there (its list went with it).
pub fn held_from(view: &dyn View, own: &ScopeValue, key: &RowKey) -> bool {
    let row = crate::keys::row_of_side_key(key).or_else(|| crate::keys::entity_of_document_key(key).map(crate::entity_key)).unwrap_or_else(|| key.clone());
    holders_of(view, &row).is_some() && crate::read_row_ignoring_archive(view, own, &row).is_none() && crate::read_row_by_one_reader(view, own, &row).is_none()
}
