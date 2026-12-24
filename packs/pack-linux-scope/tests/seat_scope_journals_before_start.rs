//! Every effect on a machine's host is journalled with the act that asks for it, before anything leaves: the two
//! production packs in one vault, and a loopback host that records what it is sent. No unit is run.

use core_checkin::{Author, Mode, ModeRow, ProofKind, Reply as Said, Subject, Whom, mode_row_id};
use core_gate::core_body::part_b::checkin::{ANSWER, AnswerArgs, ModeChange, WRITE_MODE_ROW};
use core_gate::effect::{IntentRow, IntentState};
use core_gate::kinds::TABLE_INTENT;
use core_grant::Reach;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{BlobHash, RowKey, View};
use core_pack_api::{
    ActContext, Answer, CompiledBody, CoreCalls, FarAnswer, HookOutcome, HookPoint, LookUpVerdict,
    Pin, RequestFrame,
};
use pack_gpu_jobs::forms::*;
use pack_gpu_jobs::{keys, scope_bounds, verbs, words};
use pack_linux_scope::{self as linux, HOST, LinuxScopeBody, forms as own, forms::JournalRow};
use proofs_host::{Answer as Reply, Build, Route, Seen, Service, Vault, decode, done};
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::{Arc, Mutex};

const UNIT: Name = Name::new("linux-scope.form.unit");
const JOURNAL: Name = Name::new("linux-scope.journal");
const DATA: &[u8] = b"\x00result\xff";
const FILE: &str = "result.bin";
/// Past the cadence of both GPU loops.
const PASS: u64 = 31_000;

fn world() -> Place {
    Place::whole_world(Id::of(Purpose::new("linux-scope.test"), &[b"home"]))
}

/// The unit as the host knows it, and whether its next launch loses the reply.
struct Unit {
    key: Option<Id>,
    state: ScopeState,
    lose_reply: bool,
}

/// How the host ends a unit it was told to stop.
fn ended() -> ScopeState {
    let end = End {
        cause: words::STOPPED,
        occupied_ms: 150_000,
        exit: None,
        checkpoint: None,
    };
    let output = ScopeOutput {
        name: FILE.into(),
        hash: BlobHash::of(DATA),
        bytes: DATA.len() as u64,
    };
    let outputs = vec![output];
    ScopeState::Ended { end, outputs }
}

impl Unit {
    fn answer(&mut self, request: &Seen) -> Reply {
        let ok = |bytes: Result<Vec<u8>, _>| Reply::new(200, bytes.unwrap());
        match request.path.strip_prefix("/scope/").unwrap() {
            "describe" => return ok(postcard::to_allocvec(&self.facts())),
            "output" => return Reply::new(200, DATA),
            "launch" => {
                let ScopeLaunch { key, cutoff_at, .. } = decode(&request.body);
                self.key = Some(key);
                if self.lose_reply {
                    return Reply::as_written(Vec::new());
                }
                self.state = ScopeState::Running { cutoff_at };
            }
            "stop" => self.state = ended(),
            "forget" => (self.key, self.state) = (None, ScopeState::NotKnown),
            _ => {}
        }
        ok(postcard::to_allocvec(&self.state))
    }

    fn facts(&self) -> ScopeFacts {
        let (mut running, mut ended) = (Vec::new(), Vec::new());
        match (self.key, &self.state) {
            (Some(key), ScopeState::Running { cutoff_at }) => {
                let cutoff_at = *cutoff_at;
                running.push(RunningHere { key, cutoff_at });
            }
            (Some(key), ScopeState::Ended { .. }) => ended.push(key),
            _ => {}
        }
        ScopeFacts {
            machine: Id::of(Purpose::new("linux-scope.test"), &[b"cpu"]),
            scopes: vec![UNIT],
            bounds: [REQUIRE_DEFAULT, scope_bounds::MINIMUM_CONTRACT].concat(),
            tools: Vec::new(),
            warm: Vec::new(),
            devices: Vec::new(),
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
}

struct Bench {
    v: Vault,
    host: Service,
    unit: Arc<Mutex<Unit>>,
    order: Id,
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
        require: Vec::new(),
        outputs: vec![FILE.into()],
        retry_safe: false,
        resumable: false,
    }
}

impl Bench {
    /// The vault opted in (machine execution on, and with `!asks` the Owner's row allows reversible work so the pack's
    /// guarded host effects run without asking), and one order of the workload placed in it. `asks`: every effect on
    /// the host waits for the Owner.
    fn of(
        body: impl CompiledBody + Send + Sync + 'static,
        lose_reply: bool,
        asks: bool,
        cutoff_ms: Option<u64>,
    ) -> Bench {
        let (key, state) = (None, ScopeState::NotKnown);
        let unit = Arc::new(Mutex::new(Unit {
            key,
            state,
            lose_reply,
        }));
        let served = unit.clone();
        let post = Route::new("POST", "/scope/*", move |request| {
            served.lock().unwrap().answer(request)
        });
        let receipt = Route::new("GET", "/scope/receipt", |_| Reply::new(404, Vec::new()));
        let host = Service::start(vec![post, receipt]);
        let (gpu, linux) = (pack_gpu_jobs::declaration(), linux::declaration());
        let build = Build::default().with_pack(gpu.clone(), pack_gpu_jobs::body());
        let mut v = Vault::open(build.with_pack(linux.clone(), body).reaching(HOST, &host));
        v.install(&gpu);
        v.install(&linux);
        v.put_setting(keys::SCOPE_FILLED_BY, Value::Text(linux::PACK.to_string()));
        v.put_setting(keys::MACHINE_EXECUTION, Value::Name(Name::new("on")));
        if asks {
            always_ask(&mut v);
        } else {
            v.never_ask_for_reversible_work();
        }
        let WorkloadRef { workload } = v.owner(verbs::WORKLOAD_PIN, &workload(), world());
        let args = PlaceArgs {
            workload,
            request: None,
            cutoff_ms,
            limits: Limits::default(),
            wishes: Wishes::default(),
            class: OrderClass::Normal,
            wait: Wait::Open,
            retry_on: Vec::new(),
            rent_from: None,
            after: None,
            output_to: None,
        };
        let placed: OrderOutcome = v.owner(verbs::ORDER_PLACE, &args, world());
        let order = placed.order;
        Bench {
            v,
            host,
            unit,
            order,
        }
    }

    fn seen(&mut self) -> OrderSeen {
        let order = self.order;
        self.v
            .owner(verbs::ORDER_READ, &OrderRef { order }, world())
    }

    /// The order's one attempt.
    fn attempt(&mut self) -> AttemptRow {
        self.seen().attempts[0].1.clone()
    }

    /// The passes until the launch is asked for: its attempt.
    fn requested(&mut self) -> AttemptRow {
        while self.seen().attempts.is_empty() {
            assert!(self.v.now() < 10 * PASS);
            self.v.tick_after(PASS);
        }
        let attempt = self.attempt();
        assert_eq!(attempt.phase, AttemptPhase::Asked);
        attempt
    }

    fn cancel(&mut self) {
        let (order, why, key) = (self.order, words::STOPPED, None);
        let args = CancelArgs { order, why, key };
        let _: OrderOutcome = self.v.owner(verbs::ORDER_CANCEL, &args, world());
    }

    /// What the journal and the Gate's own log hold.
    fn log(&mut self) -> (Vec<JournalRow>, Vec<IntentRow>) {
        let rows = self.v.rows_and_reopen();
        let of = |table: Name| rows.iter().filter(move |(key, _)| key.table == table);
        let journal = of(JOURNAL).map(|(key, row)| {
            let one: JournalRow = row.read_in_form().unwrap();
            assert_eq!(*key, RowKey::by_id(JOURNAL, one.key));
            one
        });
        let intents = of(TABLE_INTENT).map(|(_, row)| row.read_in_form().unwrap());
        (journal.collect(), intents.collect())
    }

    fn journal(&mut self) -> JournalRow {
        self.log().0.pop().unwrap()
    }

    fn sent(&self, op: &str) -> Vec<Seen> {
        let path = format!("/scope/{op}");
        self.host
            .seen()
            .into_iter()
            .filter(|one| one.path == path)
            .collect()
    }

    /// Passes until `op` is journalled and not sent yet: while it is, the journal names that very request.
    fn until_journalled(&mut self, op: &str) -> IntentRow {
        let operation = Name::parse(&format!("{HOST}.{op}")).unwrap();
        for _ in 0..6 {
            let (journal, intents) = self.log();
            let waits = |one: &IntentRow| {
                one.state == IntentState::IntentWritten
                    && one.operation.as_ref() == Some(&operation)
            };
            if let Some(intent) = intents.into_iter().find(waits) {
                let pending = journal[0].pending.clone().unwrap();
                assert_eq!(
                    (pending.operation, pending.request.act),
                    (operation, intent.key.call.0)
                );
                assert!(
                    self.sent(op)
                        .iter()
                        .all(|one| one.header("Idempotency-Key") != Some(&act(&intent)))
                );
                return intent;
            }
            self.v.tick_after(PASS);
        }
        panic!("no {op} was journalled")
    }

    /// The one request an intent left as: its own bytes, once, with where its receipt is asked for.
    fn delivered(&self, intent: &IntentRow, op: &str, key: Id) {
        let frame = RequestFrame::read(&intent.request).unwrap();
        let act = act(intent);
        let sent = self.sent(op);
        let own: Vec<_> = sent
            .iter()
            .filter(|one| one.header("Idempotency-Key") == Some(&act))
            .collect();
        assert_eq!((own.len(), &own[0].body), (1, &frame.body), "{op}");
        assert!(intent.never_sent_again && frame.login.is_none());
        let look = frame.look_up.unwrap();
        let query = [("key", key.to_hex()), ("op", op.to_string()), ("act", act)];
        let query = query.map(|(name, value)| (name.to_string(), value));
        assert_eq!(
            (look.path.as_str(), look.query),
            ("/scope/receipt", query.to_vec())
        );
    }

    /// The Owner says yes to every open ask, and the ticks after it.
    fn yes(&mut self) {
        for ask in self.v.open_asks() {
            let answer = AnswerArgs {
                ask: ask.ask,
                reply: Said::ApproveOnce,
                proof: ProofKind::ConfirmByHand,
                effect: ask.effect,
            };
            done(
                self.v
                    .owner_answer(ANSWER, &answer, core_vault::log::log_place()),
                &ANSWER,
            );
        }
        self.v.ticks(8);
    }
}

fn act(intent: &IntentRow) -> String {
    intent.key.call.0.to_hex()
}

/// The Owner's rows: every effect on the host asks him; the look-ups run free.
fn always_ask(v: &mut Vault) {
    let author = Author::PolicyHolder(v.owner_person());
    for op in ["launch", "stop", "signal", "forget"] {
        let about = Subject::Effect(Name::parse(&format!("{HOST}.{op}")).unwrap());
        let (at, whom, mode) = (Reach::Vault, Whom::Everyone, Mode::AlwaysAsk);
        let id = mode_row_id(&about, &at, &whom, &author);
        let row = ModeRow {
            id,
            about,
            at,
            whom,
            mode,
            author,
        };
        let written = v.owner_answer(
            WRITE_MODE_ROW,
            &ModeChange::Put(row),
            core_vault::log::log_place(),
        );
        v.done_or_confirmed(written, &WRITE_MODE_ROW);
    }
}

/// An order from its launch to its forget: each effect journalled, then sent once as it was journalled; the reads
/// carry the key alone; and the host's last word stands in the journal.
#[test]
fn seven_scope_operations() {
    let mut b = Bench::of(linux::body(), false, false, Some(150_000));
    let asks = b.v.open_asks().len();
    let attempt = b.requested();
    let key = attempt.key;
    let launch = b.until_journalled("launch");
    b.v.tick_after(1);
    b.v.tick_after(1);
    let first = b.journal();
    let cutoff_at = attempt.cutoff_at;
    assert_eq!(
        (first.pending, first.state),
        (None, own::ScopeState::Running { cutoff_at })
    );
    let signal = b.until_journalled("signal");
    b.v.tick_after(1);
    b.cancel();
    let stop = b.until_journalled("stop");
    let forget = b.until_journalled("forget");
    b.v.tick_after(1);
    b.v.tick_after(1);
    for (op, intent) in [
        ("launch", launch),
        ("signal", signal),
        ("stop", stop),
        ("forget", forget),
    ] {
        b.delivered(&intent, op, key);
    }
    let seen = b.seen();
    let end = seen.attempts[0].1.end.as_ref().unwrap();
    assert_eq!(
        (&seen.state.state, &end.cause),
        (&OrderState::Cancelled, &words::STOPPED)
    );
    assert_eq!(seen.outputs[0].2.hash, BlobHash::of(DATA));
    assert_eq!(b.v.open_asks().len(), asks, "opted in, nothing asks");

    let [launch] = &b.sent("launch")[..] else {
        panic!("one launch")
    };
    let pin = workload();
    let expected = ScopeLaunch {
        key,
        scope_form: UNIT,
        require: scope_bounds::required_of(&pin),
        spec: pin.spec,
        args: pin.args,
        request: pin.request,
        devices: Vec::new(),
        cutoff_at,
        network: NETWORK_NONE,
        outputs: pin.outputs,
    };
    assert_eq!(decode::<ScopeLaunch>(&launch.body), expected);
    for op in ["look_up", "stop", "forget"] {
        let sent = b.sent(op);
        assert!(
            !sent.is_empty()
                && sent
                    .iter()
                    .all(|one| decode::<ScopeKey>(&one.body).key == key),
            "{op}"
        );
    }
    let signals = b.sent("signal");
    let half = Signal::Checkpoint(50);
    assert!(
        signals
            .iter()
            .any(|one| decode::<ScopeSignal>(&one.body) == ScopeSignal { key, signal: half })
    );
    let asked: ScopeOutputAsk = decode(&b.sent("output")[0].body);
    assert_eq!((asked.name.as_str(), asked.len), (FILE, DATA.len() as u64));
    let last = b.journal();
    let state: ScopeState = decode(&postcard::to_allocvec(&last.state).unwrap());
    assert_eq!((last.pending, state), (None, ended()));
}

/// The real body, cut once it has its answer to a launch and before the Gate can commit it.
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
    let mut b = Bench::of(Cut(linux::body()), false, false, Some(150_000));
    let cut = catch_unwind(AssertUnwindSafe(|| b.requested())).unwrap_err();
    let answer = cut
        .downcast::<Answer>()
        .unwrap_or_else(|other| resume_unwind(other));
    assert_eq!(answer.batch.wants.len(), 1, "it would have journalled");
    assert_eq!(b.log(), (vec![], vec![]));
    let heard = b.host.seen();
    assert!(!heard.is_empty() && heard.iter().all(|one| one.path == "/scope/describe"));
}

/// A launch whose reply is lost may have started: it is never sent again and never read as absent, through a close
/// and whatever the host says, until the host shows the key.
#[test]
fn recover_requested_key() {
    let mut b = Bench::of(linux::body(), true, false, Some(150_000));
    let key = b.requested().key;
    let asked = b.journal();
    assert_eq!(asked.state, own::ScopeState::CannotTell);
    let launch = b.until_journalled("launch");
    b.v.tick_after(1);
    b.delivered(&launch, "launch", key);
    let receipt = format!(
        "/scope/receipt?key={}&op=launch&act={}",
        key.to_hex(),
        act(&launch)
    );
    assert!(
        b.host
            .seen()
            .iter()
            .any(|one| one.method == "GET" && one.path == receipt)
    );
    b.v.reopen();
    let running = ScopeState::Running { cutoff_at: None };
    for (state, phase) in [
        (ScopeState::NotKnown, AttemptPhase::Asked),
        (ScopeState::CannotTell, AttemptPhase::Unconfirmed),
        (running, AttemptPhase::Running),
    ] {
        b.unit.lock().unwrap().state = state;
        b.v.tick_after(PASS);
        assert_eq!(b.attempt().phase, phase);
        let row = b.journal();
        if phase != AttemptPhase::Running {
            assert_eq!(
                (row.state, &row.pending),
                (own::ScopeState::CannotTell, &asked.pending)
            );
        } else {
            assert_eq!(row.state, own::ScopeState::Running { cutoff_at: None });
        }
    }
    assert_eq!(b.sent("launch").len(), 1);
    assert!(
        b.sent("look_up")
            .iter()
            .all(|one| decode::<ScopeKey>(&one.body).key == key)
    );
}

/// A launch that waits for the Owner has written and sent nothing. Time goes on while he decides; only the approved
/// launch leaves, once, and the host's own cutoff is the one its checkpoints count to.
#[test]
fn held_launch_with_an_advancing_cutoff() {
    let mut b = Bench::of(linux::body(), false, true, None);
    let asks = b.v.open_asks().len();
    for _ in 0..3 {
        b.v.tick_after(PASS);
    }
    assert_eq!(b.v.open_asks().len(), asks + 1);
    assert!(b.seen().attempts.is_empty());
    assert_eq!(b.log(), (vec![], vec![]));
    assert!(
        b.host
            .seen()
            .iter()
            .all(|one| one.path == "/scope/describe")
    );
    let held_at = b.v.now();
    b.yes();
    b.v.tick_after(PASS);
    let attempt = b.attempt();
    assert_eq!(
        (attempt.phase, attempt.cutoff_at),
        (AttemptPhase::Running, None)
    );
    assert!(attempt.started_at.0 > held_at);
    let cutoff_at = Some(Moment(held_at + 300_000));
    b.unit.lock().unwrap().state = ScopeState::Running { cutoff_at };
    b.v.tick_after(PASS);
    assert_eq!(b.attempt().cutoff_at, cutoff_at);
    let until = |b: &mut Bench, op: &str| {
        while b.sent(op).is_empty() {
            assert!(b.v.now() < held_at + 20 * PASS, "{op}");
            b.v.tick_after(PASS);
            b.yes();
        }
    };
    until(&mut b, "signal");
    b.cancel();
    until(&mut b, "forget");
    assert_eq!(b.seen().state.state, OrderState::Cancelled);
    for op in ["launch", "stop", "forget"] {
        assert_eq!(b.sent(op).len(), 1, "{op}");
    }
    assert_eq!(b.v.open_asks().len(), asks);
}
