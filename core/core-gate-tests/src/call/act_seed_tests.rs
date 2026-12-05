//! c-gate-16b's MED 13 (needs HEALTH-RANDOM and ESIGN-LINK): the seed of an act's random bytes is kept with its
//! call id when the act ends refused after its body ran, through a rooted vault in a temporary folder, by `open` and
//! `call` only, with the packs of the large-bytes doors (`bytes_tests`).

use super::bytes_tests::{ask, installed, named};
use crate::g1::refused;

/// An act whose body drew its random bytes and ended refused is called again under the SAME call id: its body
/// draws the same bytes, so what its first run made from them (an inner act, a link) is made the same again. A call
/// under another id draws others.
#[test]
fn an_act_refused_after_its_body_drew_draws_the_same_bytes_when_called_again_under_its_call_id() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    let first = refused(ask(&mut gate, "a draw", "shelf", "draw_and_refuse", named("x"), 2_000));
    assert_eq!(first.word.as_str(), "shelf.drawn", "{first}");
    let again = refused(ask(&mut gate, "a draw", "shelf", "draw_and_refuse", named("x"), 2_100));
    assert_eq!(again.why, first.why, "the same call id draws the same bytes");
    let other = refused(ask(&mut gate, "another draw", "shelf", "draw_and_refuse", named("x"), 2_200));
    assert_ne!(other.why, first.why, "another call id draws others");
}

/// The kept seed ends where its use ends (the reading of c-gate-18, MED (a)): an act a body called keeps no row of
/// its own, since its seed is made from the calling act's seed and its own call id; the calling act, refused after
/// its body ran, keeps the one row its call again reads.
#[test]
fn an_inner_act_refused_after_it_drew_keeps_no_seed_row_of_its_own() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    let outer = refused(ask(&mut gate, "a draw inside", "shelf", "draw_inside", named("x"), 2_000));
    assert_eq!(outer.word.as_str(), "shelf.drawn", "{outer}");
    let seeds = core_rows::store::View::scan(&gate.store.snapshot(), &core_base::register::Name::new("gate.act_seed"), b"").len();
    assert_eq!(seeds, 1, "the calling act's row alone");
}
