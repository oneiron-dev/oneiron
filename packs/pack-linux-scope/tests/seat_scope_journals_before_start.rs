//! One rooted copy, the two production packs and a recording loopback host. No unit is run.

use core_checkin::{Author, Mode, ModeRow, ProofKind, Reply as Said, Subject, Whom, mode_row_id};
use core_gate::core_body::part_b::checkin::{self as checkin_verbs, AnswerArgs, ModeChange};
use core_gate::effect::{IntentRow, IntentState};
use core_gate::kinds::TABLE_INTENT;
use core_grant::Reach;
use core_pack_api::base::{
    Id, Purpose,
    register::{Name, Refusal},
};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{BlobHash, RowKey, View, Want};
use core_pack_api::{
    ActContext, Answer, CompiledBody, CoreCalls, FarAnswer, HookOutcome, HookPoint, LookUpVerdict,
    Pin, RequestFrame,
};
use pack_gpu_jobs::forms::*;
use pack_gpu_jobs::{keys, scope_bounds, verbs, words};
use pack_linux_scope::{self as linux, HOST, LinuxScopeBody, forms::JournalRow};
use proofs_host::{Answer as Reply, Build, Route, Seen, Service, Vault, decode, done};
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::{Arc, Mutex};

const UNIT: Name = Name::new("linux-scope.form.unit");
const JOURNAL: Name = Name::new("linux-scope.journal");
const DATA: &[u8] = b"\x00result\xff";
const FILE: &str = "result.bin";
const PASS: u64 = 31_000; // past both GPU loop cadences

fn world() -> Place {
    Place::whole_world(Id::of(Purpose::new("linux-scope.test_world"), &[b"home"]))
}

fn facts(running: Vec<RunningHere>, ended: Vec<Id>) -> ScopeFacts {
    ScopeFacts {
        machine: Id::of(Purpose::new("linux-scope.test_machine"), &[b"cpu"]),
        scopes: vec![UNIT],
        bounds: [REQUIRE_DEFAULT, scope_bounds::MINIMUM_CONTRACT].concat(),
        tools: vec![],
        warm: vec![],
        devices: vec![],
        threads_total: 4,
        threads_free: 4,
        memory_total_mib: 1024,
        memory_free_mib: 1024,
        disk_free_mib: 1024,
        running,
        ended,
        ready: true,
        drained_since: None,
    }
}

/// How the host ends a unit it was told to stop.
fn ended() -> ScopeState {
    ScopeState::Ended {
        end: End {
            cause: words::STOPPED,
            occupied_ms: 150_000,
            exit: None,
            checkpoint: None,
        },
        outputs: vec![ScopeOutput {
            name: FILE.into(),
            hash: BlobHash::of(DATA),
            bytes: DATA.len() as u64,
        }],
    }
}

fn ok(value: &impl serde::Serialize) -> Reply {
    Reply::new(200, postcard::to_allocvec(value).unwrap())
}

struct Unit {
    key: Option<Id>,
    state: ScopeState,
    lose_reply: bool,
}

impl Unit {
    fn answer(&mut self, request: &Seen) -> Reply {
        match request.path.as_str() {
            "/scope/describe" => {
                let (mut running, mut ended) = (vec![], vec![]);
                match (self.key, &self.state) {
                    (Some(key), ScopeState::Running { cutoff_at }) => running.push(RunningHere {
                        key,
                        cutoff_at: *cutoff_at,
                    }),
                    (Some(key), ScopeState::Ended { .. }) => ended.push(key),
                    _ => {}
                }
                ok(&facts(running, ended))
            }
            "/scope/launch" => {
                let launch: ScopeLaunch = decode(&request.body);
                self.key = Some(launch.key);
                if self.lose_reply {
                    return Reply::as_written(Vec::new()); // close without even a status
                }
                self.state = ScopeState::Running {
                    cutoff_at: launch.cutoff_at,
                };
                ok(&self.state)
            }
            "/scope/look_up" | "/scope/signal" => ok(&self.state),
            "/scope/stop" => {
                self.state = ended();
                ok(&self.state)
            }
            "/scope/output" => Reply::new(200, DATA),
            "/scope/forget" => {
                self.key = None;
                // The host forgets the key. NotKnown settles the forget, not the confirmed end.
                self.state = ScopeState::NotKnown;
                ok(&self.state)
            }
            _ => Reply::new(404, Vec::new()),
        }
    }
}

fn endpoint(lose_reply: bool) -> (Service, Arc<Mutex<Unit>>) {
    let unit = Arc::new(Mutex::new(Unit {
        key: None,
        state: ScopeState::NotKnown,
        lose_reply,
    }));
    let served = unit.clone();
    let host = Service::start(vec![
        Route::new("POST", "/scope/*", move |req| {
            served.lock().unwrap().answer(req)
        }),
        Route::new("GET", "/scope/receipt", |_| Reply::new(404, Vec::new())),
    ]);
    (host, unit)
}

fn workload() -> WorkloadPin {
    WorkloadPin {
        spec: b"cpu fixture".to_vec(),
        scope_form: UNIT,
        args: vec!["--test".into()],
        request: Request {
            threads: 1,
            memory_mib: 64,
            disk_mib: 8,
            ..Request::default()
        },
        network: NETWORK_NONE,
        require: vec![],
        outputs: vec![FILE.into()],
        retry_safe: false,
        resumable: false,
    }
}

/// One rooted copy with both production packs installed, the host port reaching the recording endpoint.
fn installed(host: &Service, body: impl CompiledBody + Send + Sync + 'static) -> Vault {
    let gpu = pack_gpu_jobs::declaration();
    let linux = linux::declaration();
    let build = Build::default()
        .with_pack(gpu.clone(), pack_gpu_jobs::body())
        .with_pack(linux.clone(), body)
        .reaching(HOST, host);
    let mut vault = Vault::open(build);
    vault.install(&gpu);
    vault.install(&linux);
    vault
}

/// The Owner sets a machine Setting; a risky one is confirmed by him.
fn set(vault: &mut Vault, key: Name, value: Value) {
    let answer = vault.set(None, key, value);
    vault.done_or_confirmed(answer, &Name::new("setting.set"));
}

/// The opt-in: this pack fills the machine's scope, and the machine runs work.
fn opt_in(vault: &mut Vault) {
    set(
        vault,
        keys::SCOPE_FILLED_BY,
        Value::Text(linux::PACK.to_string()),
    );
    set(vault, keys::MACHINE_EXECUTION, Value::Name(Name::new("on")));
}

fn place(host: &Service, body: impl CompiledBody + Send + Sync + 'static) -> (Vault, Id) {
    let mut vault = installed(host, body);
    opt_in(&mut vault);
    let order = placed(&mut vault);
    (vault, order)
}

fn order_of(workload: Id, cutoff_ms: Option<u64>) -> PlaceArgs {
    PlaceArgs {
        workload,
        request: None,
        cutoff_ms,
        limits: Limits::default(),
        wishes: Wishes::default(),
        class: OrderClass::Normal,
        wait: Wait::Open,
        retry_on: vec![],
        rent_from: None,
        after: None,
        output_to: None,
    }
}

/// The Owner pins the CPU workload and places one order of it.
fn placed(vault: &mut Vault) -> Id {
    let WorkloadRef { workload } = vault.owner(verbs::WORKLOAD_PIN, &workload(), world());
    let args = order_of(workload, Some(150_000));
    let result: OrderOutcome = vault.owner(verbs::ORDER_PLACE, &args, world());
    result.order
}

fn read(vault: &mut Vault, order: Id) -> OrderSeen {
    vault.owner(verbs::ORDER_READ, &OrderRef { order }, world())
}

fn requested(vault: &mut Vault, order: Id) -> AttemptRow {
    for _ in 0..3 {
        vault.tick_after(PASS);
        let seen = read(vault, order);
        if let [(1, attempt)] = seen.attempts.as_slice() {
            assert_eq!(attempt.phase, AttemptPhase::Asked);
            assert_eq!(seen.placements[0].1.key, attempt.key);
            assert_eq!(attempt.machine, facts(vec![], vec![]).machine);
            return attempt.clone();
        }
    }
    panic!("no launch: {:?}", read(vault, order));
}

fn journal(vault: &mut Vault, key: Id) -> JournalRow {
    let (_, row) = vault
        .stored_rows()
        .into_iter()
        .find(|(k, _)| *k == RowKey::by_id(JOURNAL, key))
        .unwrap();
    assert_eq!(row.kind, JOURNAL);
    vault.reopen();
    let journal: JournalRow = row.read_in_form().unwrap();
    assert_eq!(journal.key, key);
    journal
}

fn sent(host: &Service, suffix: &str) -> Vec<Seen> {
    host.seen()
        .into_iter()
        .filter(|r| r.path == format!("/scope/{suffix}"))
        .collect()
}

// Inspect pending sends before the next tick, while Gate still holds the original frames.
fn unsent(vault: &mut Vault) -> Vec<IntentRow> {
    let intents = vault
        .stored_rows()
        .into_iter()
        .filter(|(k, _)| k.table == TABLE_INTENT)
        .map(|(k, r)| {
            let intent: IntentRow = r.read_in_form().unwrap();
            assert_eq!(intent.key.row_key(), k);
            intent
        })
        .filter(|intent| intent.state == IntentState::IntentWritten)
        .collect();
    vault.reopen();
    intents
}

fn check_delivery(host: &Service, intent: &IntentRow, key: Id) {
    let frame = RequestFrame::read(&intent.request).unwrap();
    assert_eq!(frame.host, HOST);
    assert_eq!(frame.method, "POST");
    assert!(frame.headers.is_empty() && frame.query.is_empty() && frame.login.is_none());
    let suffix = frame.path.strip_prefix("/scope/").unwrap();
    let name = intent.operation.as_ref().unwrap();
    assert_eq!(name.as_str(), format!("{HOST}.{suffix}"));
    assert_eq!(intent.port, Name::new(HOST));
    assert!(intent.never_sent_again);
    assert_eq!(intent.look_up, Some(true));
    let act = intent.key.call.0.to_hex();
    let lookup = frame.look_up.unwrap();
    assert_eq!(lookup.method, "GET");
    assert_eq!(lookup.path, "/scope/receipt");
    assert!(lookup.headers.is_empty());
    assert_eq!(
        lookup.query,
        vec![
            ("key".into(), key.to_hex()),
            ("op".into(), suffix.into()),
            ("act".into(), act.clone())
        ]
    );
    let deliveries: Vec<_> = sent(host, suffix)
        .into_iter()
        .filter(|r| r.header("Idempotency-Key") == Some(&act))
        .collect();
    let [delivery] = deliveries.as_slice() else {
        panic!("one send per intent {name}")
    };
    assert_eq!(delivery.method, "POST");
    assert_eq!(delivery.body, frame.body);
}

/// The host operation an intent sends, by its suffix.
fn op_of(intent: &IntentRow) -> &str {
    let name = intent
        .operation
        .as_ref()
        .expect("an intent of a declared operation");
    let prefix = format!("{HOST}.");
    let suffix = name.as_str().strip_prefix(prefix.as_str());
    suffix.expect("an operation of the host port")
}

/// Passes of the loops until one journals `op` for `key`; every intent they write joins `intents`. While
/// that intent is unsent, the stored journal row names it: the full host operation and Gate's request key.
fn until_journalled(vault: &mut Vault, intents: &mut Vec<IntentRow>, op: &str, key: Id) {
    for _ in 0..5 {
        vault.tick_after(PASS);
        let written = unsent(vault);
        let last = written.iter().rev().find(|intent| op_of(intent) == op);
        let named = last.map(|i| (i.operation.clone(), i.key.call.0, u32::from(i.key.number)));
        intents.extend(written);
        if let Some((operation, act, number)) = named {
            let pending = journal(vault, key).pending.expect("the effect is pending");
            assert_eq!(Some(pending.operation), operation);
            assert_eq!((pending.request.act, pending.request.number), (act, number));
            return;
        }
    }
    panic!("no {op} was journalled");
}

#[test]
fn seven_scope_operations() {
    let (host, _) = endpoint(false);
    let (mut vault, order) = place(&host, linux::body());
    // Opted in, nothing the loops do below asks the Owner for a confirmation.
    let asks = vault.open_asks().len();
    let attempt = requested(&mut vault, order);
    let key = attempt.key;
    let mut intents = unsent(&mut vault);
    // The launch leaves after its commit; the host's reply is the evidence that settles the journal.
    vault.tick_after(1);
    vault.tick_after(1);
    let first = journal(&mut vault, key);
    assert!(first.pending.is_none());
    assert_eq!(
        first.state,
        linux::forms::ScopeState::Running {
            cutoff_at: attempt.cutoff_at
        }
    );
    // The next passes look the same key up, find it running and signal it at its first checkpoint.
    until_journalled(&mut vault, &mut intents, "signal", key);
    let running = read(&mut vault, order).attempts[0].1.clone();
    assert_eq!((running.key, running.phase), (key, AttemptPhase::Running));
    vault.tick_after(1);
    // Cancelled after the physical launch: the loop stops the unit, brings its output home and forgets it.
    let cancel = CancelArgs {
        order,
        why: words::STOPPED,
        key: None,
    };
    let _: OrderOutcome = vault.owner(verbs::ORDER_CANCEL, &cancel, world());
    until_journalled(&mut vault, &mut intents, "stop", key);
    until_journalled(&mut vault, &mut intents, "forget", key);
    vault.tick_after(1);
    vault.tick_after(1);
    let effects = ["launch", "stop", "signal", "forget"];
    let delivered: usize = effects.iter().map(|op| sent(&host, op).len()).sum();
    assert_eq!(intents.len(), delivered);
    for intent in &intents {
        check_delivery(&host, intent, key);
    }
    let seen = read(&mut vault, order);
    let end = seen.attempts[0].1.end.as_ref().map(|end| end.cause.clone());
    assert_eq!(seen.attempts[0].1.phase, AttemptPhase::Ended);
    assert_eq!(
        (seen.state.state, end),
        (OrderState::Cancelled, Some(words::STOPPED))
    );
    assert_eq!(seen.outputs[0].2.hash, BlobHash::of(DATA));
    assert_eq!(
        vault.open_asks().len(),
        asks,
        "no pass asked for a confirmation"
    );
    let ask = OutputAsk {
        order,
        n: 1,
        name: Some(FILE.into()),
        from: 0,
        len: DATA.len() as u64,
    };
    let output: OutputsSeen = vault.owner(verbs::OUTPUT_READ, &ask, world());
    assert_eq!(output.bytes, DATA);

    assert!(!sent(&host, "describe").is_empty());
    assert!(sent(&host, "describe").iter().all(|r| r.body.is_empty()));
    let [launch] = sent(&host, "launch").try_into().expect("one launch");
    let pin = workload();
    let expected = ScopeLaunch {
        key,
        scope_form: UNIT,
        spec: pin.spec.clone(),
        args: pin.args.clone(),
        request: pin.request.clone(),
        devices: vec![],
        cutoff_at: attempt.cutoff_at,
        require: scope_bounds::required_of(&pin),
        network: NETWORK_NONE,
        outputs: pin.outputs.clone(),
    };
    assert_eq!(launch.body, postcard::to_allocvec(&expected).unwrap());
    for op in ["look_up", "stop", "forget"] {
        let requests = sent(&host, op);
        assert!(!requests.is_empty(), "{op}");
        for req in requests {
            assert_eq!(decode::<ScopeKey>(&req.body).key, key);
        }
    }
    let signals: Vec<ScopeSignal> = sent(&host, "signal")
        .iter()
        .map(|r| decode(&r.body))
        .collect();
    assert!(signals.contains(&ScopeSignal {
        key,
        signal: Signal::Checkpoint(50)
    }));
    let [stretch] = sent(&host, "output")
        .try_into()
        .expect("one output stretch");
    assert_eq!(
        decode::<ScopeOutputAsk>(&stretch.body),
        ScopeOutputAsk {
            key,
            name: FILE.into(),
            from: 0,
            len: DATA.len() as u64
        }
    );
    let last = journal(&mut vault, key);
    assert!(last.pending.is_none());
    assert_eq!(
        postcard::to_allocvec(&last.state).unwrap(),
        postcard::to_allocvec(&ended()).unwrap()
    );
}

/// Cut after the real body gets Journalled, before Gate can commit the returned batch.
struct Cut(LinuxScopeBody);

impl CompiledBody for Cut {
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
        let answer = self.0.call(name, cx, view, input, core)?;
        if name.as_str() == "linux-scope.launch" {
            resume_unwind(Box::new(answer));
        }
        Ok(answer)
    }
    fn hook(
        &self,
        hook: &Name,
        cx: &ActContext,
        view: &dyn View,
        point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        self.0.hook(hook, cx, view, point)
    }
    fn read_look_up(&self, operation: &Name, answer: &FarAnswer) -> LookUpVerdict {
        self.0.read_look_up(operation, answer)
    }
    fn reads_input(&self, verb: &Name, input: &[u8]) -> bool {
        self.0.reads_input(verb, input)
    }
}

#[test]
fn nothing_before_commit() {
    let (host, _) = endpoint(false);
    let (mut vault, order) = place(&host, Cut(linux::body()));
    let cut = catch_unwind(AssertUnwindSafe(|| requested(&mut vault, order))).unwrap_err();
    let answer = cut
        .downcast::<Answer>()
        .unwrap_or_else(|other| resume_unwind(other));
    vault.close();
    assert_eq!(decode::<ScopeState>(&answer.output), ScopeState::NotKnown);
    let [Want::Put(draft)] = answer.batch.wants.as_slice() else {
        panic!("expected a journal draft")
    };
    let proposed: JournalRow = core_pack_api::rows::form::decode(&draft.body).unwrap();
    assert_eq!(draft.key, RowKey::by_id(JOURNAL, proposed.key));
    assert!(proposed.pending.is_some());
    // Torn down before its commit: the send log is empty, nothing is journalled and no effect left.
    let rows = vault.stored_rows();
    let log: Vec<String> = rows
        .iter()
        .filter(|(k, _)| k.table == TABLE_INTENT || k.table == JOURNAL)
        .map(|(k, _)| k.table.to_string())
        .collect();
    assert!(log.is_empty(), "{log:?}");
    let seen: Vec<String> = host.seen().into_iter().map(|r| r.path).collect();
    assert!(!seen.is_empty(), "the serving loop described the machine");
    let effects: Vec<&String> = seen.iter().filter(|p| *p != "/scope/describe").collect();
    assert!(
        effects.is_empty(),
        "no request but the reads left: {effects:?}"
    );
}

#[test]
fn recover_requested_key() {
    let (host, unit) = endpoint(true);
    let (mut vault, order) = place(&host, linux::body());
    let key = requested(&mut vault, order).key;
    // Close with durable intent, before the next tick can deliver it.
    let rows = vault.stored_rows();
    assert!(sent(&host, "launch").is_empty());
    let intents: Vec<IntentRow> = rows
        .iter()
        .filter(|(k, _)| k.table == TABLE_INTENT)
        .map(|(_, r)| r.read_in_form().unwrap())
        .collect();
    let [intent] = intents.as_slice() else {
        panic!("expected one intent")
    };
    assert_eq!(intent.state, IntentState::IntentWritten);
    assert_eq!(intent.port, Name::new(HOST));
    assert_eq!(intent.sent_by, Some(linux::declaration().pin()));
    assert_eq!(
        intent.told.as_ref().unwrap().entry,
        Name::new("linux-scope.outcome")
    );
    let frame = RequestFrame::read(&intent.request).unwrap();
    assert_eq!(decode::<ScopeLaunch>(&frame.body).key, key);
    vault.reopen();
    let requested = journal(&mut vault, key);
    assert_eq!(requested.state, linux::forms::ScopeState::CannotTell);
    let pending = requested.pending.as_ref().unwrap();
    assert_eq!(pending.operation, Name::new("linux-scope.host.launch"));
    assert_eq!(intent.operation.as_ref(), Some(&pending.operation));
    assert_eq!(pending.at, intent.written);
    assert_eq!(requested.updated_at, pending.at);
    assert_eq!(pending.request.act, intent.key.call.0);
    assert_eq!(pending.request.number, u32::from(intent.key.number));
    assert_eq!(
        read(&mut vault, order).attempts[0].1.phase,
        AttemptPhase::Asked
    );
    // The carrier loses the reply and the receipt is missing. Neither is evidence of absence.
    vault.tick_after(1);
    let [launch] = sent(&host, "launch").try_into().expect("one delivery");
    assert_eq!(launch.body, frame.body);
    let act = pending.request.act.to_hex();
    assert_eq!(launch.header("Idempotency-Key"), Some(act.as_str()));
    let receipt = format!("/scope/receipt?key={}&op=launch&act={act}", key.to_hex());
    assert!(
        host.seen()
            .iter()
            .any(|r| r.method == "GET" && r.path == receipt)
    );
    vault.reopen();
    vault.tick_after(PASS);
    let after_silence = journal(&mut vault, key);
    assert_eq!(after_silence.state, linux::forms::ScopeState::CannotTell);
    assert_eq!(after_silence.pending, requested.pending);
    assert!(after_silence.updated_at.0 > requested.updated_at.0);
    assert_eq!(
        read(&mut vault, order).attempts[0].1.phase,
        AttemptPhase::Asked
    );
    assert_eq!(decode::<ScopeKey>(&sent(&host, "look_up")[0].body).key, key);
    unit.lock().unwrap().state = ScopeState::CannotTell;
    vault.tick_after(PASS);
    assert_eq!(
        read(&mut vault, order).attempts[0].1.phase,
        AttemptPhase::Unconfirmed
    );
    let unconfirmed_row = journal(&mut vault, key);
    assert_eq!(unconfirmed_row.state, linux::forms::ScopeState::CannotTell);
    assert_eq!(unconfirmed_row.pending, requested.pending);
    unit.lock().unwrap().state = ScopeState::Running { cutoff_at: None };
    vault.tick_after(PASS);
    let attempt = &read(&mut vault, order).attempts[0].1;
    assert_eq!(
        (attempt.key, attempt.phase, attempt.cutoff_at),
        (key, AttemptPhase::Running, None)
    );
    let observed_row = journal(&mut vault, key);
    assert_eq!(
        observed_row.state,
        linux::forms::ScopeState::Running { cutoff_at: None }
    );
    assert_eq!(sent(&host, "launch").len(), 1);
    for req in sent(&host, "look_up") {
        assert_eq!(decode::<ScopeKey>(&req.body).key, key);
    }
}

/// Execution stays opt-in. With no filler named the host hears nothing; named, with the machine's execution
/// off, it is only described. An order cancelled before any launch sends nothing once execution is on.
#[test]
fn opt_in_and_a_cancel_before_launch_send_nothing() {
    let (host, _) = endpoint(false);
    let mut vault = installed(&host, linux::body());
    let order = placed(&mut vault);
    for _ in 0..2 {
        vault.tick_after(PASS);
    }
    assert!(
        host.seen().is_empty(),
        "no scope filler named: nothing reached the host"
    );
    set(
        &mut vault,
        keys::SCOPE_FILLED_BY,
        Value::Text(linux::PACK.to_string()),
    );
    for _ in 0..3 {
        vault.tick_after(PASS);
    }
    let described = |host: &Service| host.seen().iter().all(|r| r.path == "/scope/describe");
    assert!(
        !host.seen().is_empty() && described(&host),
        "execution off: only described"
    );
    assert!(read(&mut vault, order).attempts.is_empty());
    let cancel = CancelArgs {
        order,
        why: words::STOPPED,
        key: None,
    };
    let _: OrderOutcome = vault.owner(verbs::ORDER_CANCEL, &cancel, world());
    set(
        &mut vault,
        keys::MACHINE_EXECUTION,
        Value::Name(Name::new("on")),
    );
    for _ in 0..3 {
        vault.tick_after(PASS);
    }
    let seen = read(&mut vault, order);
    assert_eq!(
        (seen.state.state, seen.attempts.len()),
        (OrderState::Cancelled, 0)
    );
    assert!(described(&host), "a cancel before launch sends nothing");
    let rows = vault.stored_rows();
    let log = rows
        .iter()
        .filter(|(k, _)| k.table == TABLE_INTENT || k.table == JOURNAL);
    assert_eq!(log.count(), 0, "and journals nothing");
}

/// The Owner's own rows: every host mutation waits for his answer while journal look-ups run free.
fn always_ask(vault: &mut Vault) {
    let author = Author::PolicyHolder(vault.owner_person());
    for suffix in ["launch", "stop", "signal", "forget"] {
        let effect = Name::parse(&format!("{HOST}.{suffix}")).unwrap();
        let (about, whom) = (Subject::Effect(effect), Whom::Everyone);
        let row = ModeRow {
            id: mode_row_id(&about, &Reach::Vault, &whom, &author),
            about,
            at: Reach::Vault,
            whom,
            mode: Mode::AlwaysAsk,
            author,
        };
        let put = ModeChange::Put(row);
        let written = vault.owner_answer(
            checkin_verbs::WRITE_MODE_ROW,
            &put,
            core_vault::log::log_place(),
        );
        vault.done_or_confirmed(written, &checkin_verbs::WRITE_MODE_ROW);
    }
}

/// No intent and no journal row is stored, and the host heard nothing but describes.
fn nothing_left(vault: &mut Vault, host: &Service) {
    let rows = vault.stored_rows();
    vault.reopen();
    let log: Vec<String> = rows
        .iter()
        .filter(|(k, _)| k.table == TABLE_INTENT || k.table == JOURNAL)
        .map(|(k, _)| k.table.to_string())
        .collect();
    assert!(log.is_empty(), "{log:?}");
    let heard: Vec<String> = host.seen().into_iter().map(|r| r.path).collect();
    assert!(heard.iter().all(|p| p == "/scope/describe"), "{heard:?}");
}

/// With both packs opted in, the Owner's mode row holds the launch before it can write or send.
fn held(host: &Service) -> (Vault, Id, Id, usize) {
    let mut vault = installed(host, linux::body());
    opt_in(&mut vault);
    always_ask(&mut vault);
    let asks = vault.open_asks().len();
    let WorkloadRef { workload } = vault.owner(verbs::WORKLOAD_PIN, &workload(), world());
    // A relative cutoff would change the held launch bytes when the serving job resumes.
    let placed: OrderOutcome = vault.owner(verbs::ORDER_PLACE, &order_of(workload, None), world());
    vault.tick_after(PASS);
    vault.tick_after(PASS);
    assert_eq!(vault.open_asks().len(), asks + 1, "the launch waits");
    assert!(read(&mut vault, placed.order).attempts.is_empty());
    nothing_left(&mut vault, host);
    (vault, workload, placed.order, asks)
}

/// The Owner answers every open ask the same way; the ticks after it refuse nothing. Their receipts' words.
fn answer_every_ask(vault: &mut Vault, reply: Said) -> Vec<String> {
    for ask in vault.open_asks() {
        let answer = AnswerArgs {
            ask: ask.ask,
            reply,
            proof: ProofKind::ConfirmByHand,
            effect: ask.effect,
        };
        let place = core_vault::log::log_place();
        done(
            vault.owner_answer(checkin_verbs::ANSWER, &answer, place),
            &checkin_verbs::ANSWER,
        );
    }
    let (receipts, refused) = vault.ticks_and_refusals(8);
    assert!(refused.is_empty(), "{refused:?}");
    let word = |r: &core_gate::types::Receipt| Some(format!("{} {}", r.verb, r.word.as_ref()?));
    receipts.iter().filter_map(word).collect()
}

/// Holds. A launch held for the Owner sends and journals nothing. A workload withdrawn before his yes drops
/// it; his no ends the attempt as stopped by his word. His yes lets exactly one launch leave, journalled first,
/// and the loop then finds the same key running.
#[test]
fn a_held_launch_leaves_only_on_the_owners_yes() {
    let (host, _) = endpoint(false);
    let (mut vault, workload, order, asks) = held(&host);
    let _: WorkloadRef = vault.owner(verbs::WORKLOAD_WITHDRAW, &WorkloadRef { workload }, world());
    let said = answer_every_ask(&mut vault, Said::ApproveOnce);
    let dropped = "linux-scope.launch gate.envelope_changed".to_string();
    assert!(said.contains(&dropped), "{said:?}");
    assert!(read(&mut vault, order).attempts.is_empty());
    assert_eq!(vault.open_asks().len(), asks);
    nothing_left(&mut vault, &host);

    let (host, _) = endpoint(false);
    let (mut vault, _, order, asks) = held(&host);
    let said = answer_every_ask(&mut vault, Said::Deny);
    let denied = "linux-scope.launch gate.ask_denied".to_string();
    assert!(said.contains(&denied), "{said:?}");
    vault.tick_after(PASS);
    vault.tick_after(PASS);
    let seen = read(&mut vault, order);
    let ends: Vec<_> = seen.attempts.iter().map(|(_, a)| a.end.clone()).collect();
    assert_eq!(
        ends,
        vec![Some(End {
            cause: words::STOPPED,
            occupied_ms: 0,
            exit: None,
            checkpoint: None
        })]
    );
    assert_eq!(
        seen.state.state,
        OrderState::GivenUp {
            why: words::STOPPED
        }
    );
    assert_eq!(vault.open_asks().len(), asks);
    nothing_left(&mut vault, &host);

    let (host, _) = endpoint(false);
    let (mut vault, _, order, asks) = held(&host);
    answer_every_ask(&mut vault, Said::ApproveOnce);
    let [launch] = sent(&host, "launch").try_into().expect("one launch");
    let key = decode::<ScopeLaunch>(&launch.body).key;
    vault.tick_after(PASS);
    vault.tick_after(PASS);
    let attempt = read(&mut vault, order).attempts[0].1.clone();
    assert_eq!((attempt.key, attempt.phase), (key, AttemptPhase::Running));
    let row = journal(&mut vault, key);
    assert!(row.pending.is_none());
    let running = linux::forms::ScopeState::Running { cutoff_at: None };
    assert_eq!(row.state, running);
    assert_eq!(sent(&host, "launch").len(), 1);
    assert_eq!(vault.open_asks().len(), asks, "nothing more waits");
}

/// Time advances while the Owner decides. Only the approved launch may leave. A later
/// look-up supplies the host's cutoff, which the serving loop must use for checkpointing.
#[test]
fn held_launch_with_an_advancing_cutoff() {
    let (host, unit) = endpoint(false);
    let (mut vault, _, order, asks) = held(&host);
    let held_at = vault.now();
    let key = read(&mut vault, order).placements[0].1.key;
    vault.tick_after(PASS);
    assert!(vault.now() > held_at);
    assert_eq!(vault.open_asks().len(), asks + 1);
    nothing_left(&mut vault, &host);
    answer_every_ask(&mut vault, Said::ApproveOnce);
    let [sent_launch] = sent(&host, "launch")
        .try_into()
        .expect("one approved launch");
    let launch: ScopeLaunch = decode(&sent_launch.body);
    assert_eq!(launch.key, key);
    let seen = read(&mut vault, order);
    let [(1, attempt)] = seen.attempts.as_slice() else {
        panic!("expected one attempt: {seen:?}")
    };
    assert!(attempt.started_at.0 > held_at);
    assert_eq!(launch.cutoff_at, None);
    assert_eq!(attempt.cutoff_at, launch.cutoff_at);
    assert_eq!(
        (attempt.key, attempt.phase),
        (key, AttemptPhase::Asked),
        "{attempt:?}"
    );
    vault.tick_after(PASS);
    let running = &read(&mut vault, order).attempts[0].1;
    assert_eq!(running.phase, AttemptPhase::Running);
    assert_eq!(running.cutoff_at, launch.cutoff_at);
    let cutoff_ms = 300_000;
    let cutoff = Moment(held_at + cutoff_ms);
    unit.lock().unwrap().state = ScopeState::Running {
        cutoff_at: Some(cutoff),
    };
    vault.tick_after(PASS);
    let observed = &read(&mut vault, order).attempts[0].1;
    assert_eq!(observed.cutoff_at, Some(cutoff));
    assert!(observed.cutoff_at.unwrap().0 < observed.started_at.0 + cutoff_ms);
    for _ in 0..5 {
        vault.tick_after(PASS);
        answer_every_ask(&mut vault, Said::ApproveOnce);
        if !sent(&host, "signal").is_empty() {
            break;
        }
    }
    let signal: ScopeSignal = decode(&sent(&host, "signal")[0].body);
    assert_eq!(
        signal,
        ScopeSignal {
            key,
            signal: Signal::Checkpoint(50)
        }
    );
    let cancel = CancelArgs {
        order,
        why: words::STOPPED,
        key: None,
    };
    let _: OrderOutcome = vault.owner(verbs::ORDER_CANCEL, &cancel, world());
    for _ in 0..5 {
        vault.tick_after(PASS);
        answer_every_ask(&mut vault, Said::ApproveOnce);
        if !sent(&host, "forget").is_empty() {
            break;
        }
    }
    let finished = read(&mut vault, order);
    assert_eq!(finished.state.state, OrderState::Cancelled);
    let [(1, attempt)] = finished.attempts.as_slice() else {
        panic!("expected one attempt")
    };
    assert_eq!(attempt.phase, AttemptPhase::Ended);
    assert_eq!(attempt.end.as_ref().unwrap().cause, words::STOPPED);
    assert_eq!(finished.outputs[0].2.hash, BlobHash::of(DATA));
    assert_eq!(sent(&host, "launch").len(), 1);
    for op in ["stop", "forget"] {
        let [req] = sent(&host, op).try_into().expect("one request");
        assert_eq!(decode::<ScopeKey>(&req.body).key, key);
    }
    let last = journal(&mut vault, key);
    assert!(last.pending.is_none());
    assert_eq!(
        postcard::to_allocvec(&last.state).unwrap(),
        postcard::to_allocvec(&ended()).unwrap()
    );
    assert_eq!(vault.open_asks().len(), asks);
}

/// Cancelled while its launch is held: the Owner's yes still lets that one launch leave, and the loop then
/// stops the unit and has the host forget it, each on his yes. The confirmed end stays in the journal.
#[test]
fn a_launch_cancelled_while_held_is_stopped_and_forgotten() {
    let (host, _) = endpoint(false);
    let (mut vault, _, order, asks) = held(&host);
    let cancel = CancelArgs {
        order,
        why: words::STOPPED,
        key: None,
    };
    let _: OrderOutcome = vault.owner(verbs::ORDER_CANCEL, &cancel, world());
    answer_every_ask(&mut vault, Said::ApproveOnce);
    let [launch] = sent(&host, "launch").try_into().expect("one launch");
    let key = decode::<ScopeLaunch>(&launch.body).key;
    for _ in 0..4 {
        if !sent(&host, "forget").is_empty() && vault.open_asks().len() == asks {
            break;
        }
        vault.tick_after(PASS);
        vault.tick_after(PASS);
        answer_every_ask(&mut vault, Said::ApproveOnce);
    }
    let seen = read(&mut vault, order);
    let ends: Vec<_> = seen
        .attempts
        .iter()
        .map(|(_, a)| a.end.as_ref().map(|e| e.cause.clone()))
        .collect();
    assert_eq!(
        (seen.state.state, ends),
        (OrderState::Cancelled, vec![Some(words::STOPPED)])
    );
    assert_eq!(sent(&host, "launch").len(), 1);
    assert!(!sent(&host, "stop").is_empty() && !sent(&host, "forget").is_empty());
    for op in ["stop", "forget"] {
        for req in sent(&host, op) {
            assert_eq!(decode::<ScopeKey>(&req.body).key, key);
        }
    }
    let last = journal(&mut vault, key);
    assert!(last.pending.is_none());
    assert_eq!(
        postcard::to_allocvec(&last.state).unwrap(),
        postcard::to_allocvec(&ended()).unwrap()
    );
    assert_eq!(vault.open_asks().len(), asks);
}

/// Whole passes after a cancel: the forget waits behind the stop, so the stop's evidence settles the journal
/// first and the forget then settles it with the confirmed end kept.
#[test]
fn whole_passes_settle_the_stop_before_the_forget() {
    let (host, _) = endpoint(false);
    let (mut vault, order) = place(&host, linux::body());
    let asks = vault.open_asks().len();
    let key = requested(&mut vault, order).key;
    vault.tick_after(PASS);
    let cancel = CancelArgs {
        order,
        why: words::STOPPED,
        key: None,
    };
    let _: OrderOutcome = vault.owner(verbs::ORDER_CANCEL, &cancel, world());
    for _ in 0..4 {
        vault.tick_after(PASS);
    }
    // The forget's outcome is told after its send.
    vault.tick_after(1);
    vault.tick_after(1);
    assert!(!sent(&host, "stop").is_empty() && !sent(&host, "forget").is_empty());
    assert_eq!(read(&mut vault, order).state.state, OrderState::Cancelled);
    let last = journal(&mut vault, key);
    assert!(last.pending.is_none());
    assert_eq!(
        postcard::to_allocvec(&last.state).unwrap(),
        postcard::to_allocvec(&ended()).unwrap()
    );
    assert_eq!(vault.open_asks().len(), asks);
}
