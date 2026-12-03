//! Item 3 of "What a bare node can do": "Start a project in a project, name its lead (a person of
//! either kind, or nobody yet) and its board, put people in it, write a goal or leave it empty."
//!
//! A project starts from a card (`project.propose`, then `project.start`, step 3, 1.10). Walked in
//! a vault of start C, where two people besides the Owner can be let in (item 2's setup), and in
//! the vault of start A, where the Owner signs each revision on the device that holds the key.

use super::bench::*;
use super::item_02_people_and_grants::start_c_with_bob_and_scout;
use crate::Gate;
use core_people::PersonId;
use core_project::moves::NewCard;
use core_project::{CardId, GoalRecord, ProjectId, Revision, Seats, SignedRevision, Slice};
use core_scope::ParentChain;
use serde::{Deserialize, Serialize};

// The forms of part A's project module, in the same layout.

#[derive(Serialize)]
struct CardProposal {
    card: NewCard,
    shown_to: PersonId,
}

#[derive(Serialize)]
struct StartInput {
    card: CardId,
    signed: Option<SignedRevision>,
}

#[derive(Deserialize)]
struct Started {
    project: ProjectId,
    #[allow(dead_code)]
    home_room: core_base::fingerprint::Id,
}

#[derive(Serialize)]
enum Revised {
    Unsigned(Revision),
    Signed(SignedRevision),
}

fn root(gate: &Gate) -> ProjectId {
    core_project::read::root_project(&gate.store.snapshot()).expect("the root project")
}

fn card(parent: ProjectId, name: &str, lead: Option<PersonId>, board: Vec<PersonId>, members: Vec<PersonId>, goal: Option<&str>) -> NewCard {
    NewCard {
        name: name.into(),
        goal: goal.map(|g| GoalRecord { goal: g.into(), why: None }),
        lead,
        board,
        members,
        parents: vec![parent],
        world: id("home world"),
        slice: Slice::default(),
    }
}

/// Proposes the card and starts the project from it, unsigned (a vault with no root).
fn start_unsigned(gate: &mut Gate, name: &str, new: NewCard) -> ProjectId {
    let me = Caller::OneMachine;
    let shown_to = first_person(gate);
    let id: CardId = done_as(call(gate, me, &format!("propose {name}"), "project.propose", &CardProposal { card: new, shown_to }, vault_place(), at(2_000)));
    let started: Started = done_as(call(gate, me, &format!("start {name}"), "project.start", &StartInput { card: id, signed: None }, vault_place(), at(2_010)));
    started.project
}

fn seats(gate: &mut Gate, caller: Caller, name: &str, project: ProjectId) -> Seats {
    let s: Option<Seats> = done_as(call(gate, caller, name, "project.read_seats", &project, vault_place(), at(2_100)));
    s.expect("the project has seats in force")
}

/// 3.1 to 3.4 with no root: a project in the root project with nobody as lead and no goal; one
/// with an agent as lead, a board and a member, and a goal; a project in that project with a human
/// lead; then a revision that puts a person in and names a lead.
#[test]
fn item_3_projects_in_projects_with_a_lead_of_either_kind_or_none_a_board_people_and_a_goal_or_none() {
    let f = Folders::new();
    let (mut gate, bob, scout) = start_c_with_bob_and_scout(&f);
    let ann = first_person(&gate);
    let me = Caller::OneMachine;
    let root = root(&gate);
    // 3.1, 3.2 (nobody yet), 3.4 (empty): in the root project.
    let quiet = start_unsigned(&mut gate, "quiet", card(root, "quiet", None, vec![ann], Vec::new(), None));
    let s = seats(&mut gate, me, "seats quiet", quiet);
    assert_eq!((s.lead, s.board.clone(), s.members.clone(), s.parents.clone()), (None, vec![ann], Vec::new(), vec![root]));
    let view = gate.store.snapshot();
    assert_eq!(core_project::read::read_in_force(&view, quiet).expect("in force").goal, None);
    // 3.2 an agent as lead, 3.3 a person in it, 3.4 a goal.
    let garden = start_unsigned(&mut gate, "garden", card(root, "garden", Some(scout), vec![ann], vec![bob], Some("grow beans")));
    let s = seats(&mut gate, me, "seats garden", garden);
    assert_eq!((s.lead, s.board.clone(), s.members.clone()), (Some(scout), vec![ann], vec![bob]));
    let view = gate.store.snapshot();
    assert_eq!(core_project::read::read_in_force(&view, garden).and_then(|f| f.goal).map(|g| g.goal), Some("grow beans".to_string()));
    // 3.1 a project in a project, with a human lead.
    let beds = start_unsigned(&mut gate, "beds", card(garden, "beds", Some(bob), vec![ann], Vec::new(), Some("raise the beds")));
    let chain: ParentChain = done_as(call(&mut gate, me, "chain of beds", "project.read_parent_chain", &beds, vault_place(), at(2_200)));
    assert_eq!(chain.ancestors.len(), 3, "beds, garden and the root");
    assert_eq!(seats(&mut gate, me, "seats beds", beds).lead, Some(bob));
    // 3.3 and 3.2 by a revision: bob is put in "quiet" and named its lead.
    let mut next: Revision = done_as(call(&mut gate, me, "draft quiet", "project.draft_revision", &quiet, vault_place(), at(2_300)));
    next.seats.members.push(bob);
    next.seats.lead = Some(bob);
    next.seats = core_project::normalized(&next.seats);
    let place = next.place;
    done(call(&mut gate, me, "revise quiet", "project.revise", &Revised::Unsigned(next), place, at(2_310)));
    let s = seats(&mut gate, me, "seats quiet again", quiet);
    assert_eq!((s.lead, s.members), (Some(bob), vec![bob]));
}

/// 3.1 to 3.4 in the rooted vault: the Owner signs the birth and each revision on the device
/// that holds the key (the revision is Project's own signed row, not an act of the log).
#[test]
fn item_3_in_a_rooted_vault_the_owner_starts_a_project_in_the_root_with_a_signed_birth_and_revises_it() {
    let f = Folders::new();
    let mut gate = start_a(&f);
    let me = owner(&gate);
    let ann = first_person(&gate);
    let root = root(&gate);
    let id: CardId = done_as(call(&mut gate, me, "propose", "project.propose", &CardProposal { card: card(root, "garden", None, vec![ann], Vec::new(), None), shown_to: ann }, vault_place(), at(2_000)));
    // The host's device reads the card and signs the birth (no verb gives the birth's body to sign).
    let card_row = core_project::moves::card(&gate.store.snapshot(), id).expect("the card");
    let key = gate.signing_key.expect("the owner's key");
    let birth = SignedRevision::sign(core_project::moves::birth_of(&card_row), ann, &gate.keystore, &key).expect("signed");
    let started: Started = done_as(call(&mut gate, me, "start", "project.start", &StartInput { card: id, signed: Some(birth) }, vault_place(), at(2_010)));
    let s = seats(&mut gate, me, "seats", started.project);
    assert_eq!((s.lead, s.board.clone(), s.parents.clone()), (None, vec![ann], vec![root]));
    // A revision: the Owner names herself the lead and writes a goal.
    let mut next: Revision = done_as(call(&mut gate, me, "draft", "project.draft_revision", &started.project, vault_place(), at(2_300)));
    next.seats.lead = Some(ann);
    next.goal = Some(GoalRecord { goal: "grow beans".into(), why: None });
    let place = next.place;
    let signed = SignedRevision::sign(next, ann, &gate.keystore, &key).expect("signed");
    done(call(&mut gate, me, "revise", "project.revise", &Revised::Signed(signed), place, at(2_310)));
    assert_eq!(seats(&mut gate, me, "seats again", started.project).lead, Some(ann));
}
