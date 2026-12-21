//! Unit tests for `pack-agent-dispatch`: declaration validity, form walking, body pin agreement,
//! wire form compatibility, and child id determinism.

use crate::forms::*;
use crate::{PACK, body, child_id, declaration, forms, ports, verbs};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use core_pack_api::{Callers, CompiledBody, FormNames, PlaceFrom};

#[test]
fn declaration_validates_and_matches_body_pin() {
    let decl = declaration();
    assert_eq!(decl.name, PACK);
    assert!(core_pack::validate(&decl).is_ok());
    assert_eq!(decl.pin(), body().pin());
    assert_eq!(decl.content_hash(), declaration().content_hash());

    let spawn = decl
        .verbs
        .iter()
        .find(|v| v.name == verbs::SPAWN)
        .expect("dispatch.spawn declared");
    assert!(spawn.is_write());
    assert_eq!(spawn.place, PlaceFrom::Call);
    assert_eq!(spawn.callers, Callers::HoldersOfPower);

    let step = decl
        .verbs
        .iter()
        .find(|v| v.name == verbs::STEP)
        .expect("dispatch.step declared");
    assert!(step.is_write());
    assert_eq!(step.callers, Callers::CoreOnly);

    let seat_port = decl
        .ports_offered
        .iter()
        .find(|p| p.name == ports::SEAT)
        .expect("dispatch.seat offered");
    assert!(seat_port.operation(&ports::SEAT_DESCRIBE).is_some());
    assert!(seat_port.operation(&ports::SEAT_RUN).is_some());
    assert!(seat_port.operation(&ports::SEAT_NOTE).is_some());

    // Requests only its own work entry power and the `agentdef` / `memory.read` setup powers —
    // never `memory.write` or any power over the targets a child forwards.
    let expected_powers: std::collections::BTreeSet<Name> = [
        verbs::STEP,
        verbs::CURSOR_MOVE,
        crate::outside::AGENTDEF_GET,
        crate::outside::AGENTDEF_SEAT_OF,
        crate::outside::TASKS_GET,
        crate::outside::MODEL_GENERATE_UNKEPT,
        crate::outside::MODEL_BIND,
        crate::outside::MODEL_ATTEMPT_FREE_UNKEPT,
        crate::outside::BOARD_FRAME_PEEK,
        crate::outside::RECALL_ASK,
        core_pack_api::decls::grant::powers::READ,
    ]
    .into_iter()
    .collect();
    assert_eq!(decl.grant_asked.powers, expected_powers);
    assert!(
        !decl
            .grant_asked
            .powers
            .contains(&core_pack_api::decls::grant::powers::WORK)
    );
}

#[test]
fn every_form_the_declaration_names_is_walked_once() {
    let mut walked = FormNames::default();
    forms(&mut walked);
    let against = walked.against(&declaration());
    assert!(against.is_ok(), "{against:?}");
}

#[test]
fn wire_forms_match_agent_loop_seat_bytes() {
    let p = Purpose::new("dispatch.tests");
    let asker = Id::of(p, &[b"asker"]);
    let child = child_id(&asker, &Id::of(p, &[b"key"]));
    let agent = Id::of(p, &[b"agent"]);
    let def = Id::of(p, &[b"def"]);
    let place = Place::whole_world(Id::of(p, &[b"world"]));
    let prompt = RowKey::by_id(Name::new("memory.record"), Id::of(p, &[b"prompt"]));

    let ours = SeatRun {
        run: RunRef::Child { asker, child },
        id: child,
        agent,
        landed: 2,
        wakes: Vec::new(),
        line: None,
        recipe: None,
        wrap_at: None,
        child: Some(ChildStart {
            definition: def,
            version: 1,
            need: Name::new("dispatch.test_need"),
            prompt: prompt.clone(),
            narrowing: Some(Narrowing {
                verbs: vec![Name::new("notes.create")],
                places: vec![place],
            }),
            parent: Some(Id::of(p, &[b"parent"])),
        }),
        left: Some(b"state".to_vec()),
    };
    let bytes = postcard::to_allocvec(&ours).expect("encodes");
    let loop_run: pack_agent_loop::forms::SeatRun =
        postcard::from_bytes(&bytes).expect("decodes as pack_agent_loop::forms::SeatRun");
    assert_eq!(loop_run.id, child);
    assert_eq!(loop_run.agent, agent);
    assert_eq!(loop_run.landed, 2);
    assert_eq!(loop_run.left.as_deref(), Some(b"state".as_slice()));

    let loop_ended = pack_agent_loop::forms::SeatEnded {
        end: pack_agent_loop::forms::SeatEnd::Parked {
            after_ms: 0,
            left: b"next".to_vec(),
        },
        undone: Vec::new(),
        streams: Vec::new(),
    };
    let ended_bytes = postcard::to_allocvec(&loop_ended).expect("encodes");
    let decoded: SeatEnded = postcard::from_bytes(&ended_bytes).expect("decodes as SeatEnded");
    assert_eq!(
        decoded.end,
        SeatEnd::Parked {
            after_ms: 0,
            left: b"next".to_vec(),
        }
    );
}

#[test]
fn wake_and_advance_forms_and_ids_match_contract() {
    let p = Purpose::new("dispatch.tests");
    let agent = Id::of(p, &[b"agent"]);
    let task = Id::of(p, &[b"task"]);
    let fact = Id::of(p, &[b"fact"]);
    let attempt = Id::of(p, &[b"attempt"]);
    let place = Place::whole_world(Id::of(p, &[b"world"]));
    let cause = Cause {
        kind: crate::outside::TASKS_FACT,
        row: RowKey::new(
            crate::outside::TASKS_FACT,
            [task.to_stored().as_slice(), b"/", fact.to_stored().as_slice()].concat(),
        ),
    };

    assert_eq!(crate::wake_id(&agent, &cause), crate::wake_id(&agent, &cause));
    assert_ne!(
        crate::wake_id(&agent, &cause),
        crate::wake_id(&Id::of(p, &[b"other-agent"]), &cause)
    );
    assert_eq!(
        crate::holder_run_id(&agent, &place, &attempt),
        crate::holder_run_id(&agent, &place, &attempt)
    );
    assert_ne!(
        crate::holder_run_id(&agent, &place, &attempt),
        crate::holder_run_id(&agent, &place, &Id::of(p, &[b"attempt-2"]))
    );

    let wake_args = WakeArgs {
        agent,
        cause: cause.clone(),
        line: None,
        class: None,
        job: None,
        from: None,
    };
    let wake_bytes = postcard::to_allocvec(&wake_args).expect("encodes");
    let decoded_wake: WakeArgs = postcard::from_bytes(&wake_bytes).expect("decodes");
    assert_eq!(decoded_wake, wake_args);

    let woken = Woken {
        wake: crate::wake_id(&agent, &cause),
    };
    let woken_bytes = postcard::to_allocvec(&woken).expect("encodes");
    assert_eq!(
        postcard::from_bytes::<Woken>(&woken_bytes).expect("decodes"),
        woken
    );

    let adv = Advance {
        cause: cause.clone(),
        expected: 0,
    };
    let adv_bytes = postcard::to_allocvec(&adv).expect("encodes");
    assert_eq!(
        postcard::from_bytes::<Advance>(&adv_bytes).expect("decodes"),
        adv
    );

    let out = Advanced {
        run: crate::holder_run_id(&agent, &place, &attempt),
        landed: 1,
        seat: SeatEnded {
            end: SeatEnd::Parked {
                after_ms: 250,
                left: vec![1, 2, 3],
            },
            undone: Vec::new(),
            streams: Vec::new(),
        },
    };
    let out_bytes = postcard::to_allocvec(&out).expect("encodes");
    assert_eq!(
        postcard::from_bytes::<Advanced>(&out_bytes).expect("decodes"),
        out
    );
}

#[test]
fn cursor_state_machine_enforces_single_use_fence_due_and_unknown() {
    use crate::body::advance::{
        PrepareParams, prepare_cursor, settle_cursor_ended, settle_cursor_failed,
        settle_cursor_unknown,
    };
    use core_pack_api::rows::scope::Moment;

    let p = Purpose::new("dispatch.tests.sm");
    let agent = Id::of(p, &[b"agent"]);
    let place = Place::whole_world(Id::of(p, &[b"world"]));
    let task = Id::of(p, &[b"task"]);
    let fact = Id::of(p, &[b"fact"]);
    let attempt = Id::of(p, &[b"attempt"]);
    let cause = Cause {
        kind: crate::outside::TASKS_FACT,
        row: RowKey::new(
            crate::outside::TASKS_FACT,
            [task.to_stored().as_slice(), b"/", fact.to_stored().as_slice()].concat(),
        ),
    };
    let wake = crate::wake_id(&agent, &cause);
    let run = crate::holder_run_id(&agent, &place, &attempt);
    let act1 = Id::of(p, &[b"act1"]);
    let act2 = Id::of(p, &[b"act2"]);
    let act3 = Id::of(p, &[b"act3"]);

    let params = |expected: u64, owner_act: Id| PrepareParams {
        run,
        agent,
        place,
        wake,
        cause: cause.clone(),
        task,
        attempt,
        expected,
        owner_act,
    };

    // First visit must expect 0.
    assert_eq!(
        prepare_cursor(None, &params(1, act1), Moment(100))
            .unwrap_err()
            .word,
        crate::words::EXPECTED_MISMATCH
    );
    let reserved0 = prepare_cursor(None, &params(0, act1), Moment(100)).expect("reserves try 0");
    assert_eq!(reserved0.generation, 1);
    assert_eq!(reserved0.landed, 0);
    assert_eq!(reserved0.sequence_fence, 1);

    // Concurrent or replayed caller while reserved is refused.
    assert_eq!(
        prepare_cursor(Some(&reserved0), &params(0, act2), Moment(100))
            .unwrap_err()
            .word,
        crate::words::RUN_BUSY
    );

    // Wrong generation or wrong owner_act cannot settle.
    assert_eq!(
        settle_cursor_ended(&reserved0, 99, act1, SeatEnd::Ended, Moment(100))
            .unwrap_err()
            .word,
        crate::words::RUN_BUSY
    );
    assert_eq!(
        settle_cursor_ended(&reserved0, 1, act2, SeatEnd::Ended, Moment(100))
            .unwrap_err()
            .word,
        crate::words::RUN_BUSY
    );

    // Park with wait 250ms advances landed to 1 and fence stays at 1.
    let idle1 = settle_cursor_ended(
        &reserved0,
        1,
        act1,
        SeatEnd::Parked {
            after_ms: 250,
            left: vec![7],
        },
        Moment(100),
    )
    .expect("settles park");
    assert_eq!(idle1.generation, 2);
    assert_eq!(idle1.landed, 1);
    assert_eq!(idle1.sequence_fence, 1);

    // Replay of expected 0 is refused; before due moment (350) is refused.
    assert_eq!(
        prepare_cursor(Some(&idle1), &params(0, act2), Moment(400))
            .unwrap_err()
            .word,
        crate::words::EXPECTED_MISMATCH
    );
    assert_eq!(
        prepare_cursor(Some(&idle1), &params(1, act2), Moment(349))
            .unwrap_err()
            .word,
        crate::words::NOT_DUE
    );

    // At due moment 350, expected 1 reserves and bumps sequence_fence to 2.
    let reserved1 =
        prepare_cursor(Some(&idle1), &params(1, act2), Moment(350)).expect("reserves try 1");
    assert_eq!(reserved1.generation, 3);
    assert_eq!(reserved1.landed, 1);
    assert_eq!(reserved1.sequence_fence, 2);

    // Unknown outcome permanently blocks auto-resend.
    let unknown = settle_cursor_unknown(&reserved1, 3, act2).expect("settles unknown");
    assert_eq!(unknown.phase, RunPhase::Unknown);
    assert_eq!(
        prepare_cursor(Some(&unknown), &params(1, act3), Moment(1000))
            .unwrap_err()
            .word,
        crate::words::OUTCOME_UNKNOWN
    );

    // Failed outcome permanently ends the run.
    let failed =
        settle_cursor_failed(&reserved1, 3, act2, crate::words::SEAT_GAVE_BACK).expect("failed");
    assert_eq!(
        prepare_cursor(Some(&failed), &params(1, act3), Moment(1000))
            .unwrap_err()
            .word,
        crate::words::RUN_ENDED
    );
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.2.0 33b0d2f1790fd3dad74f3c5c544df68cbc194a0b7452a3eb5391ee040324ba73",
    );
}

#[rustfmt::skip]
#[path = "../../declaration_pin.rs"]
mod declaration_pin;

mod hold_defect_unit_tests {
    use crate::body::advance::{
        PrepareParams, prepare_cursor, settle_cursor_ended, settle_cursor_failed,
    };
    use crate::body::wake::{TaskFact, TaskFactRow, run_key, wake_key};
    use crate::forms::*;
    use crate::{body, holder_run_id, kinds, outside, verbs, wake_id, words};
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use core_pack_api::base::register::{Name, Refusal};
    use core_pack_api::decls::grant::Holder;
    use core_pack_api::rows::memory::{
        Filter, Found, MemoryCalls, NewRecord, Query, RecordId, Seen, TABLE_ENTITY, WriteContext,
        Writer, WriterClass,
    };
    use core_pack_api::rows::scope::{Axis, Moment, Place, ScopeValue};
    use core_pack_api::rows::store::{
        Batch, BlobHash, ByteRange, Draft, KindDecl, Row, RowKey, Stamp, View,
    };
    use core_pack_api::{
        ActContext, ActInput, AnswerNotAtHand, BoundEnvelope, CompiledBody, CoreCalls, HeldAct,
        InnerCall, PortAnswer, PortCall, SettingsInForce,
    };
    use serde::Serialize;
    use std::cell::RefCell;
    use std::collections::{BTreeMap, VecDeque};

    #[derive(Clone, Serialize)]
    struct MockTaskSeenHead {
        task: Id,
        line: String,
        role: u8,
        state: u8,
        ready: bool,
        parent: Option<Id>,
        waits_on: Vec<Id>,
        due: Option<Moment>,
        type_ref: Option<Id>,
        owner: Option<Id>,
        assignee: Option<Id>,
        holder: Option<Id>,
        attempt: Option<Id>,
    }

    const STATE_OPEN: u8 = 0;
    const STATE_TAKEN: u8 = 2;

    #[derive(Default)]
    struct UnitView {
        rows: BTreeMap<(Name, Vec<u8>), Row>,
    }

    impl UnitView {
        fn insert(&mut self, key: RowKey, row: Row) {
            self.rows.insert((key.table, key.key), row);
        }
    }

    impl View for UnitView {
        fn get(&self, key: &RowKey) -> Option<Row> {
            self.rows
                .get(&(key.table.clone(), key.key.clone()))
                .cloned()
        }

        fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
            self.rows
                .iter()
                .filter(|((t, k), _)| t == table && k.starts_with(prefix))
                .map(|((_, k), r)| (k.clone(), r.clone()))
                .collect()
        }

        fn seq(&self) -> u64 {
            1
        }
    }

    struct UnitMemory {
        writer: Id,
    }

    impl MemoryCalls for UnitMemory {
        fn put_record(
            &self,
            _: &dyn View,
            _: &KindDecl,
            _: &WriteContext,
            _: NewRecord,
        ) -> Result<(RecordId, Batch), Refusal> {
            unreachable!("not used in dispatch unit test")
        }

        fn archive(&self, _: &dyn View, _: &WriteContext, _: &RowKey) -> Result<Batch, Refusal> {
            unreachable!("not used in dispatch unit test")
        }

        fn put_table_row(
            &self,
            _: &dyn View,
            _: &KindDecl,
            _: &WriteContext,
            _: Draft,
            _: &[RowKey],
        ) -> Result<Batch, Refusal> {
            Ok(Batch::default())
        }

        fn writer(&self) -> Option<Writer> {
            Some(Writer {
                id: self.writer,
                class: WriterClass::Outside,
            })
        }

        fn read_row(&self, view: &dyn View, key: &RowKey) -> Option<Row> {
            view.get(key)
        }

        fn read_rows(&self, _: &dyn View, _: &Name, _: &Filter, _: usize) -> Vec<Seen> {
            Vec::new()
        }

        fn plain_search(&self, _: &dyn View, _: &Query) -> Vec<Found> {
            Vec::new()
        }
    }

    struct UnitCore {
        memory: UnitMemory,
        tasks_get: RefCell<InnerCall>,
        cursor_moves: RefCell<VecDeque<InnerCall>>,
        recorded_moves: RefCell<Vec<CursorMove>>,
        port_answers: RefCell<VecDeque<PortAnswer>>,
        port_calls: RefCell<usize>,
        prior_fill: RefCell<Option<PortAnswer>>,
    }

    impl UnitCore {
        fn new(agent: Id, seen: MockTaskSeenHead) -> Self {
            let bytes = postcard::to_allocvec(&seen).expect("MockTaskSeenHead encodes");
            Self {
                memory: UnitMemory { writer: agent },
                tasks_get: RefCell::new(InnerCall::Done(bytes)),
                cursor_moves: RefCell::new(VecDeque::new()),
                recorded_moves: RefCell::new(Vec::new()),
                port_answers: RefCell::new(VecDeque::new()),
                port_calls: RefCell::new(0),
                prior_fill: RefCell::new(None),
            }
        }

        fn push_cursor_move(&self, call: InnerCall) {
            self.cursor_moves.borrow_mut().push_back(call);
        }

        fn push_port_answer(&self, answer: PortAnswer) {
            self.port_answers.borrow_mut().push_back(answer);
        }

        fn set_prior_fill(&self, fill: Option<PortAnswer>) {
            *self.prior_fill.borrow_mut() = fill;
        }

        fn set_tasks_seen(&self, seen: MockTaskSeenHead) {
            let bytes = postcard::to_allocvec(&seen).expect("MockTaskSeenHead encodes");
            *self.tasks_get.borrow_mut() = InnerCall::Done(bytes);
        }
    }

    impl CoreCalls for UnitCore {
        fn call_verb(&self, verb: &Name, input: &[u8]) -> InnerCall {
            if verb == &outside::TASKS_GET {
                return self.tasks_get.borrow().clone();
            }
            if verb == &verbs::CURSOR_MOVE {
                let frame: ActInput = postcard::from_bytes(input).expect("ActInput decodes");
                let mov: CursorMove =
                    postcard::from_bytes(&frame.args).expect("CursorMove decodes");
                self.recorded_moves.borrow_mut().push(mov);
                return self
                    .cursor_moves
                    .borrow_mut()
                    .pop_front()
                    .expect("expected scripted dispatch.cursor.move answer");
            }
            panic!("unexpected call_verb: {verb}");
        }

        fn call_port(&self, _: &PortCall, _: &[u8], _: Option<&BoundEnvelope>) -> PortAnswer {
            *self.port_calls.borrow_mut() += 1;
            self.port_answers
                .borrow_mut()
                .pop_front()
                .expect("expected scripted call_port answer")
        }

        fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
            unreachable!("not used")
        }

        fn read_blob(
            &self,
            _: &dyn View,
            _: &RowKey,
            _: &BlobHash,
            _: ByteRange,
        ) -> Result<Vec<u8>, Refusal> {
            unreachable!("not used")
        }

        fn memory(&self) -> &dyn MemoryCalls {
            &self.memory
        }

        fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
            self.prior_fill.borrow().clone()
        }
    }

    struct Fixture {
        agent: Id,
        task: Id,
        attempt: Id,
        place_q: Place,
        place_p: Place,
        cause: Cause,
        wake: Id,
        run_p: Id,
        act1: Id,
        act2: Id,
        stamp_agent: Stamp,
    }

    impl Fixture {
        fn new(tag: &str) -> Self {
            let p = Purpose::new("dispatch.tests.hold_defects");
            let agent = Id::of(p, &[tag.as_bytes(), b"agent"]);
            let task = Id::of(p, &[tag.as_bytes(), b"task"]);
            let fact = Id::of(p, &[tag.as_bytes(), b"fact"]);
            let attempt = Id::of(p, &[tag.as_bytes(), b"attempt"]);
            let place_q = Place::whole_world(Id::of(p, &[tag.as_bytes(), b"world"]));
            let place_p = Place {
                relationship: Axis::One(Id::of(p, &[tag.as_bytes(), b"room-p"])),
                ..place_q
            };
            let cause = Cause {
                kind: outside::TASKS_FACT,
                row: RowKey::new(
                    outside::TASKS_FACT,
                    [
                        task.to_stored().as_slice(),
                        b"/",
                        fact.to_stored().as_slice(),
                    ]
                    .concat(),
                ),
            };
            let wake = wake_id(&agent, &cause);
            let run_p = holder_run_id(&agent, &place_p, &attempt);
            let act1 = Id::of(p, &[tag.as_bytes(), b"act1"]);
            let act2 = Id::of(p, &[tag.as_bytes(), b"act2"]);
            let stamp_agent = Stamp {
                who: agent,
                when: Moment(100),
                basis: Id::of(p, &[tag.as_bytes(), b"basis"]),
                machine: Id::of(p, &[tag.as_bytes(), b"machine"]),
            };
            Self {
                agent,
                task,
                attempt,
                place_q,
                place_p,
                cause,
                wake,
                run_p,
                act1,
                act2,
                stamp_agent,
            }
        }

        fn cx(&self, place: Place, act: Id) -> ActContext {
            ActContext {
                actor: Holder::person(self.agent),
                for_whom: Holder::person(self.agent),
                place,
                settings: SettingsInForce::default(),
                at: Moment(200),
                act,
                scope: ScopeValue::nothing(self.agent, Moment(200)),
            }
        }

        fn live_seen(&self) -> MockTaskSeenHead {
            MockTaskSeenHead {
                task: self.task,
                line: "unit test task".to_owned(),
                role: 0,
                state: STATE_TAKEN,
                ready: true,
                parent: None,
                waits_on: Vec::new(),
                due: None,
                type_ref: None,
                owner: None,
                assignee: Some(self.agent),
                holder: Some(self.agent),
                attempt: Some(self.attempt),
            }
        }

        fn insert_in_form<T: Serialize>(
            &self,
            view: &mut UnitView,
            key: RowKey,
            kind: Name,
            place: Place,
            value: &T,
        ) {
            let draft = Draft::in_form(key, kind, place, value).expect("draft encodes");
            let (k, row) = draft.stamped(&self.stamp_agent);
            view.insert(k, row);
        }

        fn base_view(&self, wake_place: Place, fact_place: Place) -> UnitView {
            let mut view = UnitView::default();
            let fact = TaskFactRow {
                task: self.task,
                fact: TaskFact::Accepted {
                    by: self.agent,
                    attempt: self.attempt,
                    number: 1,
                    after: None,
                    machine: None,
                },
            };
            self.insert_in_form(
                &mut view,
                self.cause.row.clone(),
                outside::TASKS_FACT,
                fact_place,
                &fact,
            );
            view.insert(
                RowKey::by_id(TABLE_ENTITY, self.task),
                Row::new(
                    Name::new("tasks.task"),
                    fact_place,
                    self.stamp_agent,
                    vec![0],
                ),
            );
            let wake_row = CursorRow::Wake(WakeRecord {
                wake: self.wake,
                agent: self.agent,
                cause: self.cause.clone(),
                line: None,
                class: None,
                job: None,
                from: None,
                woken_by: self.agent,
                woken_at: Moment(100),
                place: wake_place,
            });
            self.insert_in_form(
                &mut view,
                wake_key(self.wake),
                kinds::CURSOR,
                wake_place,
                &wake_row,
            );
            view
        }

        fn insert_cursor(&self, view: &mut UnitView, cur: RunCursor) {
            let place = cur.place;
            let key = run_key(cur.run);
            self.insert_in_form(view, key, kinds::CURSOR, place, &CursorRow::Run(cur));
        }

        fn advance_input(&self, expected: u64) -> Vec<u8> {
            ActInput {
                args: postcard::to_allocvec(&Advance {
                    cause: self.cause.clone(),
                    expected,
                })
                .expect("Advance encodes"),
                ..ActInput::default()
            }
            .encode()
        }

        fn reserved_cursor(&self, owner_act: Id, left: Option<Vec<u8>>) -> RunCursor {
            RunCursor {
                run: self.run_p,
                agent: self.agent,
                place: self.place_p,
                wake: self.wake,
                cause: self.cause.clone(),
                task: self.task,
                attempt: self.attempt,
                generation: 1,
                landed: 0,
                sequence_fence: 1,
                phase: RunPhase::Reserved { owner_act, left },
            }
        }
    }

    #[test]
    fn invalid_seat_ended_propagates_settle_unknown_hold_and_preserves_seat_unreadable() {
        let f = Fixture::new("settle-unknown-hold");
        let dispatch = body();
        let p = Purpose::new("dispatch.tests.held");
        let held_direct = HeldAct(Id::of(p, &[b"held-direct"]));
        let held_resume = HeldAct(Id::of(p, &[b"held-resume"]));

        let invalid_undone = SeatEnded {
            end: SeatEnd::Ended,
            undone: vec![Id::of(p, &[b"undone-1"])],
            streams: Vec::new(),
        };
        let invalid_stream = SeatEnded {
            end: SeatEnd::Ended,
            undone: Vec::new(),
            streams: vec![StreamLeft {
                label: Name::new("dispatch.stream"),
                bytes: vec![1, 2],
                used_a_secret: false,
            }],
        };

        // 1. Direct seat::run_seat path: SettleUnknown holding MUST return Answer::waiting_on(held).
        let view_fresh = f.base_view(f.place_p, f.place_p);
        let core_direct = UnitCore::new(f.agent, f.live_seen());
        core_direct.push_cursor_move(InnerCall::Done(
            postcard::to_allocvec(&CursorMoved::Prepared {
                generation: 1,
                landed: 0,
                left: None,
            })
            .expect("Prepared encodes"),
        ));
        core_direct.push_port_answer(PortAnswer::Answered(
            postcard::to_allocvec(&invalid_undone).expect("SeatEnded encodes"),
        ));
        core_direct.push_cursor_move(InnerCall::Held(held_direct));

        let ans_direct = dispatch
            .call(
                &verbs::ADVANCE,
                &f.cx(f.place_p, f.act1),
                &view_fresh,
                &f.advance_input(0),
                &core_direct,
            )
            .expect("held SettleUnknown on direct path must return Waiting answer");
        assert_eq!(ans_direct.waits_on, Some(held_direct));
        assert!(matches!(
            core_direct.recorded_moves.borrow().as_slice(),
            [
                CursorMove::Prepare { .. },
                CursorMove::SettleUnknown {
                    expected_generation: 1,
                    owner_act,
                    ..
                }
            ] if *owner_act == f.act1
        ));

        // 2. RunPhase::Reserved resume path: SettleUnknown holding MUST return Answer::waiting_on(held).
        let mut view_reserved = f.base_view(f.place_p, f.place_p);
        f.insert_cursor(&mut view_reserved, f.reserved_cursor(f.act1, None));
        let core_resume = UnitCore::new(f.agent, f.live_seen());
        core_resume.set_prior_fill(Some(PortAnswer::Answered(
            postcard::to_allocvec(&invalid_stream).expect("SeatEnded encodes"),
        )));
        core_resume.push_cursor_move(InnerCall::Held(held_resume));

        let ans_resume = dispatch
            .call(
                &verbs::ADVANCE,
                &f.cx(f.place_p, f.act1),
                &view_reserved,
                &f.advance_input(0),
                &core_resume,
            )
            .expect("held SettleUnknown on Reserved resume path must return Waiting answer");
        assert_eq!(ans_resume.waits_on, Some(held_resume));
        assert_eq!(*core_resume.port_calls.borrow(), 0);
        assert!(matches!(
            core_resume.recorded_moves.borrow().as_slice(),
            [CursorMove::SettleUnknown {
                expected_generation: 1,
                owner_act,
                ..
            }] if *owner_act == f.act1
        ));

        // 3. Once RunPhase::Unknown commits: resuming act with invalid prior SeatEnded gets
        //    SEAT_UNREADABLE; subsequent acts get OUTCOME_UNKNOWN.
        let mut view_unknown = f.base_view(f.place_p, f.place_p);
        let mut unknown_cur = f.reserved_cursor(f.act1, None);
        unknown_cur.generation = 2;
        unknown_cur.phase = RunPhase::Unknown;
        f.insert_cursor(&mut view_unknown, unknown_cur);

        let core_after = UnitCore::new(f.agent, f.live_seen());
        core_after.set_prior_fill(Some(PortAnswer::Answered(
            postcard::to_allocvec(&invalid_stream).expect("SeatEnded encodes"),
        )));
        let err_owner = dispatch
            .call(
                &verbs::ADVANCE,
                &f.cx(f.place_p, f.act1),
                &view_unknown,
                &f.advance_input(0),
                &core_after,
            )
            .unwrap_err();
        assert_eq!(err_owner.word, words::SEAT_UNREADABLE);

        let core_next = UnitCore::new(f.agent, f.live_seen());
        let err_next = dispatch
            .call(
                &verbs::ADVANCE,
                &f.cx(f.place_p, f.act2),
                &view_unknown,
                &f.advance_input(0),
                &core_next,
            )
            .unwrap_err();
        assert_eq!(err_next.word, words::OUTCOME_UNKNOWN);
    }

    #[test]
    fn terminal_failed_cursor_preserves_seat_refusal_for_owner_act_only() {
        let f = Fixture::new("terminal-failed");
        let dispatch = body();
        let seat_word = Name::new("loop.unreadable");

        let reserved = prepare_cursor(
            None,
            &PrepareParams {
                run: f.run_p,
                agent: f.agent,
                place: f.place_p,
                wake: f.wake,
                cause: f.cause.clone(),
                task: f.task,
                attempt: f.attempt,
                expected: 0,
                owner_act: f.act1,
            },
            Moment(100),
        )
        .expect("prepares");
        let failed =
            settle_cursor_failed(&reserved, 1, f.act1, seat_word.clone()).expect("settles failed");
        assert_eq!(
            failed.phase,
            RunPhase::Terminal {
                end: SeatEnd::Failed {
                    word: seat_word.clone(),
                },
                owner_act: Some(f.act1),
            }
        );

        let mut view = f.base_view(f.place_p, f.place_p);
        f.insert_cursor(&mut view, failed);

        // 1. Owner act with prior_fill == Some(Refused(..)) returns the refusal verbatim.
        let core_with_fill = UnitCore::new(f.agent, f.live_seen());
        core_with_fill.set_prior_fill(Some(PortAnswer::Refused(Refusal::new(
            seat_word.clone(),
            "exact seat refusal reason",
        ))));
        let err_verbatim = dispatch
            .call(
                &verbs::ADVANCE,
                &f.cx(f.place_p, f.act1),
                &view,
                &f.advance_input(0),
                &core_with_fill,
            )
            .unwrap_err();
        assert_eq!(err_verbatim.word, seat_word);
        assert_eq!(err_verbatim.why, "exact seat refusal reason");

        // 2. Owner act with prior_fill == None still returns the exact seat refusal word.
        let core_no_fill = UnitCore::new(f.agent, f.live_seen());
        let err_persisted = dispatch
            .call(
                &verbs::ADVANCE,
                &f.cx(f.place_p, f.act1),
                &view,
                &f.advance_input(0),
                &core_no_fill,
            )
            .unwrap_err();
        assert_eq!(err_persisted.word, seat_word);

        // 3. Any different act gets RUN_ENDED.
        let core_other = UnitCore::new(f.agent, f.live_seen());
        let err_other = dispatch
            .call(
                &verbs::ADVANCE,
                &f.cx(f.place_p, f.act2),
                &view,
                &f.advance_input(0),
                &core_other,
            )
            .unwrap_err();
        assert_eq!(err_other.word, words::RUN_ENDED);

        // 4. settle_cursor_ended terminal sets owner_act = None and refuses RUN_ENDED without prior_fill.
        let ended = settle_cursor_ended(&reserved, 1, f.act1, SeatEnd::Ended, Moment(200))
            .expect("settles ended");
        assert_eq!(
            ended.phase,
            RunPhase::Terminal {
                end: SeatEnd::Ended,
                owner_act: None,
            }
        );
    }

    #[test]
    fn reserved_prepare_resume_enters_seat_and_enforces_standing_and_lockout() {
        let f = Fixture::new("prepare-resume");
        let dispatch = body();

        // 1. Same owner_act + prior_fill == None enters seat::run_seat directly without Prepare or SettleUnknown.
        let mut view = f.base_view(f.place_p, f.place_p);
        f.insert_cursor(&mut view, f.reserved_cursor(f.act1, Some(vec![42])));
        let core = UnitCore::new(f.agent, f.live_seen());
        core.push_port_answer(PortAnswer::Answered(
            postcard::to_allocvec(&SeatEnded {
                end: SeatEnd::Ended,
                undone: Vec::new(),
                streams: Vec::new(),
            })
            .expect("SeatEnded encodes"),
        ));
        core.push_cursor_move(InnerCall::Done(
            postcard::to_allocvec(&CursorMoved::Settled { landed: 1 }).expect("Settled encodes"),
        ));
        let ans = dispatch
            .call(
                &verbs::ADVANCE,
                &f.cx(f.place_p, f.act1),
                &view,
                &f.advance_input(0),
                &core,
            )
            .expect("resumed Prepare must enter seat cleanly");
        assert_eq!(ans.waits_on, None);
        assert_eq!(*core.port_calls.borrow(), 1);
        assert!(matches!(
            core.recorded_moves.borrow().as_slice(),
            [CursorMove::SettleEnded {
                expected_generation: 1,
                owner_act,
                ..
            }] if *owner_act == f.act1
        ));
        let out: Advanced = postcard::from_bytes(&ans.output).expect("Advanced decodes");
        assert_eq!(out.run, f.run_p);
        assert_eq!(out.landed, 1);

        // 2. Standing lost while Prepare was held refuses STALE_ATTEMPT / NOT_HOLDER without calling seat.
        let core_stale = UnitCore::new(f.agent, f.live_seen());
        let mut stale_seen = f.live_seen();
        stale_seen.state = STATE_OPEN;
        core_stale.set_tasks_seen(stale_seen);
        let err_stale = dispatch
            .call(
                &verbs::ADVANCE,
                &f.cx(f.place_p, f.act1),
                &view,
                &f.advance_input(0),
                &core_stale,
            )
            .unwrap_err();
        assert_eq!(err_stale.word, words::STALE_ATTEMPT);
        assert_eq!(*core_stale.port_calls.borrow(), 0);
        assert!(core_stale.recorded_moves.borrow().is_empty());

        let core_not_holder = UnitCore::new(f.agent, f.live_seen());
        let mut other_holder = f.live_seen();
        other_holder.holder = Some(f.act2);
        core_not_holder.set_tasks_seen(other_holder);
        let err_holder = dispatch
            .call(
                &verbs::ADVANCE,
                &f.cx(f.place_p, f.act1),
                &view,
                &f.advance_input(0),
                &core_not_holder,
            )
            .unwrap_err();
        assert_eq!(err_holder.word, words::NOT_HOLDER);
        assert_eq!(*core_not_holder.port_calls.borrow(), 0);

        // 3. Mismatched expected or bad fence on Reserved cursor refuses without calling seat.
        let core_exp = UnitCore::new(f.agent, f.live_seen());
        assert_eq!(
            dispatch
                .call(
                    &verbs::ADVANCE,
                    &f.cx(f.place_p, f.act1),
                    &view,
                    &f.advance_input(1),
                    &core_exp,
                )
                .unwrap_err()
                .word,
            words::EXPECTED_MISMATCH
        );
        assert_eq!(*core_exp.port_calls.borrow(), 0);

        let mut bad_fence_view = f.base_view(f.place_p, f.place_p);
        let mut bad_cur = f.reserved_cursor(f.act1, None);
        bad_cur.sequence_fence = 99;
        f.insert_cursor(&mut bad_fence_view, bad_cur);
        let core_fence = UnitCore::new(f.agent, f.live_seen());
        assert_eq!(
            dispatch
                .call(
                    &verbs::ADVANCE,
                    &f.cx(f.place_p, f.act1),
                    &bad_fence_view,
                    &f.advance_input(0),
                    &core_fence,
                )
                .unwrap_err()
                .word,
            words::UNREADABLE
        );
        assert_eq!(*core_fence.port_calls.borrow(), 0);

        // 4. Different act while Reserved still refuses RUN_BUSY.
        let core_busy = UnitCore::new(f.agent, f.live_seen());
        assert_eq!(
            dispatch
                .call(
                    &verbs::ADVANCE,
                    &f.cx(f.place_p, f.act2),
                    &view,
                    &f.advance_input(0),
                    &core_busy,
                )
                .unwrap_err()
                .word,
            words::RUN_BUSY
        );
        assert_eq!(*core_busy.port_calls.borrow(), 0);

        // 5. prior_fill == Some(Unrecoverable) still settles Unknown and refuses OUTCOME_UNKNOWN.
        let core_unrec = UnitCore::new(f.agent, f.live_seen());
        core_unrec.set_prior_fill(Some(PortAnswer::DoneNotAtHand(AnswerNotAtHand::Withheld)));
        core_unrec.push_cursor_move(InnerCall::Done(
            postcard::to_allocvec(&CursorMoved::Settled { landed: 0 }).expect("Settled encodes"),
        ));
        assert_eq!(
            dispatch
                .call(
                    &verbs::ADVANCE,
                    &f.cx(f.place_p, f.act1),
                    &view,
                    &f.advance_input(0),
                    &core_unrec,
                )
                .unwrap_err()
                .word,
            words::OUTCOME_UNKNOWN
        );
        assert_eq!(*core_unrec.port_calls.borrow(), 0);
        assert!(matches!(
            core_unrec.recorded_moves.borrow().as_slice(),
            [CursorMove::SettleUnknown { .. }]
        ));
    }

    #[test]
    fn enclosing_place_refused_for_tasks_fact_wake_and_advance() {
        let f = Fixture::new("enclosing-place");
        let dispatch = body();
        let core = UnitCore::new(f.agent, f.live_seen());

        // 1. dispatch.wake at Q for tasks.fact at P refuses NOT_HOLDER.
        let view_p = f.base_view(f.place_p, f.place_p);
        let wake_input = ActInput {
            args: postcard::to_allocvec(&WakeArgs {
                agent: f.agent,
                cause: f.cause.clone(),
                line: None,
                class: None,
                job: None,
                from: None,
            })
            .expect("WakeArgs encodes"),
            ..ActInput::default()
        }
        .encode();
        let err_wake = dispatch
            .call(
                &verbs::WAKE,
                &f.cx(f.place_q, f.act1),
                &view_p,
                &wake_input,
                &core,
            )
            .unwrap_err();
        assert_eq!(err_wake.word, words::NOT_HOLDER);

        // 2. Non-tasks.fact wake at Q stays intact.
        let non_task_cause = Cause {
            kind: Name::new("talk.turn"),
            row: RowKey::by_id(Name::new("talk.turn"), f.task),
        };
        let non_task_wake_input = ActInput {
            args: postcard::to_allocvec(&WakeArgs {
                agent: f.agent,
                cause: non_task_cause,
                line: None,
                class: None,
                job: None,
                from: None,
            })
            .expect("WakeArgs encodes"),
            ..ActInput::default()
        }
        .encode();
        dispatch
            .call(
                &verbs::WAKE,
                &f.cx(f.place_q, f.act1),
                &view_p,
                &non_task_wake_input,
                &core,
            )
            .expect("non-tasks.fact wake must stay intact");

        // 3. dispatch.advance at Q when wake stands at P refuses NOT_WOKEN.
        let err_adv_wake = dispatch
            .call(
                &verbs::ADVANCE,
                &f.cx(f.place_q, f.act1),
                &view_p,
                &f.advance_input(0),
                &core,
            )
            .unwrap_err();
        assert_eq!(err_adv_wake.word, words::NOT_WOKEN);

        // 4. dispatch.advance at Q when wake claims Q while fact stands at P refuses NOT_HOLDER.
        let view_q_wake = f.base_view(f.place_q, f.place_p);
        let err_adv_fact = dispatch
            .call(
                &verbs::ADVANCE,
                &f.cx(f.place_q, f.act1),
                &view_q_wake,
                &f.advance_input(0),
                &core,
            )
            .unwrap_err();
        assert_eq!(err_adv_fact.word, words::NOT_HOLDER);
    }
}
