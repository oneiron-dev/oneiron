//! The holders of a held row (`ReaderRule::Holders`; the row only named holders read, NOTE-N9 and its family): the
//! side row that names them, written by Memory's move at the row's birth (its writer alone), read beside the row by
//! the one judge of a read ([`crate::read`]), taken out with the row, and left by an erased person.

use crate::lineage::{Held, band_and_sources, shown_at};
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
    Some(stands.body::<Holders>().unwrap_or(Holders { named: Vec::new(), owner: core_rows::store::OwnerReads::No }))
}

/// The holders row of a row BORN now (`key`, written at `place` by `writer`) of a kind that declares
/// `ReaderRule::Holders`: its writer alone, in the row's own batch, expected absent. A kind with any other rule adds
/// nothing. A rewrite of a row that stands never writes it: only a give changes a list (a later run).
pub(crate) fn with_holders_at_birth(batch: Batch, kind: &KindDecl, writer: Id, key: &RowKey, place: Place) -> Batch {
    let ReaderRule::Holders { owner } = kind.readers else { return batch };
    let at = holders_key(key);
    batch.expect(at.clone(), Expected::Absent).put(crate::stored::draft(at, KIND_HOLDERS, place, &Holders::of_writer(writer, owner)))
}

/// The holders rule beside the band, for ONE reader's own value (`scope`): true for a row that is not held, and for
/// a held row where Scope's judge (`core_scope::reader::held_row_readable`) admits the reader at the row's place,
/// moment and sources. It narrows what the band admits; it never widens it.
pub(crate) fn held_admits(scope: &ScopeValue, row: &Row, level: u8, lineage: &Held, holders: Option<&Holders>) -> bool {
    let Some(holders) = holders else { return true };
    let (level, sources) = band_and_sources(level, lineage);
    core_scope::reader::held_row_readable(scope, holders, &Asked { row: shown_at(row.place, row.stamp.when, level), sources, body: () })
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
