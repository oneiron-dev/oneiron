//! Exercise the public adapter contract through the Gate, with a separate paid offerer.
use core_gate::effect::{LookUp, OutsidePort, SendOutcome, WireRequest};
use core_gate::types::{CallAnswer, CallId};
use core_line::{LineId, Unit, UnitClass};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::setting::{Loss, Value};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::View;
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    FarAnswer, FormNames, HookOutcome, HookPoint, MoneyOut, PayerLine, Pin, PortCall, PortDecl,
    PortOperation, Quote, Reach, Undo, VerbDecl, Version, read_input,
};
use pack_rented_machine_providers::rent_port::{
    self as rent, RentDown, RentLookUp, RentQuoteAsk, RentState, Request, UpTold, nebius as spot,
};
use proofs_host::{Build, Host, Vault, done, refused};
use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};
use std::sync::{Arc, Mutex, MutexGuard};

const QUOTE: Name = Name::new("gpu.ask");
const UP: Name = Name::new("gpu.start");
const DOWN: Name = Name::new("gpu.stop");
const LOOK: Name = Name::new("gpu.find");
const TOLD: Name = Name::new("gpu.heard");
const USD: Name = Name::new("usd.cent");
const H: u64 = 3_600_000;
const HEADER: &[u8] = b"all-in\x01";

type Ask = (
    RentQuoteAsk,
    Id,
    u16,
    u64,
    Name,
    Moment,
    Id,
    Id,
    Vec<String>,
);
type Offer = (
    Ask,
    Name,
    String,
    String,
    Moment,
    Moment,
    Moment,
    Id,
    u64,
    u64,
    bool,
    Moment,
    Vec<u8>,
);

fn id(label: &str) -> Id {
    Id::of(Purpose::new("gpu.test"), &[label.as_bytes()])
}

fn home() -> Place {
    Place::whole_world(id("home"))
}

fn bytes(value: &impl Serialize) -> Vec<u8> {
    postcard::to_allocvec(value).unwrap()
}

fn all_in(value: &impl Serialize) -> Vec<u8> {
    [HEADER, &bytes(value)].concat()
}

fn gpu() -> Declaration {
    let mut d = Declaration::new(rent::OFFERER, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.ports_offered = vec![
        PortDecl::new(rent::PORT, rent::FORM_UP, rent::FORM_STATE)
            .with(PortOperation::new(
                rent::QUOTE,
                Reach::Inside,
                rent::FORM_QUOTE_ASK,
                rent::FORM_TERMS,
            ))
            .with(PortOperation::new(
                rent::UP,
                Reach::Inside,
                rent::FORM_UP,
                rent::FORM_STATE,
            ))
            .with(PortOperation::new(
                rent::DOWN,
                Reach::Inside,
                rent::FORM_DOWN,
                rent::FORM_STATE,
            ))
            .with(PortOperation::new(
                rent::LOOK_UP,
                Reach::Inside,
                rent::FORM_LOOK_UP,
                rent::FORM_STATE,
            ))
            .with(PortOperation::new(
                rent::UP_TOLD,
                Reach::Inside,
                rent::FORM_UP_TOLD,
                rent::FORM_NOTHING,
            )),
    ];
    let effect = Name::new("gpu.action");
    d.effects = vec![EffectDecl {
        name: effect.clone(),
        guarded: false,
    }];
    d.ports_filled = vec![rent::PORT];
    d.grant_asked.powers.insert(TOLD);
    let write = |name, input, output| {
        VerbDecl::write(
            name,
            input,
            output,
            REVERSIBLE_WORK,
            Undo::Unstated,
            &[effect.clone()],
        )
    };
    let paid = |name, form, operation| {
        let mut v = write(name, form, rent::FORM_STATE).calling(rent::PORT, operation);
        v.losses = vec![Loss::MoneyLeaving];
        v.money = Some(MoneyOut {
            quote: Quote::Input { unit: USD },
            payer: PayerLine::Input,
        });
        v
    };
    d.verbs = vec![
        VerbDecl::read(QUOTE, rent::FORM_QUOTE_ASK, rent::FORM_TERMS)
            .calling(rent::PORT, rent::QUOTE),
        VerbDecl::read(LOOK, rent::FORM_LOOK_UP, rent::FORM_STATE)
            .calling(rent::PORT, rent::LOOK_UP),
        paid(UP, rent::FORM_UP, rent::UP),
        paid(DOWN, rent::FORM_DOWN, rent::DOWN),
        write(TOLD, rent::FORM_UP_TOLD, rent::FORM_NOTHING).filling(rent::PORT, rent::UP_TOLD),
    ];
    d
}

struct Gpu(Declaration, Arc<Mutex<Vec<UpTold>>>);

impl CompiledBody for Gpu {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        _: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let verb = self.0.verbs.iter().find(|v| &v.name == name).unwrap();
        let args = read_input(verb, &cx.place, input)?.args;
        if name == &TOLD {
            self.1.lock().unwrap().push(UpTold::read(&args).unwrap());
            return Ok(Answer::default());
        }
        let call = PortCall::new(rent::PORT, verb.ports[0].operation.clone()).filled_by(spot::PACK);
        let output = core.call_port(&call, &args, None).answered()?;
        Ok(Answer {
            output,
            ..Answer::default()
        })
    }

    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(vec![])
    }
}

#[derive(Default)]
struct Provider {
    snapshot: Json,
    posts: Vec<Json>,
    deletes: Vec<String>,
    reads: usize,
    lose: bool,
    silence: bool,
    lost: Option<Id>,
    looked_up: Vec<Id>,
}

fn far(body: &Json) -> Vec<u8> {
    FarAnswer {
        status: 200,
        body: serde_json::to_vec(body).unwrap(),
        ..Default::default()
    }
    .encode()
}

impl Provider {
    fn start(&mut self, order: &Json) -> Json {
        let id = format!("gpu-{}", self.posts.len());
        let mut disk = order["disk"].clone();
        if disk.is_null() {
            disk = json!(format!("disk-{}", self.posts.len()));
            self.snapshot["disks"].as_array_mut().unwrap().push(json!({
                "account":order["account"],"key":order["key"],"id":disk,
                "until":order["custodyUntil"],"verified":false,"failed":false,
            }));
        }
        let rate = self.snapshot["catalogue"][0]["cents"].clone();
        self.snapshot["pods"].as_array_mut().unwrap().push(json!({
            "account":order["account"],"key":order["key"],"id":id,"disk":disk,
            "state":"running","rate":rate,"billed_ms":0,
        }));
        json!({"id":id,"disk":disk})
    }

    fn post(&mut self, order: Json) -> Json {
        self.posts.push(order.clone());
        match order["kind"].as_str().unwrap() {
            "create" => self.start(&order),
            "extend" => {
                let disk = &mut self.snapshot["disks"][0];
                assert_eq!(disk["id"], order["disk"]);
                disk["until"] = order["stopAt"].clone();
                json!({"id":order["disk"]})
            }
            _ => panic!("unrequested payment"),
        }
    }

    fn apply(&mut self, wire: WireRequest) -> Json {
        match wire.method.as_str() {
            "GET" => {
                self.reads += 1;
                self.snapshot.clone()
            }
            "POST" => self.post(serde_json::from_slice(&wire.payload).unwrap()),
            "DELETE" => {
                let id = wire.path.rsplit('/').next().unwrap();
                for kind in ["pods", "disks"] {
                    self.snapshot[kind]
                        .as_array_mut()
                        .unwrap()
                        .retain(|item| item["id"] != id);
                }
                self.deletes.push(id.to_string());
                json!({})
            }
            _ => panic!("unexpected method"),
        }
    }
}

#[derive(Default)]
struct Outside(Mutex<Provider>);

impl OutsidePort for Outside {
    fn send(&self, act: Id, request: &[u8]) -> SendOutcome {
        let wire = WireRequest::read(request).unwrap();
        assert_eq!(wire.destination, "nebius.example");
        assert!(wire.header.is_none());
        let mut p = self.0.lock().unwrap();
        let lost = wire.method == "POST" && std::mem::take(&mut p.lose);
        let result = p.apply(wire);
        if lost {
            p.lost = Some(act);
            return SendOutcome::Unknown;
        }
        SendOutcome::Sent {
            answer: far(&result),
        }
    }

    fn look_up(&self, act: Id, _: &[u8]) -> LookUp {
        let mut p = self.0.lock().unwrap();
        p.looked_up.push(act);
        if p.silence {
            LookUp::CannotTell
        } else {
            LookUp::Sent {
                answer: far(&p.snapshot),
            }
        }
    }
}

fn policy() -> Value {
    let mut values: std::collections::BTreeMap<_, _> = [
        ("owner_cents", 10000),
        ("committed", 4900),
        ("outstanding", 800),
        ("permission", 5100),
        ("grant_until", 100 * H),
        ("rate_cents", 400),
        ("band_cents", 5000),
        ("above_rate_cents", 149),
        ("bid_cents", 149),
        ("gpu_ms", 12 * H),
        ("max_restarts", 8),
        ("setup_ms", H / 4),
        ("teardown_ms", H / 2),
        ("recovery_ms", 2 * H / 5),
        ("wait_ms", 3 * H),
        ("step_ms", 6 * H),
        ("fetch_ms", H / 4),
        ("close_bps", 500),
        ("close_cents", 5),
    ]
    .into_iter()
    .map(|(k, n)| (k.to_string(), Value::Int(n as i64)))
    .collect();
    for key in ["public_package", "public_model", "reproducible"] {
        values.insert(key.into(), Value::Bool(true));
    }
    values.insert("package".into(), Value::Text("pinned".into()));
    values.insert("model".into(), Value::Text("public".into()));
    values.insert("stream".into(), Value::Bool(false));
    values.insert("classes".into(), Value::List(vec![Value::Text("a".into())]));
    Value::Map(values)
}

fn ask(span: u64) -> Ask {
    let request = Request {
        disk_mib: 100 * 1024 - 1,
        ..Default::default()
    };
    let rent = RentQuoteAsk {
        account: id("account"),
        request,
        class: "a".into(),
        region: "west".into(),
    };
    (
        rent,
        id("order"),
        1,
        span,
        USD,
        Moment(72 * H),
        id("scope"),
        id("job"),
        vec!["a".into()],
    )
}

#[derive(Deserialize)]
struct Statement {
    opening: u64,
    booked: u64,
    measured: Option<u64>,
    priced: u64,
    gpu_ms: u64,
    unresolved: bool,
    custody_until: u64,
}

struct Rig {
    vault: Vault,
    line: LineId,
    next: u64,
    heard: Arc<Mutex<Vec<UpTold>>>,
    outside: Arc<Outside>,
    host: Option<Host>,
}

impl Rig {
    fn new(policy: Value) -> Self {
        let heard = Arc::default();
        let build = Build::default()
            .with_pack(gpu(), Gpu(gpu(), Arc::clone(&heard)))
            .with_pack(spot::declaration(), spot::body());
        let mut vault = Vault::open(build);
        vault.install(&gpu());
        vault.install(&spot::declaration());
        let set = vault.set(None, spot::POLICY, policy);
        vault.done_or_confirmed(set, &Name::new("setting.set"));
        let payer = vault.owner_person();
        let line =
            vault.open_line_with_cap(payer, Unit::new(UnitClass::Cash, USD), home(), 100_000);
        vault.close();
        let mut rig = Self {
            vault,
            line,
            next: 0,
            heard,
            outside: Arc::default(),
            host: None,
        };
        rig.provider().snapshot = json!({
            "catalogue":[{"class":"a","region":"west","cents":149}],"expires":H,
            "end":true,"max":true,"diskEnd":true,"balance":10000,"diskMicros":120,
            "addressMicros":50000,"fixed":0,"pods":[],"disks":[],"bills":[],
        });
        rig.reopen();
        rig
    }

    fn reopen(&mut self) {
        self.host.take();
        let mut o = self.vault.machine.opening();
        o.compiled = vec![gpu(), spot::declaration()];
        o.bodies = vec![
            Arc::new(Gpu(gpu(), self.heard.clone())),
            Arc::new(spot::body()),
        ];
        o.ports.outside.insert(spot::API, self.outside.clone());
        self.host = Some(proofs_host::open(o));
    }

    fn provider(&self) -> MutexGuard<'_, Provider> {
        self.outside.0.lock().unwrap()
    }

    fn call(&mut self, verb: Name, args: Vec<u8>, amount: Option<u64>) -> CallAnswer {
        self.next += 1;
        let call = CallId::of(&[b"spot", &self.next.to_le_bytes()]);
        let input = ActInput {
            args,
            payer: amount.map(|_| self.line.0),
            amount,
            ..Default::default()
        };
        self.host
            .as_mut()
            .unwrap()
            .call_with_this_machines_key(call, verb, input.encode(), home())
            .unwrap()
    }

    fn ticks(&mut self) {
        for _ in 0..5 {
            self.vault.machine.later(100);
            let report = self.host.as_mut().unwrap().tick(Default::default());
            assert!(report.refused.is_empty(), "{:?}", report.refused);
        }
    }

    fn quote(&mut self, span: u64) -> Offer {
        let out = done(self.call(QUOTE, all_in(&ask(span)), None), &QUOTE).0;
        let offer: Offer = postcard::from_bytes(out.strip_prefix(HEADER).unwrap()).unwrap();
        assert_eq!(out, all_in(&offer));
        assert_eq!(offer.0, ask(span));
        assert_eq!(offer.1, spot::PACK);
        assert_eq!(
            offer.7,
            Id::of(Purpose::new("rented.nebius.tariff"), &[&offer.12])
        );
        offer
    }

    fn up(&mut self, key: Id, offer: &Offer) -> CallAnswer {
        self.call(UP, all_in(&(key, offer)), Some(offer.9))
    }

    fn start(&mut self, key: Id, offer: &Offer) {
        let out = done(self.up(key, offer), &UP).0;
        assert_eq!(out, bytes(&RentState::Asked));
        self.ticks();
    }

    fn down(&mut self, key: Id) {
        let down = RentDown {
            key,
            account: id("account"),
            resource: None,
            up_told: None,
        };
        done(self.call(DOWN, bytes(&down), Some(100)), &DOWN);
        self.ticks();
    }

    fn read<T: serde::de::DeserializeOwned>(&mut self, verb: Name, key: Id) -> T {
        let lookup = RentLookUp {
            key,
            account: id("account"),
            up_told: None,
        };
        let answer = self.call(verb.clone(), bytes(&lookup), None);
        postcard::from_bytes(&done(answer, &verb).0).unwrap()
    }

    fn statement(&mut self, key: Id) -> Statement {
        self.read(spot::STATEMENT, key)
    }
    fn lookup(&mut self, key: Id) -> RentState {
        self.read(LOOK, key)
    }
}

#[test]
fn installed_forms() {
    let mut names = FormNames::default();
    spot::forms(&mut names);
    names.against(&spot::declaration()).unwrap();
    let mut rig = Rig::new(policy());
    refused(rig.call(spot::Q, all_in(&ask(H)), None));
    let mut bad = all_in(&ask(H));
    bad.push(0);
    refused(rig.call(QUOTE, bad, None));
    assert_eq!(rig.provider().reads, 0);
    let mut offer = rig.quote(H);
    offer.0.7 = id("substitution");
    refused(rig.up(id("rent"), &offer));
    rig.ticks();
    assert!(rig.provider().posts.is_empty());
}

#[test]
fn band_and_max() {
    let mut rig = Rig::new(policy());
    let key = id("rent");
    rig.provider().snapshot["catalogue"][0]["cents"] = json!(150);
    refused(rig.call(QUOTE, all_in(&ask(H)), None));
    rig.provider().snapshot["catalogue"][0]["cents"] = json!(149);
    let offer = rig.quote(H);
    assert_eq!((offer.8, offer.9), (353, 376));
    assert_eq!(offer.6.0, offer.4.0 + 215 * H / 100);
    assert_eq!(offer.11.0, offer.6.0 + 3 * H);
    rig.provider().snapshot["balance"] = json!(5275);
    refused(rig.up(key, &offer));
    rig.provider().snapshot["balance"] = json!(5276);
    rig.start(key, &offer);
    let statement = rig.statement(key);
    assert_eq!(
        (statement.opening, statement.booked, statement.priced),
        (353, 376, 149)
    );
    assert_eq!(statement.measured, None);
    assert_eq!(rig.provider().posts[0]["scratchGiB"], 100);
    assert_eq!(rig.provider().posts[0]["maxCents"], 149);
    assert!(rig.heard.lock().unwrap()[0].sent);
}

#[test]
fn preemption_and_custody() {
    let mut rig = Rig::new(policy());
    let key = id("rent");
    let offer = rig.quote(12 * H);
    rig.start(key, &offer);
    assert_eq!(
        rig.lookup(key),
        RentState::Up {
            resource: "gpu-1".into(),
            rate: 149,
            machine: None
        }
    );
    {
        let mut p = rig.provider();
        p.snapshot["pods"][0]["state"] = json!("taken");
        p.snapshot["pods"][0]["billed_ms"] = json!(H);
        p.snapshot["bills"] = json!([{"id":"gpu-1","cents":149},{"id":"gpu-1","cents":149}]);
    }
    rig.reopen();
    assert_eq!(rig.lookup(key), RentState::TakenAway);
    rig.start(key, &offer);
    let resumed = rig.provider().posts[1].clone();
    assert_eq!(resumed["gpuMs"], 11 * H);
    assert_eq!(resumed["stopAt"], offer.6.0);
    assert_eq!(resumed["disk"], "disk-1");
    let bill = rig.statement(key);
    assert_eq!(
        (bill.booked, bill.measured, bill.gpu_ms),
        (offer.9, Some(149), H)
    );
    rig.provider().snapshot["disks"][0]["failed"] = json!(true);
    rig.provider().snapshot["expires"] = json!(60 * H);
    rig.vault.machine.at(offer.11.0 - 1000);
    rig.down(key);
    rig.reopen();
    rig.down(key);
    let step = rig.statement(key);
    assert_eq!(step.custody_until, offer.11.0 + 6 * H);
    assert!(!step.unresolved);
    assert_eq!(step.booked, offer.9 + 84);
    assert_eq!(rig.provider().posts.len(), 3);
    assert_eq!(rig.provider().deletes, ["gpu-2"]);
    rig.provider().snapshot["balance"] = json!(4900 + step.booked);
    rig.vault.machine.at(step.custody_until - 1000);
    rig.down(key);
    assert!(rig.statement(key).unresolved);
    assert_eq!(rig.provider().posts.len(), 3);
    assert_eq!(rig.provider().deletes, ["gpu-2"]);
    rig.provider().snapshot["disks"][0]["verified"] = json!(true);
    rig.down(key);
    rig.down(key);
    let reads = rig.provider().reads;
    rig.down(key);
    assert_eq!(rig.provider().deletes, ["gpu-2", "disk-1"]);
    assert_eq!(rig.provider().reads, reads);
}

#[test]
fn owner_required_and_non_default_band_uses_the_whole_bound() {
    let Value::Map(mut fields) = policy() else {
        unreachable!()
    };
    fields.remove("owner_cents");
    let mut missing = Rig::new(Value::Map(fields.clone()));
    refused(missing.call(QUOTE, all_in(&ask(H)), None));
    assert_eq!(missing.provider().reads, 0);
    fields.insert("owner_cents".into(), Value::Int(8000));
    fields.insert("band_cents".into(), Value::Int(5276));
    fields.insert("above_rate_cents".into(), Value::Int(130));
    let mut rig = Rig::new(Value::Map(fields));
    rig.provider().snapshot["fixed"] = json!(1);
    refused(rig.call(QUOTE, all_in(&ask(H)), None));
    rig.provider().snapshot["fixed"] = json!(0);
    rig.provider().snapshot["diskEnd"] = json!(false);
    let diagnostic = rig.quote(H);
    assert!(!diagnostic.10);
    refused(rig.up(id("rent"), &diagnostic));
    rig.provider().snapshot["diskEnd"] = json!(true);
    let offer = rig.quote(H);
    rig.start(id("rent"), &offer);
    refused(rig.call(QUOTE, all_in(&ask(H)), None));
}

#[test]
fn lookup_uses_the_effect_id_and_silence_cannot_restart() {
    for silence in [true, false] {
        let mut rig = Rig::new(policy());
        let offer = rig.quote(H);
        let key = id("uncertain");
        rig.provider().lose = true;
        rig.provider().silence = silence;
        rig.start(key, &offer);
        rig.reopen();
        assert_eq!(rig.provider().looked_up.len(), 1);
        let lost = rig.provider().lost.unwrap();
        assert_eq!(rig.provider().looked_up[0], lost);
        assert_eq!(rig.heard.lock().unwrap()[0].not_confirmed, silence);
        if silence {
            rig.provider().snapshot["pods"] = json!([]);
            assert_eq!(rig.lookup(key), RentState::CannotTell);
        } else {
            assert!(matches!(rig.lookup(key), RentState::Up { .. }));
        }
        done(rig.up(key, &offer), &UP);
        rig.ticks();
        assert_eq!(rig.provider().posts.len(), 1);
    }
}

#[test]
fn cumulative_time_and_restart_count_stop_independently() {
    for allowed in [1, 8] {
        let mut rig = Rig::new(policy());
        let offer = rig.quote(12 * H);
        let key = id("spot");
        rig.start(key, &offer);
        rig.provider().snapshot["expires"] = json!(24 * H);
        let mut billed = 0;
        for loss in 0..=allowed {
            let elapsed = if allowed == 1 { 6 * H } else { H };
            rig.vault.machine.later(elapsed);
            billed += elapsed;
            {
                let mut p = rig.provider();
                let pod = &mut p.snapshot["pods"][loss];
                pod["state"] = json!("taken");
                pod["billed_ms"] = json!(elapsed);
            }
            if loss == allowed {
                break;
            }
            rig.provider().snapshot["catalogue"][0]["cents"] = json!(150);
            refused(rig.up(key, &offer));
            rig.provider().snapshot["catalogue"][0]["cents"] = json!(125);
            rig.start(key, &offer);
            let post = rig.provider().posts[loss + 1].clone();
            assert_eq!(post["gpuMs"], 12 * H - billed);
            assert_eq!(post["maxCents"], 149);
            assert_eq!(post["stopAt"], offer.6.0);
        }
        rig.reopen();
        refused(rig.up(key, &offer));
        rig.ticks();
        let report = rig.statement(key);
        assert_eq!((report.booked, report.gpu_ms), (offer.9, billed));
        assert_eq!(rig.lookup(key), RentState::TakenAway);
        assert_eq!(rig.provider().posts.len(), allowed + 1);
    }
}

#[test]
fn limits_across_the_door_survive_reopen() {
    let mut rig = Rig::new(policy());
    let offer = rig.quote(H);
    for label in ["first", "second"] {
        let out = done(rig.up(id(label), &offer), &UP).0;
        assert_eq!(out, bytes(&RentState::Asked));
    }
    refused(rig.up(id("third"), &offer));
    rig.ticks();
    rig.reopen();
    refused(rig.up(id("third"), &offer));
    rig.ticks();
    assert_eq!(rig.provider().posts.len(), 2);
}
