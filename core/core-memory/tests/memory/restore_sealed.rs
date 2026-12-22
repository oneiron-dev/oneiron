//! A row that was archived and then sealed: its restore lifts the archive mark and leaves the seal.

use core_base::fingerprint::{Id, Purpose};
use core_memory::*;
use core_rows::scope::{Moment, Place, Window};
use core_rows::store::{Batch, Change, Stamp};
use core_scope::{ScopeValue, Sight};
use core_store::{WriteHandle};

fn id(s: &str) -> Id {
    Id::of(Purpose::new("test.memory.restore_sealed"), &[s.as_bytes()])
}
fn whole() -> Place {
    Place::whole_world(id("world"))
}
fn human(at: u64) -> WriteContext {
    WriteContext { writer: Writer { id: id("writer-a"), class: WriterClass::Human }, at: Moment(at) }
}
fn reader(floor: u8) -> ScopeValue {
    ScopeValue { reader: id("reader"), at: Moment(1000), sights: vec![Sight { place: whole(), window: Window::ALWAYS, floor }] }
}
fn apply(handle: &mut WriteHandle, at: u64, batch: Batch) {
    let stamp = Stamp { who: id("writer-a"), when: Moment(at), basis: id("act"), machine: id("machine") };
    handle.apply(Change::from_batch(batch, &stamp)).expect("the batch applies");
}
