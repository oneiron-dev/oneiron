//! Admission and history through a real installed pack, including a standing 0.4 vault.

use core_gate::types::{CallAnswer, ReceiptEnd};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::View;
use core_pack_api::{
    ActContext, ActInput, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint,
    Pin, Version,
};
use pack_tasks::forms::*;
use pack_tasks::{body, declaration, jobs, kinds, purposes, verbs, words};
use proofs_host::{Build, LetIn, Vault, decode, done, refused};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

fn project() -> Place {
    Place::whole_world(Id::of(Purpose::new("tasks.tests.pause"), &[b"project"]))
}

fn installed() -> Vault {
    let mut v = Vault::open(Build::default().with_pack(declaration(), body()));
    v.install(&declaration());
    v
}

fn create(v: &mut Vault, open: bool, assignee: Option<Id>) -> Id {
    let args = CreateArgs {
        open_to_take: Some(open),
        assignee,
        ..CreateArgs::line("Mend the fence")
    };
    let made: Created = v.owner(verbs::CREATE, &args, project());
    made.task
}

fn get(v: &mut Vault, task: Id) -> TaskSeen {
    v.owner(verbs::GET, &TaskRef { task }, project())
}

fn tries(v: &mut Vault, task: Id) -> TriesSeen {
    v.owner(verbs::TRIES, &TaskRef { task }, project())
}

fn brief(v: &mut Vault, task: Id, revision: u32) -> BriefSeen {
    v.owner(verbs::BRIEF, &BriefRef { task, revision }, project())
}

fn snapshot(v: &mut Vault, task: Id) -> (TaskSeen, TriesSeen, Revised) {
    let current = v.owner(verbs::REVISE, &ReviseArgs::of(task), project());
    (get(v, task), tries(v, task), current)
}

fn take(v: &mut Vault, who: &LetIn, task: Id) -> Id {
    let moved: Moved = v.done_by(Some(who.key), verbs::TAKE, &TaskRef { task }, project());
    assert_eq!((moved.task, moved.state), (task, TaskState::Taken));
    moved.attempt.unwrap()
}

fn request(task: Id, attempt: Id) -> PauseArgs {
    PauseArgs {
        task,
        attempt,
        reason: " waiting for parts ".into(),
        head: "abcdef01".repeat(5),
        session: " unit ".into(),
        session_id: "bench 2".into(),
        via: "kit/pause".into(),
        hand_in_seq: None,
    }
}

fn applied<T: DeserializeOwned>(call: CallAnswer, verb: Name) -> T {
    let (output, receipt) = done(call, &verb);
    assert_eq!(receipt.end, ReceiptEnd::Applied);
    decode(&output)
}

fn pause(v: &mut Vault, who: &LetIn, args: &PauseArgs, state: TaskState) -> Id {
    let moved: Moved = applied(
        v.call_as(&who.key, verbs::PAUSE, args, project()),
        verbs::PAUSE,
    );
    assert_eq!(
        moved,
        Moved {
            task: args.task,
            state,
            attempt: Some(args.attempt)
        }
    );
    let at = Moment(v.now());
    let by = who.person.into();
    let fact = Fact::Paused {
        by,
        attempt: args.attempt,
        reason: args.reason.clone(),
        head: args.head.clone(),
        session: args.session.clone(),
        session_id: args.session_id.clone(),
        via: args.via.clone(),
    };
    let id = fact_id(args.task, &fact);
    let history = tries(v, args.task);
    assert_eq!(
        history.pauses.last(),
        Some(&PauseSeen {
            id,
            task: args.task,
            attempt: args.attempt,
            by,
            at,
            reason: args.reason.clone(),
            head: args.head.clone(),
            session: args.session.clone(),
            session_id: args.session_id.clone(),
            via: args.via.clone(),
            resumes: None
        })
    );
    id
}

fn fact_id(task: Id, fact: &Fact) -> Id {
    Id::of(
        purposes::FACT,
        &[&task.to_stored(), &postcard::to_allocvec(fact).unwrap()],
    )
}

fn steer(v: &mut Vault, args: SteerArgs, task: Id, state: TaskState) {
    let reply: Steered = applied(v.owner_answer(verbs::STEER, &args, project()), verbs::STEER);
    assert_eq!(
        reply,
        Steered {
            task,
            state,
            ordered: vec![]
        }
    );
}

fn denied(call: CallAnswer, word: Name) {
    assert_eq!(refused(call).word, word);
}

#[test]
fn holder_pause_and_operator_resume() {
    let mut v = installed();
    let owner = v.owner_person().into();
    let one = v.let_in("One", Some(project()));
    let two = v.let_in("Two", Some(project()));
    let task = create(&mut v, true, None);
    let first = take(&mut v, &one, task);
    let start = Moment(v.now());
    let args = request(task, first);
    let id = pause(&mut v, &one, &args, TaskState::Open);
    v.reopen();
    let (seen, history, revision) = snapshot(&mut v, task);
    assert_eq!(
        (seen.state, seen.holder, seen.attempt, seen.assignee),
        (TaskState::Open, None, None, None)
    );
    assert!(seen.ready && !seen.open_to_take && seen.result.is_none());
    assert_eq!((revision.edits, revision.revision), (1, 1));
    let ready: TasksSeen = v.owner(
        verbs::LIST,
        &ListArgs {
            ready_only: true,
            ..Default::default()
        },
        project(),
    );
    assert!(ready.tasks.is_empty());
    let tree: TasksSeen = v.owner(verbs::TREE, &TreeArgs::default(), project());
    assert_eq!(tree.tasks[0].1.task, task);
    assert!(!tree.tasks[0].1.open_to_take);
    assert!(history.results.is_empty() && history.dispositions.is_empty());
    assert_eq!(history.pauses.len(), 1);
    let original = &history.pauses[0];
    assert_eq!(original.id, id);
    assert_eq!(
        history.tries,
        [TrySeen {
            attempt: first,
            number: 1,
            by: one.person.into(),
            at: start,
            ended: Some(TryEnded {
                how: TryEnd::GivenBack,
                at: Some(original.at),
                text: args.reason.clone()
            })
        }]
    );
    let resume = SteerArgs::Resume { task, pause: id };
    denied(
        v.call_as(&two.key, verbs::TAKE, &TaskRef { task }, project()),
        words::NOT_IN_THAT_STATE,
    );
    denied(
        v.call_as(&one.key, verbs::STEER, &resume, project()),
        core_grant::words::MISSING_POWER,
    );
    steer(&mut v, resume, task, TaskState::Open);
    let resumed = PauseSeen {
        id: fact_id(
            task,
            &Fact::Resumed {
                by: owner,
                pause: id,
            },
        ),
        by: owner,
        at: Moment(v.now()),
        resumes: Some(id),
        ..original.clone()
    };
    let (seen, after, revision) = snapshot(&mut v, task);
    assert!(seen.open_to_take && seen.holder.is_none());
    assert_eq!((revision.edits, revision.revision), (2, 1));
    assert_eq!(after.pauses, [original.clone(), resumed]);
    assert_eq!(after.tries, history.tries);
    let second = take(&mut v, &two, task);
    assert_ne!(first, second);
    let now = tries(&mut v, task);
    assert_eq!(now.pauses, after.pauses);
    assert_eq!(now.tries.len(), 2);
    assert_eq!(now.tries[0], history.tries[0]);
    let next = &now.tries[1];
    assert_eq!(
        (next.number, next.attempt, next.by, &next.ended),
        (2, second, two.person.into(), &None)
    );
    let reports: Vec<_> = v
        .stored_rows()
        .into_iter()
        .filter(|(key, _)| key.table == kinds::REPORT)
        .map(|(_, row)| row.read_in_form::<ReportRow>().unwrap())
        .collect();
    assert_eq!(
        reports,
        [ReportRow {
            task,
            attempt: Some(first),
            by: one.person.into(),
            kind: ReportKind::GivenBack,
            text: args.reason,
            on: vec![]
        }]
    );
}

#[test]
fn pause_guards_and_replays() {
    let mut v = installed();
    let one = v.let_in("One", Some(project()));
    let two = v.let_in("Two", Some(project()));
    let task = create(&mut v, true, None);
    let first = take(&mut v, &one, task);
    let args = request(task, first);
    let before = snapshot(&mut v, task);
    denied(
        v.owner_answer(verbs::PAUSE, &args, project()),
        words::NOT_HOLDER,
    );
    denied(
        v.call_as(&two.key, verbs::PAUSE, &args, project()),
        words::NOT_HOLDER,
    );
    let wrong = PauseArgs {
        attempt: task,
        ..args.clone()
    };
    denied(
        v.call_as(&one.key, verbs::PAUSE, &wrong, project()),
        words::CLOSED_TRY,
    );
    for bad in [
        PauseArgs {
            head: "A".repeat(40),
            ..args.clone()
        },
        PauseArgs {
            head: "a".repeat(63),
            ..args.clone()
        },
        PauseArgs {
            reason: "   ".into(),
            ..args.clone()
        },
        PauseArgs {
            session: "a\nb".into(),
            ..args.clone()
        },
        PauseArgs {
            session_id: "".into(),
            ..args.clone()
        },
        PauseArgs {
            via: "other".into(),
            ..args.clone()
        },
        PauseArgs {
            hand_in_seq: Some(0),
            ..args.clone()
        },
    ] {
        denied(
            v.call_as(&one.key, verbs::PAUSE, &bad, project()),
            words::INPUT_UNREADABLE,
        );
    }
    let too_large = PauseArgs {
        session: "á".repeat(513),
        ..args.clone()
    };
    denied(
        v.call_as(&one.key, verbs::PAUSE, &too_large, project()),
        words::INPUT_TOO_LARGE,
    );
    let bytes = postcard::to_allocvec(&args).unwrap();
    for payload in [
        bytes[..bytes.len() - 1].to_vec(),
        [bytes.as_slice(), &[0]].concat(),
    ] {
        let frame = ActInput {
            args: payload,
            ..Default::default()
        };
        denied(
            v.call(Some(one.key), verbs::PAUSE, frame, project()),
            words::INPUT_UNREADABLE,
        );
    }
    assert_eq!(snapshot(&mut v, task), before);
    let disposed = SteerArgs::DisposeTry {
        task,
        attempt: first,
        kind: TryDisposition::Continued,
        reason: "started".into(),
    };
    steer(&mut v, disposed, task, TaskState::Taken);
    let wait = WaitArgs {
        task,
        on: vec![two.person.into()],
    };
    let blocked: Moved = v.done_by(Some(one.key), verbs::WAIT, &wait, project());
    assert_eq!(blocked.state, TaskState::Blocked);
    let id = pause(&mut v, &one, &args, TaskState::Open);
    let paused = snapshot(&mut v, task);
    assert_eq!(paused.1.dispositions.len(), 1);
    assert!(!paused.0.open_to_take);
    denied(
        v.call_as(&one.key, verbs::PAUSE, &args, project()),
        words::NOT_IN_THAT_STATE,
    );
    let revise = ReviseArgs {
        open_to_take: Some(true),
        line: Some("changed".into()),
        ..ReviseArgs::of(task)
    };
    denied(
        v.owner_answer(verbs::REVISE, &revise, project()),
        words::NOT_IN_THAT_STATE,
    );
    denied(
        v.call_as(&one.key, verbs::REVISE, &revise, project()),
        words::NOT_OWNER,
    );
    let stale = ReviseArgs {
        expected: Some(before.2.edits),
        ..revise
    };
    denied(
        v.owner_answer(verbs::REVISE, &stale, project()),
        words::NOT_IN_THAT_STATE,
    );
    let change = SteerArgs::Change(SteerChange {
        task,
        open_to_take: Some(true),
        line: None,
        objective: None,
        done_means: None,
        waits_on: None,
    });
    denied(
        v.owner_answer(verbs::STEER, &change, project()),
        words::NOT_IN_THAT_STATE,
    );
    assert_eq!(snapshot(&mut v, task), paused);
    let resume = SteerArgs::Resume { task, pause: id };
    steer(&mut v, resume.clone(), task, TaskState::Open);
    let resumed = snapshot(&mut v, task);
    denied(
        v.owner_answer(verbs::STEER, &resume, project()),
        words::NOT_IN_THAT_STATE,
    );
    assert_eq!(snapshot(&mut v, task), resumed);
    let second = take(&mut v, &one, task);
    let taken = snapshot(&mut v, task);
    denied(
        v.call_as(&one.key, verbs::PAUSE, &args, project()),
        words::CLOSED_TRY,
    );
    denied(
        v.owner_answer(verbs::STEER, &resume, project()),
        words::NOT_IN_THAT_STATE,
    );
    assert_eq!(snapshot(&mut v, task), taken);
    let later = PauseArgs {
        attempt: second,
        head: "0".repeat(64),
        ..args
    };
    let fresh = pause(&mut v, &one, &later, TaskState::Open);
    assert_ne!(fresh, id);
    let again = snapshot(&mut v, task);
    assert_eq!(again.1.pauses.len(), 3);
    assert_eq!(again.1.dispositions, paused.1.dispositions);
    denied(
        v.owner_answer(verbs::STEER, &resume, project()),
        words::MOVED_SINCE_READ,
    );
    assert_eq!(snapshot(&mut v, task), again);
    steer(
        &mut v,
        SteerArgs::Close {
            task,
            reason: "shelve".into(),
        },
        task,
        TaskState::Done,
    );
    steer(
        &mut v,
        SteerArgs::Reopen {
            task,
            left: "continue".into(),
        },
        task,
        TaskState::Open,
    );
    denied(
        v.call_as(&two.key, verbs::TAKE, &TaskRef { task }, project()),
        words::NOT_IN_THAT_STATE,
    );
    steer(
        &mut v,
        SteerArgs::Resume { task, pause: fresh },
        task,
        TaskState::Open,
    );
    assert!(get(&mut v, task).open_to_take);
}

#[test]
fn paused_assignment_cannot_be_taken() {
    let mut v = installed();
    let one = v.let_in("One", Some(project()));
    let two = v.let_in("Two", Some(project()));
    let assignee = Some(one.person.into());
    let task = create(&mut v, true, assignee);
    let other = create(&mut v, true, None);
    let accepted: Moved = v.done_by(Some(one.key), verbs::ACCEPT, &TaskRef { task }, project());
    let id = pause(
        &mut v,
        &one,
        &request(task, accepted.attempt.unwrap()),
        TaskState::Assigned,
    );
    let before = snapshot(&mut v, task);
    assert_eq!(
        (before.0.state, before.0.assignee, before.0.holder),
        (TaskState::Assigned, assignee, None)
    );
    assert!(!before.0.open_to_take);
    for verb in [verbs::TAKE, verbs::ACCEPT] {
        denied(
            v.call_as(&one.key, verb, &TaskRef { task }, project()),
            words::NOT_IN_THAT_STATE,
        );
    }
    let give = AssignArgs {
        task,
        to: two.person.into(),
    };
    for verb in [verbs::ASSIGN, verbs::REASSIGN] {
        denied(
            v.owner_answer(verb, &give, project()),
            words::NOT_IN_THAT_STATE,
        );
    }
    let dispatch = DispatchArgs {
        gives: vec![
            AssignArgs {
                task: other,
                ..give
            },
            give,
        ],
    };
    denied(
        v.owner_answer(verbs::DISPATCH, &dispatch, project()),
        words::NOT_IN_THAT_STATE,
    );
    assert_eq!(get(&mut v, other).assignee, None);
    assert_eq!(snapshot(&mut v, task), before);
    steer(
        &mut v,
        SteerArgs::Resume { task, pause: id },
        task,
        TaskState::Assigned,
    );
    denied(
        v.call_as(&two.key, verbs::TAKE, &TaskRef { task }, project()),
        words::NOT_ASSIGNEE,
    );
    let next = take(&mut v, &one, task);
    assert_ne!(Some(next), accepted.attempt);
    assert_eq!(get(&mut v, task).holder, assignee);

    let task = create(&mut v, false, assignee);
    let resume = SteerArgs::Resume { task, pause: id };
    denied(
        v.owner_answer(verbs::STEER, &resume, project()),
        words::NOT_IN_THAT_STATE,
    );
    let named: Moved = v.done_by(Some(one.key), verbs::ACCEPT, &TaskRef { task }, project());
    let closed = snapshot(&mut v, task);
    assert_eq!(closed.0.holder, assignee);
    let args = request(task, named.attempt.unwrap());
    denied(
        v.call_as(&one.key, verbs::PAUSE, &args, project()),
        words::NOT_IN_THAT_STATE,
    );
    assert_eq!(snapshot(&mut v, task), closed);

    let task = create(&mut v, true, None);
    let own: Moved = v.owner(verbs::TAKE, &TaskRef { task }, project());
    let args = request(task, own.attempt.unwrap());
    let paused: Moved = applied(v.owner_answer(verbs::PAUSE, &args, project()), verbs::PAUSE);
    assert_eq!(paused.state, TaskState::Assigned);
    let owner = v.owner_person().into();
    assert_eq!(get(&mut v, task).assignee, Some(owner));
    denied(
        v.owner_answer(verbs::TAKE, &TaskRef { task }, project()),
        words::NOT_IN_THAT_STATE,
    );
}

fn answer(task: Id, default: &str, answer: &str) -> SteerArgs {
    SteerArgs::CloseWithDone {
        task,
        reason: format!("answered: {answer}"),
        done_means: vec![default.into(), answer.into()],
    }
}

fn real_ask(v: &mut Vault, person: Id) -> Id {
    let option = |id: &str| AskOption {
        id: id.into(),
        then: format!("choose {id}"),
    };
    let spec = AskSpec {
        what: "Which way?".into(),
        options: vec![option("left"), option("right")],
        rec: None,
        who: vec![person],
        need: 0,
        decide: Some(Decide::First),
        until: Some(Moment(v.now() + 3_600_000)),
        default: DefaultBranch::Hold,
        consult: false,
        about: None,
    };
    let asked: Asked = v.owner(verbs::ASK, &AskArgs { task: None, spec }, project());
    asked.ask
}

#[test]
fn close_with_done_is_atomic() {
    let mut v = installed();
    let owner = v.owner_person().into();
    let maker = v.let_in("Maker", Some(project()));
    let first = Brief {
        objective: "Which way should we turn?".into(),
        intent: "question marker".into(),
        done_means: vec!["left".into(), String::new()],
        ..Default::default()
    };
    let args = CreateArgs {
        brief: first.clone(),
        open_to_take: Some(false),
        ..CreateArgs::line("Directions")
    };
    let made: Created = v.done_by(Some(maker.key), verbs::CREATE, &args, project());
    let task = made.task;
    let before = get(&mut v, task);
    let past = tries(&mut v, task);
    let close = answer(task, "left", "right");
    denied(
        v.call_as(&maker.key, verbs::STEER, &close, project()),
        core_grant::words::MISSING_POWER,
    );
    for (bad, word) in [
        (answer(task, "up", "right"), words::MOVED_SINCE_READ),
        (
            answer(task, "left", &"a".repeat(16_370)),
            words::INPUT_TOO_LARGE,
        ),
        (answer(task, "left", "  "), words::INPUT_UNREADABLE),
        (
            SteerArgs::CloseWithDone {
                task,
                reason: "not this answer".into(),
                done_means: vec!["left".into(), "right".into()],
            },
            words::INPUT_UNREADABLE,
        ),
    ] {
        denied(v.owner_answer(verbs::STEER, &bad, project()), word);
        assert_eq!(get(&mut v, task), before);
        assert_eq!(tries(&mut v, task), past);
        assert_eq!(brief(&mut v, task, 0).newest, 1);
    }
    steer(&mut v, close.clone(), task, TaskState::Done);
    let at = Moment(v.now());
    let mut second = first.clone();
    second.done_means[1] = "right".into();
    let seen = get(&mut v, task);
    assert_eq!(seen.state, TaskState::Done);
    assert_eq!(seen.owner, Some(maker.person.into()));
    assert_eq!(seen.line, before.line);
    assert!(!seen.open_to_take);
    assert_eq!(seen.brief, Some(second.clone()));
    let old = brief(&mut v, task, 1);
    assert_eq!((old.revision, old.newest, old.brief), (1, 2, first));
    assert_eq!(brief(&mut v, task, 2).brief, second);
    assert_eq!(
        seen.result,
        Some(ResultSeen {
            outcome: Outcome::Done,
            text: "answered: right".into(),
            by: owner,
            attempt: None,
            behind: None,
            judged: None
        })
    );
    let history = tries(&mut v, task);
    assert!(history.tries.is_empty());
    assert_eq!(history.results.len(), 1);
    let result = &history.results[0];
    assert!(result.closes);
    assert_eq!(
        (result.by, result.at, result.attempt, result.outcome),
        (owner, at, None, Outcome::Done)
    );
    assert_eq!(result.text, "answered: right");
    denied(
        v.owner_answer(verbs::STEER, &close, project()),
        words::NOT_IN_THAT_STATE,
    );
    assert_eq!(tries(&mut v, task), history);
    steer(
        &mut v,
        SteerArgs::Reopen {
            task,
            left: "check".into(),
        },
        task,
        TaskState::Open,
    );
    let reopened = get(&mut v, task);
    assert_eq!(reopened.brief, Some(second));
    assert!(reopened.result.is_none());
    steer(&mut v, close, task, TaskState::Done);
    assert_eq!(brief(&mut v, task, 0).newest, 2);

    let ask = real_ask(&mut v, maker.person.into());
    denied(
        v.owner_answer(verbs::STEER, &answer(ask, "left", "right"), project()),
        words::NOT_IN_THAT_STATE,
    );
    assert_eq!(get(&mut v, ask).state, TaskState::Asked);
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct PriorHistory {
    task: Id,
    state: TaskState,
    tries: Vec<TrySeen>,
    made_by: Option<Id>,
    made_at: Option<Moment>,
    results: Vec<ResultEntry>,
    declined: Vec<DeclinedReport>,
    dispositions: Vec<TryDispositionSeen>,
}

fn fixture<T: Serialize + DeserializeOwned + std::fmt::Debug + PartialEq>(
    old: impl Serialize,
    expected: T,
) {
    let bytes = postcard::to_allocvec(&old).unwrap();
    assert_eq!(decode::<T>(&bytes), expected);
    assert_eq!(postcard::to_allocvec(&expected).unwrap(), bytes);
}

fn old_tags(task: Id, attempt: Id, by: Id) {
    fixture(
        (3u8, task, "closed"),
        SteerArgs::Close {
            task,
            reason: "closed".into(),
        },
    );
    let row = SteerRow {
        line: "test".into(),
        brief: Brief::default(),
        waits_on: vec![],
        open_to_take: true,
    };
    fixture(
        (6u8, row.clone(), Placing::First),
        SteerArgs::AddAt {
            row,
            to: Placing::First,
        },
    );
    let kind = TryDisposition::Continued;
    fixture(
        (7u8, task, attempt, kind, "go"),
        SteerArgs::DisposeTry {
            task,
            attempt,
            kind,
            reason: "go".into(),
        },
    );
    fixture(
        (10u8, by, attempt, kind, "go"),
        Fact::TryDisposed {
            by,
            attempt,
            kind,
            reason: "go".into(),
        },
    );
}

/// The prior pin, delegating only the old operations used to make and read this store.
struct Prior(Declaration, pack_tasks::TasksBody);

impl CompiledBody for Prior {
    fn pin(&self) -> Pin {
        self.0.pin()
    }
    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        if name == &verbs::STEER {
            let frame: ActInput = decode(input);
            assert!(matches!(
                decode::<SteerArgs>(&frame.args),
                SteerArgs::DisposeTry { .. }
            ));
        } else {
            assert!(
                [
                    verbs::CREATE,
                    verbs::TAKE,
                    verbs::GET,
                    verbs::TRIES,
                    jobs::TRACKER_TELL
                ]
                .contains(name)
            );
        }
        self.1.call(name, cx, view, input, core)
    }
    fn hook(
        &self,
        hook: &Name,
        cx: &ActContext,
        view: &dyn View,
        point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        self.1.hook(hook, cx, view, point)
    }
}

#[test]
fn old_bytes_and_upgrade() {
    let mut old = declaration();
    old.version = Version::new(0, 4, 0);
    old.verbs.retain(|verb| verb.name != verbs::PAUSE);
    old.kinds.retain(|kind| kind.name != kinds::ENTRY);
    for kind in &mut old.kinds {
        kind.erased_with.retain(|erased| *erased != kinds::ENTRY);
    }
    assert_eq!(
        core_pack_api::base::hex::encode(&old.content_hash().0),
        "2a6d4fc04544236b18507089fa0ee9a3f821f7c42b137174cf5161995fb139a9"
    );
    let mut v = Vault::open(Build::default().with_pack(old.clone(), Prior(old.clone(), body())));
    v.install(&old);
    let one = v.let_in("Builder", Some(project()));
    let task = create(&mut v, true, None);
    let attempt = take(&mut v, &one, task);
    old_tags(task, attempt, v.owner_person().into());
    let disposition = SteerArgs::DisposeTry {
        task,
        attempt,
        kind: TryDisposition::Continued,
        reason: "go".into(),
    };
    steer(&mut v, disposition, task, TaskState::Taken);
    let before = get(&mut v, task);
    let prior: PriorHistory = v.owner(verbs::TRIES, &TaskRef { task }, project());
    assert_eq!(prior.dispositions.len(), 1);
    let full: TriesSeen = decode(&postcard::to_allocvec(&prior).unwrap());
    assert_eq!(full.dispositions, prior.dispositions);
    assert!(full.pauses.is_empty());
    let short = (
        task,
        prior.state,
        &prior.tries,
        prior.made_by,
        prior.made_at,
    );
    let early: TriesSeen = decode(&postcard::to_allocvec(&short).unwrap());
    assert_eq!(early.tries, prior.tries);
    assert!(early.dispositions.is_empty() && early.pauses.is_empty());

    v.build = Build::default().with_pack(declaration(), body());
    v.reopen();
    let frame = ActInput {
        args: declaration().encode(),
        ..Default::default()
    };
    let accept = core_pack::verbs::ACCEPT_UPGRADE;
    done(
        v.owner_frame(accept.clone(), frame, core_vault::log::log_place()),
        &accept,
    );
    assert_eq!(get(&mut v, task), before);
    assert_eq!(tries(&mut v, task), full);
    let id = pause(&mut v, &one, &request(task, attempt), TaskState::Open);
    v.reopen();
    let paused = tries(&mut v, task);
    assert_eq!(paused.dispositions, prior.dispositions);
    let prefix: PriorHistory = v.owner(verbs::TRIES, &TaskRef { task }, project());
    assert_eq!(
        prefix,
        PriorHistory {
            state: TaskState::Open,
            tries: paused.tries,
            ..prior
        }
    );
    denied(
        v.call_as(&one.key, verbs::TAKE, &TaskRef { task }, project()),
        words::NOT_IN_THAT_STATE,
    );
    steer(
        &mut v,
        SteerArgs::Resume { task, pause: id },
        task,
        TaskState::Open,
    );
    assert!(get(&mut v, task).open_to_take);
}
