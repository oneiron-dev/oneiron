use crate::*;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{BlobHash, Draft, Row, RowKey, Want};
use core_pack_api::{
    ActInput, Answer, CompiledBody, FarAnswer, LookUpVerdict, OutcomeTold, OutsideOutcome,
    PortAnswer, PortCall, RequestFrame, RequestKey,
};
use forms::*;
use proofs_host::models::{BodyAlone, Rows, call_of_a_person, encode, id, stamp};

#[path = "../../declaration_pin.rs"]
mod declaration_pin;

#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.2.0 d6f2071677d3ce3d533299bbf5d922551500264eb5beb8585a6de7756a34af31",
    );
}

fn name(prefix: &str, op: &str) -> Name {
    Name::parse(&format!("{prefix}.{op}")).unwrap()
}

fn running() -> ScopeState {
    ScopeState::Running { cutoff_at: Some(Moment(90)) }
}

fn ended() -> ScopeState {
    let end = End { cause: Name::new("gpu.exited"), occupied_ms: 40, exit: Some(0), checkpoint: None };
    let output = ScopeOutput { name: "out".into(), hash: BlobHash::of(b"out"), bytes: 3 };
    ScopeState::Ended { end, outputs: vec![output] }
}

fn row(state: ScopeState) -> JournalRow {
    JournalRow { key: id("key"), state, pending: None, updated_at: Moment(1) }
}

fn args(op: &str) -> Vec<u8> {
    let key = id("key");
    match op {
        "describe" => vec![],
        "launch" => encode(&ScopeLaunch {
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
        }),
        "signal" => encode(&ScopeSignal { key, signal: Signal::Warning }),
        "output" => encode(&ScopeOutputAsk { key, name: "out".into(), from: 0, len: 3 }),
        "stop_force" => encode(&ScopeStop { key, kind: Some(StopKind::Force) }),
        "look_up" | "stop" | "forget" => encode(&ScopeKey { key }),
        _ => panic!("unexpected operation {op}"),
    }
}

fn stored(draft: Draft) -> Row {
    Row::new(draft.kind, draft.place, stamp("journal"), draft.body)
}

/// Drive one public entry. An empty reply queue rules out even a single host send.
fn invoke(
    op: &str,
    input: Vec<u8>,
    before: Option<&JournalRow>,
    reply: Option<PortAnswer>,
) -> Result<Answer, Refusal> {
    let place = Place::whole_world(id("home"));
    let mut cx = call_of_a_person(place, 9, Default::default());
    if let Some(PortAnswer::Journalled(request)) = &reply {
        cx.act = request.act;
        cx.at = Moment(5);
    }
    let mut rows = Rows::default();
    if let Some(journal) = before {
        let key = RowKey::by_id(JOURNAL, journal.key);
        let draft = Draft::in_form(key.clone(), JOURNAL, place, journal).unwrap();
        rows.0.insert(key, stored(draft));
    }
    let body = body();
    let host_expected = reply.is_some();
    let act = cx.act;
    let core = BodyAlone::new(&body, cx, rows, reply);
    let answer = core.call(&name("linux-scope", op), input.clone());
    assert!(core.verbs.into_inner().is_empty());
    let ports = core.ports.into_inner();
    assert_eq!(ports.len(), usize::from(host_expected), "{op}");
    if let [(port, bytes, bound)] = &ports[..] {
        assert_eq!(port, &PortCall::new(PORT, name(HOST, op)));
        assert!(bound.is_none());
        let frame = RequestFrame::read(bytes).unwrap();
        assert_eq!((&*frame.host, &*frame.method), (HOST, "POST"));
        assert_eq!(frame.path, format!("/scope/{op}"));
        assert_eq!(frame.body, input);
        assert_eq!(frame.look_up.is_some(), EFFECTS.contains(&op));
        if let Some(probe) = frame.look_up {
            assert_eq!((&*probe.method, &*probe.path), ("GET", "/scope/receipt"));
            assert_eq!(probe.query, [
                ("key".to_string(), id("key").to_hex()),
                ("op".to_string(), op.to_string()),
                ("act".to_string(), act.to_hex()),
            ]);
        }
    }
    answer
}

fn written(answer: Answer) -> Option<JournalRow> {
    let mut wants = answer.batch.wants.into_iter();
    let Want::Put(draft) = wants.next()? else { panic!("expected journal write") };
    assert!(wants.next().is_none());
    let journal: JournalRow = stored(draft.clone()).read_in_form().unwrap();
    assert_eq!((draft.key, draft.kind), (RowKey::by_id(JOURNAL, journal.key), JOURNAL));
    Some(journal)
}

fn send(op: &str, before: Option<&JournalRow>, number: u32) -> JournalRow {
    let request = RequestKey { act: id(op), number };
    let verb = op.strip_suffix("_force").unwrap_or(op);
    let answer = invoke(verb, args(op), before, Some(PortAnswer::Journalled(request))).unwrap();
    let waiting = if op == "launch" { ScopeState::NotKnown } else { ScopeState::CannotTell };
    assert_eq!(answer.output, encode(&waiting));
    let pending = Pending { operation: name(HOST, op), request, at: Moment(5) };
    let asked = written(answer).unwrap();
    assert_eq!(asked.pending.as_ref(), Some(&pending));
    assert_eq!(asked.updated_at, pending.at);
    assert_eq!(asked.key, id("key"));
    asked
}

fn suppressed(op: &str, before: &JournalRow, state: ScopeState) {
    let verb = op.strip_suffix("_force").unwrap_or(op);
    let answer = invoke(verb, args(op), Some(before), None).unwrap();
    assert_eq!(answer.output, encode(&state));
    assert_eq!(written(answer), None);
}

fn far(status: u16, body: Vec<u8>) -> FarAnswer {
    FarAnswer { status, body, ..FarAnswer::default() }
}

fn evidence(state: &ScopeState) -> OutsideOutcome {
    OutsideOutcome::Sent { answer: far(200, encode(state)).encode() }
}

fn told(row: &JournalRow, outcome: OutsideOutcome) -> OutcomeTold {
    let RequestKey { act, number } = row.pending.as_ref().unwrap().request;
    OutcomeTold { act, request: number, port: PORT, outcome }
}

fn settle(before: &JournalRow, answer: OutcomeTold) -> Option<JournalRow> {
    let result = invoke("outcome", encode(&answer), Some(before), None).unwrap();
    assert!(result.output.is_empty());
    written(result)
}

fn inconclusive() -> Vec<FarAnswer> {
    let missing = encode(&ScopeState::NotKnown);
    let observed = encode(&running());
    let cut = observed[..observed.len() - 1].to_vec();
    vec![
        far(404, vec![]), far(404, missing.clone()),
        far(503, observed), far(503, missing.clone()),
        far(200, vec![]), far(200, vec![9]), far(200, vec![2, 0]),
        far(200, vec![0x82, 0]), // Overlong Stopping discriminant.
        far(200, cut), far(200, [missing, vec![0]].concat()),
        far(200, encode(&ScopeState::CannotTell)),
    ]
}

const READS: [&str; 3] = ["describe", "look_up", "output"];
const EFFECTS: [&str; 4] = ["launch", "stop", "signal", "forget"];

#[test]
fn a_receipt_is_taken_only_for_an_observed_state_and_never_authorizes_a_retry() {
    let host = body();
    for op in READS.into_iter().chain(EFFECTS) {
        let operation = name(HOST, op);
        let check = |answer: FarAnswer, taken| {
            let actual = host.read_look_up(&operation, &answer);
            let expected = if taken { LookUpVerdict::Taken(answer) } else { LookUpVerdict::CannotTell };
            assert_eq!(actual, expected, "{op}");
        };
        for answer in inconclusive() {
            check(answer, false);
        }
        check(far(200, encode(&ScopeState::NotKnown)), op == "forget");
        for state in [running(), ScopeState::Stopping, ended()] {
            check(far(200, encode(&state)), EFFECTS.contains(&op));
        }
    }
}

#[test]
fn an_outcome_settles_only_its_own_pending_effect_and_only_on_evidence() {
    use ScopeState::*;
    let launch = send("launch", None, 2);
    let good = told(&launch, evidence(&running()));
    for wrong in [
        OutcomeTold { port: SCOPE, ..good.clone() },
        OutcomeTold { act: id("other"), ..good.clone() },
        OutcomeTold { request: 3, ..good },
    ] {
        assert_eq!(settle(&launch, wrong), None);
    }
    let mut cut = far(200, encode(&running())).encode();
    cut.pop();
    let invalid = [
        OutsideOutcome::NotConfirmed,
        OutsideOutcome::Failed { word: UNANSWERED },
        OutsideOutcome::Sent { answer: cut },
        OutsideOutcome::Sent { answer: vec![0xff] },
    ];
    let malformed = inconclusive().into_iter().map(|reply| OutsideOutcome::Sent { answer: reply.encode() });
    for outcome in malformed.chain(invalid) {
        assert_eq!(settle(&launch, told(&launch, outcome.clone())), None, "{outcome:?}");
    }
    let settled = |state| Some(JournalRow { updated_at: Moment(9), ..row(state) });
    for (number, op) in EFFECTS.into_iter().enumerate() {
        let pending = send(op, None, 10 + number as u32);
        assert_eq!(pending.state, CannotTell);
        for state in [running(), Stopping, ended()] {
            assert_eq!(settle(&pending, told(&pending, evidence(&state))), settled(state), "{op}");
        }
        for state in [CannotTell, running(), Stopping] {
            let standing = JournalRow { state, ..pending.clone() };
            for seen in [NotKnown, CannotTell] {
                assert_eq!(settle(&standing, told(&standing, evidence(&seen))), None, "{op}");
            }
        }
    }
    let forgetting = send("forget", Some(&row(ended())), 16);
    let after = |state| settle(&forgetting, told(&forgetting, evidence(&state)));
    let cleared = Ended {
        end: End { cause: Name::new("gpu.stopped"), occupied_ms: 0, exit: None, checkpoint: None },
        outputs: vec![],
    };
    assert_eq!(after(NotKnown), settled(ended()));
    assert_eq!(after(cleared), settled(ended()));
    assert_eq!(after(CannotTell), None);
}

#[test]
fn a_repeat_launch_under_the_same_key_while_an_effect_is_pending_sends_nothing_to_the_host() {
    for op in ["stop", "signal", "forget"] {
        let before = row(if op == "forget" { ended() } else { running() });
        let pending = send(op, Some(&before), 3);
        assert_eq!(pending.state, before.state);
        suppressed(op, &pending, ScopeState::CannotTell);
        suppressed("launch", &pending, ScopeState::NotKnown);
    }
    let launch = send("launch", None, 4);
    suppressed("launch", &launch, ScopeState::NotKnown);
}

#[test]
fn a_force_stop_passes_a_graceful_one_and_is_passed_by_none() {
    use ScopeState::*;
    assert_eq!(args("stop"), encode(&ScopeStop { key: id("key"), kind: None }));
    let graceful = send("stop", Some(&row(running())), 1);
    suppressed("stop", &graceful, CannotTell);
    let forced = send("stop_force", Some(&graceful), 3);
    for op in ["stop", "stop_force"] {
        suppressed(op, &forced, CannotTell);
    }
    assert_eq!(settle(&forced, told(&graceful, evidence(&Stopping))), None);
    let taken = settle(&forced, told(&forced, evidence(&Stopping))).unwrap();
    assert_eq!((taken.state, taken.pending), (Stopping, None));
    suppressed("stop", &row(Stopping), Stopping);
    send("stop_force", Some(&row(Stopping)), 7);
    suppressed("stop_force", &row(ended()), ended());
}

#[test]
fn reads_relay_host_bytes_and_only_observations_change_the_journal() {
    use ScopeState::*;
    fn read(op: &str, before: Option<&JournalRow>, status: u16, bytes: Vec<u8>) -> Result<Answer, Refusal> {
        let reply = PortAnswer::Answered(far(status, bytes).encode());
        invoke(op, args(op), before, Some(reply))
    }
    let raw = vec![0xff, 0, 7];
    assert_eq!(read("output", None, 200, raw.clone()).unwrap().output, raw);
    assert_eq!(read("output", None, 404, raw).unwrap_err().word, UNANSWERED);
    let seen = ScopeSeen {
        state: Stopping,
        told: Some(ScopeTold {
            stop: Some(StopKind::Force),
            checkpoint: Some(CheckpointSeen { digest: BlobHash::of(b"checkpoint"), at: Moment(7) }),
        }),
    };
    let bytes = encode(&seen);
    for bad in [vec![9], bytes[..bytes.len() - 1].to_vec()] {
        assert_eq!(read("look_up", None, 200, bad).unwrap_err().word, BAD_ANSWER);
    }
    let stop = send("stop", Some(&row(running())), 4);
    let launch = send("launch", None, 5);
    for (before, live, state) in [
        (None, bytes, Stopping),
        (None, encode(&running()), running()),
        (Some(stop), encode(&Stopping), Stopping),
        (Some(launch), encode(&NotKnown), CannotTell),
        (Some(row(ended())), encode(&NotKnown), ended()),
        (Some(row(running())), encode(&NotKnown), CannotTell),
        (Some(row(NotKnown)), encode(&NotKnown), NotKnown),
    ] {
        let answer = read("look_up", before.as_ref(), 200, live.clone()).unwrap();
        assert_eq!(answer.output, live);
        let pending = before.and_then(|journal| journal.pending);
        let expected = JournalRow { pending, updated_at: Moment(9), ..row(state) };
        assert_eq!(written(answer), Some(expected));
    }
}

#[test]
fn canonical_inputs_reach_the_port_once_and_propagate_its_denial() {
    let scope = body();
    let denied = Refusal::new(Name::new("gate.denied"), "not this call");
    let frame = |args, place| ActInput { args, place, ..ActInput::default() }.encode();
    let key = args("look_up");
    for op in READS.into_iter().chain(EFFECTS).chain(["outcome"]) {
        let verb = name("linux-scope", op);
        let good = if op == "outcome" {
            encode(&OutcomeTold { act: id("act"), request: 0, port: PORT, outcome: OutsideOutcome::NotConfirmed })
        } else {
            let input = args(op);
            let result = invoke(op, input.clone(), None, Some(PortAnswer::Refused(denied.clone())));
            assert_eq!(result, Err(denied.clone()));
            input
        };
        let bad = match op {
            "describe" => vec![0],
            "look_up" => vec![],
            "stop" | "outcome" => vec![0xff],
            "forget" => [key.clone(), vec![0]].concat(),
            _ => key.clone(),
        };
        let valid = frame(good.clone(), None);
        assert!(scope.reads_input(&verb, &valid));
        assert_eq!(invoke(op, bad.clone(), None, None).unwrap_err().word, BAD_INPUT);
        for invalid in [
            vec![], vec![0xff, 0xff], frame(bad, None),
            [valid, vec![0]].concat(), frame(good, Some(Place::whole_world(id("home")))),
        ] {
            assert!(!scope.reads_input(&verb, &invalid), "{op}: {invalid:?}");
        }
    }
    assert!(!scope.reads_input(&Name::new("linux-scope.unknown"), &frame(vec![], None)));
}

#[test]
fn only_effects_are_guarded_and_report_to_a_core_only_outcome() {
    use core_pack_api::{FormNames, forms::Walked};
    use pack_gpu_jobs::{forms::names, ports};
    let d = declaration();
    assert_eq!(body().pin(), d.pin());
    let guide = FileDecl::of("PACK.md", include_bytes!("../PACK.md"));
    assert!(guide.len > 0 && d.files.contains(&guide));
    let mut walked = FormNames::default();
    forms(&mut walked);
    walked.against(&d).unwrap();
    assert!(walked.0.contains(&(names::SCOPE_OUTPUT_BYTES, Walked::Bytes)));
    let names: std::collections::BTreeSet<_> = walked.0.iter().map(|(n, _)| n).collect();
    assert_eq!((walked.0.len(), names.len()), (11, 11));
    let gpu = pack_gpu_jobs::declaration();
    let scope = gpu.ports_offered.iter().find(|p| p.name == ports::SCOPE).unwrap();
    let [host] = &d.ports_offered[..] else { panic!("one host port") };
    assert_eq!((host.name.clone(), host.operations.len(), scope.operations.len()), (PORT, 7, 7));
    assert_eq!((d.ports_filled.len(), d.verbs.len(), d.grant_asked.powers.len()), (1, 8, 8));
    let verb = |name: &Name| d.verbs.iter().find(|v| &v.name == name).unwrap();
    for entry in &d.verbs {
        assert_eq!(entry.callers, Callers::CoreOnly);
        assert_eq!(entry.power, entry.name);
        assert!(d.grant_asked.powers.contains(&entry.power));
    }
    let outcome = verb(&OUTCOME);
    assert_eq!((&outcome.input, &outcome.output), (&OUTCOME_TOLD, &NOTHING));
    assert!(outcome.ports.is_empty() && outcome.fills.is_none());
    assert_eq!(outcome.effects, [JOURNAL]);
    let declared: Vec<_> = d.effects.iter().map(|e| (e.name.clone(), e.guarded)).collect();
    let effects = EFFECTS.map(|op| (name(HOST, op), true));
    assert_eq!(declared, [vec![(JOURNAL, false)], effects.to_vec()].concat());
    for op in READS.into_iter().chain(EFFECTS) {
        let entry = verb(&name("linux-scope", op));
        let inside = scope.operation(&name("gpu.scope", op)).unwrap();
        let outside = host.operation(&name(HOST, op)).unwrap();
        let effect = EFFECTS.contains(&op);
        assert_eq!(entry.input, inside.request);
        assert_eq!(entry.output, inside.answer);
        assert_eq!(entry.fills, Some(PortCall::new(SCOPE, name("gpu.scope", op))));
        assert_eq!(entry.ports, [PortCall::new(PORT, name(HOST, op))]);
        assert_eq!(entry.on_outcome, effect.then_some(OUTCOME));
        let expected = match op {
            "look_up" => vec![JOURNAL],
            _ if effect => vec![JOURNAL, name(HOST, op)],
            _ => vec![],
        };
        assert_eq!(entry.is_write(), !expected.is_empty());
        assert_eq!(entry.effects, expected);
        assert_eq!((&outside.request, &outside.answer), (&REQUEST_FRAME, &FAR_ANSWER));
        assert_eq!(outside.reach, if effect { Reach::EffectOutside } else { Reach::ReadOutside });
        assert_eq!(outside.look_up, effect);
        assert!(!outside.safe_to_repeat && !outside.awaited);
    }
}
