//! Drive CompiledBody with a recording core. Compare the whole proposal
//! before observing it, then apply it to the next call's view in the test.

use super::rows::task_key;
use super::{Act, TasksBody};
use crate::forms::*;
use crate::{kinds, receipts, verbs, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::Holder;
use core_pack_api::rows::memory::{
    EntityBody, EntityId, Filter, Found, MemoryCalls, NewEntity, NewRecord, Query, RecordId, Seen,
    WriteContext, entity_id,
};
use core_pack_api::rows::scope::{Moment, Place, ScopeValue};
use core_pack_api::rows::store::{
    Batch, BlobHash, ByteRange, Draft, KindDecl, Row, RowKey, Stamp, View, Want,
};
use core_pack_api::run_evidence::{AttemptRef, ProducerFact, TaskFact};
use core_pack_api::{
    ActContext, ActInput, Answer, BoundEnvelope, CompiledBody, CoreCalls, InnerCall, PortAnswer,
    PortCall,
};
use serde::Serialize;
use std::cell::RefCell;
use std::collections::BTreeMap;

fn id(label: &str) -> Id {
    Id::of(Purpose::new("tasks.test"), &[label.as_bytes()])
}

#[derive(Default)]
struct Bench {
    tick: u64,
    rows: BTreeMap<RowKey, Row>,
    docs: BTreeMap<Id, String>,
    proposed_docs: RefCell<BTreeMap<Id, String>>,
    notes: RefCell<Vec<ProducerFact>>,
}

impl View for Bench {
    fn get(&self, key: &RowKey) -> Option<Row> {
        self.rows.get(key).cloned()
    }
    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        self.rows
            .iter()
            .filter(|(key, _)| key.table == *table && key.key.starts_with(prefix))
            .map(|(key, row)| (key.key.clone(), row.clone()))
            .collect()
    }
    fn seq(&self) -> u64 {
        self.tick
    }
}

impl CoreCalls for Bench {
    fn note_run_fact(&self, fact: ProducerFact) {
        self.notes.borrow_mut().push(fact);
    }
    fn memory(&self) -> &dyn MemoryCalls {
        self
    }
    fn call_verb(&self, _: &Name, _: &[u8]) -> InnerCall {
        unreachable!()
    }
    fn call_port(&self, _: &PortCall, _: &[u8], _: Option<&BoundEnvelope>) -> PortAnswer {
        unreachable!()
    }
    fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
        unreachable!()
    }
    fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
        unreachable!()
    }
    fn read_blob(
        &self,
        _: &dyn View,
        _: &RowKey,
        _: &BlobHash,
        _: ByteRange,
    ) -> Result<Vec<u8>, Refusal> {
        unreachable!()
    }
}

impl MemoryCalls for Bench {
    fn put_entity(
        &self,
        _: &dyn View,
        kind: &KindDecl,
        _: &WriteContext,
        new: NewEntity,
    ) -> Result<(EntityId, Batch), Refusal> {
        let task = entity_id(&kind.name, &new.origin);
        let mut body = EntityBody::new(kind.name.clone(), new.label);
        body.fields = new.fields;
        body.level = new.level;
        if let Some(doc) = new.document {
            self.proposed_docs.borrow_mut().insert(task.0, doc);
        }
        let draft = Draft::of(task_key(task.0), kind.name.clone(), new.place, &body);
        Ok((task, Batch::new().put(draft)))
    }
    fn read_document(&self, _: &dyn View, entity: EntityId) -> Option<String> {
        self.docs.get(&entity.0).cloned()
    }
    fn put_record(
        &self,
        _: &dyn View,
        _: &KindDecl,
        _: &WriteContext,
        _: NewRecord,
    ) -> Result<(RecordId, Batch), Refusal> {
        unreachable!()
    }
    fn archive(&self, _: &dyn View, _: &WriteContext, _: &RowKey) -> Result<Batch, Refusal> {
        unreachable!()
    }
    fn read_row(&self, _: &dyn View, _: &RowKey) -> Option<Row> {
        unreachable!()
    }
    fn read_rows(&self, _: &dyn View, _: &Name, _: &Filter, _: usize) -> Vec<Seen> {
        unreachable!()
    }
    fn plain_search(&self, _: &dyn View, _: &Query) -> Vec<Found> {
        unreachable!()
    }
}

fn mark(task: Id, attempt: Option<AttemptRef>, result: Option<Id>) -> ProducerFact {
    ProducerFact::Task(TaskFact {
        task,
        attempt,
        result,
    })
}

impl Bench {
    fn call(&mut self, who: Id, name: Name, args: &impl Serialize) -> Result<Answer, Refusal> {
        self.tick += 1;
        let actor = Holder::person(who);
        let at = Moment(self.tick);
        let act = id(&format!("act {}", self.tick));
        let cx = ActContext {
            actor,
            for_whom: actor,
            at,
            act,
            place: Place::whole_world(id("world")),
            settings: Default::default(),
            scope: ScopeValue::nothing(who, at),
        };
        let input = ActInput {
            args: postcard::to_allocvec(args).unwrap(),
            ..ActInput::default()
        }
        .encode();
        let body = TasksBody::new();
        let original = Act {
            body: &body,
            cx: &cx,
            view: self,
            core: self,
            everywhere: false,
        }
        .proposal(&name, &input);
        assert!(self.notes.borrow().is_empty());
        self.proposed_docs.take();
        let observed = body.call(&name, &cx, self, &input, self);
        assert_eq!(
            observed, original,
            "{name}: observation changed the proposal"
        );
        let answer = observed?;
        let stamp = Stamp {
            who,
            when: at,
            basis: act,
            machine: id("machine"),
        };
        for want in &answer.batch.wants {
            let Want::Put(draft) = want else {
                panic!("expected task writes")
            };
            let (key, row) = draft.clone().stamped(&stamp);
            self.rows.insert(key, row);
        }
        self.docs.extend(self.proposed_docs.take());
        Ok(answer)
    }

    fn create(&mut self) -> Id {
        let mut args = CreateArgs::line("review changes");
        args.open_to_take = Some(true);
        args.type_ref = Some(id("type"));
        args.brief.done_means = vec!["first check".into(), "expected output".into()];
        let answer = self.call(id("owner"), verbs::CREATE, &args).unwrap();
        let created: Created = postcard::from_bytes(&answer.output).unwrap();
        assert_eq!(self.notes.take(), [mark(created.task, None, None)]);
        created.task
    }

    fn begin(&mut self, task: Id, verb: Name, generation: u64) -> AttemptRef {
        let answer = self.call(id("worker"), verb, &TaskRef { task }).unwrap();
        let moved: Moved = postcard::from_bytes(&answer.output).unwrap();
        let attempt = AttemptRef {
            attempt: moved.attempt.unwrap(),
            generation,
            work: None,
        };
        assert_eq!(self.notes.take(), [mark(task, Some(attempt), None)]);
        attempt
    }

    fn change(
        &mut self,
        who: Id,
        verb: Name,
        args: &impl Serialize,
        expected: ProducerFact,
    ) -> Answer {
        let answer = self.call(who, verb, args).unwrap();
        assert_eq!(self.notes.take(), [expected]);
        answer
    }

    fn tries(&mut self, task: Id) -> TriesSeen {
        let answer = self
            .call(id("owner"), verbs::TRIES, &TaskRef { task })
            .unwrap();
        assert!(self.notes.borrow().is_empty());
        postcard::from_bytes(&answer.output).unwrap()
    }
}

#[test]
fn dispatch_marks_each_write_and_no_part_of_a_refusal() {
    let mut b = Bench::default();
    let tasks = [b.create(), b.create(), b.create()];
    let gives = tasks.map(|task| AssignArgs {
        task,
        to: id("worker"),
    });
    let duplicate = DispatchArgs {
        gives: vec![gives[0].clone(), gives[0].clone()],
    };
    let refused = b
        .call(id("owner"), verbs::DISPATCH, &duplicate)
        .unwrap_err();
    assert_eq!(refused.word, words::INPUT_UNREADABLE);
    assert!(b.notes.borrow().is_empty());

    let args = DispatchArgs {
        gives: gives.to_vec(),
    };
    b.call(id("owner"), verbs::DISPATCH, &args).unwrap();
    let mut expected = tasks.map(|t| mark(t, None, None));
    expected.sort();
    let mut actual = b.notes.take();
    actual.sort();
    assert_eq!(actual, expected);
    let task = tasks[1];
    let first = b.begin(task, verbs::ACCEPT, 1);
    let back = NoteArgs {
        attempt: Some(first.attempt),
        ..NoteArgs::new(task, "release")
    };
    b.change(
        id("worker"),
        verbs::GIVE_BACK,
        &back,
        mark(task, None, None),
    );
    let second = b.begin(task, verbs::ACCEPT, 2);
    b.change(
        id("owner"),
        verbs::STEER,
        &SteerArgs::DisposeTry {
            task,
            attempt: first.attempt,
            kind: TryDisposition::RowReceipt,
            reason: "older receipt".into(),
        },
        mark(task, Some(second), None),
    );
    b.change(
        id("owner"),
        verbs::STEER,
        &SteerArgs::DisposeTry {
            task,
            attempt: second.attempt,
            kind: TryDisposition::RefusedStart,
            reason: "not started".into(),
        },
        mark(task, None, None),
    );
}

#[test]
fn revision_keeps_the_judged_result_until_redo() {
    let mut b = Bench::default();
    let task = b.create();
    let worker = id("worker");
    let first = b.begin(task, verbs::TAKE, 1);
    let live = mark(task, Some(first), None);
    let report = ReportArgs {
        task,
        text: "private progress".into(),
        blocked_on: vec![],
    };
    b.change(worker, verbs::REPORT, &report, live);
    let wait = WaitArgs {
        task,
        on: vec![id("private dependency")],
    };
    let blocked = b.change(worker, verbs::WAIT, &wait, live);
    assert_eq!(blocked.ends_in, Some(receipts::BLOCKED));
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
    b.call(worker, verbs::FINISH, &finish).unwrap();
    let observed = b.notes.take();
    let history = b.tries(task);
    assert_eq!(history.state, TaskState::Done);
    let result = history.results[0].result;
    let done = mark(task, Some(first), Some(result));
    assert_eq!(observed, [done]);
    let edit = ReviseArgs {
        done_means: Some(vec!["replacement".into()]),
        ..ReviseArgs::of(task)
    };
    b.change(id("owner"), verbs::REVISE, &edit, done);
    let seen = b.call(worker, verbs::GET, &TaskRef { task }).unwrap();
    let seen: TaskSeen = postcard::from_bytes(&seen.output).unwrap();
    assert_eq!(seen.type_ref, Some(id("type")));
    assert_eq!(seen.brief.unwrap().done_means, ["replacement"]);
    assert!(b.notes.borrow().is_empty());
    b.change(
        id("owner"),
        verbs::REDO,
        &NoteArgs::new(task, "retry"),
        mark(task, None, None),
    );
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
    let mut b = Bench::default();
    let task = b.create();
    b.begin(task, verbs::TAKE, 1);
    let steer = id("steering");
    let close = SteerArgs::Close {
        task,
        reason: "resolved".into(),
    };
    b.call(steer, verbs::STEER, &close).unwrap();
    let first = b.notes.take();
    let result = b.tries(task).results[0].result;
    assert_eq!(first, [mark(task, None, Some(result))]);
    let reopen = SteerArgs::Reopen {
        task,
        left: "check again".into(),
    };
    b.change(steer, verbs::STEER, &reopen, mark(task, None, None));
    b.call(steer, verbs::STEER, &close).unwrap();
    let second = b.notes.take();
    let history = b.tries(task);
    assert_eq!(history.tries.len(), 1);
    assert!(!history.results[0].closes);
    assert!(history.results[1].closes);
    assert_eq!(second, [mark(task, None, Some(history.results[1].result))]);
}

#[test]
fn non_done_ends_invalidate_the_live_try() {
    let mut b = Bench::default();
    for verb in [verbs::CANCEL, verbs::FAIL] {
        let task = b.create();
        b.begin(task, verbs::TAKE, 1);
        b.change(
            id("owner"),
            verb,
            &NoteArgs::new(task, "stop"),
            mark(task, None, None),
        );
    }
}

#[test]
fn a_kept_result_needs_both_a_counted_take_and_its_writers_stamp() {
    let mut b = Bench::default();
    let task = b.create();
    let first = b.begin(task, verbs::TAKE, 1);
    let finish = FinishArgs {
        task,
        attempt: Some(first.attempt),
        result: "recorded".into(),
        behind: None,
        judged: None,
    };
    b.call(id("worker"), verbs::FINISH, &finish).unwrap();
    let original = b.notes.take();
    let result = b.tries(task).results[0].result;
    assert_eq!(original, [mark(task, Some(first), Some(result))]);

    let gate = |open| ReviseArgs {
        open_to_take: Some(open),
        ..ReviseArgs::of(task)
    };
    b.change(
        id("owner"),
        verbs::REVISE,
        &gate(false),
        mark(task, None, None),
    );
    assert!(!b.tries(task).results[0].closes);
    // Same body, different proved writer: counting the take again cannot
    // certify the result just because the row names the right holder.
    let key = super::rows::id_key(&kinds::RESULT, task, result);
    b.rows.get_mut(&key).unwrap().stamp.who = id("other");
    b.change(
        id("owner"),
        verbs::REVISE,
        &gate(true),
        mark(task, None, None),
    );
    let after = b.tries(task);
    assert_eq!(after.tries[0].attempt, first.attempt);
    assert!(!after.results[0].closes);
}
