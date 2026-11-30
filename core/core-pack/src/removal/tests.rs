//! PK7: a removal halts every route of the pack in the write that takes it out.
use super::{removal, route_open};
use crate::catalogue::{PackState, install, live_held, read_row};
use crate::declaration::{BodyForm, PortDecl, Version};
use crate::tests::{apply, notes, place, refused_with, store_with_core};
use crate::words::ROUTE_HALTED;
use core_base::register::Name;

fn n(s: &'static str) -> Name {
    Name::new(s)
}

#[test]
fn pk7_a_removal_halts_the_packs_routes_in_the_write_that_takes_it_out() {
    let (store, mut w) = store_with_core();
    let mut relay = notes();
    relay.ports_offered = vec![PortDecl::new(n("notes.port"), n("notes.in"), n("notes.out"))];
    relay.ports_filled = vec![n("mail.port")];
    apply(&mut w, install(&store.snapshot(), &relay, place()).expect("installs").1);
    let (found, row) = read_row(&store.snapshot(), &n("notes")).expect("reads").expect("a row");
    assert_eq!(row.state, PackState::Active);
    route_open(Some(&row), &relay.pin()).expect("an active pack's route is open at the pin the call was built from");
    // A call built from another pin than the one in force does not route (PK6: qualification is for one declaration).
    let mut other = relay.clone();
    other.version = Version::new(2, 0, 0);
    refused_with(route_open(Some(&row), &other.pin()), ROUTE_HALTED);

    let live = live_held(&store.snapshot(), &row).expect("reads");
    let out = removal(&found, row, &live, place()).expect("removes");
    assert_eq!(out.halted, vec![n("mail.port"), n("notes.port")], "every port it offered or filled");
    apply(&mut w, out.batch);
    // The same write: a call that reads the catalogue row after this commit finds every route halted, before any
    // rebuild of the tables at the marker the removal owes.
    let (_, after) = read_row(&store.snapshot(), &n("notes")).expect("reads").expect("the row stays, removed (PK1)");
    assert_eq!(after.state, PackState::Removed);
    refused_with(route_open(Some(&after), &relay.pin()), ROUTE_HALTED);
    refused_with(route_open(None, &relay.pin()), ROUTE_HALTED);
}

#[test]
fn pk7_a_candidate_removed_leaves_no_row_and_halts_the_routes_it_declared() {
    let (store, mut w) = store_with_core();
    let mut coded = notes();
    coded.body = BodyForm::Compiled;
    coded.ports_filled = vec![n("mail.port")];
    apply(&mut w, install(&store.snapshot(), &coded, place()).expect("installs").1);
    let (found, row) = read_row(&store.snapshot(), &n("notes")).expect("reads").expect("a row");
    assert_eq!(row.state, PackState::Candidate, "code lands as a candidate");
    let live = live_held(&store.snapshot(), &row).expect("reads");
    let out = removal(&found, row, &live, place()).expect("removes");
    assert_eq!(out.halted, vec![n("mail.port")]);
    apply(&mut w, out.batch);
    assert!(read_row(&store.snapshot(), &n("notes")).expect("reads").is_none());
}
