//! The stored form of a held or waiting act that carries the rows its request may have been made from (the packs'
//! need TAG-N8). The door tests, through the base host on a rooted vault, are `held_act_that_read_an_erased_row`
//! among the example packs of `proofs-host`.

use crate::call::FrozenOrigin;
use crate::types::{CallId, Origin};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_rows::store::RowKey;

fn id(what: &[u8]) -> Id {
    Id::of(Purpose::new("test.gate.read_rows"), &[what])
}

fn called(bound: Vec<(RowKey, Id)>, read: Vec<(RowKey, Id)>) -> Origin {
    Origin::Nested {
        outer: CallId::of(&[b"the outer act"]),
        chain: Vec::new(),
        fills: None,
        in_fill: 0,
        audience: Vec::new(),
        bound,
        read,
        carried: None,
        ordinal: 0,
    }
}

/// A verb a body called keeps every row that body had read through the stored bytes, beside the rows it is bound
/// to, in a case of its own; an act whose caller had read nothing is frozen in the case that stood before, so a
/// held row written before reads as it did.
#[test]
fn the_rows_an_acts_request_may_have_been_made_from_are_kept_through_the_frozen_form() {
    let turn = (
        RowKey::by_id(Name::new("memory.record"), id(b"a turn")),
        id(b"the turn's version"),
    );
    let page = (
        RowKey::by_id(Name::new("memory.record"), id(b"a page")),
        id(b"the page's version"),
    );
    let other = RowKey::by_id(Name::new("memory.record"), id(b"another row"));
    let frozen = FrozenOrigin::freeze(&called(vec![page.clone()], vec![turn.clone()]));
    assert!(
        matches!(&frozen, FrozenOrigin::ReadRows { act, rows } if *rows == [turn.clone()] && matches!(&**act, FrozenOrigin::BoundFill { row, .. } if *row == page.0)),
        "{frozen:?}"
    );
    assert_eq!(
        frozen.outer(),
        Some(CallId::of(&[b"the outer act"])),
        "the act that waits on it is still found"
    );
    assert!(
        frozen.names_row(&turn.0) && frozen.names_row(&page.0) && !frozen.names_row(&other),
        "a read row and a bound row are named, no other"
    );
    let stored = postcard::to_allocvec(&frozen).expect("the frozen origin encodes");
    let thawed = postcard::from_bytes::<FrozenOrigin>(&stored)
        .expect("and reads")
        .thaw();
    assert!(
        matches!(&thawed, Origin::Nested { fills: None, bound, read, .. } if *bound == [page.clone()] && *read == [turn.clone()]),
        "thawed with both lists: {thawed:?}"
    );
    assert_eq!(
        FrozenOrigin::freeze(&thawed),
        frozen,
        "and whole: frozen again it is the same"
    );
    let plain = FrozenOrigin::freeze(&called(Vec::new(), Vec::new()));
    assert!(
        matches!(plain, FrozenOrigin::Nested { .. }),
        "nothing read: the case that stood before"
    );
    assert!(
        matches!(plain.thaw(), Origin::Nested { bound, read, .. } if bound.is_empty() && read.is_empty())
    );
}
