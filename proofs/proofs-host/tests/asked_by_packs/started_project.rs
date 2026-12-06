//! The door of a started project (needs SETUP-PROJECT, OFFER-N2): the Owner starts a real project in a rooted vault,
//! a member let in at its place acts there, and a place that names a project nobody started is still refused.

use core_gate::types::CallAnswer;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::{Axis, Place};
use proofs_test_client::forms::PutArgs;
use proofs_host::{Build, Vault, refused};

#[test]
fn a_member_let_in_at_a_started_project_puts_a_note_there_and_a_project_nobody_started_is_refused() {
    let mut vault = Vault::open(Build::default().with_pack(proofs_test_client::declaration(), proofs_test_client::body()));
    vault.install(&proofs_test_client::declaration());
    let world = Id::of(Purpose::new("proofs.host_test"), &[b"the world of the beds"]);
    let beds = vault.start_project("beds", world);
    assert!(beds.world == world && matches!(beds.project, Axis::One(_)), "the place of the project's own rows: {beds:?}");
    let mia = vault.let_in("Mia", Some(beds));
    let put = vault.call_as(&mia.key, proofs_test_client::verbs::PUT, &PutArgs { text: "water the beds".into() }, beds);
    assert!(matches!(put, CallAnswer::Done { .. }), "the member's put at the project's place: {put:?}");
    let nobody_started = Place { project: Axis::One(Id::of(Purpose::new("proofs.host_test"), &[b"a project nobody started"])), ..beds };
    let put = vault.owner_answer(proofs_test_client::verbs::PUT, &PutArgs { text: "water the beds".into() }, nobody_started);
    assert_eq!(refused(put).word, Name::new("project.unknown_project"), "a place that names a project nobody started");
}
