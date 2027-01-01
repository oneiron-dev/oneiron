//! Memory's side rows, document parts and erase markers.
//!
//! Every inverse checks the forward encoding. Rejecting noncanonical keys
//! prevents a changed layout from identifying the wrong row.

use crate::marks::{archive_key, mark_key, swept_key};
use crate::shapes::{TABLE_ARCHIVED, TABLE_CLAIM, TABLE_DOCUMENT, TABLE_EDGE, TABLE_ERASE_SWEPT, TABLE_LINEAGE, TABLE_MARK, key_bytes, key_from_bytes};
use crate::EntityId;
use core_base::fingerprint::Id;
use core_base::register::Name;
use core_rows::store::RowKey;

pub use crate::lineage::lineage_key;
pub use crate::marks::{archive_key_of, mark_key_of};
pub use crate::shapes::{claim_key, document_key, edge_key, entity_key, record_key};

/// The length of a stored id inside a key.
pub(crate) const ID_LEN: usize = 33;

fn about(key: &RowKey, table: &Name, forward: fn(&RowKey) -> RowKey) -> Option<RowKey> {
    if &key.table != table {
        return None;
    }
    let row = key_from_bytes(&key.key)?;
    (forward(&row) == *key).then_some(row)
}

/// The row a redaction, delete or erase mark stands for, from the mark's key: the inverse of
/// [`mark_key_of`].
pub fn row_of_mark_key(key: &RowKey) -> Option<RowKey> {
    about(key, &TABLE_MARK, mark_key)
}

/// The row a lineage row is about, from its key: the inverse of [`crate::lineage_key`].
pub fn row_of_lineage_key(key: &RowKey) -> Option<RowKey> {
    about(key, &TABLE_LINEAGE, lineage_key)
}

/// The row an archive mark stands for, from its key: the inverse of [`archive_key_of`].
pub fn row_of_archive_key(key: &RowKey) -> Option<RowKey> {
    about(key, &TABLE_ARCHIVED, archive_key)
}

/// The row a side row of Memory is about: a lineage row, a mark, an archive mark, or the record
/// of an erase's sweep on this machine. `None` for any other row.
pub fn row_of_side_key(key: &RowKey) -> Option<RowKey> {
    row_of_mark_key(key)
        .or_else(|| row_of_lineage_key(key))
        .or_else(|| row_of_archive_key(key))
        .or_else(|| about(key, &TABLE_ERASE_SWEPT, swept_key))
        .or_else(|| crate::goes_with::row_of_bind_key(key))
        .or_else(|| crate::holders::row_of_holders_key(key))
}

/// The key of every marker of an erase (`memory.erase.purge`, `.sweep`, `.carry`,
/// `.sweep_arrived`), from the row the erase was asked for.
pub fn erase_marker_key(asked: &RowKey) -> Vec<u8> {
    key_bytes(asked)
}

/// The row an erase's marker names, the row the erase was asked for: the inverse of
/// [`erase_marker_key`].
pub fn row_of_erase_marker(marker_key: &[u8]) -> Option<RowKey> {
    let row = key_from_bytes(marker_key)?;
    (erase_marker_key(&row) == marker_key).then_some(row)
}

/// The entity, the number and the writer of one edit of a document, from the edit's key: the
/// inverse of [`document_key`].
pub fn document_key_parts(key: &RowKey) -> Option<(EntityId, u64, Id)> {
    if key.table != TABLE_DOCUMENT || key.key.len() != ID_LEN + 8 + ID_LEN {
        return None;
    }
    let entity = EntityId(Id::from_stored(&key.key[..ID_LEN])?);
    let number = u64::from_be_bytes(key.key[ID_LEN..ID_LEN + 8].try_into().ok()?);
    let writer = Id::from_stored(&key.key[ID_LEN + 8..])?;
    (document_key(entity, number, writer) == *key).then_some((entity, number, writer))
}

/// Entity named by a legacy edit, text operation or layout operation key.
pub fn entity_of_document_key(key: &RowKey) -> Option<EntityId> {
    let operation = || crate::text_ops::op_of_key(key).or_else(|| crate::layout_ops::layout_op_of_key(key));
    document_key_parts(key).map(|(entity, _, _)| entity).or_else(|| operation().map(|(entity, _)| entity))
}

/// Visibility and last-edit checks must include operation keys even when their bodies
/// no longer decode. A legacy edit needs both its key and its body.
pub(crate) fn in_document(key: &RowKey, row: &core_rows::store::Row) -> bool {
    use crate::stored::Body;
    crate::text_ops::op_of_key(key).is_some()
        || crate::layout_ops::layout_op_of_key(key).is_some()
        || (document_key_parts(key).is_some() && row.body::<crate::shapes::DocumentEdit>().is_some())
}

/// Require a decodable body of the form named by the key. Erased or
/// malformed rows must never supply a level or an index entry.
pub fn entity_of_document_row(key: &RowKey, row: &core_rows::store::Row) -> Option<EntityId> {
    use crate::stored::Body;
    if let Some((of, _, _)) = document_key_parts(key) {
        row.body::<crate::shapes::DocumentEdit>().map(|_| of)
    } else if let Some((of, _)) = crate::text_ops::op_of_key(key) {
        row.body::<crate::text_ops::OpRow>().map(|_| of)
    } else {
        let (of, _) = crate::layout_ops::layout_op_of_key(key)?;
        row.body::<crate::layout_ops::LayoutOpRow>().map(|_| of)
    }
}

/// The entities a part hangs from, from the part's key: an edit's entity, a claim's subject, an
/// edge's two ends. A part goes with each of them (`crate::parts_of`). Empty for a row that is no
/// part of an entity, and for a key that is not one of Memory's layouts.
pub fn entities_of_part(key: &RowKey) -> Vec<EntityId> {
    let t = &key.table;
    if *t == TABLE_DOCUMENT {
        return entity_of_document_key(key).into_iter().collect();
    }
    let id_at = |at: usize| key.key.get(at..at + ID_LEN).and_then(Id::from_stored).map(EntityId);
    if *t == TABLE_CLAIM {
        let (Some(subject), Some(id)) = (id_at(0), id_at(ID_LEN)) else { return Vec::new() };
        if key.key.len() == 2 * ID_LEN && claim_key(subject, crate::ClaimId(id.0)) == *key {
            return vec![subject];
        }
    } else if *t == TABLE_EDGE {
        let (Some(from), Some(to)) = (id_at(0), id_at(ID_LEN)) else { return Vec::new() };
        let Some(relation) = std::str::from_utf8(&key.key[2 * ID_LEN..]).ok().and_then(|r| Name::parse(r).ok()) else { return Vec::new() };
        if edge_key(from, to, &relation) == *key {
            return if from == to { vec![from] } else { vec![from, to] };
        }
    }
    Vec::new()
}
