//! A task's run facts accompany its proposal and never change that proposal.

use super::Act;
use crate::forms::*;
use crate::{body, declaration, receipts, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{Holder, Reach};
use core_pack_api::rows::memory::MemoryCalls;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{BlobHash, ByteRange, RowKey, View};
use core_pack_api::run_evidence::{AttemptRef, ProducerFact, TaskFact};
use core_pack_api::{BoundEnvelope, CompiledBody, CoreCalls, InnerCall, PortAnswer, PortCall};
use proofs_host::{Build, LetIn, Vault, done, models::id, openings::overlaid, refused};
use std::{cell::RefCell, sync::mpsc};

struct Recorder<'a> {
    core: &'a dyn CoreCalls,
    facts: RefCell<Vec<ProducerFact>>,
}

impl CoreCalls for Recorder<'_> {
    fn note_run_fact(&self, fact: ProducerFact) {
        self.facts.borrow_mut().push(fact);
        self.core.note_run_fact(fact);
    }

    fn memory(&self) -> &dyn MemoryCalls {
        self.core.memory()
    }
    fn call_verb(&self, verb: &Name, input: &[u8]) -> InnerCall {
        self.core.call_verb(verb, input)
    }
    fn call_port(
        &self,
        port: &PortCall,
        input: &[u8],
        bound: Option<&BoundEnvelope>,
    ) -> PortAnswer {
        self.core.call_port(port, input, bound)
    }
    fn fill_outcome(&self, port: &PortCall) -> Option<PortAnswer> {
        self.core.fill_outcome(port)
    }
    fn stage_blob(&self, bytes: &[u8]) -> Result<BlobHash, Refusal> {
        self.core.stage_blob(bytes)
    }
    fn read_blob(
        &self,
        view: &dyn View,
        key: &RowKey,
        hash: &BlobHash,
        range: ByteRange,
    ) -> Result<Vec<u8>, Refusal> {
        self.core.read_blob(view, key, hash, range)
    }
}

fn mark(task: Id, attempt: Option<AttemptRef>, result: Option<Id>) -> ProducerFact {
    ProducerFact::Task(TaskFact {
        task,
        attempt,
        result,
    })
}

struct Bench {
    v: Vault,
    worker: LetIn,
    place: Place,
    notes: mpsc::Receiver<Vec<ProducerFact>>,
}

impl Bench {
    fn new() -> Self {
        let (send, notes) = mpsc::channel();
        let observed = overlaid(
            &declaration(),
            body(),
            move |body, verb, cx, view, input, core| {
                let recorder = Recorder {
                    core,
                    facts: RefCell::default(),
                };
                let before = Act {
                    body,
                    cx,
                    view,
                    core: &recorder,
                    everywhere: false,
                }
                .proposal(verb, input);
                assert!(recorder.facts.borrow().is_empty());
                let answer = body.call(verb, cx, view, input, &recorder);
                assert_eq!(answer, before, "{verb}: observing changed the proposal");
                send.send(recorder.facts.into_inner()).unwrap();
                Some(answer)
            },
        );
        let mut v = Vault::open(Build::default().with_pack(declaration(), observed));
        v.install(&declaration());
        v.never_ask_for_reversible_work();
        let place = Place::whole_world(id("world"));
        let worker = v.let_in("Worker", Some(place));
        Self {
            v,
            worker,
            place,
            notes,
        }
    }

    #[track_caller]
    fn facts(&self) -> Vec<ProducerFact> {
        let seen = self.notes.try_recv().expect("one proposal");
        assert!(self.notes.try_recv().is_err());
        seen
    }

    fn create(&mut self) -> Id {
        let mut args = CreateArgs::line("review changes");
        args.open_to_take = Some(true);
        args.type_ref = Some(id("type"));
        args.brief.done_means = vec!["first check".into(), "expected output".into()];
        let made: Created = self.v.owner(verbs::CREATE, &args, self.place);
        assert_eq!(self.facts(), [mark(made.task, None, None)]);
        made.task
    }

    fn begin(&mut self, task: Id, verb: Name, generation: u64) -> AttemptRef {
        let moved: Moved =
            self.v
                .done_by(Some(self.worker.key), verb, &TaskRef { task }, self.place);
        let attempt = AttemptRef {
            attempt: moved.attempt.unwrap(),
            generation,
            work: None,
        };
        assert_eq!(self.facts(), [mark(task, Some(attempt), None)]);
        attempt
    }

    fn tries(&mut self, task: Id) -> TriesSeen {
        let seen = self.v.owner(verbs::TRIES, &TaskRef { task }, self.place);
        assert!(self.facts().is_empty());
        seen
    }
}

#[test]
fn dispatch_marks_each_write_and_no_part_of_a_refusal() {
    let mut b = Bench::new();
    let tasks = [b.create(), b.create(), b.create()];
    let gives = tasks.map(|task| AssignArgs {
        task,
        to: b.worker.person.into(),
    });
    let duplicate = DispatchArgs {
        gives: vec![gives[0].clone(), gives[0].clone()],
    };
    let bad = b.v.owner_answer(verbs::DISPATCH, &duplicate, b.place);
    assert_eq!(refused(bad).word, words::INPUT_UNREADABLE);
    assert!(b.facts().is_empty());

    let args = DispatchArgs {
        gives: gives.to_vec(),
    };
    done(
        b.v.owner_answer(verbs::DISPATCH, &args, b.place),
        &verbs::DISPATCH,
    );
    let mut expected = tasks.map(|t| mark(t, None, None));
    let mut actual = b.facts();
    expected.sort();
    actual.sort();
    assert_eq!(actual, expected);

    let task = tasks[1];
    let first = b.begin(task, verbs::ACCEPT, 1);
    let back = NoteArgs {
        attempt: Some(first.attempt),
        ..NoteArgs::new(task, "release")
    };
    let _: Moved =
        b.v.done_by(Some(b.worker.key), verbs::GIVE_BACK, &back, b.place);
    assert_eq!(b.facts(), [mark(task, None, None)]);
    let second = b.begin(task, verbs::ACCEPT, 2);
    for (attempt, kind, reason, live) in [
        (
            first,
            TryDisposition::RowReceipt,
            "older receipt",
            Some(second),
        ),
        (second, TryDisposition::RefusedStart, "not started", None),
    ] {
        let dispose = SteerArgs::DisposeTry {
            task,
            attempt: attempt.attempt,
            kind,
            reason: reason.into(),
        };
        let _: Steered = b.v.owner(verbs::STEER, &dispose, b.place);
        assert_eq!(b.facts(), [mark(task, live, None)]);
    }
}

#[test]
fn revision_keeps_the_judged_result_until_redo() {
    let mut b = Bench::new();
    let task = b.create();
    let worker = Some(b.worker.key);
    let first = b.begin(task, verbs::TAKE, 1);
    let live = mark(task, Some(first), None);
    let report = ReportArgs {
        task,
        text: "private progress".into(),
        blocked_on: vec![],
    };
    let _: Moved = b.v.done_by(worker, verbs::REPORT, &report, b.place);
    assert_eq!(b.facts(), [live]);
    let wait = WaitArgs {
        task,
        on: vec![id("private dependency")],
    };
    let blocked = b.v.call_as(&b.worker.key, verbs::WAIT, &wait, b.place);
    assert_eq!(done(blocked, &verbs::WAIT).1.word, Some(receipts::BLOCKED));
    assert_eq!(b.facts(), [live]);

    let judged = Some(Judged {
        brief_revision: 1,
        by: id("judge"),
    });
    let finish = FinishArgs {
        task,
        attempt: Some(first.attempt),
        result: "private result".into(),
        behind: Some(id("review")),
        judged,
    };
    let _: Moved = b.v.done_by(worker, verbs::FINISH, &finish, b.place);
    let observed = b.facts();
    let history = b.tries(task);
    assert_eq!(history.state, TaskState::Done);
    let result = history.results[0].result;
    let closed = mark(task, Some(first), Some(result));
    assert_eq!(observed, [closed]);

    let edit = ReviseArgs {
        done_means: Some(vec!["replacement".into()]),
        ..ReviseArgs::of(task)
    };
    done(
        b.v.owner_answer(verbs::REVISE, &edit, b.place),
        &verbs::REVISE,
    );
    assert_eq!(b.facts(), [closed]);
    let seen: TaskSeen = b.v.done_by(worker, verbs::GET, &TaskRef { task }, b.place);
    assert_eq!(seen.type_ref, Some(id("type")));
    assert_eq!(seen.brief.unwrap().done_means, ["replacement"]);
    assert!(b.facts().is_empty());

    let _: Moved =
        b.v.owner(verbs::REDO, &NoteArgs::new(task, "retry"), b.place);
    assert_eq!(b.facts(), [mark(task, None, None)]);
    let history = b.tries(task);
    assert!(!history.results[0].closes);
    let check = history.prior_check.unwrap();
    assert_eq!(
        (check.result, check.judged, check.behind),
        (result, judged, finish.behind)
    );
    assert_eq!(check.done_means, ["first check", "expected output"]);
    b.begin(task, verbs::ACCEPT, 2);
}

#[test]
fn steering_replaces_a_close_without_making_a_try() {
    let mut b = Bench::new();
    let task = b.create();
    b.begin(task, verbs::TAKE, 1);
    let steer = b.v.let_in("Steering", Some(b.place));
    b.v.give(
        Holder::person(steer.person),
        None,
        &[verbs::STEER],
        Reach::At(b.place),
    );
    let by = Some(steer.key);
    let close = SteerArgs::Close {
        task,
        reason: "resolved".into(),
    };
    let denied = b.v.call(
        by,
        verbs::STEER,
        proofs_host::openings::plain(&close),
        b.place,
    );
    assert_eq!(refused(denied).word, core_grant::words::MISSING_POWER);
    assert!(b.notes.try_iter().flatten().next().is_none());
    b.v.give(
        Holder::person(steer.person),
        None,
        &[verbs::DISPATCH],
        Reach::At(b.place),
    );
    let reopen = SteerArgs::Reopen {
        task,
        left: "check again".into(),
    };
    for round in 0..2 {
        if round > 0 {
            let _: Steered = b.v.done_by(by, verbs::STEER, &reopen, b.place);
            assert_eq!(b.facts(), [mark(task, None, None)]);
        }
        let _: Steered = b.v.done_by(by, verbs::STEER, &close, b.place);
        let observed = b.facts();
        let history = b.tries(task);
        assert_eq!(history.tries.len(), 1);
        assert_eq!(history.results.len(), round + 1);
        assert!(history.results[round].closes);
        if round > 0 {
            assert!(!history.results[0].closes);
        }
        assert_eq!(
            observed,
            [mark(task, None, Some(history.results[round].result))]
        );
    }
}

#[test]
fn tries_wire_preserves_legacy_bytes_without_handed_in_pauses() {
    use core_pack_api::rows::scope::Moment;
    use proofs_host::{decode, models::encode};

    let mut b = Bench::new();
    let task = b.create();
    let base = b.tries(task);
    let empty = TriesWire::with_handed_in(base.clone(), vec![]);
    let wire = encode(&empty);
    assert_eq!(wire, encode(&base));
    assert_eq!(
        postcard::take_from_bytes::<TriesSeen>(&wire).unwrap(),
        (base.clone(), &[][..])
    );

    let record = HandedInPauseSeen {
        id: id("pause-id"),
        task: base.task,
        by: id("adapter"),
        holder: id("holder"),
        attempt: id("attempt"),
        hand_in: id("proof"),
        hand_in_seq: 3,
        at: Moment(42),
        reason: "honest pause".into(),
        head: "c".repeat(40),
        session: "runner".into(),
        session_id: "run-3".into(),
        via: "honest-exit".into(),
    };
    let extended = encode(&TriesWire::with_handed_in(
        base.clone(),
        vec![record.clone()],
    ));
    assert_eq!(decode::<TriesWire>(&extended).handed_in_pauses, [record]);
    assert_eq!(decode::<TriesSeen>(&extended), base);
}
