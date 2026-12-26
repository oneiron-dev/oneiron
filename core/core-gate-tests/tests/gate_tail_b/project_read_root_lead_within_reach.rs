//! `project.read_root_lead`: who leads the vault's root project, read without naming a project. Within the caller's
//! reach it is the root's own lead, never a sub-project's; beyond it, the bytes of a root with no lead.

#[path = "../laboratory/mod.rs"]
mod laboratory;
use core_decls::grant::powers;
use core_gate::core_body::part_a::project::*;
use core_gate::open::vault_place;
use core_pack_api::forms::FormNames;
use core_people::PersonId;
use core_project::Revision;
use laboratory::*;
use std::collections::BTreeSet;

fn root_lead(lab: &mut Lab, who: &Device, at: core_rows::scope::Place) -> Option<PersonId> {
    decode(&done(lab.call_at(who, READ_ROOT_LEAD, &Nothing, at)).0)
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

/// Every form a core verb names is walked once, and no other: what an app reads a verb's bytes by.
#[test]
fn the_forms_are_walked_once_and_the_root_lead_round_trips() {
    let mut walked = FormNames::default();
    core_gate_bodies::forms::all(&mut walked);
    let verbs = core_gate_bodies::core_body::all();
    let forms = verbs.iter().flat_map(|v| [&v.decl.input, &v.decl.output]);
    assert_eq!(walked.names(), forms.cloned().collect::<BTreeSet<_>>());
    assert!(walked.twice().is_empty());
}
