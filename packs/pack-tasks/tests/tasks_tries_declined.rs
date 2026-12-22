//! `tasks.tries` returns the calling actor's own `ReportKind::Declined` reports
//! without exposing any other actor's declined notes or relaxing task readability.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::scope::{Moment, Place};
use pack_tasks::forms::{
    AssignArgs, CreateArgs, Created, Moved, NoteArgs, TaskRef, TaskState, TriesSeen,
};
use pack_tasks::{body, declaration, kinds, verbs};
use proofs_host::{Build, Vault};
use proptest::prelude::*;

fn project() -> Place {
    Place::whole_world(Id::of(Purpose::new("tasks.tests.declined"), &[b"project"]))
}

fn elsewhere() -> Place {
    Place::whole_world(Id::of(
        Purpose::new("tasks.tests.declined"),
        &[b"elsewhere"],
    ))
}

fn installed() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    vault.install(&declaration());
    vault
}

/// The moment of the vault's next call: each call advances its clock by 10 ms.
fn next_moment(vault: &Vault) -> Moment {
    Moment(vault.now() + 10)
}

fn non_zero_id(id: Id) -> bool {
    !id.to_hex().is_empty() && id.to_stored().iter().any(|&b| b != 0)
}

fn stored_report_ids(vault: &mut Vault, task: Id) -> Vec<Id> {
    let prefix = [task.to_stored().as_slice(), b"/"].concat();
    vault
        .stored_rows()
        .into_iter()
        .filter(|(key, _)| key.table == kinds::REPORT && key.key.starts_with(&prefix))
        .filter_map(|(key, _)| Id::from_stored(key.key.get(prefix.len()..)?))
        .collect()
}

#[test]
fn declined_reports_are_visible_only_to_their_author_across_reassignment() {
    let mut vault = installed();
    let alice = vault.let_in("Alice", Some(project()));
    let bob = vault.let_in("Bob", Some(project()));
    let cara = vault.let_in("Cara", Some(project()));
    let alice_id: Id = alice.person.into();
    let bob_id: Id = bob.person.into();

    // Cara owns the task and assigns it to Alice.
    let created: Created = vault.done_by(
        Some(cara.key),
        verbs::CREATE,
        &CreateArgs {
            assignee: Some(alice_id),
            ..CreateArgs::line("inspect the greenhouse glazing")
        },
        project(),
    );
    let task = created.task;

    // Alice declines with a distinct note before taking any try.
    let alice_note = "alice-only private capacity note";
    let alice_declined_at = next_moment(&vault);
    let declined_move: Moved = vault.done_by(
        Some(alice.key),
        verbs::DECLINE,
        &NoteArgs::new(task, alice_note),
        project(),
    );
    assert_eq!(declined_move.state, TaskState::Assigned);
    assert_eq!(declined_move.attempt, None);

    // Cara reassigns the task to Bob.
    let reassigned: Moved = vault.done_by(
        Some(cara.key),
        verbs::REASSIGN,
        &AssignArgs { task, to: bob_id },
        project(),
    );
    assert_eq!(reassigned.state, TaskState::Assigned);

    // Alice sees her own declined report while tries stays empty.
    let alice_seen: TriesSeen =
        vault.done_by(Some(alice.key), verbs::TRIES, &TaskRef { task }, project());
    assert_eq!(alice_seen.task, task);
    assert_eq!(alice_seen.state, TaskState::Assigned);
    assert!(alice_seen.tries.is_empty());
    assert!(alice_seen.results.is_empty());
    assert_eq!(alice_seen.declined.len(), 1);
    let alice_report = &alice_seen.declined[0];
    assert!(non_zero_id(alice_report.report));
    assert_eq!(alice_report.at, alice_declined_at);
    assert_eq!(alice_report.text, alice_note);

    // Bob (current assignee), Cara (task owner), and the vault Owner see an empty declined list.
    let bob_seen: TriesSeen =
        vault.done_by(Some(bob.key), verbs::TRIES, &TaskRef { task }, project());
    assert!(bob_seen.tries.is_empty());
    assert!(bob_seen.declined.is_empty());

    let cara_seen: TriesSeen =
        vault.done_by(Some(cara.key), verbs::TRIES, &TaskRef { task }, project());
    assert!(cara_seen.tries.is_empty());
    assert!(cara_seen.declined.is_empty());

    let owner_seen: TriesSeen = vault.owner(verbs::TRIES, &TaskRef { task }, project());
    assert!(owner_seen.tries.is_empty());
    assert!(owner_seen.declined.is_empty());

    // Bob also declines with a separate note.
    let bob_note = "bob-only scheduling conflict";
    let bob_declined_at = next_moment(&vault);
    let bob_declined: Moved = vault.done_by(
        Some(bob.key),
        verbs::DECLINE,
        &NoteArgs::new(task, bob_note),
        project(),
    );
    assert_eq!(bob_declined.state, TaskState::Assigned);
    assert_eq!(bob_declined.attempt, None);

    // Bob sees only Bob's declined report.
    let bob_after: TriesSeen =
        vault.done_by(Some(bob.key), verbs::TRIES, &TaskRef { task }, project());
    assert!(bob_after.tries.is_empty());
    assert_eq!(bob_after.declined.len(), 1);
    assert!(non_zero_id(bob_after.declined[0].report));
    assert_ne!(bob_after.declined[0].report, alice_report.report);
    assert_eq!(bob_after.declined[0].at, bob_declined_at);
    assert_eq!(bob_after.declined[0].text, bob_note);

    // Alice still sees only Alice's declined report.
    let alice_after: TriesSeen =
        vault.done_by(Some(alice.key), verbs::TRIES, &TaskRef { task }, project());
    assert!(alice_after.tries.is_empty());
    assert_eq!(alice_after.declined, vec![alice_report.clone()]);

    // Task owner Cara and the vault Owner still see no declined reports.
    let cara_after: TriesSeen =
        vault.done_by(Some(cara.key), verbs::TRIES, &TaskRef { task }, project());
    assert!(cara_after.declined.is_empty());

    let owner_after: TriesSeen = vault.owner(verbs::TRIES, &TaskRef { task }, project());
    assert!(owner_after.declined.is_empty());

    // Both returned report ids match the actual stored `tasks.report` rows on disk.
    let mut stored = stored_report_ids(&mut vault, task);
    let mut returned = vec![alice_report.report, bob_after.declined[0].report];
    stored.sort();
    returned.sort();
    assert_eq!(returned, stored);
}

proptest! {}
