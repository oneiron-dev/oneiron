//! Try dispositions through the installed tasks pack and the in-process Gate.
//! A disposition is a fact about a try, never a new task state.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Place;
use core_secret::KeyHandle;
use pack_tasks::forms::{
    CreateArgs, Created, Fact, FactRow, Moved, NoteArgs, ReportKind, ReportRow, SteerArgs, Steered,
    TaskRef, TaskSeen, TaskState, TriesSeen, TryDisposition, TryDispositionSeen, TryEnd,
};
use pack_tasks::{body, declaration, kinds, verbs, words};
use proofs_host::{Build, Vault, refused};

fn project() -> Place {
    Place::whole_world(Id::of(
        Purpose::new("tasks.tests.dispositions"),
        &[b"project"],
    ))
}

fn installed() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    vault.install(&declaration());
    vault
}

struct Seat {
    id: Id,
    key: KeyHandle,
}

fn seat(vault: &mut Vault, label: &str) -> Seat {
    let let_in = vault.let_in(label, Some(project()));
    Seat {
        id: let_in.person.into(),
        key: let_in.key,
    }
}

fn open_task(vault: &mut Vault, line: &str) -> Id {
    let args = CreateArgs {
        open_to_take: Some(true),
        ..CreateArgs::line(line)
    };
    let created: Created = vault.owner(verbs::CREATE, &args, project());
    created.task
}

fn take(vault: &mut Vault, who: &Seat, task: Id) -> Id {
    let moved: Moved = vault.done_by(Some(who.key), verbs::TAKE, &TaskRef { task }, project());
    assert_eq!(moved.state, TaskState::Taken);
    moved.attempt.expect("a take answers its try")
}

fn dispose(
    vault: &mut Vault,
    task: Id,
    attempt: Id,
    kind: TryDisposition,
    reason: &str,
) -> Steered {
    let args = SteerArgs::DisposeTry {
        task,
        attempt,
        kind,
        reason: reason.to_string(),
    };
    vault.owner(verbs::STEER, &args, project())
}

fn seen(vault: &mut Vault, task: Id) -> TaskSeen {
    vault.owner(verbs::GET, &TaskRef { task }, project())
}

fn tries(vault: &mut Vault, task: Id) -> TriesSeen {
    vault.owner(verbs::TRIES, &TaskRef { task }, project())
}

fn rows_of<T: serde::Serialize + serde::de::DeserializeOwned>(
    vault: &mut Vault,
    table: &Name,
    task: Id,
) -> Vec<T> {
    let stored = vault.stored_rows();
    vault.reopen();
    stored
        .into_iter()
        .filter(|(key, _)| key.table == *table && key.key.starts_with(&task.to_stored()))
        .filter_map(|(_, row)| row.read_in_form::<T>().ok())
        .collect()
}

fn disposed_facts(vault: &mut Vault, task: Id) -> Vec<Fact> {
    rows_of::<FactRow>(vault, &kinds::FACT, task)
        .into_iter()
        .map(|row| row.fact)
        .filter(|fact| matches!(fact, Fact::TryDisposed { .. }))
        .collect()
}

fn given_back(vault: &mut Vault, task: Id, attempt: Id) -> Vec<ReportRow> {
    rows_of::<ReportRow>(vault, &kinds::REPORT, task)
        .into_iter()
        .filter(|row| row.attempt == Some(attempt) && row.kind == ReportKind::GivenBack)
        .collect()
}

fn of_kind(seen: &TriesSeen, attempt: Id, kind: TryDisposition) -> Vec<&TryDispositionSeen> {
    seen.dispositions
        .iter()
        .filter(|one| one.attempt == attempt && one.kind == kind)
        .collect()
}

/// Open tries are the attempts that still count. A released try counts as none.
fn counted_attempts(seen: &TriesSeen) -> usize {
    seen.tries.iter().filter(|one| one.ended.is_none()).count()
}

fn assert_ordered(seen: &TriesSeen) {
    let mut ordered = seen.dispositions.clone();
    ordered.sort_by_key(|entry| (entry.at, entry.id));
    assert_eq!(
        seen.dispositions, ordered,
        "dispositions are ordered by (at, id)"
    );
    let mut once = std::collections::BTreeMap::<(Id, TryDisposition), usize>::new();
    for entry in &seen.dispositions {
        if entry.kind != TryDisposition::RowReceipt {
            *once.entry((entry.attempt, entry.kind)).or_default() += 1;
        }
    }
    assert!(
        once.values().all(|count| *count == 1),
        "a refused start or a continuation is one"
    );
}

#[test]
fn a_refused_start_of_the_open_try_releases_it_and_a_replay_writes_nothing() {
    let mut vault = installed();
    let owner: Id = vault.owner_person().into();
    let one = seat(&mut vault, "Seat 1");
    let task = open_task(&mut vault, "turn the compost");
    let attempt = take(&mut vault, &one, task);
    let reason = "no model started";

    let first = dispose(
        &mut vault,
        task,
        attempt,
        TryDisposition::RefusedStart,
        reason,
    );
    assert_eq!(first.task, task);
    assert!(first.ordered.is_empty());
    assert_eq!(
        first.state,
        TaskState::Open,
        "the open try is released in the same act"
    );

    let now = seen(&mut vault, task);
    assert_eq!(
        (now.state, now.holder, now.attempt),
        (TaskState::Open, None, None)
    );
    let read = tries(&mut vault, task);
    assert_eq!(read.state, TaskState::Open);
    assert_eq!(read.tries.len(), 1);
    let ended = read.tries[0].ended.as_ref().expect("the try ended");
    assert_eq!(read.tries[0].attempt, attempt);
    assert_eq!(
        (ended.how, ended.text.as_str()),
        (TryEnd::GivenBack, reason)
    );
    let refused = of_kind(&read, attempt, TryDisposition::RefusedStart);
    assert_eq!(refused.len(), 1);
    assert_eq!((refused[0].by, refused[0].reason.as_str()), (owner, reason));
    assert_ordered(&read);
    assert_eq!(counted_attempts(&read), 0, "derived counted attempts");
    assert_eq!(disposed_facts(&mut vault, task).len(), 1);
    assert_eq!(given_back(&mut vault, task, attempt).len(), 1);

    let again = dispose(
        &mut vault,
        task,
        attempt,
        TryDisposition::RefusedStart,
        reason,
    );
    assert_eq!(again.state, TaskState::Open);
    assert!(again.ordered.is_empty());
    let replayed = tries(&mut vault, task);
    assert_eq!(
        of_kind(&replayed, attempt, TryDisposition::RefusedStart).len(),
        1
    );
    assert_eq!(counted_attempts(&replayed), 0, "derived counted attempts");
    assert_eq!(
        disposed_facts(&mut vault, task).len(),
        1,
        "a replay writes no second fact"
    );
    let backs = given_back(&mut vault, task, attempt);
    assert_eq!(backs.len(), 1, "a replay writes no second give-back");

    // A different reason is still the same refused start: nothing new is written.
    let other = dispose(
        &mut vault,
        task,
        attempt,
        TryDisposition::RefusedStart,
        "a later wording",
    );
    assert_eq!(other.state, TaskState::Open);
    let kept = tries(&mut vault, task);
    let still = of_kind(&kept, attempt, TryDisposition::RefusedStart);
    assert_eq!(still.len(), 1);
    assert_eq!(still[0].reason, reason);
    assert_eq!(disposed_facts(&mut vault, task).len(), 1);
}

#[test]
fn continued_and_a_row_receipt_do_not_release_an_open_try_and_replay_is_idempotent() {
    let mut vault = installed();
    let owner: Id = vault.owner_person().into();
    let one = seat(&mut vault, "Seat 1");
    let task = open_task(&mut vault, "water the seedlings");
    let attempt = take(&mut vault, &one, task);

    let continued = dispose(
        &mut vault,
        task,
        attempt,
        TryDisposition::Continued,
        "the work goes on",
    );
    assert_eq!(continued.state, TaskState::Taken);
    assert!(continued.ordered.is_empty());
    let held = seen(&mut vault, task);
    assert_eq!(held.state, TaskState::Taken);
    assert_eq!((held.holder, held.attempt), (Some(one.id), Some(attempt)));
    let read = tries(&mut vault, task);
    assert!(
        read.tries[0].ended.is_none(),
        "a continuation does not end the open try"
    );
    assert_eq!(counted_attempts(&read), 1);
    let kept = of_kind(&read, attempt, TryDisposition::Continued);
    assert_eq!(kept.len(), 1);
    assert_eq!(
        (kept[0].by, kept[0].reason.as_str()),
        (owner, "the work goes on")
    );
    assert_ordered(&read);
    assert!(given_back(&mut vault, task, attempt).is_empty());

    dispose(
        &mut vault,
        task,
        attempt,
        TryDisposition::Continued,
        "the work goes on",
    );
    dispose(
        &mut vault,
        task,
        attempt,
        TryDisposition::Continued,
        "a different wording",
    );
    let after = tries(&mut vault, task);
    assert_eq!(of_kind(&after, attempt, TryDisposition::Continued).len(), 1);
    assert_eq!(
        of_kind(&after, attempt, TryDisposition::Continued)[0].reason,
        "the work goes on"
    );
    assert_eq!(
        disposed_facts(&mut vault, task).len(),
        1,
        "a continuation is not written twice"
    );
    assert_eq!(seen(&mut vault, task).state, TaskState::Taken);

    let receipt = dispose(
        &mut vault,
        task,
        attempt,
        TryDisposition::RowReceipt,
        "row landed",
    );
    assert_eq!(receipt.state, TaskState::Taken);
    dispose(
        &mut vault,
        task,
        attempt,
        TryDisposition::RowReceipt,
        "row landed",
    );
    let once = tries(&mut vault, task);
    assert_eq!(of_kind(&once, attempt, TryDisposition::RowReceipt).len(), 1);
    assert_eq!(
        disposed_facts(&mut vault, task).len(),
        2,
        "the same receipt is not written twice"
    );
    assert!(once.tries[0].ended.is_none());

    let second = dispose(
        &mut vault,
        task,
        attempt,
        TryDisposition::RowReceipt,
        "row amended",
    );
    assert_eq!(second.state, TaskState::Taken);
    dispose(
        &mut vault,
        task,
        attempt,
        TryDisposition::RowReceipt,
        "row amended",
    );
    let both = tries(&mut vault, task);
    let mut reasons: Vec<_> = of_kind(&both, attempt, TryDisposition::RowReceipt)
        .into_iter()
        .map(|one| one.reason.clone())
        .collect();
    reasons.sort();
    assert_eq!(reasons, ["row amended", "row landed"]);
    assert_ordered(&both);
    assert!(
        both.tries[0].ended.is_none(),
        "a receipt does not end the open try"
    );
    assert_eq!(both.state, TaskState::Taken);
    let held = seen(&mut vault, task);
    assert_eq!((held.holder, held.attempt), (Some(one.id), Some(attempt)));
    assert_eq!(disposed_facts(&mut vault, task).len(), 3);
    assert!(given_back(&mut vault, task, attempt).is_empty());
}

#[test]
fn a_late_refused_start_of_an_earlier_try_does_not_release_the_open_one() {
    let mut vault = installed();
    let first = seat(&mut vault, "Seat 1");
    let second = seat(&mut vault, "Seat 2");
    let task = open_task(&mut vault, "sift the compost");
    let earlier = take(&mut vault, &first, task);
    let back: Moved = vault.done_by(
        Some(first.key),
        verbs::GIVE_BACK,
        &NoteArgs {
            task,
            text: "no time this week".into(),
            attempt: None,
        },
        project(),
    );
    assert_eq!(back.state, TaskState::Open);
    let live = take(&mut vault, &second, task);
    let held = seen(&mut vault, task);
    assert_eq!(held.state, TaskState::Taken);
    assert_eq!((held.holder, held.attempt), (Some(second.id), Some(live)));

    let late = dispose(
        &mut vault,
        task,
        earlier,
        TryDisposition::RefusedStart,
        "no model started",
    );
    assert_eq!(
        late.state,
        TaskState::Taken,
        "a late refusal does not answer as a release"
    );
    assert!(late.ordered.is_empty());
    let now = seen(&mut vault, task);
    assert_eq!(now.state, TaskState::Taken);
    assert_eq!((now.holder, now.attempt), (Some(second.id), Some(live)));
    let read = tries(&mut vault, task);
    assert_eq!(
        of_kind(&read, earlier, TryDisposition::RefusedStart).len(),
        1
    );
    assert!(of_kind(&read, live, TryDisposition::RefusedStart).is_empty());
    assert_eq!(read.tries.len(), 2);
    let ended = read
        .tries
        .iter()
        .find(|one| one.attempt == earlier)
        .expect("try A is listed");
    let end = ended
        .ended
        .as_ref()
        .expect("try A already ended when it was given back");
    assert_eq!(
        (end.how, end.text.as_str()),
        (TryEnd::GivenBack, "no time this week")
    );
    let open = read
        .tries
        .iter()
        .find(|one| one.attempt == live)
        .expect("try B is listed");
    assert!(open.ended.is_none(), "try B stays open");
    assert_ordered(&read);
    let backs = given_back(&mut vault, task, earlier);
    assert_eq!(backs.len(), 1, "the late refusal writes no give-back");
    assert!(given_back(&mut vault, task, live).is_empty());

    let replay = dispose(
        &mut vault,
        task,
        earlier,
        TryDisposition::RefusedStart,
        "no model started",
    );
    assert_eq!(replay.state, TaskState::Taken);
    let again = tries(&mut vault, task);
    assert_eq!(
        of_kind(&again, earlier, TryDisposition::RefusedStart).len(),
        1
    );
    let still = seen(&mut vault, task);
    assert_eq!(still.state, TaskState::Taken);
    assert_eq!((still.holder, still.attempt), (Some(second.id), Some(live)));
    let open = tries(&mut vault, task)
        .tries
        .into_iter()
        .any(|one| one.attempt == live && one.ended.is_none());
    assert!(open, "try B stays open after the replay");
    assert_eq!(disposed_facts(&mut vault, task).len(), 1);
    assert_eq!(given_back(&mut vault, task, earlier).len(), 1);
}

#[test]
fn an_unknown_try_a_blank_reason_and_a_caller_without_the_power_are_refused() {
    let mut vault = installed();
    let one = seat(&mut vault, "Seat 1");
    let task = open_task(&mut vault, "plant the leeks");
    let attempt = take(&mut vault, &one, task);
    let before = seen(&mut vault, task);
    let facts_before = disposed_facts(&mut vault, task).len();

    let unknown = Id::of(Purpose::new("tasks.tests.dispositions"), &[b"no such try"]);
    let missing = SteerArgs::DisposeTry {
        task,
        attempt: unknown,
        kind: TryDisposition::RefusedStart,
        reason: "not a try".into(),
    };
    let closed = refused(vault.owner_answer(verbs::STEER, &missing, project()));
    assert_eq!(closed.word, words::CLOSED_TRY);
    assert_eq!(disposed_facts(&mut vault, task).len(), facts_before);

    for blank in ["", "  \t"] {
        let args = SteerArgs::DisposeTry {
            task,
            attempt,
            kind: TryDisposition::Continued,
            reason: blank.into(),
        };
        let refusal = refused(vault.owner_answer(verbs::STEER, &args, project()));
        assert_eq!(refusal.word, words::INPUT_UNREADABLE, "{blank:?}");
    }
    assert_eq!(disposed_facts(&mut vault, task).len(), facts_before);

    let args = SteerArgs::DisposeTry {
        task,
        attempt,
        kind: TryDisposition::RowReceipt,
        reason: "a member does not steer".into(),
    };
    let denied = refused(vault.call_as(&one.key, verbs::STEER, &args, project()));
    assert_eq!(denied.word, core_grant::words::MISSING_POWER);
    assert_eq!(disposed_facts(&mut vault, task).len(), facts_before);
    let after = seen(&mut vault, task);
    assert_eq!(after.state, before.state);
    assert_eq!(
        (after.holder, after.attempt),
        (before.holder, before.attempt)
    );
    assert!(tries(&mut vault, task).dispositions.is_empty());
}
