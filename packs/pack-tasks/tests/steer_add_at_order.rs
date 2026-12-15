//! AddAt must realize the requested position in a ready read, or write no task rows.
use core_gate::types::{CallAnswer, CallId};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::memory::entity_id;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Row, RowKey};
use pack_tasks::forms::{
    Brief, BriefRef, BriefSeen, ListArgs, Placing, SteerArgs, SteerRow, Steered, TaskState,
    TasksSeen,
};
use pack_tasks::{body, declaration, kinds, purposes, verbs, words};
use proofs_host::{Build, Vault, decode, done, frame, refused};

fn project() -> Place {
    Place::whole_world(Id::of(Purpose::new("tasks.tests"), &[b"project"]))
}

fn installed() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    vault.install(&declaration());
    vault
}

fn row(line: &str) -> SteerRow {
    SteerRow {
        line: line.into(),
        brief: Brief::default(),
        waits_on: Vec::new(),
        open_to_take: true,
    }
}

fn add_at(to: Placing) -> SteerArgs {
    SteerArgs::AddAt { row: row("B"), to }
}

fn steer(vault: &mut Vault, args: SteerArgs) -> Steered {
    vault.owner(verbs::STEER, &args, project())
}

fn ready(vault: &mut Vault) -> Vec<Id> {
    let args = ListArgs {
        ready_only: true,
        count: 512,
        ..ListArgs::default()
    };
    let list: TasksSeen = vault.owner(verbs::LIST, &args, project());
    assert!(!list.more);
    assert_eq!(list.unreadable, 0);
    list.tasks.into_iter().map(|(_, task)| task.task).collect()
}

// Compare the stored tasks (including priority and edit count) and their facts, not
// just the visible order: a stray non-ready task would not appear in a ready read.
fn task_rows(vault: &mut Vault) -> Vec<(RowKey, Row)> {
    let rows = vault.stored_rows();
    vault.reopen();
    rows.into_iter()
        .filter(|(_, row)| row.kind.as_str().starts_with("tasks."))
        .collect()
}

fn assert_refused(vault: &mut Vault, call: impl FnOnce(&mut Vault) -> CallAnswer) {
    let before = task_rows(vault);
    assert!(before.iter().any(|(_, row)| row.kind == kinds::TASK));
    assert_eq!(refused(call(vault)).word, words::INPUT_UNREADABLE);
    assert!(
        task_rows(vault) == before,
        "refusal changed stored task rows"
    );
}

// Give 255 unnumbered tasks their numbers in one Order, not 255 walks of the table.
fn numbered(vault: &mut Vault) -> Vec<Id> {
    let mut ids: Vec<_> = (1..=u8::MAX)
        .map(|n| steer(vault, SteerArgs::Add(row(&format!("row {n}")))).task)
        .collect();
    ids.sort_unstable();
    let order = SteerArgs::Order {
        task: ids[0],
        to: Placing::First,
    };
    let expected: Vec<_> = ids
        .iter()
        .zip(1..=u8::MAX)
        .map(|(&id, n)| (id, Some(n)))
        .collect();
    assert_eq!(steer(vault, order).ordered, expected);
    ids
}

// The Owner differs between vaults. Choose explicit Gate calls by the task ids
// they will make, so both sides of the tie are exercised on every run.
fn calls_by_task(owner: Id) -> [(Id, CallId); 5] {
    let mut calls = [0u8, 1, 2, 3, 4].map(|n| {
        let call = CallId::of(&[b"tail", &[n]]);
        let origin = Id::of(
            purposes::TASK,
            &[&call.0.to_stored(), &owner.to_stored(), b"task"],
        );
        (entity_id(&kinds::TASK, &origin.to_stored()).0, call)
    });
    calls.sort_unstable_by_key(|&(task, _)| task);
    calls
}

fn named(vault: &mut Vault, call: CallId, args: SteerArgs) -> CallAnswer {
    let input = frame(postcard::to_allocvec(&args).unwrap());
    vault
        .host()
        .call_with_this_machines_key(call, verbs::STEER, input, project())
        .expect("the vault holds the Owner's key")
}

fn tail(placing: fn(Id) -> Placing) {
    let mut vault = installed();
    let mut ids = numbered(&mut vault);
    let [low, left, (anchor, call), right, high] = calls_by_task(vault.owner_person().into());
    let answer = named(&mut vault, call, SteerArgs::Add(row("A")));
    let added: Steered = decode(&done(answer, &verbs::STEER).0);
    assert_eq!(added.task, anchor);
    let brief: BriefSeen = vault.owner(
        verbs::BRIEF,
        &BriefRef {
            task: anchor,
            revision: 0,
        },
        project(),
    );
    assert_eq!(brief.priority, None);
    ids.push(anchor);
    assert_eq!(ready(&mut vault), ids);

    let to = placing(anchor);
    let (wrong, valid, farther, index) = match to {
        Placing::Before(_) => (right, left, low, 255),
        Placing::After(_) | Placing::Last => (left, right, high, 256),
        Placing::First => unreachable!(),
    };
    assert_refused(&mut vault, |v| named(v, wrong.1, add_at(to)));
    assert_eq!(ready(&mut vault), ids);
    let answer = named(&mut vault, valid.1, add_at(to));
    let added: Steered = decode(&done(answer, &verbs::STEER).0);
    assert_eq!(added.task, valid.0);
    assert_eq!(added.ordered, [(valid.0, None)]);
    ids.insert(index, added.task);
    assert_eq!(ready(&mut vault), ids);

    // Now the correct side alone isn't enough: the last insertion would intervene.
    if to != Placing::Last {
        assert_refused(&mut vault, |v| named(v, farther.1, add_at(to)));
    }
}

#[test]
fn unnumbered_tail_requires_exact_adjacency_or_last() {
    tail(Placing::Before);
    tail(Placing::After);
    tail(|_| Placing::Last);
}

#[test]
fn first_and_before_the_first_still_work_at_256() {
    for placing in [Placing::Before as fn(Id) -> Placing, |_| Placing::First] {
        let mut vault = installed();
        let ids = numbered(&mut vault);
        let anchor = steer(&mut vault, SteerArgs::Add(row("A"))).task;
        let before = ready(&mut vault);
        assert_eq!(before.len(), 256);
        assert_eq!(before[255], anchor);
        let added = steer(&mut vault, add_at(placing(ids[0])));
        let after = ready(&mut vault);
        assert_eq!(after.len(), 257);
        assert_eq!(&after[..2], &[added.task, ids[0]]);
    }
}

#[test]
fn missing_and_completed_anchors_leave_no_writes() {
    let mut vault = installed();
    let active = steer(&mut vault, SteerArgs::Add(row("active"))).task;
    let task = steer(&mut vault, SteerArgs::Add(row("closed"))).task;
    let close = SteerArgs::Close {
        task,
        reason: "done".into(),
    };
    assert_eq!(steer(&mut vault, close).state, TaskState::Done);
    let missing = Id::of(Purpose::new("tasks.tests"), &[b"missing"]);
    for to in [Placing::Before(missing), Placing::After(task)] {
        assert_refused(&mut vault, |v| {
            v.owner_answer(verbs::STEER, &add_at(to), project())
        });
    }
    assert_eq!(ready(&mut vault), [active]);
}
