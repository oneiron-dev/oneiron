//! A give-back ends a try. Only a refused start removes it from the attempt count.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::scope::Place;
use pack_tasks::forms::{
    CreateArgs, Created, Fact, FactRow, Moved, NoteArgs, ReportKind, ReportRow, SteerArgs, Steered,
    TaskRef, TaskState, TriesSeen, TryDisposition,
};
use pack_tasks::{body, declaration, kinds, verbs};
use proofs_host::{Build, LetIn, Vault};

fn counted_attempts(seen: &TriesSeen) -> usize {
    seen.tries
        .iter()
        .filter(|one| {
            !seen.dispositions.iter().any(|entry| {
                entry.attempt == one.attempt && entry.kind == TryDisposition::RefusedStart
            })
        })
        .count()
}

fn project() -> Place {
    Place::whole_world(Id::of(
        Purpose::new("tasks.tests.dispositions"),
        &[b"project"],
    ))
}

fn open_task() -> (Vault, Id) {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    vault.install(&declaration());
    let args = CreateArgs {
        open_to_take: Some(true),
        ..CreateArgs::line("turn the compost")
    };
    let created: Created = vault.owner(verbs::CREATE, &args, project());
    (vault, created.task)
}

fn take(vault: &mut Vault, task: Id, seat: LetIn) -> Id {
    let moved: Moved = vault.done_by(Some(seat.key), verbs::TAKE, &TaskRef { task }, project());
    assert_eq!(moved.state, TaskState::Taken);
    moved.attempt.expect("a take starts a try")
}

fn history(vault: &mut Vault, task: Id) -> TriesSeen {
    vault.owner(verbs::TRIES, &TaskRef { task }, project())
}

fn dispose(vault: &mut Vault, task: Id, attempt: Id, kind: TryDisposition, reason: &str) {
    let args = SteerArgs::DisposeTry {
        task,
        attempt,
        kind,
        reason: reason.into(),
    };
    let _: Steered = vault.owner(verbs::STEER, &args, project());
}

fn disposition_count(seen: &TriesSeen, attempt: Id, kind: TryDisposition) -> usize {
    seen.dispositions
        .iter()
        .filter(|entry| entry.attempt == attempt && entry.kind == kind)
        .count()
}

fn sorted(mut attempts: Vec<Id>) -> Vec<Id> {
    attempts.sort_unstable();
    attempts
}

// The read folds duplicate refusals, so also check the stored rows, keeping duplicates.
fn assert_writes(vault: &mut Vault, task: Id, disposed: &[Id], given_back: &[Id]) {
    let rows = vault.stored_rows();
    vault.reopen();
    let prefix = task.to_stored();
    let facts = rows
        .iter()
        .filter(|(key, _)| key.table == kinds::FACT && key.key.starts_with(&prefix))
        .filter_map(
            |(_, row)| match row.read_in_form::<FactRow>().unwrap().fact {
                Fact::TryDisposed { attempt, .. } => Some(attempt),
                _ => None,
            },
        )
        .collect();
    let reports = rows
        .iter()
        .filter(|(key, _)| key.table == kinds::REPORT && key.key.starts_with(&prefix))
        .map(|(_, row)| row.read_in_form::<ReportRow>().unwrap())
        .filter(|row| row.kind == ReportKind::GivenBack)
        .map(|row| row.attempt.expect("give-back names a try"))
        .collect();
    assert_eq!(sorted(facts), sorted(disposed.to_vec()), "TryDisposed");
    assert_eq!(sorted(reports), sorted(given_back.to_vec()), "GivenBack");
}

#[test]
fn replaying_a_refused_start_keeps_the_released_try_out_of_the_count() {
    let (mut vault, task) = open_task();
    let one = vault.let_in("Seat 1", Some(project()));
    let a = take(&mut vault, task, one);
    let tries = history(&mut vault, task);
    assert_eq!(counted_attempts(&tries), 1);

    let refused = TryDisposition::RefusedStart;
    let reason = "no model started";
    dispose(&mut vault, task, a, refused, reason);
    let tries = history(&mut vault, task);
    assert_eq!(tries.state, TaskState::Open);
    assert!(tries.tries[0].ended.is_some());
    assert_eq!(disposition_count(&tries, a, refused), 1);
    assert_eq!(counted_attempts(&tries), 0);
    assert_writes(&mut vault, task, &[a], &[a]);

    for wording in [reason, "a later wording"] {
        dispose(&mut vault, task, a, refused, wording);
        let replayed = history(&mut vault, task);
        assert_eq!(replayed.tries.len(), 1);
        assert_eq!(replayed.tries[0].attempt, a);
        assert_eq!(disposition_count(&replayed, a, refused), 1);
        assert_eq!(counted_attempts(&replayed), 0);
        assert_eq!(replayed, tries);
        assert_writes(&mut vault, task, &[a], &[a]);
    }
}

#[test]
fn an_ordinary_give_back_still_counts_until_that_attempt_is_refused() {
    let (mut vault, task) = open_task();
    let one = vault.let_in("Seat 1", Some(project()));
    let two = vault.let_in("Seat 2", Some(project()));
    let a = take(&mut vault, task, one);
    let note = NoteArgs {
        task,
        text: "out of time".into(),
        attempt: None,
    };
    let back: Moved = vault.done_by(Some(one.key), verbs::GIVE_BACK, &note, project());
    assert_eq!(back.state, TaskState::Open);
    let tries = history(&mut vault, task);
    assert_eq!(tries.tries.len(), 1);
    assert_eq!(tries.tries[0].attempt, a);
    assert!(tries.tries[0].ended.is_some());
    assert!(tries.dispositions.is_empty());
    assert_eq!(counted_attempts(&tries), 1);
    assert_writes(&mut vault, task, &[], &[a]);

    let b = take(&mut vault, task, two);
    let refused = TryDisposition::RefusedStart;
    dispose(&mut vault, task, b, refused, "second start refused");
    assert_writes(&mut vault, task, &[b], &[a, b]);
    dispose(&mut vault, task, b, refused, "second start refused");
    let replayed = history(&mut vault, task);
    assert_eq!(replayed.tries.len(), 2);
    assert_eq!(replayed.tries[0].attempt, a);
    assert_eq!(replayed.tries[1].attempt, b);
    assert!(replayed.tries.iter().all(|one| one.ended.is_some()));
    assert_eq!(disposition_count(&replayed, a, refused), 0);
    assert_eq!(disposition_count(&replayed, b, refused), 1);
    assert_eq!(counted_attempts(&replayed), 1);
    assert_writes(&mut vault, task, &[b], &[a, b]);

    let ended = replayed.tries;
    dispose(&mut vault, task, a, refused, "first start refused late");
    assert_writes(&mut vault, task, &[a, b], &[a, b]);
    dispose(&mut vault, task, a, refused, "first start refused late");
    let replayed = history(&mut vault, task);
    assert_eq!(replayed.tries, ended);
    assert_eq!(disposition_count(&replayed, a, refused), 1);
    assert_eq!(disposition_count(&replayed, b, refused), 1);
    assert_eq!(counted_attempts(&replayed), 0);
    assert_writes(&mut vault, task, &[a, b], &[a, b]);
}

#[test]
fn a_continuation_and_a_row_receipt_leave_the_attempt_count_unchanged() {
    let (mut vault, task) = open_task();
    let one = vault.let_in("Seat 1", Some(project()));
    let a = take(&mut vault, task, one);
    let tries = history(&mut vault, task);
    assert_eq!(counted_attempts(&tries), 1);

    for (kind, reason) in [
        (TryDisposition::Continued, "work continues"),
        (TryDisposition::RowReceipt, "row landed"),
    ] {
        dispose(&mut vault, task, a, kind, reason);
        let tries = history(&mut vault, task);
        assert_eq!(tries.state, TaskState::Taken);
        assert_eq!(disposition_count(&tries, a, kind), 1);
        assert_eq!(counted_attempts(&tries), 1);
    }
}
