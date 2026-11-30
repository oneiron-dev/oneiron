//! Item 1 of "What a bare node can do" (DESIGN.md, after the table of the notions): "Be made by
//! its first act, with its first Owner (a human or an agent), its root project and a way back in;
//! be opened again." Walked in a folder of a temporary directory, in all three starts of step 2,
//! 4.5 (where step 2 changes step 1, step 2 wins: start C has no first act).

use super::bench::*;
use crate::open::Start;
use core_decls::grant::Holder;
use core_decls::grant::roles;
use core_grant::GrantState;
use core_people::{PersonId, PersonKind};
use core_vault::RootedBy;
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

/// The root project with its state in force and the first person on its board.
fn root_project_stands(gate: &crate::Gate) -> bool {
    let view = gate.store.snapshot();
    let first = first_person(gate);
    let Some(root) = core_project::read::root_project(&view) else { return false };
    core_project::read::read_in_force(&view, root).is_some_and(|f| f.seats.board.contains(&first) && f.seats.parents.is_empty())
}

fn first_holds_the_owner_role(gate: &crate::Gate) -> bool {
    let first = first_person(gate);
    gate.folded.grant.all().any(|(g, s)| g.holder == Holder::person(first) && g.role == Some(roles::OWNER) && s == GrantState::Standing)
}

// ---------------------------------------------------------------------------------------------
// Start A
// ---------------------------------------------------------------------------------------------

/// Sentences 1.1 to 1.4 in start A: made by its first act, its first Owner (a human), its root
/// project, a way back in.
#[test]
fn item_1_start_a_is_made_by_its_first_act_with_its_first_owner_its_root_project_and_a_way_back_in() {
    let f = Folders::new();
    let gate = start_a(&f);
    let view = gate.store.snapshot();
    // 1.1 Made by its first act: the vault's id is the first act's fingerprint, signed by the key it names.
    let identity = core_vault::log::identity(&view).expect("a rooted store holds the vault's id");
    let first_act = core_vault::log::act(&view, &identity.first.expect("the first act")).expect("in the log");
    assert_eq!(first_act.body.kind, core_vault::part::KIND_FIRST_ACT);
    assert_eq!(identity.vault, core_vault::vault_id_of(&first_act));
    assert_eq!(gate.folded.vault.rooted_by(), Some(RootedBy::OwnerKey));
    // 1.2 Its first Owner, a human, bound to the key that roots the vault.
    let first = first_person(&gate);
    assert_eq!(gate.folded.owners(), &[first]);
    assert_eq!(gate.folded.people.kind(&first), Some(PersonKind::Human));
    assert!(first_holds_the_owner_role(&gate));
    let key = gate.keystore.public(&gate.signing_key.expect("the owner's key")).expect("held");
    assert_eq!(gate.folded.people.person_of_key(&key), Some(first));
    // 1.3 Its root project, the first person on its board, its lead empty (no companion on a bare node).
    assert!(root_project_stands(&gate));
    let root = core_project::read::root_project(&view).expect("the root project");
    assert_eq!(core_project::read::read_in_force(&view, root).expect("in force").seats.lead, None);
    // 1.4 A way back in: the first recovery root.
    assert!(gate.folded.people.recovery_root_of(&first).is_some());
}

/// Sentence 1.5 in start A: closed, opened again from the folder, the same vault; the Owner acts.
#[test]
fn item_1_start_a_is_opened_again_and_its_owner_acts_after_the_reopen() {
    let f = Folders::new();
    let (vault, owners, seq, signer, root) = {
        let mut gate = start_a(&f);
        let me = owner(&gate);
        let people = who_is_in(&mut gate, me, "who before", at(1_100));
        assert_eq!(people, vec![(first_person(&gate), PersonKind::Human)]);
        let view = gate.store.snapshot();
        let signer = gate.signing_key.and_then(|k| gate.keystore.public(&k));
        (gate.folded.vault.vault(), gate.folded.owners().to_vec(), gate.seq(), signer, core_project::read::root_project(&view))
    };
    let mut again = opened(open_in(&f, Start::NoRootYet, at(2_000)));
    assert_eq!(again.folded.vault.vault(), vault);
    assert_eq!(again.folded.owners(), owners.as_slice());
    assert_eq!(again.seq(), seq, "a plain open writes nothing");
    assert_eq!(again.signing_key.and_then(|k| again.keystore.public(&k)), signer, "the owner's key is found again");
    assert_eq!(core_project::read::root_project(&again.store.snapshot()), root);
    assert!(root_project_stands(&again));
    // The Owner acts on the vault opened again.
    let me = owner(&again);
    let people = who_is_in(&mut again, me, "who after", at(2_100));
    assert_eq!(people, vec![(first_person(&again), PersonKind::Human)]);
}

// ---------------------------------------------------------------------------------------------
// Start B
// ---------------------------------------------------------------------------------------------

/// Sentences 1.1, 1.2 and 1.5 in start B: made by our host's first act, its first Owner holds no
/// key and is proved by a sign-in our host vouches for; opened again.
#[test]
fn item_1_start_b_is_made_by_our_hosts_first_act_with_its_first_owner_and_opened_again() {
    let f = Folders::new();
    let account = id("the account of the sign-up");
    let vault = {
        let mut gate = opened(open_in(&f, Start::HostedFor { account }, at(1_000)));
        assert_eq!(gate.folded.vault.rooted_by(), Some(RootedBy::OurHost));
        let first = first_person(&gate);
        assert_eq!(gate.folded.owners(), &[first]);
        assert!(first_holds_the_owner_role(&gate));
        assert_eq!(gate.folded.people.owner_keys_of(&first).len(), 0, "the first person holds no key yet");
        let people = who_is_in(&mut gate, Caller::SignIn(first), "who, signed in", at(1_100));
        assert_eq!(people, vec![(first, PersonKind::Human)]);
        gate.folded.vault.vault()
    };
    let mut again = opened(open_in(&f, Start::NoRootYet, at(2_000)));
    assert_eq!(again.folded.vault.vault(), vault);
    let first = first_person(&again);
    let people = who_is_in(&mut again, Caller::SignIn(first), "who, signed in again", at(2_100));
    assert_eq!(people, vec![(first, PersonKind::Human)]);
}

/// Sentence 1.3 in start B: the root project, with its state in force.
///
/// WHAT: "Be made by its first act, with its first Owner ..., its root project" (DESIGN.md item 1;
/// step 2, 4.5: "Project: the root project ..., its board the first person").
/// WHAT HAPPENED: after `open` in start B the root project's row is there, but
/// `core_project::read::read_in_force` gives `None`: the project serves no authority.
/// WHERE: `open/rooting.rs` (TRIAL[gate-g6-16]) against `core_project`'s fold (TRIAL[project-2]):
/// from the rooting on an unsigned revision counts for nothing, and a seal is signed by a person's
/// key, which nobody holds in start B (our host's key speaks for no person).
/// WHOSE: JOIN of `open` (the rooting commit) and Project (its fold of unsigned revisions).
#[test]
#[ignore = "JOIN open/rooting x Project: in start B nobody can seal the root project, so it has no state in force (gate-g6-16, project-2)"]
fn item_1_start_b_has_its_root_project_in_force() {
    let f = Folders::new();
    let gate = opened(open_in(&f, Start::HostedFor { account: id("account") }, at(1_000)));
    assert!(root_project_stands(&gate), "the root project of start B stands");
}

// ---------------------------------------------------------------------------------------------
// Start C
// ---------------------------------------------------------------------------------------------

/// Sentences 1.2, 1.3 and 1.5 in start C (no root yet): the first commit alone, the first Owner
/// proved as this host's one owner, the root project; opened again; then rooted later by
/// `Gate::root`, after which it stands as a vault of start A (1.1 and 1.4 come with the rooting).
#[test]
fn item_1_start_c_is_made_by_the_first_commit_opened_again_and_rooted_later() {
    let f = Folders::new();
    let seq = {
        let mut gate = opened(open_in(&f, Start::NoRootYet, at(1_000)));
        assert!(!gate.folded.rooted);
        assert!(core_vault::log::identity(&gate.store.snapshot()).is_none(), "no first act: step 2's start C");
        let first = first_person(&gate);
        assert_eq!(gate.folded.owners(), &[first]);
        assert!(first_holds_the_owner_role(&gate));
        assert!(root_project_stands(&gate));
        let people = who_is_in(&mut gate, Caller::OneMachine, "who, one machine", at(1_100));
        assert_eq!(people, vec![(first, PersonKind::Human)]);
        gate.seq()
    };
    let mut again = opened(open_in(&f, Start::OwnersKey, at(2_000)));
    assert_eq!(again.seq(), seq, "the start is used only on an empty store");
    assert!(!again.folded.rooted);
    let first = first_person(&again);
    assert_eq!(who_is_in(&mut again, Caller::OneMachine, "who again", at(2_100)), vec![(first, PersonKind::Human)]);
    // Rooted later: the first act, the Owner bound to the key, a way back in.
    again.root(Start::OwnersKey, at(3_000)).expect("the rooting lands");
    assert!(again.folded.rooted);
    assert_eq!(again.folded.owners(), &[first]);
    assert!(again.folded.people.recovery_root_of(&first).is_some());
    assert!(root_project_stands(&again));
    let me = owner(&again);
    let people = who_is_in(&mut again, me, "who, rooted", at(3_100));
    assert_eq!(people, vec![(first, PersonKind::Human)]);
}

// ---------------------------------------------------------------------------------------------
// What does not pass
// ---------------------------------------------------------------------------------------------

/// Sentence 1.2, "its first Owner (a human or an agent)", for an agent: the host asks for an
/// agent (`OpenRequest::first_person_kind`, J3) and the first Owner is one, in start A and C; the
/// agent acts as the Owner after the open.
#[test]
fn item_1_the_first_owner_may_be_an_agent() {
    for (label, start) in [("start A", Start::OwnersKey), ("start C", Start::NoRootYet)] {
        let f = Folders::new();
        let mut gate = opened(open_request_in(&f, start, at(1_000), |r| r.first_person_kind(PersonKind::Agent)));
        let first = first_person(&gate);
        assert_eq!(gate.folded.people.kind(&first), Some(PersonKind::Agent), "the host asked for an agent as the first Owner ({label})");
        assert!(first_holds_the_owner_role(&gate));
        let me = if gate.folded.rooted { owner(&gate) } else { Caller::OneMachine };
        assert_eq!(who_is_in(&mut gate, me, "who", at(1_100)), vec![(first, PersonKind::Agent)]);
    }
}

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

/// The host's half of every call in start A: the proof of the Owner made with the key `open`
/// made. The keystore stays locked inside the Gate (`Keystore::open` of its folder is refused
/// while the Gate holds it), and the Gate signs its own challenge for the host that holds it
/// (`Gate::present_signing_key`, public; TRIAL[gate-j1-12]): with that proof alone, as a host
/// outside the crate would, the Owner calls, is proved, and the receipt names him.
#[test]
fn item_1_a_host_proves_the_owner_with_the_key_open_made() {
    let f = Folders::new();
    let mut gate = start_a(&f);
    assert!(core_secret::Keystore::open(&f.keys()).is_err(), "the keystore is the Gate's while it is open");
    let t = at(1_100);
    let call = crate::CallId::of(&[b"the host's own call"]);
    let presented = gate.present_signing_key(call, t).expect("the key open made is on this machine");
    let r = crate::CallReq { call, verb: core_base::register::Name::new("people.read"), input: frame(&(), None), presented, for_whom: None, place: vault_place() };
    let (_, receipt) = done(gate.call(r, t));
    assert_eq!(receipt.actor, Holder::person(first_person(&gate)), "the Owner is proved");
}
