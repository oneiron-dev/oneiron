//! The reader rule on a sealed row, by the cause of its seal.

use super::*;
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_rows::scope::{Moment, Place, ScopeValue, Sight, Window, level};
use core_rows::store::{Row, RowKey, Stamp};

/// The ruling "a sealed row is sealed from everyone else, and the Owner opens it", with its limit: a row sealed
/// because a source was erased or dropped is unproved, also when every mark it arrived with was a seen one.
#[test]
fn a_row_sealed_because_its_source_is_gone_opens_for_no_one_and_one_sealed_by_a_redaction_for_the_owner_alone() {
    let id = |s: &str| Id::of(Purpose::new("test.memory.lineage"), &[s.as_bytes()]);
    let place = Place::whole_world(id("world"));
    let x = id("gate");
    let row = Row { kind: Name::new("test.note"), place, stamp: Stamp { who: x, when: Moment(100), basis: x, machine: x }, body: Vec::new(), readers: None };
    let reader = |floor: u8| ScopeValue { reader: id("reader"), at: Moment(1000), sights: vec![Sight { place, window: Window::ALWAYS, floor }] };
    let (owner, other) = (reader(level::SEALED), reader(level::RESTRICTED));
    let held = |cause: Option<SealCause>| {
        let mut l = Lineage::default();
        l.sources.insert(RowKey::new(Name::new("test.note"), b"source".as_slice()), SourceMark::Seen { place, written: Moment(50), level: 0 });
        l.sealed = cause;
        Held::Lineage(l)
    };
    assert!(admits(&other, &row, 0, &held(None)) && admits(&owner, &row, 0, &held(None)), "not sealed: both read it");
    let redacted = held(Some(SealCause::SourceRedacted));
    assert!(admits(&owner, &row, 0, &redacted), "the Owner opens a row sealed by a redaction");
    assert!(!admits(&other, &row, 0, &redacted), "and no one else does");
    for gone in [SealCause::SourceErased, SealCause::SourceDropped] {
        let sealed = held(Some(gone));
        assert!(!admits(&owner, &row, 0, &sealed), "{gone:?}: the source is gone, so the row is unproved for the Owner too");
        assert!(!admits(&other, &row, 0, &sealed));
    }
}
