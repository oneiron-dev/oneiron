use crate::*;
use core_pack_api::base::register::Refusal;
use core_pack_api::base::{Id, Purpose};
use core_pack_api::decls::grant::{Holder, HolderKind};
use core_pack_api::rows::memory::MemoryCalls;
use core_pack_api::rows::scope::{Moment, Place, ScopeValue};
use core_pack_api::rows::store::{BlobHash, ByteRange, Draft, Row, RowKey, Stamp, View, Want};
use core_pack_api::{
    ActContext, ActInput, Answer, BoundEnvelope, CompiledBody, CoreCalls, FarAnswer, InnerCall,
    LookUpVerdict, OutcomeTold, OutsideOutcome, PortAnswer, PortCall, RequestFrame, RequestKey,
};
use forms::{
    CheckpointSeen, End, JournalRow, Pending, Request, ScopeKey, ScopeLaunch, ScopeOutput,
    ScopeOutputAsk, ScopeSeen, ScopeSignal, ScopeState, ScopeStop, ScopeTold, Signal, StopKind,
};
use std::cell::RefCell;

#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.1.0 be7dd5275b30132fdd4b9d4918f8b501cbddd47bcf53245ca2d1e5237008f58c",
    );
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;

#[test]
fn linux_scope_declaration_includes_pack_md_file() {
    let guide = FileDecl::of("PACK.md", include_bytes!("../PACK.md"));
    assert!(guide.len > 0);
    assert!(declaration().files.contains(&guide));
}

fn id(what: &str) -> Id {
    Id::of(Purpose::new("linux-scope.unit_test"), &[what.as_bytes()])
}

fn place() -> Place {
    Place::whole_world(id("home"))
}

fn cx(at: u64) -> ActContext {
    let actor = Holder {
        kind: HolderKind::Person,
        id: id("person"),
    };
    ActContext {
        actor,
        for_whom: actor,
        place: place(),
        settings: Default::default(),
        at: Moment(at),
        act: id("this act"),
        scope: ScopeValue::nothing(actor.id, Moment(at)),
    }
}

fn running() -> ScopeState {
    ScopeState::Running {
        cutoff_at: Some(Moment(90)),
    }
}

fn ended() -> ScopeState {
    let end = End {
        cause: Name::new("gpu.exited"),
        occupied_ms: 40,
        exit: Some(0),
        checkpoint: None,
    };
    let output = ScopeOutput {
        name: "out".into(),
        hash: BlobHash::of(b"out"),
        bytes: 3,
    };
    ScopeState::Ended {
        end,
        outputs: vec![output],
    }
}

fn launch(key: Id) -> ScopeLaunch {
    ScopeLaunch {
        key,
        scope_form: Name::new("linux-scope.form.unit"),
        spec: b"spec".to_vec(),
        args: vec![],
        request: Request::default(),
        devices: vec![],
        cutoff_at: None,
        require: vec![],
        network: Name::new("gpu.network.none"),
        outputs: vec![],
    }
}

fn stored(draft: Draft) -> Row {
    let stamp = Stamp {
        who: id("who"),
        when: Moment(1),
        basis: id("basis"),
        machine: id("machine"),
    };
    Row::new(draft.kind, draft.place, stamp, draft.body)
}

/// The journal as the body's view shows it.
#[derive(Default)]
struct Journal(Vec<(RowKey, Row)>);

impl Journal {
    fn holding(journal: &JournalRow) -> Journal {
        let key = RowKey::by_id(JOURNAL, journal.key);
        let draft = Draft::in_form(key.clone(), JOURNAL, place(), journal).unwrap();
        Journal(vec![(key, stored(draft))])
    }
}

impl View for Journal {
    fn get(&self, key: &RowKey) -> Option<Row> {
        self.0
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, row)| row.clone())
    }
    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        let rows = self.0.iter().filter(|(k, _)| &k.table == table);
        let rows = rows.filter(|(k, _)| k.key.starts_with(prefix));
        rows.map(|(k, row)| (k.key.clone(), row.clone())).collect()
    }
    fn seq(&self) -> u64 {
        0
    }
}

/// Gate's side of the host port: every call is recorded and answered alike.
struct Gate {
    answer: PortAnswer,
    sent: RefCell<Vec<(PortCall, RequestFrame)>>,
}

impl Gate {
    fn answering(answer: PortAnswer) -> Gate {
        Gate {
            answer,
            sent: RefCell::default(),
        }
    }
    fn replying(status: u16, body: Vec<u8>) -> Gate {
        let far = FarAnswer {
            status,
            body,
            ..FarAnswer::default()
        };
        Gate::answering(PortAnswer::Answered(far.encode()))
    }
}

impl CoreCalls for Gate {
    fn call_verb(&self, verb: &Name, _: &[u8]) -> InnerCall {
        panic!("the filler calls no verb, here {verb}")
    }
    fn call_port(&self, call: &PortCall, request: &[u8], _: Option<&BoundEnvelope>) -> PortAnswer {
        let frame = RequestFrame::read(request).expect("a request frame");
        self.sent.borrow_mut().push((call.clone(), frame));
        self.answer.clone()
    }
    fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
        unreachable!("the filler asks after no fill of its own")
    }
    fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
        unreachable!("the filler stages no bytes")
    }
    fn read_blob(
        &self,
        _: &dyn View,
        _: &RowKey,
        _: &BlobHash,
        _: ByteRange,
    ) -> Result<Vec<u8>, Refusal> {
        unreachable!("the filler reads no bytes")
    }
    fn memory(&self) -> &dyn MemoryCalls {
        unreachable!("the filler reaches no Memory move")
    }
}

fn run(
    op: Op,
    cx: &ActContext,
    view: &dyn View,
    args: Vec<u8>,
    gate: &Gate,
) -> Result<Answer, Refusal> {
    let input = ActInput {
        args,
        ..ActInput::default()
    };
    body().call(&op.under(PACK), cx, view, &input.encode(), gate)
}

/// The journal row an answer writes, if it writes one.
fn written(answer: &Answer) -> Option<JournalRow> {
    let draft = match answer.batch.wants.as_slice() {
        [] => return None,
        [Want::Put(draft)] => draft.clone(),
        other => panic!("one journal row at most: {other:?}"),
    };
    let journal: JournalRow = stored(draft.clone()).read_in_form().unwrap();
    assert_eq!(
        (draft.key, draft.kind),
        (RowKey::by_id(JOURNAL, journal.key), JOURNAL)
    );
    Some(journal)
}

/// The outcome entry told `told` over `journal`: the row it writes, if any.
fn settle(journal: &Journal, told: OutcomeTold) -> Option<JournalRow> {
    let gate = Gate::answering(PortAnswer::Refused(Refusal::new(BAD_ROW, "no port")));
    let input = ActInput {
        args: postcard::to_allocvec(&told).unwrap(),
        ..ActInput::default()
    };
    let answer = body()
        .call(&OUTCOME, &cx(9), journal, &input.encode(), &gate)
        .unwrap();
    assert!(answer.output.is_empty() && gate.sent.borrow().is_empty());
    written(&answer)
}

#[test]
fn a_receipt_is_taken_only_for_an_observed_state_and_never_authorizes_a_retry() {
    let body = body();
    assert_eq!(body.pin(), declaration().pin());
    let reply = |status, body| FarAnswer {
        status,
        body,
        ..FarAnswer::default()
    };
    let state = |s: &ScopeState| reply(200, postcard::to_allocvec(s).unwrap());
    let observed = postcard::to_allocvec(&running()).unwrap();
    let truncated = observed[..observed.len() - 1].to_vec();
    for op in Op::ALL {
        let name = op.under(PORT);
        for answer in [
            reply(404, vec![]),
            reply(503, observed.clone()),
            reply(200, vec![]),
            reply(200, vec![9]),
            reply(200, vec![2, 0]),
            reply(200, vec![0x82, 0]), // overlong Stopping discriminant
            reply(200, truncated.clone()),
            state(&ScopeState::CannotTell),
        ] {
            let verdict = body.read_look_up(&name, &answer);
            assert_eq!(verdict, LookUpVerdict::CannotTell, "{name}: {answer:?}");
        }
        let absent = state(&ScopeState::NotKnown);
        let verdict = body.read_look_up(&name, &absent);
        if op == Op::Forget {
            assert_eq!(verdict, LookUpVerdict::Taken(absent));
        } else {
            assert_eq!(verdict, LookUpVerdict::CannotTell, "{name}");
        }
        let effect = op.class() != RequestClass::Read;
        for seen in [running(), ScopeState::Stopping, ended()].iter().map(state) {
            let taken = effect.then(|| LookUpVerdict::Taken(seen.clone()));
            let verdict = body.read_look_up(&name, &seen);
            assert_eq!(
                verdict,
                taken.unwrap_or(LookUpVerdict::CannotTell),
                "{name}"
            );
        }
    }
}

#[test]
fn linux_scope_forget_lookup_confirms_not_known_as_taken() {
    let body = body();
    let forget = Op::Forget.under(PORT);
    let absent = FarAnswer {
        status: 200,
        body: postcard::to_allocvec(&ScopeState::NotKnown).unwrap(),
        ..FarAnswer::default()
    };
    assert_eq!(
        body.read_look_up(&forget, &absent),
        LookUpVerdict::Taken(absent.clone())
    );
    for op in Op::ALL.into_iter().filter(|op| *op != Op::Forget) {
        assert_eq!(
            body.read_look_up(&op.under(PORT), &absent),
            LookUpVerdict::CannotTell
        );
    }

    // Even an otherwise valid absence is not evidence on error or with trailing bytes.
    let mut trailing = absent.body.clone();
    trailing.push(0);
    for (status, bytes) in [
        (404, absent.body.clone()),
        (503, absent.body),
        (200, trailing),
        (200, postcard::to_allocvec(&ScopeState::CannotTell).unwrap()),
    ] {
        let answer = FarAnswer {
            status,
            body: bytes,
            ..FarAnswer::default()
        };
        assert_eq!(
            body.read_look_up(&forget, &answer),
            LookUpVerdict::CannotTell
        );
    }
}

#[test]
fn an_outcome_settles_only_its_own_pending_effect_and_only_on_evidence() {
    let key = id("scope key");
    let request = RequestKey {
        act: id("sending act"),
        number: 2,
    };
    let row = |state, op: Op| JournalRow {
        key,
        state,
        pending: Some(Pending {
            operation: op.under(PORT),
            request,
            at: Moment(5),
        }),
        updated_at: Moment(5),
    };
    let far = |status, body| {
        let far = FarAnswer {
            status,
            body,
            ..FarAnswer::default()
        };
        OutsideOutcome::Sent {
            answer: far.encode(),
        }
    };
    let state = |s: &ScopeState| postcard::to_allocvec(s).unwrap();
    let told = |act, number, port, outcome| OutcomeTold {
        act,
        request: number,
        port,
        outcome,
    };
    let asked = row(ScopeState::CannotTell, Op::Launch);
    let journal = Journal::holding(&asked);
    // Truncated replies: the state cut short, and the whole answer cut short.
    let observed = state(&running());
    let cut_state = observed[..observed.len() - 1].to_vec();
    let whole = FarAnswer {
        status: 200,
        body: observed,
        ..FarAnswer::default()
    }
    .encode();
    let cut_answer = whole[..whole.len() - 1].to_vec();
    for unmoved in [
        told(
            request.act,
            request.number,
            SCOPE,
            far(200, state(&running())),
        ),
        told(
            id("other act"),
            request.number,
            PORT,
            far(200, state(&running())),
        ),
        told(
            request.act,
            request.number + 1,
            PORT,
            far(200, state(&running())),
        ),
        told(
            request.act,
            request.number,
            PORT,
            OutsideOutcome::NotConfirmed,
        ),
        told(
            request.act,
            request.number,
            PORT,
            OutsideOutcome::Failed { word: UNANSWERED },
        ),
        told(
            request.act,
            request.number,
            PORT,
            far(503, state(&running())),
        ),
        told(request.act, request.number, PORT, far(200, vec![9])),
        told(request.act, request.number, PORT, far(200, vec![0x82, 0])),
        told(request.act, request.number, PORT, far(404, vec![])),
        told(request.act, request.number, PORT, far(200, vec![])),
        told(request.act, request.number, PORT, far(200, cut_state)),
        told(
            request.act,
            request.number,
            PORT,
            OutsideOutcome::Sent { answer: cut_answer },
        ),
        told(
            request.act,
            request.number,
            PORT,
            OutsideOutcome::Sent { answer: vec![0xff] },
        ),
        told(
            request.act,
            request.number,
            PORT,
            far(200, state(&ScopeState::CannotTell)),
        ),
        told(
            request.act,
            request.number,
            PORT,
            far(200, state(&ScopeState::NotKnown)),
        ),
    ] {
        assert_eq!(settle(&journal, unmoved.clone()), None, "{unmoved:?}");
    }
    let mine = |s: &ScopeState| told(request.act, request.number, PORT, far(200, state(s)));
    let settled = |state| JournalRow {
        state,
        pending: None,
        updated_at: Moment(9),
        ..asked.clone()
    };
    let effects = [Op::Launch, Op::Stop, Op::Signal, Op::Forget];
    // An observed Running, Stopping or Ended settles the effect and is taken as reported.
    for op in effects {
        let pending = Journal::holding(&row(ScopeState::CannotTell, op));
        for seen in [running(), ScopeState::Stopping, ended()] {
            let after = settle(&pending, mine(&seen));
            assert_eq!(after, Some(settled(seen)), "{}", op.suffix());
        }
    }
    // NotKnown is no release and CannotTell is unconfirmed: the effect stays pending, the state stands.
    for op in effects {
        for standing in [ScopeState::CannotTell, running(), ScopeState::Stopping] {
            let pending = Journal::holding(&row(standing, op));
            for unsettled in [ScopeState::NotKnown, ScopeState::CannotTell] {
                assert_eq!(settle(&pending, mine(&unsettled)), None, "{}", op.suffix());
            }
        }
    }
    // Cleanup settles the forget and keeps the confirmed end, whatever the host reports after it.
    let forgetting = Journal::holding(&row(ended(), Op::Forget));
    let cleared = ScopeState::Ended {
        end: End {
            cause: Name::new("gpu.stopped"),
            occupied_ms: 0,
            exit: None,
            checkpoint: None,
        },
        outputs: vec![],
    };
    for after in [ScopeState::NotKnown, cleared] {
        assert_eq!(settle(&forgetting, mine(&after)), Some(settled(ended())));
    }
    assert_eq!(settle(&forgetting, mine(&ScopeState::CannotTell)), None);
}

#[test]
fn reentering_a_pending_mutation_keeps_the_first_request() {
    let key = id("scope key");
    let args = postcard::to_allocvec(&ScopeKey { key }).unwrap();
    let signal = ScopeSignal {
        key,
        signal: Signal::Warning,
    };
    let first = cx(5);
    let mut later = cx(10);
    later.act = id("second act");
    let request = RequestKey {
        act: first.act,
        number: 3,
    };
    let gate = Gate::answering(PortAnswer::Journalled(request));
    for (op, args, state) in [
        (
            Op::Signal,
            postcard::to_allocvec(&signal).unwrap(),
            running(),
        ),
        (Op::Stop, args.clone(), running()),
        (Op::Forget, args, ended()),
    ] {
        let row = JournalRow {
            key,
            state,
            pending: None,
            updated_at: Moment(1),
        };
        let result = run(op, &first, &Journal::holding(&row), args.clone(), &gate).unwrap();
        let asked = written(&result).unwrap();
        assert_eq!(asked.state, row.state);
        assert_eq!(
            asked.pending,
            Some(Pending {
                operation: op.under(PORT),
                request,
                at: first.at
            })
        );
        assert_eq!(gate.sent.take().len(), 1);
        let replay = run(op, &later, &Journal::holding(&asked), args, &gate).unwrap();
        assert_eq!(
            replay.output,
            postcard::to_allocvec(&ScopeState::CannotTell).unwrap()
        );
        assert_eq!(written(&replay), None);
        assert!(gate.sent.borrow().is_empty());
    }
}

// Loss guarded: a retried launch reaches the host a second time and is billed twice.
#[test]
fn a_repeat_launch_under_the_same_key_while_an_effect_is_pending_sends_nothing_to_the_host() {
    let key = id("scope key");
    let request = RequestKey {
        act: id("this act"),
        number: 3,
    };
    let gate = Gate::answering(PortAnswer::Journalled(request));
    let running_row = JournalRow {
        key,
        state: running(),
        pending: None,
        updated_at: Moment(1),
    };
    let stopped = run(
        Op::Stop,
        &cx(5),
        &Journal::holding(&running_row),
        postcard::to_allocvec(&ScopeKey { key }).unwrap(),
        &gate,
    )
    .unwrap();
    let asked = written(&stopped).expect("the stop is journalled as pending");
    assert_eq!(
        gate.sent.take().len(),
        1,
        "the first effect reached the host once"
    );
    let mut later = cx(9);
    later.act = id("second act");
    let answer = run(
        Op::Launch,
        &later,
        &Journal::holding(&asked),
        postcard::to_allocvec(&launch(key)).unwrap(),
        &gate,
    )
    .unwrap();
    assert_eq!(
        answer.output,
        postcard::to_allocvec(&ScopeState::NotKnown).unwrap(),
        "the repeat reads as the pending launch did"
    );
    assert_eq!(written(&answer), None, "no second intent is journalled");
    assert!(
        gate.sent.borrow().is_empty(),
        "nothing reaches the host a second time"
    );
}

/// A force passes a graceful stop that is pending and one the host took, and is asked until the unit is seen to have
/// ended. Nothing passes a pending force: not a graceful stop, and not the late answer to the one before it.
#[test]
fn a_force_stop_passes_a_graceful_one_and_is_passed_by_none() {
    let key = id("scope key");
    let stop = |kind| postcard::to_allocvec(&ScopeStop { key, kind }).unwrap();
    let (graceful, force) = (stop(None), stop(Some(StopKind::Force)));
    assert_eq!(graceful, postcard::to_allocvec(&ScopeKey { key }).unwrap());
    // One stop over `journal`: the row it writes, if any, and the bodies that reached the host.
    let ask = |journal: &JournalRow, args: &Vec<u8>, number| {
        let request = RequestKey {
            act: id("this act"),
            number,
        };
        let gate = Gate::answering(PortAnswer::Journalled(request));
        let held = Journal::holding(journal);
        let answer = run(Op::Stop, &cx(9), &held, args.clone(), &gate).unwrap();
        let sent: Vec<_> = gate.sent.take();
        let bodies: Vec<_> = sent.into_iter().map(|(_, frame)| frame.body).collect();
        (written(&answer), bodies)
    };
    let nothing = (None, vec![]);
    let row = |state| JournalRow {
        key,
        state,
        pending: None,
        updated_at: Moment(1),
    };
    let (asked, sent) = ask(&row(running()), &graceful, 1);
    let asked = asked.expect("a graceful stop is pending");
    assert_eq!(sent, vec![graceful.clone()]);
    assert_eq!(ask(&asked, &graceful, 2), nothing);

    let (forced, sent) = ask(&asked, &force, 3);
    let forced = forced.expect("a force is pending in its place");
    assert_eq!(sent, vec![force.clone()]);
    let pending = forced.pending.clone().expect("a force is pending");
    assert_eq!((pending.request.number, pending.at), (3, Moment(9)));
    assert_eq!(ask(&forced, &force, 4), nothing);
    assert_eq!(ask(&forced, &graceful, 5), nothing);
    let answered = |number| OutcomeTold {
        act: id("this act"),
        request: number,
        port: PORT,
        outcome: OutsideOutcome::Sent {
            answer: FarAnswer {
                status: 200,
                body: postcard::to_allocvec(&ScopeState::Stopping).unwrap(),
                ..FarAnswer::default()
            }
            .encode(),
        },
    };
    let held = Journal::holding(&forced);
    assert_eq!(
        settle(&held, answered(1)),
        None,
        "the graceful one's answer"
    );
    let taken = settle(&held, answered(3)).expect("the force's own answer");
    assert_eq!((taken.state, taken.pending), (ScopeState::Stopping, None));

    // The host took a stop and the unit is not empty yet: a graceful one has nothing to add, a force has.
    let stopping = row(ScopeState::Stopping);
    assert_eq!(ask(&stopping, &graceful, 6), nothing);
    assert_eq!(ask(&stopping, &force, 7).1, vec![force.clone()]);
    assert_eq!(ask(&row(ended()), &force, 8), nothing);
}

/// What the host tells beside the state reaches the caller as the host sent it; the journal keeps the state alone.
#[test]
fn a_look_up_hands_on_the_stop_and_the_checkpoint_the_host_tells_of() {
    let key = id("scope key");
    let seen = ScopeSeen {
        state: ScopeState::Stopping,
        told: Some(ScopeTold {
            stop: Some(StopKind::Force),
            checkpoint: Some(CheckpointSeen {
                digest: BlobHash::of(b"checkpoint"),
                at: Moment(7),
            }),
        }),
    };
    let body = postcard::to_allocvec(&seen).unwrap();
    let ask = |body: Vec<u8>| {
        let args = postcard::to_allocvec(&ScopeKey { key }).unwrap();
        let gate = Gate::replying(200, body);
        run(Op::LookUp, &cx(9), &Journal::default(), args, &gate)
    };
    let looked = ask(body.clone()).unwrap();
    assert_eq!(looked.output, body);
    assert_eq!(written(&looked).unwrap().state, ScopeState::Stopping);
    let cut = ask(body[..body.len() - 1].to_vec());
    assert_eq!(cut.unwrap_err().word, BAD_ANSWER);
}

#[test]
fn reads_hand_on_the_host_answer_and_bad_input_or_a_denial_leaves_nothing() {
    let cx = cx(9);
    let key = id("scope key");
    let none = Journal::default();
    let word = |result: Result<Answer, Refusal>| result.unwrap_err().word;
    let scope_key = postcard::to_allocvec(&ScopeKey { key }).unwrap();
    let ask = ScopeOutputAsk {
        key,
        name: "out".into(),
        from: 0,
        len: 3,
    };
    let ask = postcard::to_allocvec(&ask).unwrap();
    // Output is the host's bytes as sent, with no length before them.
    let raw = vec![0xff, 0, 7];
    let output = run(
        Op::Output,
        &cx,
        &none,
        ask.clone(),
        &Gate::replying(200, raw.clone()),
    );
    assert_eq!(output.unwrap().output, raw);
    let refused = run(
        Op::Output,
        &cx,
        &none,
        ask.clone(),
        &Gate::replying(404, raw),
    );
    assert_eq!(word(refused), UNANSWERED);
    // A look-up hands on the live answer, updates the journal state, and keeps pending unchanged.
    let pending = Pending {
        operation: Op::Stop.under(PORT),
        request: RequestKey {
            act: id("earlier act"),
            number: 0,
        },
        at: Moment(5),
    };
    let stopping = Journal::holding(&JournalRow {
        key,
        state: running(),
        pending: Some(pending.clone()),
        updated_at: Moment(5),
    });
    let live = postcard::to_allocvec(&ScopeState::Stopping).unwrap();
    let gate = Gate::replying(200, live.clone());
    let looked = run(Op::LookUp, &cx, &stopping, scope_key.clone(), &gate).unwrap();
    assert_eq!(looked.output, live);
    assert_eq!(
        written(&looked),
        Some(JournalRow {
            key,
            state: ScopeState::Stopping,
            pending: Some(pending),
            updated_at: cx.at,
        })
    );
    // Look-up on a fresh key records the observed state with no pending effect.
    let run_bytes = postcard::to_allocvec(&running()).unwrap();
    let fresh = run(
        Op::LookUp,
        &cx,
        &none,
        scope_key.clone(),
        &Gate::replying(200, run_bytes.clone()),
    )
    .unwrap();
    assert_eq!(fresh.output, run_bytes);
    assert_eq!(
        written(&fresh),
        Some(JournalRow {
            key,
            state: running(),
            pending: None,
            updated_at: cx.at,
        })
    );
    // While a launch is pending, NotKnown keeps CannotTell and pending unchanged in the journal.
    let launch_pending = Pending {
        operation: Op::Launch.under(PORT),
        request: RequestKey {
            act: id("launch act"),
            number: 1,
        },
        at: Moment(4),
    };
    let pending_launch = Journal::holding(&JournalRow {
        key,
        state: ScopeState::CannotTell,
        pending: Some(launch_pending.clone()),
        updated_at: Moment(4),
    });
    let not_known = postcard::to_allocvec(&ScopeState::NotKnown).unwrap();
    let quiet = run(
        Op::LookUp,
        &cx,
        &pending_launch,
        scope_key.clone(),
        &Gate::replying(200, not_known.clone()),
    )
    .unwrap();
    assert_eq!(quiet.output, not_known);
    assert_eq!(
        written(&quiet),
        Some(JournalRow {
            key,
            state: ScopeState::CannotTell,
            pending: Some(launch_pending),
            updated_at: cx.at,
        })
    );
    // A confirmed end stands in the journal even after cleanup reports NotKnown.
    let ended_row = Journal::holding(&JournalRow {
        key,
        state: ended(),
        pending: None,
        updated_at: Moment(6),
    });
    let after_clean = run(
        Op::LookUp,
        &cx,
        &ended_row,
        scope_key.clone(),
        &Gate::replying(200, not_known.clone()),
    )
    .unwrap();
    assert_eq!(after_clean.output, not_known);
    assert_eq!(
        written(&after_clean),
        Some(JournalRow {
            key,
            state: ended(),
            pending: None,
            updated_at: cx.at,
        })
    );
    let unreadable = run(
        Op::LookUp,
        &cx,
        &none,
        scope_key.clone(),
        &Gate::replying(200, vec![9]),
    );
    assert_eq!(word(unreadable), BAD_ANSWER);
    // Unreadable input on each of the seven is refused before anything leaves or is journalled;
    // describe takes no bytes at all.
    for (op, args) in [
        (Op::Describe, vec![0]),
        (Op::Launch, scope_key.clone()),
        (Op::LookUp, vec![]),
        (Op::Stop, vec![0xff]),
        (Op::Signal, scope_key.clone()),
        (Op::Output, scope_key.clone()),
        (Op::Forget, [scope_key.clone(), vec![0]].concat()),
    ] {
        let gate = Gate::answering(PortAnswer::Journalled(RequestKey {
            act: cx.act,
            number: 0,
        }));
        assert_eq!(word(run(op, &cx, &none, args, &gate)), BAD_INPUT);
        assert!(gate.sent.borrow().is_empty());
    }
    // Gate's denial is the answer, and nothing is journalled.
    let signal = ScopeSignal {
        key,
        signal: Signal::Warning,
    };
    let denied = Refusal::new(Name::new("gate.denied"), "not this call");
    for (op, args) in [
        (Op::Describe, vec![]),
        (Op::Launch, postcard::to_allocvec(&launch(key)).unwrap()),
        (Op::LookUp, scope_key.clone()),
        (Op::Stop, scope_key.clone()),
        (Op::Signal, postcard::to_allocvec(&signal).unwrap()),
        (Op::Output, ask.clone()),
        (Op::Forget, scope_key.clone()),
    ] {
        let gate = Gate::answering(PortAnswer::Refused(denied.clone()));
        assert_eq!(run(op, &cx, &none, args, &gate), Err(denied.clone()));
        assert_eq!(gate.sent.borrow().len(), 1);
    }
}

#[test]
fn the_fills_match_the_gpu_port_and_walk_output_as_raw_bytes() {
    use core_pack_api::{FormNames, forms::Walked};
    use pack_gpu_jobs::{forms::names, ports};

    let d = declaration();
    let mut walked = FormNames::default();
    forms(&mut walked);
    walked.against(&d).unwrap();
    let raw = (names::SCOPE_OUTPUT_BYTES, Walked::Bytes);
    assert!(walked.0.contains(&raw));
    assert_eq!(walked.0.len(), 11);
    let distinct: std::collections::BTreeSet<_> = walked.0.iter().map(|(n, _)| n).collect();
    assert_eq!(distinct.len(), 11);
    assert_eq!(
        (
            d.ports_filled.len(),
            d.ports_offered.len(),
            d.ports_offered[0].operations.len(),
            d.verbs.len(),
        ),
        (1, 1, 7, 8)
    );

    let gpu = pack_gpu_jobs::declaration();
    let scope = gpu
        .ports_offered
        .iter()
        .find(|p| p.name == ports::SCOPE)
        .unwrap();
    let host = &d.ports_offered[0];
    assert_eq!(host.name, PORT);
    assert_eq!(scope.operations.len(), host.operations.len());
    for op in Op::ALL {
        let inside = scope.operation(&op.under(ports::SCOPE)).unwrap();
        let fill = d.verbs.iter().find(|v| v.name == op.under(PACK)).unwrap();
        assert_eq!(fill.input, inside.request);
        assert_eq!(fill.output, inside.answer);
        assert_eq!(fill.power, fill.name);
        let outside = host.operation(&op.under(PORT)).unwrap();
        assert_eq!(outside.request, REQUEST_FRAME);
        assert_eq!(outside.answer, FAR_ANSWER);
        let reach = match op {
            Op::Describe | Op::LookUp | Op::Output => Reach::ReadOutside,
            _ => Reach::EffectOutside,
        };
        assert_eq!(outside.reach, reach);
        assert_eq!(outside.look_up, reach == Reach::EffectOutside);
        assert!(!outside.safe_to_repeat && !outside.awaited);
    }
}

#[test]
fn the_outcome_entry_is_core_only_and_every_effect_reports_to_it() {
    let d = declaration();
    let verb = |name: &Name| d.verbs.iter().find(|v| &v.name == name).unwrap();
    // The journal table's writes are unguarded; each host mutation is guarded.
    let guards: Vec<(&str, bool)> = d
        .effects
        .iter()
        .map(|e| (e.name.as_str(), e.guarded))
        .collect();
    assert_eq!(
        guards,
        [
            ("linux-scope.journal", false),
            ("linux-scope.host.launch", true),
            ("linux-scope.host.stop", true),
            ("linux-scope.host.signal", true),
            ("linux-scope.host.forget", true),
        ]
    );
    let outcome = verb(&OUTCOME);
    assert_eq!(outcome.callers, Callers::CoreOnly);
    let shape = (&outcome.power, &outcome.input, &outcome.output);
    assert_eq!(shape, (&OUTCOME, &OUTCOME_TOLD, &NOTHING));
    assert!(outcome.ports.is_empty() && outcome.fills.is_none());
    assert_eq!(outcome.effects, [JOURNAL]);
    for op in Op::ALL {
        let entry = verb(&op.under(PACK));
        let effect = op.class() != RequestClass::Read;
        assert_eq!(entry.callers, Callers::CoreOnly);
        assert_eq!(entry.fills, Some(PortCall::new(SCOPE, op.under(SCOPE))));
        assert_eq!(entry.ports, vec![PortCall::new(PORT, op.under(PORT))]);
        assert_eq!(entry.on_outcome, effect.then_some(OUTCOME));
        let host = op.under(PORT);
        let declared = d.effects.iter().find(|e| e.name == host);
        assert_eq!(declared.map(|e| e.guarded), effect.then_some(true));
        if effect {
            assert!(entry.is_write());
            assert_eq!(entry.effects, [JOURNAL, host]);
        } else if op == Op::LookUp {
            assert!(entry.is_write());
            assert_eq!(entry.effects, [JOURNAL]);
        } else {
            assert!(!entry.is_write());
            assert!(entry.effects.is_empty());
        }
    }
    assert_eq!(d.grant_asked.powers.len(), 8);
    assert!(
        d.verbs
            .iter()
            .all(|v| d.grant_asked.powers.contains(&v.power))
    );
}

#[test]
fn reads_input_accepts_only_canonical_frames_of_declared_verbs() {
    let body = body();
    let key = id("scope key");
    let frame = |args: Vec<u8>| {
        ActInput {
            args,
            ..ActInput::default()
        }
        .encode()
    };
    let scope_key = postcard::to_allocvec(&ScopeKey { key }).unwrap();
    let signal = postcard::to_allocvec(&ScopeSignal {
        key,
        signal: Signal::Warning,
    })
    .unwrap();
    let ask = postcard::to_allocvec(&ScopeOutputAsk {
        key,
        name: "out".into(),
        from: 0,
        len: 4,
    })
    .unwrap();
    let told = postcard::to_allocvec(&OutcomeTold {
        act: id("act"),
        request: 0,
        port: PORT,
        outcome: OutsideOutcome::NotConfirmed,
    })
    .unwrap();
    let cases = [
        (Op::Describe.under(PACK), vec![], vec![0]),
        (
            Op::Launch.under(PACK),
            postcard::to_allocvec(&launch(key)).unwrap(),
            scope_key.clone(),
        ),
        (Op::LookUp.under(PACK), scope_key.clone(), vec![]),
        (Op::Stop.under(PACK), scope_key.clone(), vec![0xff]),
        (Op::Signal.under(PACK), signal, scope_key.clone()),
        (Op::Output.under(PACK), ask, scope_key.clone()),
        (
            Op::Forget.under(PACK),
            scope_key.clone(),
            [scope_key, vec![0]].concat(),
        ),
        (OUTCOME, told, vec![0xff]),
    ];
    for (verb, good, bad) in cases {
        let encoded = frame(good.clone());
        assert!(body.reads_input(&verb, &encoded), "{verb} valid frame");
        assert!(!body.reads_input(&verb, &frame(bad)), "{verb} bad args");
        assert!(!body.reads_input(&verb, &[]), "{verb} empty frame");
        assert!(!body.reads_input(&verb, &[0xff, 0xff]), "{verb} bad frame");
        let trailing = [encoded, vec![0]].concat();
        assert!(!body.reads_input(&verb, &trailing), "{verb} trailing byte");
        let with_place = ActInput {
            place: Some(place()),
            args: good,
            ..ActInput::default()
        }
        .encode();
        assert!(!body.reads_input(&verb, &with_place), "{verb} extra place");
    }
    assert!(!body.reads_input(&Name::new("linux-scope.unknown"), &frame(vec![])));
}
