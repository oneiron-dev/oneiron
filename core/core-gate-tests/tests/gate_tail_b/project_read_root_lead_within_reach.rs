//! A root lead beyond the caller's reach looks like an unassigned lead.

use crate::laboratory::*;
use core_decls::grant::powers;
use core_gate::core_body::part_a::project::*;
use core_gate::open::vault_place;
use core_pack_api::forms::{FormNames, Walked};
use core_people::PersonId;
use core_project::Revision;
use std::collections::BTreeSet;

fn root_lead(lab: &mut Lab, who: &Device, at: core_rows::scope::Place) -> Option<PersonId> {
    lab.read_at(who, READ_ROOT_LEAD, &Nothing, at)
}

#[test]
fn a_reader_in_reach_reads_the_roots_own_lead_never_a_child_projects() {
    let mut lab = Lab::rooted();
    let [bob, carol, near, far] = ["Bob", "Carol", "Near", "Far"].map(|name| lab.let_in(name, &[]));
    lab.give_at(near.holder(), &[powers::READ], vault_place());
    lab.give_at(far.holder(), &[powers::READ], world("elsewhere"));
    assert_eq!(root_lead(&mut lab, &near, vault_place()), None);

    let root = lab.root_project();
    let mut next: Revision = lab.read(OWNER, DRAFT_REVISION, &root);
    next.seats.lead = Some(bob.person);
    let place = next.place;
    let next = Revised::Signed(lab.sign_revision(next));
    done(lab.call_at(OWNER, REVISE, &next, place));
    let (garden, _) = lab.start_project("garden", Some(carol.person));
    let seats = core_project::read_seats(&lab.rows(), &garden).unwrap();
    assert_eq!(seats.lead, Some(carol.person));

    assert_eq!(root_lead(&mut lab, &near, vault_place()), Some(bob.person));
    assert_eq!(root_lead(&mut lab, &far, world("elsewhere")), None);
}

#[test]
fn the_forms_are_walked_once_and_the_root_lead_round_trips() {
    let mut walked = FormNames::default();
    core_gate_bodies::forms::all(&mut walked);
    let verbs = core_gate_bodies::core_body::all();
    let forms = verbs.iter().flat_map(|v| [&v.decl.input, &v.decl.output]);
    assert_eq!(walked.names(), forms.cloned().collect::<BTreeSet<_>>());
    assert!(walked.twice().is_empty());
    let read = verbs
        .iter()
        .find(|v| v.decl.name == READ_ROOT_LEAD)
        .unwrap();
    let wire = Walked::Form(std::any::type_name::<Option<PersonId>>());
    assert!(walked.0.contains(&(read.decl.output.clone(), wire)));
}
