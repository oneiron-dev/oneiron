//! The stored form of a held fill that is bound to a row (the packs' need CHAN-R5). The door test, through the base
//! host on a rooted vault, is `held_fill_of_an_erased_row` among the example packs of `proofs-host`.

use crate::call::FrozenOrigin;
use crate::types::{CallId, Fill, OnTheWay, Origin};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_pack_api::PortCall;
use core_rows::store::RowKey;

fn fill(bound: Vec<(RowKey, Id)>) -> Origin {
    let on_the_way = OnTheWay { asked: Vec::new(), power: Name::new("board.send"), reach: core_grant::Reach::Vault };
    let fill = Fill { line: PortCall::new(Name::new("board.platform"), Name::new("board.platform.send")), by_pack: Name::new("board"), by_verb: Name::new("board.send"), depth: 1, on_the_way };
    Origin::Nested { outer: CallId::of(&[b"the outer act"]), chain: Vec::new(), fills: Some(fill), in_fill: 0, audience: Vec::new(), bound, read: Vec::new(), carried: None }
}

/// A held fill keeps the row it is bound to through the stored bytes, in a case of its own; a fill bound to no row
/// is frozen in the case that stood before, so a held row written before reads as it did.
#[test]
fn a_fills_bound_row_is_kept_through_the_frozen_form_and_a_fill_bound_to_none_is_stored_as_before() {
    let row = (RowKey::by_id(Name::new("memory.record"), Id::of(Purpose::new("test.gate.bound_fill"), &[b"a turn"])), Id::of(Purpose::new("test.gate.bound_fill"), &[b"its version"]));
    let frozen = FrozenOrigin::freeze(&fill(vec![row.clone()]));
    assert!(matches!(&frozen, FrozenOrigin::BoundFill { row: key, revision, .. } if (key, revision) == (&row.0, &row.1)), "{frozen:?}");
    assert_eq!(frozen.outer(), Some(CallId::of(&[b"the outer act"])), "the act that waits on it is still found");
    let stored = postcard::to_allocvec(&frozen).expect("the frozen origin encodes");
    let thawed = postcard::from_bytes::<FrozenOrigin>(&stored).expect("and reads").thaw();
    assert!(matches!(&thawed, Origin::Nested { fills: Some(Fill { depth: 1, .. }), bound, .. } if *bound == [row.clone()]), "thawed with the row and the version: {thawed:?}");
    assert_eq!(FrozenOrigin::freeze(&thawed), frozen, "and whole: frozen again it is the same");
    let unbound = FrozenOrigin::freeze(&fill(Vec::new()));
    assert!(matches!(unbound, FrozenOrigin::Fills { .. }), "bound to no row: the case that stood before");
    assert!(matches!(unbound.thaw(), Origin::Nested { fills: Some(_), bound, .. } if bound.is_empty()));
}

/// An act started under a bound fill carries that fill's row, whatever it is itself: a verb a body called keeps
/// the rows of the acts above it, in their order, through the stored bytes, and each of them is asked when the
/// held act is judged again.
#[test]
fn a_called_verb_under_bound_fills_keeps_every_row_above_it_through_the_frozen_form() {
    let id = |what: &[u8]| Id::of(Purpose::new("test.gate.bound_fill"), &[what]);
    let rows = vec![(RowKey::by_id(Name::new("memory.record"), id(b"a turn")), id(b"its version")), (RowKey::by_id(Name::new("memory.record"), id(b"a page")), id(b"the page's version"))];
    let under = Origin::Nested { outer: CallId::of(&[b"the outer act"]), chain: Vec::new(), fills: None, in_fill: 2, audience: Vec::new(), bound: rows.clone(), read: Vec::new(), carried: None };
    let frozen = FrozenOrigin::freeze(&under);
    assert!(matches!(&frozen, FrozenOrigin::BoundFill { fill, row, .. } if *row == rows[1].0 && matches!(&**fill, FrozenOrigin::BoundFill { row, .. } if *row == rows[0].0)), "{frozen:?}");
    assert_eq!(frozen.outer(), Some(CallId::of(&[b"the outer act"])));
    let stored = postcard::to_allocvec(&frozen).expect("the frozen origin encodes");
    let thawed = postcard::from_bytes::<FrozenOrigin>(&stored).expect("and reads").thaw();
    assert!(matches!(&thawed, Origin::Nested { fills: None, in_fill: 2, bound, .. } if *bound == rows), "thawed with both rows in their order: {thawed:?}");
}

/// A held act a pack's body called keeps that pack through the stored bytes, so its
/// resume hands it on as `CoreFacts::called_by` (the claim door and the import admission read it); an act no body
/// called is frozen as before.
#[test]
fn a_held_act_a_packs_body_called_keeps_that_pack_through_the_frozen_form() {
    let nested = Origin::Nested { outer: CallId::of(&[b"the outer act"]), chain: Vec::new(), fills: None, in_fill: 0, audience: Vec::new(), bound: Vec::new(), read: Vec::new(), carried: None };
    let frozen = FrozenOrigin::freeze(&nested).calling(Some(&Name::new("compliance")));
    let stored = postcard::to_allocvec(&frozen).expect("the frozen origin encodes");
    let back = postcard::from_bytes::<FrozenOrigin>(&stored).expect("and reads");
    assert_eq!((back.called_by(), back.outer()), (Some(Name::new("compliance")), Some(CallId::of(&[b"the outer act"]))));
    assert_eq!(FrozenOrigin::freeze(&back.thaw()), FrozenOrigin::freeze(&nested), "it thaws as the act it keeps");
    assert_eq!(FrozenOrigin::freeze(&nested).calling(None), FrozenOrigin::freeze(&nested), "no body called it: as before");
}
