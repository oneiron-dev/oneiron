//! A try its holder pauses is set aside with where its work stands, and nobody takes the task until that very pause
//! is resumed; a legacy question is closed and answered in one act; and older bytes and vaults read on.

use crate::laboratory::*;
use core_gate::words::NO_SUCH_VERB;
use core_grant::words::MISSING_POWER;
use core_pack_api::Version;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use pack_tasks::forms::*;
use pack_tasks::{body, declaration, kinds, verbs, words};
use proofs_host::models::encode as bytes;
use proofs_host::{Build, LetIn, decode, done, openings::overlaid};

const WRONG_STATE: Name = words::NOT_IN_THAT_STATE;

fn pause_of(task: Id, attempt: Id) -> PauseArgs {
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

fn take_fence(t: &mut Tasks, holder: &LetIn) -> PauseArgs {
    let task = t.create(None, &open("mend the fence"));
    pause_of(task, t.begin(Some(holder), verbs::TAKE, task))
}

fn pause(t: &mut Tasks, by: &LetIn, args: &PauseArgs, state: TaskState) -> Id {
    t.moves_to(Some(by), verbs::PAUSE, args, state);
    let told = t.tries(None, args.task).pauses.pop().unwrap();
    assert_eq!(
        (told.by, told.attempt, told.resumes),
        (who(by), args.attempt, None)
    );
    assert_eq!(told.task, args.task);
    assert_eq!(told.reason, args.reason);
    assert_eq!(told.head, args.head);
    assert_eq!(told.session, args.session);
    assert_eq!(told.session_id, args.session_id);
    assert_eq!(told.via, args.via);
    told.id
}

#[test]
fn holder_pause_and_operator_resume() {
    let (mut t, [one, two]) = Tasks::open().with_members(["One", "Two"]);
    let args = take_fence(&mut t, &one);
    let task = args.task;
    let id = pause(&mut t, &one, &args, TaskState::Open);
    t.v.reopen();
    let seen = t.get(task);
    assert_eq!(
        (seen.state, seen.holder, seen.attempt),
        (TaskState::Open, None, None)
    );
    assert!(!seen.open_to_take && t.ready().is_empty());
    let before = t.tries(None, task);
    let ended = before.tries[0].ended.as_ref().unwrap();
    assert_eq!((ended.how, &ended.text), (TryEnd::GivenBack, &args.reason));
    let resume = SteerArgs::Resume { task, pause: id };
    t.refuses(Some(&two), verbs::TAKE, &of(task), WRONG_STATE);
    t.refuses(Some(&one), verbs::STEER, &resume, MISSING_POWER);
    assert_eq!(t.steer(&resume).state, TaskState::Open);
    let after = t.tries(None, task);
    assert_eq!((after.pauses.len(), after.pauses[1].resumes), (2, Some(id)));
    let second = t.begin(Some(&two), verbs::TAKE, task);
    let now = t.tries(None, task);
    assert_eq!(now.tries[0], before.tries[0]);
    assert_eq!((now.tries[1].number, now.tries[1].attempt), (2, second));
}

#[test]
fn pause_guards_and_replays() {
    let (mut t, [one, two]) = Tasks::open().with_members(["One", "Two"]);
    let args = take_fence(&mut t, &one);
    let task = args.task;
    t.refuses(None, verbs::PAUSE, &args, words::NOT_HOLDER);
    t.refuses(Some(&two), verbs::PAUSE, &args, words::NOT_HOLDER);
    let unreadable = words::INPUT_UNREADABLE;
    type Change = fn(&mut PauseArgs);
    let changes: [(Change, Name); 9] = [
        (|a| a.attempt = a.task, words::CLOSED_TRY),
        (|a| a.head = "A".repeat(40), unreadable.clone()),
        (|a| a.head = "a".repeat(63), unreadable.clone()),
        (|a| a.reason = "   ".into(), unreadable.clone()),
        (|a| a.session = "a\nb".into(), unreadable.clone()),
        (|a| a.session_id.clear(), unreadable.clone()),
        (|a| a.via = "other".into(), unreadable.clone()),
        (|a| a.hand_in_seq = Some(0), unreadable.clone()),
        (|a| a.session = "á".repeat(513), words::INPUT_TOO_LARGE),
    ];
    for (change, word) in changes {
        let mut bad = args.clone();
        change(&mut bad);
        t.refuses(Some(&one), verbs::PAUSE, &bad, word);
    }
    t.refuses(Some(&one), verbs::PAUSE, &(&args, 0u8), unreadable);
    let on = vec![who(&two)];
    t.moved(Some(&one), verbs::WAIT, &WaitArgs { task, on });
    let id = pause(&mut t, &one, &args, TaskState::Open);
    t.refuses(Some(&one), verbs::PAUSE, &args, WRONG_STATE);
    let open_to_take = Some(true);
    let revise = ReviseArgs {
        open_to_take,
        ..ReviseArgs::of(task)
    };
    t.refuses(None, verbs::REVISE, &revise, WRONG_STATE);
    let change = SteerArgs::Change(SteerChange {
        open_to_take,
        ..unchanged(task)
    });
    t.refuses(None, verbs::STEER, &change, WRONG_STATE);
    let resume = |pause| SteerArgs::Resume { task, pause };
    t.refuses(
        None,
        verbs::STEER,
        &resume(args.attempt),
        words::MOVED_SINCE_READ,
    );
    let resume = resume(id);
    t.steer(&resume);
    t.refuses(None, verbs::STEER, &resume, WRONG_STATE);
    let attempt = t.begin(Some(&one), verbs::TAKE, task);
    t.refuses(Some(&one), verbs::PAUSE, &args, words::CLOSED_TRY);
    let next = PauseArgs {
        attempt,
        head: "0".repeat(64),
        ..args
    };
    let fresh = pause(&mut t, &one, &next, TaskState::Open);
    t.refuses(None, verbs::STEER, &resume, words::MOVED_SINCE_READ);
    t.steer(&close(task, "shelve"));
    t.steer(&reopen(task, "go on"));
    t.refuses(Some(&two), verbs::TAKE, &of(task), WRONG_STATE);
    t.steer(&SteerArgs::Resume { task, pause: fresh });
    assert!(t.get(task).open_to_take);
}

#[test]
fn paused_assignment_cannot_be_taken() {
    let (mut t, [one, two]) = Tasks::open().with_members(["One", "Two"]);
    let assigned = |line: &str, open| CreateArgs {
        open_to_take: Some(open),
        ..given(line, &one)
    };
    let task = t.create(None, &assigned("hers", true));
    let other = t.create(None, &open("another"));
    let first = t.begin(Some(&one), verbs::ACCEPT, task);
    let id = pause(&mut t, &one, &pause_of(task, first), TaskState::Assigned);
    for verb in [verbs::TAKE, verbs::ACCEPT] {
        t.refuses(Some(&one), verb, &of(task), WRONG_STATE);
    }
    for verb in [verbs::ASSIGN, verbs::REASSIGN] {
        t.refuses(None, verb, &give(task, &two), WRONG_STATE);
    }
    let gives = vec![give(other, &two), give(task, &two)];
    t.refuses(None, verbs::DISPATCH, &DispatchArgs { gives }, WRONG_STATE);
    assert_eq!(
        t.get(other).assignee,
        None,
        "a dispatch is whole or nothing"
    );
    let resume = SteerArgs::Resume { task, pause: id };
    assert_eq!(t.steer(&resume).state, TaskState::Assigned);
    t.refuses(Some(&two), verbs::TAKE, &of(task), words::NOT_ASSIGNEE);
    assert_ne!(t.begin(Some(&one), verbs::TAKE, task), first);
    let named = t.create(None, &assigned("hers alone", false));
    let attempt = t.begin(Some(&one), verbs::ACCEPT, named);
    let pause = pause_of(named, attempt);
    t.refuses(Some(&one), verbs::PAUSE, &pause, WRONG_STATE);
}

/// The answer to a legacy question is its close: the default it was read with, the answer's words, both or neither.
#[test]
fn close_with_done_is_atomic() {
    let (mut t, [maker]) = Tasks::open().with_members(["Maker"]);
    let mut args = CreateArgs::line("directions");
    args.brief.done_means = vec!["left".into(), String::new()];
    args.open_to_take = Some(false);
    let task = t.create(Some(&maker), &args);
    let close = |task, default: &str, answer: &str| SteerArgs::CloseWithDone {
        task,
        reason: format!("answered: {answer}"),
        done_means: vec![default.into(), answer.into()],
    };
    let right = close(task, "left", "right");
    t.refuses(Some(&maker), verbs::STEER, &right, MISSING_POWER);
    let before = t.stored();
    let mismatch = SteerArgs::CloseWithDone {
        task,
        reason: "not this".into(),
        done_means: vec!["left".into(), "right".into()],
    };
    let too_long = "a".repeat(16_384);
    for (bad, word) in [
        (close(task, "up", "right"), words::MOVED_SINCE_READ),
        (close(task, "left", &too_long), words::INPUT_TOO_LARGE),
        (close(task, "left", "  "), words::INPUT_UNREADABLE),
        (mismatch, words::INPUT_UNREADABLE),
    ] {
        t.refuses(None, verbs::STEER, &bad, word);
    }
    assert_eq!(t.stored(), before);
    assert_eq!(t.steer(&right).state, TaskState::Done);
    let seen = t.get(task);
    assert_eq!(seen.owner, Some(who(&maker)));
    assert_eq!(seen.brief.unwrap().done_means, ["left", "right"]);
    assert_eq!(seen.result.unwrap().text, "answered: right");
    let first: BriefSeen = t.call(None, verbs::BRIEF, &BriefRef { task, revision: 1 });
    assert_eq!((first.newest, &first.brief.done_means[1][..]), (2, ""));
    t.refuses(None, verbs::STEER, &right, WRONG_STATE);
    // Opened again, the same answer closes it with no further revision; a real ask is not closed so.
    t.steer(&reopen(task, "check"));
    t.steer(&right);
    let newest: BriefSeen = t.call(None, verbs::BRIEF, &BriefRef { task, revision: 0 });
    assert_eq!(newest.newest, 2);
    let ask = t.ask(question(&["left"], &[who(&maker)], None, None));
    let answer = close(ask, "left", "right");
    t.refuses(None, verbs::STEER, &answer, WRONG_STATE);
}

/// The body of now under the pin of the pack before it could pause.
#[test]
fn old_bytes_and_upgrade() {
    let mut old = declaration();
    old.version = Version::new(0, 0, 9);
    old.verbs.retain(|verb| verb.name != verbs::PAUSE);
    old.kinds.retain(|kind| kind.name != kinds::ENTRY);
    for kind in &mut old.kinds {
        kind.erased_with.retain(|erased| *erased != kinds::ENTRY);
    }
    let before = overlaid(&old, body(), |_, _, _, _, _, _| None);
    let mut v = proofs_host::Vault::open(Build::default().with_pack(old.clone(), before));
    v.install(&old);
    let mut t = Tasks { v, place: project() };
    let one = t.member("Builder");
    let args = take_fence(&mut t, &one);
    let (task, attempt) = (args.task, args.attempt);
    t.refuses(Some(&one), verbs::PAUSE, &args, NO_SUCH_VERB);
    let before = t.tries(None, task);
    t.v.build = Build::default().with_pack(declaration(), body());
    t.v.reopen();
    let accept = core_pack::verbs::ACCEPT_UPGRADE;
    let upgrade = frame(declaration().encode());
    done(
        t.v.owner_frame(accept.clone(), upgrade, core_vault::log::log_place()),
        &accept,
    );
    assert_eq!(t.tries(None, task), before);
    pause(&mut t, &one, &args, TaskState::Open);
    let short = (
        task,
        before.state,
        &before.tries,
        before.made_by,
        before.made_at,
    );
    let short: TriesSeen = decode(&bytes(&short));
    assert!(short.tries == before.tries && short.pauses.is_empty());

    let row = SteerRow {
        line: "a".into(),
        brief: Brief::default(),
        waits_on: vec![],
        open_to_take: true,
    };
    let to = Placing::First;
    let kind = TryDisposition::Continued;
    let tags = [
        SteerArgs::Add(row.clone()),
        SteerArgs::Change(unchanged(task)),
        SteerArgs::Order { task, to },
        close(task, "go"),
        reopen(task, "go"),
        SteerArgs::Answer {
            ask: task,
            text: "go".into(),
        },
        SteerArgs::AddAt { row, to },
        SteerArgs::DisposeTry {
            task,
            attempt,
            kind,
            reason: "go".into(),
        },
        SteerArgs::Resume {
            task,
            pause: attempt,
        },
        SteerArgs::CloseWithDone {
            task,
            reason: "go".into(),
            done_means: vec!["go".into()],
        },
        SteerArgs::AnswerLegacyQuestion {
            task,
            expected_revision: 2,
            answer: "go".into(),
        },
    ];
    for (tag, act) in tags.iter().enumerate() {
        let encoded = bytes(act);
        assert_eq!(usize::from(encoded[0]), tag);
        assert_eq!(decode::<SteerArgs>(&encoded), *act);
    }
    assert_eq!(bytes(&tags[7]), bytes(&(7u8, task, attempt, kind, "go")));
    assert_eq!(bytes(&tags[10]), bytes(&(10u8, task, 2u32, "go")));
}

/// A list asked for in an earlier form, which ended where a later field begins, is answered as if that field were left
/// out; one that is cut inside a field, or goes on after the last, is no request.
#[test]
fn an_earlier_form_of_a_list_reads_on_and_a_broken_one_does_not() {
    let mut t = Tasks::open();
    let after = t.create(None, &CreateArgs::line("mend the fence"));
    let first = bytes(&ListArgsFirst::default());
    let with_after = ListArgs {
        after: Some(after),
        ready_only: true,
        ..ListArgs::default()
    };
    let whole = bytes(&with_after);
    let mut answered = |raw: &[u8]| {
        let answer = t.v.owner_frame(verbs::LIST, frame(raw.to_vec()), project());
        matches!(answer, core_gate::types::CallAnswer::Done { .. })
    };
    let ends: Vec<_> = (0..=whole.len())
        .filter(|n| answered(&whole[..*n]))
        .collect();
    assert_eq!(ends, [first.len(), whole.len() - 1, whole.len()]);
    assert!(answered(&[&whole[..], &[0, 0]].concat()));
    assert!(!answered(&[&whole[..], &[0; 8]].concat()));
}
