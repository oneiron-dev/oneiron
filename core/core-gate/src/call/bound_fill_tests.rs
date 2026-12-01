//! The stored form of a held fill that is bound to a row (the packs' need CHAN-R5). The door test, through the base
//! host on a rooted vault, is `held_fill_of_an_erased_row` among the example packs of `proofs-host`.

use crate::call::FrozenOrigin;
use crate::types::{CallId, Fill, OnTheWay, Origin};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_pack_api::PortCall;
use core_rows::store::RowKey;

fn fill(bound: Option<(RowKey, Id)>) -> Origin {
    let on_the_way = OnTheWay { asked: Vec::new(), power: Name::new("board.send"), reach: core_grant::Reach::Vault };
    let fill = Fill { line: PortCall::new(Name::new("board.platform"), Name::new("board.platform.send")), by_pack: Name::new("board"), by_verb: Name::new("board.send"), depth: 1, on_the_way, bound };
    Origin::Nested { outer: CallId::of(&[b"the outer act"]), chain: Vec::new(), fills: Some(fill), in_fill: 0, audience: Vec::new() }
}

/// A held fill keeps the row it is bound to through the stored bytes, in a case of its own; a fill bound to no row
/// is frozen in the case that stood before, so a held row written before reads as it did.
#[test]
fn a_fills_bound_row_is_kept_through_the_frozen_form_and_a_fill_bound_to_none_is_stored_as_before() {
    let row = (RowKey::by_id(Name::new("memory.record"), Id::of(Purpose::new("test.gate.bound_fill"), &[b"a turn"])), Id::of(Purpose::new("test.gate.bound_fill"), &[b"its version"]));
    let frozen = FrozenOrigin::freeze(&fill(Some(row.clone())));
    assert!(matches!(&frozen, FrozenOrigin::BoundFill { row: key, revision, .. } if (key, revision) == (&row.0, &row.1)), "{frozen:?}");
    assert_eq!(frozen.outer(), Some(CallId::of(&[b"the outer act"])), "the act that waits on it is still found");
    let stored = postcard::to_allocvec(&frozen).expect("the frozen origin encodes");
    let thawed = postcard::from_bytes::<FrozenOrigin>(&stored).expect("and reads").thaw();
    assert!(matches!(&thawed, Origin::Nested { fills: Some(Fill { bound: Some(bound), depth: 1, .. }), .. } if *bound == row), "thawed with the row and the version: {thawed:?}");
    assert_eq!(FrozenOrigin::freeze(&thawed), frozen, "and whole: frozen again it is the same");
    let unbound = FrozenOrigin::freeze(&fill(None));
    assert!(matches!(unbound, FrozenOrigin::Fills { .. }), "bound to no row: the case that stood before");
    assert!(matches!(unbound.thaw(), Origin::Nested { fills: Some(Fill { bound: None, .. }), .. }));
}
