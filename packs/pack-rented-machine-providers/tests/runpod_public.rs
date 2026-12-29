//! The RunPod filler of `gpu.rent` in a vault, against a stand-in of RunPod: what a lease is priced and booked at,
//! that no policy but a whole one spends, that one pod is made and ended once, and that a lease is open, counted and
//! watched until RunPod's bill for it is read.

#[allow(dead_code)]
#[path = "gate/calling_pack.rs"]
mod calling_pack;
mod paid_call;

use calling_pack::{CALL_DOWN, CALL_LOOK_UP, CALL_QUOTE, CALL_UP};
use core_gate::Ports;
use core_gate::core_body::part_a::setting;
use core_gate::types::{CallAnswer, CallId};

use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::secret::RequestClass;
use core_pack_api::decls::setting::Value as Set;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::RowKey;
use core_secret::broker::{Classified, OutsideRequest, classify};
use pack_rented_machine_providers::rent_port::*;
use pack_rented_machine_providers::runpod::forms::Statement;
use pack_rented_machine_providers::runpod::{self, keys, kinds, verbs, wire, words};
use paid_call::paid_call;
use proofs_host::models::id;
use proofs_host::{Answer, Build, Route, Seen, Service, Vault, decode, refused};
use proofs_host::{HttpPort, LineId, Unit, UnitClass};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

const HALF_HOUR: u64 = 1_800_000;
const DEADLINE: Duration = Duration::from_millis(500);
const LATER: u64 = 4_000_000_000_000;
const LINK: &[u8] = b"a link that never leaves";

fn home() -> Place {
    Place::whole_world(id("home"))
}

/// RunPod's side.
struct Far {
    catalogue: Vec<Value>,
    expires: u64,
    end: bool,
    balance: Option<u64>,
    pods: Vec<Value>,
    bills: Vec<Value>,
    made: Vec<Value>,
    ended: Vec<String>,
    /// The answer to the next create comes after the vault gave up on it, and its pod is not listed yet.
    loses_the_next_answer: bool,
    not_listed_yet: Option<Value>,
}

fn listing(class: &str, region: &str, cents: u64) -> Value {
    json!({ "class": class, "region": region, "cents": cents })
}

fn routes(far: &Arc<Mutex<Far>>) -> Vec<Route> {
    let with = |answer: fn(&mut Far, &Seen) -> Value| {
        let far = far.clone();
        move |seen: &Seen| {
            let mut far = far.lock().unwrap();
            let body = answer(&mut far, seen).to_string();
            if seen.method == "POST" && std::mem::take(&mut far.loses_the_next_answer) {
                far.not_listed_yet = far.pods.pop();
                drop(far);
                std::thread::sleep(2 * DEADLINE);
            }
            Answer::new(200, body)
        }
    };
    let snapshot = with(|far, _| {
        json!({ "catalogue": far.catalogue, "expires": far.expires, "end": far.end,
            "balance": far.balance, "pods": far.pods, "bills": far.bills })
    });
    let make = with(|far, seen| {
        let asked: Value = serde_json::from_slice(&seen.body).unwrap();
        let pod = json!({ "account": asked["account"], "key": asked["key"], "rate": 100,
            "id": format!("pod-{}", far.made.len()) });
        far.made.push(asked);
        far.pods.push(pod.clone());
        pod
    });
    let end = with(|far, seen| {
        far.ended.push(seen.path.rsplit('/').next().unwrap().into());
        json!({ "accepted": true })
    });
    vec![
        Route::new("GET", "/v1/snapshot", snapshot),
        Route::new("POST", "/v1/pods", make),
        Route::new("DELETE", "/v1/pods/*", end),
    ]
}

type Policy = BTreeMap<String, Set>;

/// A whole policy of a ceiling of $100, with these fields other than usual (`Absent`: without it).
fn policy(changes: &[(&str, Set)]) -> Policy {
    let on = || Set::Bool(true);
    let whole = [
        ("owner_cents", Set::Int(10_000)),
        ("run_min_ms", Set::Int(600_000)),
        ("run_max_ms", Set::Int(3_600_000)),
        ("package", Set::Text("ghcr.io/example/public:1".into())),
        ("model", Set::Text("example/public-7b".into())),
        ("public_package", on()),
        ("public_model", on()),
        ("reproducible", on()),
        ("stream", on()),
    ];
    let fields = whole.iter().chain(changes);
    fields
        .map(|(key, value)| (key.to_string(), value.clone()))
        .collect()
}

struct Bench {
    v: Vault,
    /// What a create is paid from.
    line: LineId,
    far: Arc<Mutex<Far>>,
    service: Service,
}

/// The word a call was refused with.
type Word = Name;

impl Bench {
    fn new() -> Bench {
        let far = Far {
            catalogue: vec![listing("A40", "EU-1", 100)],
            expires: LATER,
            end: true,
            balance: Some(10_000),
            pods: Vec::new(),
            bills: Vec::new(),
            made: Vec::new(),
            ended: Vec::new(),
            loses_the_next_answer: false,
            not_listed_yet: None,
        };
        let far = Arc::new(Mutex::new(far));
        let service = Service::start(routes(&far));
        let mut build = Build::default()
            .with_pack(
                calling_pack::declaration(),
                calling_pack::body_for(runpod::PACK),
            )
            .with_pack(runpod::declaration(), runpod::body())
            .reaching(wire::HOST, &service);
        build.network.deadline = DEADLINE;
        let mut v = Vault::open(build);
        v.install(&calling_pack::declaration());
        v.install(&runpod::declaration());
        for class in [
            classes::REVERSIBLE_WORK,
            classes::DELETE_ITEMS,
            classes::OUTBOUND_SEND,
        ] {
            v.never_ask_for(class);
        }
        let owner = v.owner_person();
        let cents = Unit::new(UnitClass::Cash, Name::new("usd.cent"));
        let line = v.open_line_with_cap(owner, cents, home(), 1_000_000);
        let mut bench = Bench {
            v,
            line,
            far,
            service,
        };
        bench.policy(&[]);
        for count in [keys::MAX_OPEN, keys::MAX_NEW] {
            bench.set(count, Set::Int(100));
        }
        bench
    }

    fn set(&mut self, key: Name, value: Set) {
        let set = self.v.set(None, key, value);
        self.v.done_or_confirmed(set, &setting::SET);
    }

    fn policy(&mut self, changes: &[(&str, Set)]) {
        self.set(keys::POLICY, Set::Map(policy(changes)));
    }

    fn far(&self) -> MutexGuard<'_, Far> {
        self.far.lock().unwrap()
    }

    fn call<T: Serialize>(&mut self, verb: Name, ask: &T) -> Result<Vec<u8>, Word> {
        let answer = self.v.owner_answer(verb, ask, home());
        self.ended(answer)
    }

    /// What a call came to, with two ticks for what it sends.
    fn ended(&mut self, answer: CallAnswer) -> Result<Vec<u8>, Word> {
        let output = self
            .v
            .settled(answer)
            .map_err(|(refusal, _)| refusal.word)?
            .0;
        self.v.ticks(2);
        Ok(output)
    }

    fn quote(&mut self, class: &str, disk_mib: u64, cards: u32) -> Result<RentTerms, Word> {
        let device = DeviceClaim {
            kind: Name::new("gpu.device.any"),
            count: cards,
            memory_mib: 0,
            features: Vec::new(),
            sharing: Sharing::Exclusive,
        };
        let request = Request {
            disk_mib,
            devices: vec![device],
            ..Request::default()
        };
        let (class, region) = (class.into(), String::new());
        let ask = RentQuoteAsk {
            account: id("account"),
            request,
            class,
            region,
        };
        self.call(CALL_QUOTE, &ask)
            .map(|terms| read_whole(&terms).unwrap())
    }

    /// A quote of one card and 40 GiB of disk.
    fn quoted(&mut self) -> RentTerms {
        self.quote("", 40 * 1024, 1).unwrap()
    }

    fn up(&mut self, key: &str, terms: &RentTerms, run_ms: u64) -> Result<(), Word> {
        let answer = self.submit_up(key, terms, run_ms);
        self.ended(answer).map(drop)
    }

    /// A create is paid for: the whole span at the quoted rate is reserved for it, as the offerer counts it.
    fn submit_up(&mut self, key: &str, terms: &RentTerms, run_ms: u64) -> CallAnswer {
        let span_ms = wire::OVERHEAD_MS + run_ms;
        let ask = RentUp {
            key: id(key),
            account: id("account"),
            class: terms.class.clone(),
            region: terms.region.clone(),
            ends_at: Moment(terms.quoted_at.0 + span_ms),
            link: LINK.to_vec(),
            terms: Some(terms.clone()),
        };
        let amount = terms.rate * span_ms.div_ceil(1_000);
        self.v.machine.later(10);
        let call = CallId::of(&[b"a paid create", &self.v.now().to_le_bytes()]);
        let input = proofs_host::frame(postcard::to_allocvec(&ask).unwrap());
        let port = Arc::new(HttpPort::new(self.v.build.network.clone()));
        let mut ports = Ports::default();
        ports.outside.insert(runpod::ports::PROVIDER, port);
        self.v.close();
        let answer = paid_call(&self.v, ports, self.line, amount, call, CALL_UP, input);
        self.v.reopen();
        answer
    }

    fn look_up(&mut self, key: &str, account: &str) -> Result<RentState, Word> {
        let (key, account) = (id(key), id(account));
        let ask = RentLookUp {
            key,
            account,
            up_told: None,
        };
        self.call(CALL_LOOK_UP, &ask).map(|state| decode(&state))
    }

    fn down(&mut self, key: &str, account: &str) -> Result<(), Word> {
        let (key, account) = (id(key), id(account));
        let ask = RentDown {
            key,
            account,
            resource: None,
            up_told: None,
        };
        self.call(CALL_DOWN, &ask).map(drop)
    }

    fn statement(&mut self, key: &str) -> Statement {
        let (key, account) = (id(key), id("account"));
        let ask = RentLookUp {
            key,
            account,
            up_told: None,
        };
        self.v.owner(verbs::STATEMENT, &ask, home())
    }

    /// RunPod lists the pod no more; with `cents`, it has billed it.
    fn gone(&mut self, pod: &str, cents: Option<u64>) {
        self.far().pods.retain(|listed| listed["id"] != pod);
        let bill = cents.map(|cents| json!({ "id": pod, "cents": cents }));
        self.far().bills.extend(bill);
    }

    /// One round of the guard.
    fn guard(&mut self) {
        self.v.tick_after(31_000);
        self.v.ticks(3);
    }
}

#[test]
fn installed_forms() {
    let ours = runpod::declaration();
    let offerer = pack_gpu_jobs::declaration();
    let port = offerer
        .ports_offered
        .iter()
        .find(|p| p.name == PORT)
        .unwrap();
    for name in [QUOTE, UP, LOOK_UP, DOWN] {
        let offered = port.operations.iter().find(|o| o.name == name).unwrap();
        let fills = |v: &&core_pack_api::VerbDecl| {
            v.fills
                .as_ref()
                .is_some_and(|f| f.port == PORT && f.operation == name)
        };
        let [filled] = ours.verbs.iter().filter(fills).collect::<Vec<_>>()[..] else {
            panic!("one verb fills {name}")
        };
        assert_eq!(
            (&filled.input, &filled.output),
            (&offered.request, &offered.answer)
        );
    }
    for (method, path, class) in [
        ("GET", "/v1/snapshot", RequestClass::Read),
        ("POST", "/v1/pods", RequestClass::Pay),
        ("DELETE", "/v1/pods/pod-1", RequestClass::Write),
    ] {
        let (host, method, path) = (wire::HOST.into(), method.into(), path.into());
        let request = OutsideRequest { host, method, path };
        assert_eq!(
            classify(&ours.requests, &request),
            Classified::Listed(class)
        );
    }
    let statement = Statement {
        opening: 135,
        booked: 144,
        measured: None,
        priced: 100,
    };
    let shown = json!({ "opening": 135, "booked": 144, "measured": null, "priced": 100 });
    assert_eq!(serde_json::to_value(statement).unwrap(), shown);

    let mut b = Bench::new();
    let nothing = RentLookUp {
        key: id("nothing"),
        account: id("account"),
        up_told: None,
    };
    let lease = RowKey::by_id(kinds::LEASE, id("a lease"));
    for (answer, word) in [
        (
            b.v.owner_answer(verbs::STATEMENT, &nothing, home()),
            words::NO_SUCH_LEASE,
        ),
        (
            b.v.owner_answer(verbs::GUARD, &lease, home()),
            words::JOB_ONLY,
        ),
    ] {
        assert_eq!(refused(answer).word, word);
    }
}

#[test]
fn runpod_outcome_calls_up_told_for_sent_failed_and_unconfirmed_creates() {
    use core_gate::effect::words::SEND_FAILED;
    use core_pack_api::rows::store::Want;
    use core_pack_api::{ArmMove, FarAnswer, OutsideOutcome};
    use core_secret::words::PAID_WITHOUT_HOLD;
    use pack_rented_machine_providers::runpod::forms::LeaseRow;
    use proofs_host::models::stamp;

    let mut b = Bench::new();
    let terms = b.quoted();
    let key = id("runpod create");
    let pending = b.submit_up("runpod create", &terms, HALF_HOUR);
    let body = runpod::body();
    let mut report = |outcome| paid_call::create_outcome(b.v.host(), &body, outcome);
    let failed = |word| OutsideOutcome::Failed { word };
    let (told, answer) = report(failed(PAID_WITHOUT_HOLD));
    assert_eq!(told.key, key);
    assert_eq!((told.sent, told.not_confirmed), (false, false));
    assert_eq!(told.word, PAID_WITHOUT_HOLD.to_string());
    let [Want::Put(draft)] = answer.batch.wants.as_slice() else {
        panic!("a pre-send refusal closes the lease")
    };
    let (about, row) = draft.clone().stamped(&stamp("refused"));
    let lease = row.read_in_form::<LeaseRow>().unwrap();
    assert_eq!(lease.key, key);
    assert!(!lease.open && lease.gone && lease.measured == Some(0));
    let disarm = ArmMove::Disarm {
        job: verbs::GUARD,
        about,
    };
    assert_eq!(answer.arms, [disarm]);

    let sent = |status| OutsideOutcome::Sent {
        answer: FarAnswer {
            status,
            body: b"{}".to_vec(),
            ..Default::default()
        }
        .encode(),
    };
    for (outcome, word) in [
        (failed(SEND_FAILED), SEND_FAILED),
        (OutsideOutcome::NotConfirmed, words::CREATE_NOT_CONFIRMED),
        (sent(409), words::CREATE_NOT_CONFIRMED),
        (sent(200), words::CREATE_NOT_CONFIRMED),
    ] {
        let (told, answer) = report(outcome);
        assert_eq!(told.key, key);
        assert_eq!((told.sent, told.not_confirmed), (false, true));
        assert_eq!(told.word, word.to_string());
        assert!(answer.batch.is_empty(), "the open lease stays unresolved");
        assert!(answer.arms.is_empty(), "the guard stays armed");
    }

    // Let the actual POST complete through the Gate and the installed offerer.
    b.ended(pending).unwrap();
    let heard = calling_pack::heard(&key);
    assert_eq!(heard.len(), 1);
    assert!(heard[0].sent && !heard[0].not_confirmed && heard[0].word.is_empty());
}

#[test]
fn public_quote_and_end() {
    let mut b = Bench::new();
    b.far().catalogue = vec![
        listing("Z90", "US-1", 100),
        listing("A40", "US-2", 100),
        listing("A40", "EU-1", 100),
        listing("H100", "US-1", 200),
        listing("L4", "EU-1", 50),
        listing("A100", "EU-1", 0),
    ];
    // the policy's list only allows; the lowest rate is taken, or the first the caller names
    let classes = |names: &[&str]| {
        let names = names.iter().map(|name| Set::Text((*name).into()));
        ("classes", Set::List(names.collect()))
    };
    let allowed = classes(&["MISSING", "H100", "Z90", "A40"]);
    let rate = |cents| ("rate_cents", Set::Int(cents));
    for (change, asked, found) in [
        (allowed.clone(), "", Ok("A40")),
        (allowed.clone(), "any", Ok("A40")),
        (allowed, "H100,A40", Ok("H100")),
        (classes(&["MISSING"]), "", Err(words::NO_CANDIDATE)),
        (rate(100), "A40", Ok("A40")),
        (rate(99), "A40", Err(words::NO_CANDIDATE)),
        (rate(100), "A100", Err(words::UNPRICED)),
    ] {
        b.policy(&[change]);
        let terms = b.quote(asked, 0, 1);
        assert_eq!(terms.map(|t| t.class), found.map(str::to_string), "{asked}");
    }
    assert_eq!(b.quote("", 0, 2), Err(words::BAD_DEVICES));

    // $1 an hour, 40 GiB and half an hour: 135 cents at the opening, 144 booked
    b.policy(&[]);
    b.far().catalogue = vec![listing("A40", "EU-1", 100)];
    let terms = b.quoted();
    b.up("first", &terms, HALF_HOUR).unwrap();
    let asked = b.far().made[0].clone();
    assert_eq!(
        (&asked["gpuCount"], &asked["scratchGiB"]),
        (&json!(1), &json!(40))
    );
    let stop = terms.quoted_at.0 + wire::OVERHEAD_MS + HALF_HOUR;
    assert_eq!(
        (&asked["stopAt"], &asked["package"]),
        (&json!(stop), &json!("ghcr.io/example/public:1"))
    );
    let open = Statement {
        opening: 135,
        booked: 144,
        measured: None,
        priced: 100,
    };
    assert_eq!(b.statement("first"), open);
    let up = b.look_up("first", "account").unwrap();
    let resource = "pod-0".to_string();
    assert_eq!(
        up,
        RentState::Up {
            resource,
            rate: 100,
            machine: None
        }
    );

    // it is ended by one request, however often it is asked and as long as RunPod still lists it
    for _ in 0..2 {
        b.down("first", "account").unwrap();
        b.guard();
    }
    assert_eq!(b.far().ended, ["pod-0"]);
    // and the lease is open until the bill is read, which may be more than was booked
    b.gone("pod-0", None);
    assert!(matches!(
        b.look_up("first", "account"),
        Ok(RentState::Gone { .. })
    ));
    b.guard();
    assert_eq!(b.statement("first"), open);
    b.gone("pod-0", Some(200));
    b.guard();
    assert_eq!(
        b.statement("first"),
        Statement {
            measured: Some(200),
            ..open
        }
    );
    // then the row alone answers
    let asked = b.service.seen().len();
    b.guard();
    b.down("first", "account").unwrap();
    assert!(matches!(
        b.look_up("first", "account"),
        Ok(RentState::Gone { .. })
    ));
    let seen = b.service.seen();
    assert_eq!(seen.len(), asked);
    assert!(
        seen.iter()
            .all(|seen| !proofs_host::holds(&seen.body, LINK))
    );

    // the dearest eligible listing is what is booked, and a listing that went is not replaced by another
    b.far().catalogue.push(listing("H100", "US-1", 200));
    let terms = b.quote("", 1025, 1).unwrap();
    b.up("second", &terms, HALF_HOUR).unwrap();
    assert_eq!(
        (b.statement("second").priced, &b.far().made[1]["scratchGiB"]),
        (200, &json!(2))
    );
    b.far().catalogue = vec![listing("A40", "US-1", 100)];
    assert!(b.up("third", &terms, HALF_HOUR).is_err());
    assert_eq!(b.far().made.len(), 2);
}

/// Each refusal comes before anything is sent.
#[test]
fn no_policy_but_a_whole_one_and_no_snapshot_but_a_fresh_one_rents() {
    let mut b = Bench::new();
    for (key, value, word) in [
        ("owner_cents", Set::Absent, words::NO_CAP),
        ("owner_cents", Set::Int(0), words::NO_HEADROOM),
        ("owner_cents", Set::Text("100".into()), words::BAD_POLICY),
        ("rate_cents", Set::Int(-1), words::BAD_POLICY),
        ("classes", Set::Text("A40".into()), words::BAD_POLICY),
        ("ingress", Set::Bool(true), words::FORBIDDEN_FIELD),
        ("public_package", Set::Bool(false), words::NOT_PUBLIC),
        ("public_model", Set::Absent, words::NOT_PUBLIC),
        ("reproducible", Set::Bool(false), words::NOT_REPRODUCIBLE),
        ("stream", Set::Bool(false), words::NOT_REPRODUCIBLE),
        ("stream", Set::Int(1), words::BAD_POLICY),
        ("model", Set::Int(1), words::BAD_POLICY),
        ("grant_until", Set::Int(1), words::GRANT_ENDED),
        (
            "package",
            Set::Text("p?secret=abc".into()),
            words::SECRET_FIELD,
        ),
    ] {
        b.policy(&[(key, value)]);
        assert_eq!(b.quote("", 0, 1), Err(word), "{key}");
    }
    assert_eq!(b.service.seen().len(), 0);

    b.policy(&[]);
    let changes: [(fn(&mut Far), Word); 3] = [
        (|far| far.expires = 1, words::STALE),
        (|far| far.end = false, words::NO_END),
        (|far| far.balance = None, words::NO_BALANCE),
    ];
    for (change, word) in changes {
        change(&mut b.far());
        assert_eq!(b.quote("", 0, 1), Err(word));
        let mut far = b.far();
        (far.expires, far.end, far.balance) = (LATER, true, Some(10_000));
    }
    let terms = b.quoted();
    for run in [599_999, 3_600_001] {
        assert_eq!(b.up("a run", &terms, run), Err(words::RUN_OUT_OF_BOUNDS));
    }
    // nor does a price the vault was not quoted
    let unquoted = Moment(terms.quoted_at.0 - 1);
    let made_up = RentTerms {
        quoted_at: unquoted,
        ..terms.clone()
    };
    let refused = b.up("made up", &made_up, HALF_HOUR);
    assert_eq!(refused, Err(words::TERMS_NOT_HANDED));
    assert!(b.far().made.is_empty());
    for (key, run) in [("shortest", 600_000), ("longest", 3_600_000)] {
        b.up(key, &terms, run).unwrap();
    }
}

/// A lease books 144 cents here, and a lease that is not billed yet counts as open, against every bound.
#[test]
fn the_ceiling_the_permission_the_balance_and_the_counts_hold_to_the_cent() {
    let mut b = Bench::new();
    let terms = b.quoted();
    let try_up = |b: &mut Bench, key: &str| b.up(key, &terms, HALF_HOUR);
    let cents = |key, cents| (key, Set::Int(cents));
    b.policy(&[cents("permission", 143)]);
    assert_eq!(try_up(&mut b, "a"), Err(words::NO_HEADROOM));
    b.policy(&[cents("permission", 144)]);
    try_up(&mut b, "a").unwrap();
    b.policy(&[cents("owner_cents", 300), cents("committed", 13)]);
    assert_eq!(try_up(&mut b, "b"), Err(words::NO_HEADROOM));
    b.policy(&[cents("owner_cents", 300), cents("committed", 12)]);
    try_up(&mut b, "b").unwrap();
    b.policy(&[cents("outstanding", 100)]);
    b.far().balance = Some(100 + 2 * 144 + 143);
    assert_eq!(try_up(&mut b, "c"), Err(words::NO_HEADROOM));
    b.far().balance = Some(100 + 3 * 144);
    try_up(&mut b, "c").unwrap();

    b.far().balance = Some(10_000);
    b.set(keys::MAX_OPEN, Set::Int(3));
    b.set(keys::MAX_NEW, Set::Int(4));
    b.gone("pod-0", None);
    assert_eq!(
        try_up(&mut b, "d"),
        Err(words::TOO_MANY_OPEN),
        "it is not billed yet"
    );
    b.gone("pod-0", Some(50));
    try_up(&mut b, "d").unwrap();
    b.gone("pod-1", Some(50));
    assert_eq!(
        try_up(&mut b, "e"),
        Err(words::TOO_MANY_NEW),
        "a closed lease was one too"
    );
}

#[test]
fn guard_and_find() {
    let mut b = Bench::new();
    let terms = b.quoted();
    // a pod billed above its listed rate plus 5 % and a cent is ended, and so is one at its end
    b.up("dear", &terms, HALF_HOUR).unwrap();
    for (rate, ended) in [(106, 0), (107, 1)] {
        b.far().pods[0]["rate"] = json!(rate);
        b.guard();
        assert_eq!(b.far().ended.len(), ended, "{rate}");
    }
    b.gone("pod-0", Some(180));
    b.guard();
    assert_eq!(b.statement("dear").measured, Some(180));

    let terms = b.quoted();
    b.up("late", &terms, HALF_HOUR).unwrap();
    let stop = terms.quoted_at.0 + wire::OVERHEAD_MS + HALF_HOUR;
    let left = stop - b.v.now();
    b.v.tick_after(left - 10_000);
    assert_eq!(b.far().ended.len(), 1);
    b.guard();
    assert_eq!(b.far().ended, ["pod-0", "pod-1"]);
    b.gone("pod-1", Some(130));
    b.guard();

    // a create whose answer was lost is never asked again, and its pod is found by its key, for its account alone
    let terms = b.quoted();
    b.far().loses_the_next_answer = true;
    b.up("lost", &terms, HALF_HOUR).unwrap();
    assert_eq!(b.far().made.len(), 3);
    let nowhere = b.look_up("lost", "account").unwrap();
    assert!(!matches!(
        nowhere,
        RentState::Gone { .. } | RentState::NotThere | RentState::Up { .. }
    ));
    b.up("lost", &terms, HALF_HOUR).unwrap();
    assert_eq!(b.far().made.len(), 3);
    let pod = b.far().not_listed_yet.take();
    b.far().pods.extend(pod);
    let found = b.look_up("lost", "account").unwrap();
    assert!(matches!(found, RentState::Up { resource, .. } if resource == "pod-2"));
    assert!(!matches!(
        b.look_up("lost", "another account"),
        Ok(RentState::Up { .. })
    ));
    let _ = b.down("lost", "another account");
    b.v.ticks(3);
    assert_eq!(b.far().ended.len(), 2);
}
