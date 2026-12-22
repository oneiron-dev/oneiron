//! Need G37, the second reading of the text layer: one arrived row never makes a document unreadable for every
//! reader, costs what its real size costs, and the two doors of the contract refuse a write on a document their
//! reader is not given whole (`MemoryCalls::edit`, `fork_at`, `import`: reader not shown, written_from not shown).

use super::body_moves::{Vault, everyone, human, id};
use core_memory::narrowed::{ScopeSeal, ScopedMemory};
use core_memory::text_ops::{KIND_DOCUMENT_OP, OpRow, op_id, op_key};
use core_memory::*;
use core_rows::document::{DocumentId, OpId};
use core_rows::scope::{Place, ReaderScope, Window, level};
use core_rows::store::{Batch, View};
use core_scope::{ScopeValue, Sight};

/// A row of an operation another machine made from `row` (true hash, own key), as `receive` would land it.
fn arrive(v: &mut Vault, document: DocumentId, row: OpRow) -> OpId {
    let id = op_id(&row);
    let place = v.view().get(&entity_key(document.entity)).expect("the entity").place;
    v.apply(&human(60), Batch::new().put(core_memory::stored::draft(op_key(document.entity, id), KIND_DOCUMENT_OP, place, &row)));
    id
}

fn door(scope: ScopeValue) -> ScopedMemory<'static> {
    ScopedMemory::for_reader(ReaderScope::sealed(scope))
}

fn wide() -> ScopeValue {
    let mut wide = everyone();
    wide.sights.push(Sight { place: Place::whole_world(id("another-world")), window: Window::ALWAYS, floor: level::RESTRICTED });
    wide
}
