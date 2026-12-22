//! Small random values for the property tests of this crate: places over two worlds, sights and
//! rows at every band, the sealed one included.

use crate::audience::Shown;
use crate::reader::{Proved, reader_scope};
use crate::{Actor, ActorKind, Axis, Moment, Place, ScopeValue, Sight, Window, level};
use core_base::fingerprint::{Id, Purpose};
use proptest::prelude::*;

const P: Purpose = Purpose::new("test.scope.values");
pub fn id(s: &str) -> Id {
    Id::of(P, &[s.as_bytes()])
}
/// A person who acts, by their id (a fixture looks its id up at the call).
pub fn human(who: Id) -> Actor {
    Actor { who, kind: ActorKind::Human }
}
/// A person who moves a roster as the Gate proves them in the fold: no other standing, nothing
/// before the act, the Setting for an agent's own join off, nobody erased or let back in.
pub fn person(who: Id) -> crate::acts::Mover<'static> {
    crate::acts::Mover { before: &[], who, kind: ActorKind::Human, standing: crate::VaultStanding::Other, agent_joins_by_itself: false, erased: None, let_back_in: None, implicit_member: None }
}
fn axis(kind: &str, n: u8) -> Axis {
    if n == 0 { Axis::Whole } else { Axis::One(id(&format!("{kind}{n}"))) }
}
pub fn place() -> impl Strategy<Value = Place> {
    (0..2u8, 0..2u8, 0..2u8, 0..3u8).prop_map(|(w, f, r, p)| Place {
        world: id(&format!("w{w}")),
        facet: axis("f", f),
        relationship: axis("r", r),
        project: axis("p", p),
    })
}
pub fn band() -> impl Strategy<Value = u8> {
    prop_oneof![0..=level::RESTRICTED, Just(level::SEALED)]
}
pub fn sight() -> impl Strategy<Value = Sight> {
    (place(), proptest::option::of(0..40u64), proptest::option::of(0..40u64), band())
        .prop_map(|(place, from, until, floor)| Sight { place, window: Window { from: from.map(Moment), until: until.map(Moment) }, floor })
}
pub fn shown() -> impl Strategy<Value = Shown> {
    (0..1000u32, place(), 0..40u64, band()).prop_map(|(n, place, written, level)| Shown { row: id(&format!("row{n}")), place, written: Moment(written), level })
}
/// The scope of someone who is no Owner, from proved sights.
pub fn value(who: &str, sights: &[Sight]) -> ScopeValue {
    reader_scope(id(who), Moment(50), Proved::Sights(sights))
}
