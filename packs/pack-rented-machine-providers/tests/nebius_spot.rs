//! Exercise the public adapter contract through the Gate, with a separate paid offerer.
#[path = "gate/calling_pack.rs"]
mod calling_pack;
mod paid_call;

use calling_pack::{CallingBody, CALL_QUOTE as QUOTE, CALL_UP as UP, CALL_LOOK_UP as LOOK, CALL_DOWN as DOWN};

use core_gate::Ports;
use core_gate::effect::{LookUp, OutsidePort, SendOutcome, WireRequest};
use core_gate::types::{CallAnswer, CallId};
use core_line::{LineId, Unit, UnitClass};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::{Loss, Value};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::{ActInput, FarAnswer, FormNames, MoneyOut, PayerLine, Quote};
use forms_gpu::{Ask, Offer};
use proofs_host::models::{encode as bytes, id};
use pack_rented_machine_providers::rent_port::{
    RentDown, RentLookUp, RentQuoteAsk, RentState, Request, UpTold, nebius as spot,
};
use paid_call::paid_call;
use proofs_host::{Build, Vault, done, refused};
use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};
use std::sync::{Arc, Mutex, MutexGuard};

const USD: Name = Name::new("usd.cent");
const H: u64 = 3_600_000;
const HEADER: &[u8] = b"all-in\x01";

fn home() -> Place {
    Place::whole_world(id("home"))
}

fn all_in(value: &impl Serialize) -> Vec<u8> {
    [HEADER, &bytes(value)].concat()
}

fn gpu() -> CallingBody {
    let mut gpu = CallingBody::new(spot::PACK);
    for verb in &mut gpu.declaration.verbs {
        if [UP, DOWN].contains(&verb.name) {
            verb.losses = vec![Loss::MoneyLeaving];
            verb.money = Some(MoneyOut { quote: Quote::Input { unit: USD }, payer: PayerLine::Input });
        }
    }
    gpu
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
    Ask {
        rent, order: id("order"), count: 1, span, currency: USD, limit: Moment(72 * H),
        scope: id("scope"), job: id("job"), candidates: vec!["a".into()],
    }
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
    gpu: CallingBody,
    outside: Arc<Outside>,
}

impl Rig {
    fn new() -> Self {
        let gpu = gpu();
        let outside = Arc::new(Outside::default());
        let build = Build::default()
            .with_pack(gpu.declaration.clone(), gpu.clone())
            .with_pack(spot::declaration(), spot::body())
            .with_outside(spot::API, outside.clone());
        let mut vault = Vault::open(build);
        vault.install(&gpu.declaration);
        vault.install(&spot::declaration());
        vault.put_setting(spot::POLICY, policy());
        let payer = vault.owner_person();
        let line =
            vault.open_line_with_cap(payer, Unit::new(UnitClass::Cash, USD), home(), 100_000);
        let rig = Self { vault, line, next: 0, gpu, outside };
        rig.provider().snapshot = json!({
            "catalogue":[{"class":"a","region":"west","cents":149}],"expires":H,
            "end":true,"max":true,"diskEnd":true,"balance":10000,"diskMicros":120,
            "addressMicros":50000,"fixed":0,"pods":[],"disks":[],"bills":[],
        });
        rig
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
        if let Some(amount) = amount {
            let mut ports = Ports::default();
            ports.outside.insert(spot::API, self.outside.clone());
            paid_call(&mut self.vault, ports, self.line, amount, call, verb, input.encode())
        } else {
            self.vault.host().call_with_this_machines_key(call, verb, input.encode(), home()).unwrap()
        }
    }

    fn ticks(&mut self) {
        for _ in 0..5 {
            self.vault.tick_after(100);
        }
    }

    fn quote(&mut self, span: u64) -> Offer {
        let out = done(self.call(QUOTE, all_in(&ask(span)), None), &QUOTE).0;
        let offer: Offer = postcard::from_bytes(out.strip_prefix(HEADER).unwrap()).unwrap();
        // Check the v1 positional wire independently of the derived field order.
        let a = &offer.ask;
        let request = (&a.rent, a.order, a.count, a.span, &a.currency, a.limit, a.scope, a.job, &a.candidates);
        assert_eq!(out, all_in(&(
            request, &offer.pack, &offer.class, &offer.region, offer.read_at, offer.expires, offer.ends_at,
            offer.tariff, offer.opening, offer.maximum, offer.supported, offer.custody_until, &offer.terms,
        )));
        assert_eq!(offer.ask, ask(span));
        assert_eq!(offer.pack, spot::PACK);
        assert_eq!(
            offer.tariff,
            Id::of(Purpose::new("rented.nebius.tariff"), &[&offer.terms])
        );
        offer
    }

    fn up(&mut self, key: Id, offer: &Offer) -> CallAnswer {
        self.call(UP, all_in(&(key, offer)), Some(offer.maximum))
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
    let mut rig = Rig::new();
    refused(rig.call(spot::Q, all_in(&ask(H)), None));
    let mut bad = all_in(&ask(H));
    bad.push(0);
    refused(rig.call(QUOTE, bad, None));
    assert_eq!(rig.provider().reads, 0);
    let mut offer = rig.quote(H);
    offer.ask.job = id("substitution");
    refused(rig.up(id("rent"), &offer));
    rig.ticks();
    assert!(rig.provider().posts.is_empty());
}

#[test]
fn nebius_outcome_treats_gate_send_failed_as_not_confirmed() {
    use core_pack_api::OutsideOutcome;

    let mut rig = Rig::new();
    let key = id("nebius create");
    let offer = rig.quote(H);
    done(rig.up(key, &offer), &UP);
    let host = rig.vault.host();
    for (word, not_confirmed) in [
        (core_gate::effect::words::SEND_FAILED, true),
        (core_secret::words::PAID_WITHOUT_HOLD, false),
    ] {
        let expected = UpTold {
            key,
            sent: false,
            word: word.to_string(),
            not_confirmed,
        };
        let failure = OutsideOutcome::Failed { word };
        let (told, _) = paid_call::create_outcome(host, &spot::body(), failure);
        assert_eq!(told, expected);
    }
}

#[test]
fn band_and_max() {
    let mut rig = Rig::new();
    let key = id("rent");
    rig.provider().snapshot["catalogue"][0]["cents"] = json!(150);
    refused(rig.call(QUOTE, all_in(&ask(H)), None));
    rig.provider().snapshot["catalogue"][0]["cents"] = json!(149);
    let offer = rig.quote(H);
    assert_eq!((offer.opening, offer.maximum), (353, 376));
    assert_eq!(offer.ends_at.0, offer.read_at.0 + 215 * H / 100);
    assert_eq!(offer.custody_until.0, offer.ends_at.0 + 3 * H);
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
    assert!(rig.gpu.heard.lock().unwrap()[0].sent);
}

#[test]
fn preemption_and_custody() {
    let mut rig = Rig::new();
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
    rig.vault.reopen();
    assert_eq!(rig.lookup(key), RentState::TakenAway);
    rig.start(key, &offer);
    let resumed = rig.provider().posts[1].clone();
    assert_eq!(resumed["gpuMs"], 11 * H);
    assert_eq!(resumed["stopAt"], offer.ends_at.0);
    assert_eq!(resumed["disk"], "disk-1");
    let bill = rig.statement(key);
    assert_eq!(
        (bill.booked, bill.measured, bill.gpu_ms),
        (offer.maximum, Some(149), H)
    );
    rig.provider().snapshot["disks"][0]["failed"] = json!(true);
    rig.provider().snapshot["expires"] = json!(60 * H);
    rig.vault.machine.at(offer.custody_until.0 - 1000);
    rig.down(key);
    rig.vault.reopen();
    rig.down(key);
    let step = rig.statement(key);
    assert_eq!(step.custody_until, offer.custody_until.0 + 6 * H);
    assert!(!step.unresolved);
    assert_eq!(step.booked, offer.maximum + 84);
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

/// One reservation pays for one request: the Down that stops compute leaves the paid custody
/// step to the next Down, and the custody reads as unresolved between the two.
#[test]
fn a_stop_and_a_paid_custody_step_leave_in_acts_of_their_own() {
    let mut rig = Rig::new();
    let key = id("rent");
    let offer = rig.quote(H);
    rig.start(key, &offer);
    rig.provider().snapshot["disks"][0]["failed"] = json!(true);
    rig.provider().snapshot["expires"] = json!(60 * H);
    rig.vault.machine.at(offer.custody_until.0 - 10_000);
    rig.down(key);
    assert_eq!(rig.provider().deletes, ["gpu-1"]);
    assert_eq!(rig.provider().posts.len(), 1, "the create alone");
    assert!(rig.statement(key).unresolved);
    rig.down(key);
    let kept = rig.statement(key);
    assert_eq!(kept.custody_until, offer.custody_until.0 + 6 * H);
    assert!(!kept.unresolved);
    assert_eq!(rig.provider().deletes, ["gpu-1"]);
}

#[test]
fn limits_across_the_door_survive_reopen() {
    let mut rig = Rig::new();
    let offer = rig.quote(H);
    for label in ["first", "second"] {
        let out = done(rig.up(id(label), &offer), &UP).0;
        assert_eq!(out, bytes(&RentState::Asked));
    }
    refused(rig.up(id("third"), &offer));
    rig.ticks();
    rig.vault.reopen();
    refused(rig.up(id("third"), &offer));
    rig.ticks();
    assert_eq!(rig.provider().posts.len(), 2);
}
