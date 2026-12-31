//! The local document head. This is not a search result: the Gate must admit the
//! entity and prove the whole interval before using the version or the editor.

use super::{IndexedRow, encode_row_key};
use crate::EntityId;
use crate::keys::{archive_key_of, entity_key, lineage_key, mark_key_of};
use crate::layout_ops::{KIND_LAYOUT_OP, LayoutOpRow, layout_op_id, layout_op_of_key};
use crate::shapes::{DocumentEdit, KIND_DOCUMENT_EDIT, TABLE_DOCUMENT};
use crate::text_ops::{KIND_DOCUMENT_OP, op_of_key};
use core_base::fingerprint::Id;
use core_base::register::Name;
use core_rows::document::Version;
use core_rows::scope::{Moment, Place};
use core_rows::store::{Row, RowKey, View};
use serde::{Deserialize, Serialize};

pub const TABLE_DOC_HEAD: Name = Name::new("memory.index.doc_head");

pub fn doc_head_key(entity: EntityId) -> RowKey {
    RowKey::new(TABLE_DOC_HEAD, encode_row_key(&entity_key(entity)))
}

/// The head affected by a change to a document prefix, including a side row.
/// A malformed or deleted edit still invalidates the previous proof of uniformity.
pub fn document_head_owner(key: &RowKey) -> Option<EntityId> {
    let side = crate::keys::row_of_side_key(key);
    let key = side.as_ref().unwrap_or(key);
    let id = if key.table == TABLE_DOCUMENT {
        key.key.get(..crate::keys::ID_LEN)?
    } else if key.table == crate::TABLE_ENTITY {
        &key.key
    } else {
        return None;
    };
    Id::from_stored(id).map(EntityId)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocumentHeadSummary {
    pub of: IndexedRow,
    pub version: Option<Version>,
    pub edited: Option<(Moment, Id)>,
    pub doc_row_count: u32,
    pub min_when: Moment,
    pub max_when: Moment,
    pub uniform_plain: bool,
}

fn plain(view: &dyn View, key: &RowKey, row: &Row, place: Place, entity: EntityId) -> bool {
    if row.place != place
        || row.readers.is_some()
        || view.get(&lineage_key(key)).is_some()
        || view.get(&crate::holders::holders_key(key)).is_some()
        || view.get(&mark_key_of(key)).is_some()
        || view.get(&archive_key_of(key)).is_some()
    {
        return false;
    }
    if let Some((of, _)) = op_of_key(key) {
        // Binding to the op id is checked by the same scan that computes the head.
        return of == entity && row.kind == KIND_DOCUMENT_OP;
    }
    if let Some((of, id)) = layout_op_of_key(key) {
        return of == entity
            && row.kind == KIND_LAYOUT_OP
            && row.read::<LayoutOpRow>().is_some_and(|body| {
                body.op.document.entity == entity
                    && layout_op_id(&body) == id
                    && !matches!(body.op.change, core_rows::layout::LayoutChange::Text { .. })
                    && crate::layout_ops::fits(body.op.layout, &body.op.change)
            });
    }
    row.kind == KIND_DOCUMENT_EDIT
        && crate::keys::document_key_parts(key).is_some()
        && row
            .read::<DocumentEdit>()
            .is_some_and(|edit| edit.entity == entity)
}

impl DocumentHeadSummary {
    /// Build from the rows as they will stand, including the stamp of the pending write.
    /// Keep no per-edit sources here: a non-plain document always takes the full read.
    pub fn from_view(view: &dyn View, entity: EntityId) -> Option<Self> {
        let (row, body) = crate::read_entity(view, &entity)?;
        let key = entity_key(entity);
        let of = IndexedRow {
            row: key.clone(),
            place: row.place,
            written: row.stamp.when,
            level: body.level,
            sources: crate::lineage::lineage_carried(view, &key).marks(),
        };
        let rows = view.scan(&TABLE_DOCUMENT, &entity.0.to_stored());
        if rows.is_empty() {
            return None;
        }
        let doc_row_count = u32::try_from(rows.len()).ok()?;
        let times = rows.iter().map(|(_, r)| r.stamp.when);
        let min_when = times.clone().min().unwrap_or_default();
        let max_when = times.max().unwrap_or_default();
        let uniform = rows.iter().all(|(k, r)| {
            plain(
                view,
                &RowKey::new(TABLE_DOCUMENT, k.clone()),
                r,
                row.place,
                entity,
            )
        });
        let (version, edited, bound) = crate::text_ops::checked_head(view, entity, rows);
        Some(Self {
            of,
            version,
            edited,
            doc_row_count,
            min_when,
            max_when,
            uniform_plain: uniform && bound,
        })
    }
}
