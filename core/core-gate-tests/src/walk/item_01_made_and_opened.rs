//! Item 1 of "What a bare node can do" (DESIGN.md, after the table of the notions): "Be made by
//! its first act, with its first Owner (a human or an agent), its root project and a way back in;
//! be opened again." Walked in a folder of a temporary directory, in all three starts of step 2,
//! 4.5 (where step 2 changes step 1, step 2 wins: start C has no first act).

use super::bench::*;
use crate::open::Start;
use core_people::{PersonId, PersonKind};
use serde::Deserialize;

/// `people.read`'s answer, in the layout of part B's own (private) form.
#[derive(Deserialize)]
struct WhoIsIn {
    people: Vec<(PersonId, PersonKind)>,
}

fn who_is_in(gate: &mut crate::Gate, caller: Caller, name: &str, t: crate::Times) -> Vec<(PersonId, PersonKind)> {
    let w: WhoIsIn = done_as(call(gate, caller, name, "people.read", &(), vault_place(), t));
    w.people
}

// ---------------------------------------------------------------------------------------------
// Start A
// ---------------------------------------------------------------------------------------------

// ---------------------------------------------------------------------------------------------
// Start B
// ---------------------------------------------------------------------------------------------

// ---------------------------------------------------------------------------------------------
// Start C
// ---------------------------------------------------------------------------------------------

// ---------------------------------------------------------------------------------------------
// What does not pass
// ---------------------------------------------------------------------------------------------

/// Sentence 1.4 in starts B and C: "a way back in" when the vault is made.
///
/// WHAT: DESIGN.md item 1: made "with ... a way back in". Step 2, 4.5 says two other things: in
/// start B "the first way back in" comes with "the Owner's first key" later; start C is "the first
/// commit alone", one machine, where the host proves its one owner.
/// WHAT HAPPENED: `recovery_root_of(first)` is `None` in both, as step 2 says.
/// WHERE: `open/rooting.rs` (start B roots with no recovery root); `open/first_commit.rs` (start C).
/// WHOSE: DESIGN: step 1 says every vault is made with a way back in; step 2 makes two of the three
/// starts without one. By the architecture step 2 wins; the owner should confirm.
#[test]
#[ignore = "DESIGN step 1 vs step 2 4.5: starts B and C are made with no way back in"]
fn item_1_starts_b_and_c_are_made_with_a_way_back_in() {
    let b = Folders::new();
    let gate = opened(open_in(&b, Start::HostedFor { account: id("account") }, at(1_000)));
    assert!(gate.folded.people.recovery_root_of(&first_person(&gate)).is_some(), "start B");
    let c = Folders::new();
    let gate = opened(open_in(&c, Start::NoRootYet, at(1_000)));
    assert!(gate.folded.people.recovery_root_of(&first_person(&gate)).is_some(), "start C");
}
