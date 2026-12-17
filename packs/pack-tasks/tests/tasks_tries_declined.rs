//! `tasks.tries` returns the calling actor's own `ReportKind::Declined` reports
//! without exposing any other actor's declined notes or relaxing task readability.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::scope::{Moment, Place};
use pack_tasks::forms::{
    AssignArgs, CreateArgs, Created, DeclinedReport, FinishArgs, Moved, NoteArgs, ReportArgs,
    ResultEntry, TaskRef, TaskState, TriesSeen, TryEnd, TrySeen,
};
use pack_tasks::{body, declaration, kinds, verbs, words};
use proofs_host::{Build, Vault, refused};
use proptest::prelude::*;
use serde::{Deserialize, Serialize};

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

#[test]
fn owner_sees_own_declined_report_and_hides_it_from_members() {
    let mut vault = installed();
    let alice = vault.let_in("Alice", Some(project()));
    let owner_id: Id = vault.owner_person().into();
    let alice_id: Id = alice.person.into();

    let created: Created = vault.owner(
        verbs::CREATE,
        &CreateArgs {
            assignee: Some(owner_id),
            ..CreateArgs::line("review the annual budget")
        },
        project(),
    );
    let task = created.task;

    let owner_note = "owner private defer note";
    let owner_at = next_moment(&vault);
    let _: Moved = vault.owner(verbs::DECLINE, &NoteArgs::new(task, owner_note), project());
    let _: Moved = vault.owner(
        verbs::REASSIGN,
        &AssignArgs { task, to: alice_id },
        project(),
    );

    let owner_seen: TriesSeen = vault.owner(verbs::TRIES, &TaskRef { task }, project());
    assert!(owner_seen.tries.is_empty());
    assert_eq!(owner_seen.declined.len(), 1);
    assert!(non_zero_id(owner_seen.declined[0].report));
    assert_eq!(owner_seen.declined[0].at, owner_at);
    assert_eq!(owner_seen.declined[0].text, owner_note);

    let alice_seen: TriesSeen =
        vault.done_by(Some(alice.key), verbs::TRIES, &TaskRef { task }, project());
    assert!(alice_seen.tries.is_empty());
    assert!(alice_seen.declined.is_empty());
}

#[test]
fn multiple_declines_stay_sorted_and_separate_from_tries_and_other_reports() {
    let mut vault = installed();
    let alice = vault.let_in("Alice", Some(project()));
    let bob = vault.let_in("Bob", Some(project()));
    let alice_id: Id = alice.person.into();
    let bob_id: Id = bob.person.into();

    let created: Created = vault.owner(
        verbs::CREATE,
        &CreateArgs {
            assignee: Some(alice_id),
            ..CreateArgs::line("repair the cold frame")
        },
        project(),
    );
    let task = created.task;

    // Alice declines twice before any try exists.
    let t1 = next_moment(&vault);
    let _: Moved = vault.done_by(
        Some(alice.key),
        verbs::DECLINE,
        &NoteArgs::new(task, "first decline"),
        project(),
    );
    let t2 = next_moment(&vault);
    let _: Moved = vault.done_by(
        Some(alice.key),
        verbs::DECLINE,
        &NoteArgs::new(task, "second decline"),
        project(),
    );

    // Reassign to Bob; Bob takes a try, posts a progress report, and gives it back.
    let _: Moved = vault.owner(verbs::REASSIGN, &AssignArgs { task, to: bob_id }, project());
    let _: Moved = vault.done_by(Some(bob.key), verbs::ACCEPT, &TaskRef { task }, project());
    let _: Moved = vault.done_by(
        Some(bob.key),
        verbs::REPORT,
        &ReportArgs {
            task,
            text: "bob progress note".into(),
            blocked_on: Vec::new(),
        },
        project(),
    );
    let _: Moved = vault.done_by(
        Some(bob.key),
        verbs::GIVE_BACK,
        &NoteArgs::new(task, "bob give-back reason"),
        project(),
    );

    // Reassign back to Alice; Alice declines a third time.
    let _: Moved = vault.owner(
        verbs::REASSIGN,
        &AssignArgs { task, to: alice_id },
        project(),
    );
    let t3 = next_moment(&vault);
    let _: Moved = vault.done_by(
        Some(alice.key),
        verbs::DECLINE,
        &NoteArgs::new(task, "third decline"),
        project(),
    );

    // Reassign to Bob; Bob accepts and finishes.
    let _: Moved = vault.owner(verbs::REASSIGN, &AssignArgs { task, to: bob_id }, project());
    let _: Moved = vault.done_by(Some(bob.key), verbs::ACCEPT, &TaskRef { task }, project());
    let _: Moved = vault.done_by(
        Some(bob.key),
        verbs::FINISH,
        &FinishArgs {
            task,
            attempt: None,
            result: "repaired".into(),
            behind: None,
            judged: None,
        },
        project(),
    );

    let alice_seen: TriesSeen =
        vault.done_by(Some(alice.key), verbs::TRIES, &TaskRef { task }, project());
    let bob_seen: TriesSeen =
        vault.done_by(Some(bob.key), verbs::TRIES, &TaskRef { task }, project());

    // Existing fields are identical and preserved.
    assert_eq!(alice_seen.state, TaskState::Done);
    assert_eq!(alice_seen.state, bob_seen.state);
    assert_eq!(alice_seen.tries, bob_seen.tries);
    assert_eq!(alice_seen.results, bob_seen.results);
    assert_eq!(alice_seen.made_by, bob_seen.made_by);
    assert_eq!(alice_seen.made_at, bob_seen.made_at);
    assert_eq!(alice_seen.tries.len(), 2);
    assert_eq!(
        alice_seen.tries[0].ended.as_ref().map(|e| e.how),
        Some(TryEnd::GivenBack)
    );
    assert_eq!(
        alice_seen.tries[1].ended.as_ref().map(|e| e.how),
        Some(TryEnd::Done)
    );
    assert_eq!(alice_seen.results.len(), 1);

    // Alice gets all three of her declined reports sorted by (at, report).
    assert_eq!(alice_seen.declined.len(), 3);
    assert_eq!(
        alice_seen
            .declined
            .iter()
            .map(|r| (r.at, r.text.as_str()))
            .collect::<Vec<_>>(),
        vec![
            (t1, "first decline"),
            (t2, "second decline"),
            (t3, "third decline"),
        ]
    );
    assert!(alice_seen.declined.iter().all(|r| non_zero_id(r.report)));
    assert_ne!(alice_seen.declined[0].report, alice_seen.declined[1].report);
    assert_ne!(alice_seen.declined[1].report, alice_seen.declined[2].report);
    assert_ne!(alice_seen.declined[0].report, alice_seen.declined[2].report);

    // Bob's progress and give-back reports are NOT declined reports, and Alice's are hidden.
    assert!(bob_seen.declined.is_empty());
}

#[test]
fn unreadable_caller_is_refused_cleanly() {
    let mut vault = installed();
    let alice = vault.let_in("Alice", Some(project()));
    let dan = vault.let_in("Dan", None);
    let eve = vault.let_in("Eve", Some(elsewhere()));
    let alice_id: Id = alice.person.into();

    let created: Created = vault.owner(
        verbs::CREATE,
        &CreateArgs {
            assignee: Some(alice_id),
            ..CreateArgs::line("lock the tool shed")
        },
        project(),
    );
    let task = created.task;
    let _: Moved = vault.done_by(
        Some(alice.key),
        verbs::DECLINE,
        &NoteArgs::new(task, "private decline on restricted task"),
        project(),
    );

    // No Grant at the project: refused by the Gate before the body runs.
    let dan_refusal = refused(vault.call_as(&dan.key, verbs::TRIES, &TaskRef { task }, project()));
    assert_eq!(dan_refusal.word, core_grant::words::MISSING_POWER);

    let eve_at_project =
        refused(vault.call_as(&eve.key, verbs::TRIES, &TaskRef { task }, project()));
    assert_eq!(eve_at_project.word, core_grant::words::MISSING_POWER);

    // Grant only at another place: the task is not shown there.
    let eve_elsewhere =
        refused(vault.call_as(&eve.key, verbs::TRIES, &TaskRef { task }, elsewhere()));
    assert_eq!(eve_elsewhere.word, words::NO_SUCH_TASK);

    // Missing task id at the project is also refused cleanly.
    let missing = Id::of(Purpose::new("tasks.tests.declined"), &[b"missing"]);
    let missing_refusal = refused(vault.call_as(
        &alice.key,
        verbs::TRIES,
        &TaskRef { task: missing },
        project(),
    ));
    assert_eq!(missing_refusal.word, words::NO_SUCH_TASK);
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct TriesSeenPrior {
    task: Id,
    state: TaskState,
    tries: Vec<TrySeen>,
    made_by: Option<Id>,
    made_at: Option<Moment>,
    results: Vec<ResultEntry>,
}

fn id_from_seed(tag: &[u8], seed: u64) -> Id {
    Id::of(
        Purpose::new("tasks.tests.declined"),
        &[tag, &seed.to_le_bytes()],
    )
}

proptest! {
    #[test]
    fn postcard_tail_compat_and_roundtrip_hold_for_any_declined_list(
        task_seed in any::<u64>(),
        maker_seed in any::<Option<u64>>(),
        made_at in any::<Option<u64>>(),
        items in prop::collection::vec((any::<u64>(), any::<u64>(), ".{0,40}"), 0..6),
    ) {
        let task = id_from_seed(b"task", task_seed);
        let made_by = maker_seed.map(|s| id_from_seed(b"maker", s));
        let made_at = made_at.map(Moment);
        let prior = TriesSeenPrior {
            task,
            state: TaskState::Assigned,
            tries: Vec::new(),
            made_by,
            made_at,
            results: Vec::new(),
        };
        let old_bytes = postcard::to_allocvec(&prior).expect("prior encodes");
        let from_old: TriesSeen = postcard::from_bytes(&old_bytes).expect("tail reads prior");
        prop_assert_eq!(from_old.task, task);
        prop_assert_eq!(from_old.made_by, made_by);
        prop_assert_eq!(from_old.made_at, made_at);
        prop_assert!(from_old.declined.is_empty());

        let declined: Vec<DeclinedReport> = items
            .into_iter()
            .map(|(r, at, text)| DeclinedReport {
                report: id_from_seed(b"rep", r),
                at: Moment(at),
                text,
            })
            .collect();
        let current = TriesSeen { declined, ..from_old };
        let new_bytes = postcard::to_allocvec(&current).expect("current encodes");
        let roundtrip: TriesSeen = postcard::from_bytes(&new_bytes).expect("current roundtrips");
        prop_assert_eq!(roundtrip, current);

        let prefix: TriesSeenPrior = postcard::from_bytes(&new_bytes).expect("prior reads prefix");
        prop_assert_eq!(prefix, prior);
    }
}
