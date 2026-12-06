//! Need TASK-ABOUT-READ: an ERASE-ONLY bind. An entity, or a Record (need LANE-N2: a family's seats and an arm's
//! reviews go with the erase of the project they are about), may name rows it goes with on their erase, without
//! narrowing who may read it (the bind `written_from` also narrows the readers to those shown the source). One side
//! row per named row, keyed by the named row first: two keys and nothing else. The erase of a named row reaches
//! every entity bound to it that stands ([`Reach::GoesWith`](crate::lineage::Reach)); a delete of it reaches none,
//! and no read, no reader rule and no index reads a bind.

use crate::body_moves::{IsShown, SideRows};
use crate::shapes::{key_bytes, key_from_bytes};
use crate::stored::Body;
use crate::{TABLE_ENTITY, words};
use core_rows::memory::TABLE_RECORD;
use core_base::register::{Name, Refusal};
use core_rows::store::{Batch, Draft, Expected, RowKey, View};

/// The binds of entities to the rows they go with on their erase (row by row; `KindDecl::goes_with` is the same
/// rule declared for a whole kind, by key).
pub const TABLE_GOES_WITH: Name = Name::new("memory.goes_with_row");
pub const KIND_GOES_WITH: Name = Name::new("memory.goes_with_row");

fn bind_key(named: &RowKey, entity: &RowKey) -> RowKey {
    RowKey::new(TABLE_GOES_WITH, [key_bytes(named), key_bytes(entity)].concat())
}

/// The entity a bind row is about, from its key: the part after the named row's.
pub(crate) fn row_of_bind_key(key: &RowKey) -> Option<RowKey> {
    if key.table != TABLE_GOES_WITH {
        return None;
    }
    let (_, rest) = postcard::take_from_bytes::<RowKey>(&key.key).ok()?;
    key_from_bytes(rest)
}

/// True when a bind of `entity` to go with the erase of `named` is held here (standing or not).
pub(crate) fn is_bound(view: &dyn View, named: &RowKey, entity: &RowKey) -> bool {
    view.get(&bind_key(named, entity)).is_some()
}

/// The entities bound to go with the erase of `named` that stand in `view`, in key order.
pub fn goes_with_erase_of(view: &dyn View, named: &RowKey) -> Vec<RowKey> {
    view.scan(&TABLE_GOES_WITH, &key_bytes(named)).into_iter().filter_map(|(_, row)| row.body::<RowKey>()).filter(|entity| view.get(entity).is_some()).collect()
}

/// For a body: binds the entity or the Record at `entity`, of the calling pack's own kind (`own_kind`) and shown to the act's
/// reader, to go with the erase of each row of `rows`, each shown to that reader too; else ONE word,
/// `memory.not_shown`. Binding again changes nothing. `side` is the Gate's whole view.
/// It can NOT: narrow or widen who reads the entity or a named row, reach a row by its delete, bind a row of
/// another pack's kind or of the core's, or name a row its reader is not shown.
pub fn bind_goes_with(side: SideRows<'_>, shown: IsShown<'_>, own_kind: &dyn Fn(&Name) -> bool, entity: &RowKey, rows: &[RowKey]) -> Result<Batch, Refusal> {
    let not_given = || Refusal::new(words::NOT_SHOWN, "no entity of this pack's kinds, or no named row, that this reader is shown stands at this key");
    let bindable = entity.table == TABLE_ENTITY || entity.table == TABLE_RECORD;
    let stands = side.0.get(entity).filter(|row| bindable && own_kind(&row.kind) && shown(entity)).ok_or_else(not_given)?;
    let mut batch = Batch::new();
    for named in rows {
        if side.0.get(named).is_none() || !shown(named) || named == entity {
            return Err(not_given());
        }
        let key = bind_key(named, entity);
        if side.0.get(&key).is_none() {
            batch = batch.expect(key.clone(), Expected::Absent).put(Draft::of(key, KIND_GOES_WITH, stands.place, entity));
        }
    }
    Ok(batch)
}
