//! "A floor only grows" across an UNKNOWN reading of a source (the second readings of the second and third fan-out
//! runs; the lead's ruling: unknown stays unknown until the row is written again from one known state, AT THE SAME
//! KEY). The highest band a row ever read a source at is kept beside an unknown reading, so a later write that reads
//! the source in one known state at one place opens the row again, at that band or the later one, whichever is higher.

use super::body_moves::{card_kind, id, whole};
use core_memory::*;
use core_rows::scope::{Moment, Place, Window, level};
use core_memory::stored::Body;
use core_rows::store::{Row, RowKey, Stamp};
use core_scope::{ScopeValue, Sight};

fn elsewhere() -> Place {
    Place::whole_world(id("another world"))
}
/// A reader of both places up to `floor`.
pub(super) fn reader(floor: u8) -> ScopeValue {
    let sight = |place| Sight { place, window: Window::ALWAYS, floor };
    ScopeValue { reader: id("reader"), at: Moment(1000), sights: vec![sight(whole()), sight(elsewhere())] }
}
pub(super) fn card(name: &[u8]) -> RowKey {
    RowKey::new(card_kind().table, name)
}

/// No stored byte of a lineage of today changes: a lineage with no kept level is written as it was before the
/// field (its three parts and nothing after them), bytes written before the field read back, and a kept level
/// is written and reads back.
#[test]
fn a_lineage_with_no_kept_level_keeps_its_stored_bytes_and_a_kept_level_reads_back() {
    let n = card(b"n");
    let plain = Lineage { written_from: [n.clone()].into(), sources: [(n.clone(), SourceMark::Unknown)].into(), sealed: Some(SealCause::SourceRedacted), ..Lineage::default() };
    let before = core_memory::stored::bytes(&(&plain.written_from, &plain.sources, &plain.sealed));
    assert_eq!(core_memory::stored::bytes(&plain), before, "the three parts as before the field, and nothing after them");
    let read = |bytes: Vec<u8>| Row::new(core_memory::shapes::KIND_LINEAGE, whole(), Stamp { who: id("a"), when: Moment(1), basis: id("act"), machine: id("m") }, bytes).body::<Lineage>();
    assert_eq!(read(before), Some(plain.clone()), "a lineage written before the field reads, with no level kept");
    let kept = Lineage { kept_levels: [(n, level::RESTRICTED)].into(), ..plain };
    assert_eq!(read(core_memory::stored::bytes(&kept)), Some(kept), "a kept level is written and reads back");
}
