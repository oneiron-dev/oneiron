//! Item 3 of "What a bare node can do": "Start a project in a project, name its lead (a person of
//! either kind, or nobody yet) and its board, put people in it, write a goal or leave it empty."
//!
//! A project starts from a card (`project.propose`, then `project.start`, step 3, 1.10). Walked in
//! a vault of start C, where two people besides the Owner can be let in (item 2's setup), and in
//! the vault of start A, where the Owner signs each revision on the device that holds the key.

use super::bench::*;
use crate::Gate;
use core_people::PersonId;
use core_project::moves::NewCard;
use core_project::{CardId, GoalRecord, ProjectId, Revision, Seats, SignedRevision, Slice};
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

fn seats(gate: &mut Gate, caller: Caller, name: &str, project: ProjectId) -> Seats {
    let s: Option<Seats> = done_as(call(gate, caller, name, "project.read_seats", &project, vault_place(), at(2_100)));
    s.expect("the project has seats in force")
}
