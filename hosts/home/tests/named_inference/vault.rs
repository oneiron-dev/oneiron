//! Install from the program's own link list. Reopen those same folders for
//! dispatch with Home's issuer and a line quote on the real HTTP port.
use super::{inference, linked, service};
use core_gate::core_body::part_a::setting::SET;
use core_gate::core_body::part_b::{checkin, secret};
use core_gate::effect::{IntentKey, LookUp, OutsidePort, SendOutcome};
use core_gate::host::named::Job;
use core_gate::live::Receiver;
use core_gate::{CallAnswer, CallId, CallReq, ReadState, Times, meter, tick::TickBudget};
use core_line::{HeldFor, HoldRequest, IssuerRequest, LineId, Unit, UnitClass};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::outside::named::{Endpoint, Frame};
use core_pack_api::rows::scope::{Moment, Place};
use host_node::Host;
use host_node::outside::{HttpPort, Network};
use pack_budget_presets::policy::{Change, Class, Entry, Kind, Limit, LineKey, Scope, Snapshot};
use pack_budget_presets::verbs::LIMITS_READ;
use pack_model_routing::forms::{
    CacheWindows, CallKind, Locality, LoginHandle, Model, ModelAbility, OfferRow, PaidBy, Prices,
    Provider, RowsChanged,
};
use pack_model_routing::{keys, verbs};
use pack_model_wire::Wire;
use proofs_host::{Build, Machine, Vault, decode, frame, owner_call};
use serde::Serialize;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Instant;

pub const TAKE: u64 = 7;
const UNIT: Name = Name::new("test.inference.credit");

pub fn id(text: &str) -> Id {
    Id::of(Purpose::new("test.named_inference"), &[text.as_bytes()])
}

pub fn place() -> Place {
    Place::whole_world(id("garden"))
}

pub fn install(v: &mut Vault, name: Name) {
    let declaration = v
        .build
        .compiled
        .iter()
        .find(|d| d.name == name)
        .unwrap()
        .clone();
    v.install(&declaration);
}

pub fn setup(wire: Wire, signed_read: bool) -> Vault {
    let home = linked::linked();
    let mut v = Vault::open(Build {
        compiled: home.compiled,
        bodies: home.bodies,
        ..Build::default()
    });
    install(&mut v, pack_model_routing::PACK);
    install(&mut v, wire.pack());
    if signed_read {
        let reader = v
            .build
            .compiled
            .iter()
            .find(|d| d.verbs.iter().any(|verb| verb.name == LIMITS_READ))
            .expect("Home links the limits reader")
            .name
            .clone();
        install(&mut v, reader);
    }
    v
}

pub fn login(v: &mut Vault, wire: Wire, host: &str) -> LoginHandle {
    let account = id("api");
    let args: secret::PutArgs = serde_json::from_value(serde_json::json!({
        "bindings":[{"account":account,"destination":{"host":host,"subdomains":false},"purpose":wire.serve()}],
        "placement":"BearerHeader", "paid":false, "value":service::KEY.as_bytes()
    })).unwrap();
    let kept: secret::PutDone = v.owner(secret::PUT, &args, place());
    LoginHandle {
        login: kept.secret.0,
        account,
    }
}

pub fn set(v: &mut Vault, key: Name, value: Value) {
    let answer = v.set(None, key, value);
    v.done_or_confirmed(answer, &SET);
}

pub fn provider(wire: Wire, name: &str, host: String, login: Option<LoginHandle>) -> Provider {
    Provider {
        name: name.into(),
        filler: wire.pack(),
        locality: Locality::OwnServer,
        host: Some(host),
        base_path: service::BASE.into(),
        login,
        codecs: [(CallKind::Generate, pack_model_wire::codecs(wire)[0].into())].into(),
        requests_a_minute: 0,
        cache: CacheWindows::default(),
        prepaid: false,
        sends_output_cap: true,
        max_output_tokens: 0,
    }
}

pub fn entry(p: &Provider) -> Value {
    let scheme = if p.login.is_some() { "https" } else { "http" };
    let url = format!("{scheme}://{}{}", p.host.as_ref().unwrap(), p.base_path);
    let mut map = BTreeMap::from([
        ("url".into(), Value::Text(url)),
        ("transport".into(), Value::Text("sse".into())),
    ]);
    if let Some(h) = p.login {
        map.insert("login".into(), Value::Text(h.login.to_hex()));
        map.insert("account".into(), Value::Text(h.account.to_hex()));
    }
    Value::Map(map)
}

pub fn servers(providers: &[Provider]) -> Value {
    Value::Map(
        providers
            .iter()
            .map(|p| (p.name.clone(), entry(p)))
            .collect(),
    )
}

pub fn catalogue(v: &mut Vault, model: &str, routes: &[(&str, &Provider)]) {
    let row = Model {
        id: format!("test/{model}"),
        kinds: vec![CallKind::Generate],
        takes_images: false,
        takes_audio: false,
        context_tokens: 32_768,
        max_output_tokens: 4_096,
        prices: Prices::default(),
        descriptions: [
            "Test model".into(),
            String::new(),
            String::new(),
            String::new(),
        ],
        scores: vec![],
        retires_at: None,
        abilities: vec![ModelAbility::Streaming],
    };
    let _: RowsChanged = v.owner(verbs::MODEL_PUT, &row, place());
    let mut roles = BTreeMap::new();
    for (role, p) in routes {
        let _: RowsChanged = v.owner(verbs::PROVIDER_PUT, p, place());
        let offer = OfferRow {
            name: format!("offer-{}", p.name),
            model: row.id.clone(),
            provider: p.name.clone(),
            wire_model: model.into(),
            kinds: row.kinds.clone(),
            paid: PaidBy::Free,
            outside_agent: false,
        };
        let _: RowsChanged = v.owner(verbs::OFFER_PUT, &offer, place());
        roles.insert((*role).into(), Value::List(vec![Value::Text(offer.name)]));
    }
    set(v, keys::ROLES, Value::Map(roles));
    let _: RowsChanged = v.owner(verbs::HERE_REPORT, &(), place());
}

// A flat credit quote, independent of the model's money price. No admission,
// secret placement, reading or transport is implemented here.
struct Quoted {
    http: HttpPort,
    wire: Wire,
    line: LineId,
    amount: u64,
    quoted: Mutex<Option<IntentKey>>,
    starts: Mutex<Vec<Id>>,
}

impl OutsidePort for Quoted {
    fn meters_operation(&self, op: Option<&Name>) -> bool {
        op == Some(&self.wire.name("provider.named_send"))
    }
    fn meter_quote(
        &self,
        read: &ReadState,
        call: CallId,
        person: Id,
        _: Place,
        op: Option<&Name>,
        bytes: &[u8],
        _: Moment,
    ) -> Result<meter::Quote, Refusal> {
        assert!(self.meters_operation(op));
        let frame = Frame::read(bytes)?;
        assert_eq!(frame.key, self.wire.name("servers"));
        let key = IntentKey { call, number: 0 };
        *self.quoted.lock().unwrap() = Some(key);
        let row = core_line::read_line(&read.snapshot, &self.line).unwrap();
        Ok(meter::Quote {
            request: IssuerRequest {
                issuer: row.issuer,
                generation: row.generation,
                hold: HoldRequest {
                    line: self.line,
                    amount: self.amount,
                    unit: row.unit,
                    held_for: HeldFor::Act(call.0),
                },
            },
            effect: key.sent_under(),
            client: row.issuer,
            person,
            provider: frame.name,
            account: frame
                .request
                .login
                .map_or_else(|| "local".into(), |h| h.account.to_hex()),
            parents: vec![],
            mode: meter::Mode::Measured,
            quantum_ms: 1,
            units: 1,
            restrictions: vec![],
        })
    }
    fn start_named(
        &self,
        endpoint: &Endpoint,
        effect: Id,
        bytes: &[u8],
    ) -> Result<Box<dyn Job>, Refusal> {
        self.starts.lock().unwrap().push(effect);
        self.http.start_named(endpoint, effect, bytes)
    }
    fn send(&self, id: Id, bytes: &[u8]) -> SendOutcome {
        self.http.send(id, bytes)
    }
    fn look_up(&self, id: Id, bytes: &[u8]) -> LookUp {
        self.http.look_up(id, bytes)
    }
}

pub struct Running {
    pub host: Host,
    machine: Machine,
    port: Arc<Quoted>,
}

fn open(machine: &Machine, port: &Arc<Quoted>) -> Host {
    let home = linked::linked();
    let mut opening = machine.opening();
    opening.compiled = home.compiled;
    opening.bodies = home.bodies;
    opening.forms = home.forms;
    inference::configure_ports(&mut opening.ports);
    opening
        .ports
        .outside
        .insert(port.wire.provider_port(), port.clone());
    Host::open(opening).unwrap()
}

impl Running {
    pub fn new(mut v: Vault, wire: Wire, network: Network, amount: u64) -> Self {
        let owner = v.owner_person();
        let line = v.open_line_with_cap(owner, Unit::new(UnitClass::Credit, UNIT), place(), 1000);
        v.close();
        let machine = v.machine;
        let port = Arc::new(Quoted {
            http: HttpPort::new(network),
            wire,
            line,
            amount,
            quoted: Mutex::new(None),
            starts: Mutex::new(Vec::new()),
        });
        let host = open(&machine, &port);
        Self {
            host,
            machine,
            port,
        }
    }
    pub fn reopen(self) -> Self {
        self.host.close_durably().unwrap();
        self.machine.later(10);
        let host = open(&self.machine, &self.port);
        Self { host, ..self }
    }
    pub fn starts(&self) -> Vec<Id> {
        self.port.starts.lock().unwrap().clone()
    }
    pub fn key(&self) -> IntentKey {
        self.port
            .quoted
            .lock()
            .unwrap()
            .expect("quoted named request")
    }
    fn now(&self) -> Times {
        let now = Moment(self.machine.now());
        Times {
            authority: now,
            recording: now,
        }
    }
    pub fn meter(&self, key: IntentKey) -> Option<meter::Reading> {
        self.host
            .gate()
            .read_metered(key.sent_under(), self.now())
            .unwrap()
    }
    pub fn tick(&mut self) {
        self.machine.later(10);
        self.host.tick(TickBudget::default());
    }
    pub fn request(&self, verb: Name, args: &impl Serialize) -> CallReq {
        self.machine.later(10);
        let call = CallId::of(&[verb.as_str().as_bytes(), &self.machine.now().to_be_bytes()]);
        CallReq {
            call,
            verb,
            input: frame(postcard::to_allocvec(args).unwrap()),
            place: place(),
            for_whom: None,
            presented: self
                .host
                .gate()
                .present_signing_key(call, self.now())
                .unwrap(),
        }
    }
    pub fn observe(&mut self, req: &CallReq) -> Option<Receiver> {
        let (answer, rx) = self.host.call_observing(req.clone());
        assert!(matches!(answer, CallAnswer::Held { .. }), "{answer:?}");
        rx
    }
    pub fn retell(&mut self, req: &CallReq) -> CallAnswer {
        self.machine.later(10);
        self.host
            .call_with_this_machines_key(req.call, req.verb.clone(), req.input.clone(), req.place)
            .unwrap()
    }
    pub fn finish(&mut self, req: &CallReq) -> CallAnswer {
        let start = Instant::now();
        loop {
            self.tick();
            let answer = self.retell(req);
            if !matches!(answer, CallAnswer::Held { .. }) {
                return answer;
            }
            assert!(
                start.elapsed() < service::LIMIT,
                "still waiting: {answer:?}"
            );
        }
    }
    pub fn asks(&mut self) -> Vec<checkin::OpenAskSeen> {
        self.machine.later(10);
        let name = format!("asks-{}", self.machine.now());
        decode(&owner_call(&mut self.host, &name, "checkin.open_asks", &()).0)
    }
    pub fn limit(&mut self, provider: &str, cap: u64, replaces: Option<&Entry>) -> Entry {
        self.machine.later(10);
        let owner = self.host.gate().first_person().unwrap().0;
        let change = Change {
            source: provider.into(),
            place: place(),
            revision: replaces.map_or(1, |e| e.change.revision + 1),
            replaces: replaces.map(|e| e.signed.act),
            words: "signed credit ceiling".into(),
            spoken_at: self.now().authority,
            limits: vec![Limit {
                scope: Scope {
                    line: LineKey {
                        provider: provider.into(),
                        payer: owner,
                        class: Class::Credit,
                        unit: UNIT,
                    },
                    place: place(),
                    account: None,
                    person: None,
                    tree: None,
                    project: None,
                    purpose: None,
                },
                aliases: vec![],
                owner,
                kind: Kind::Ceiling,
                from: Moment(1),
                until: Moment(1_000_000),
                zone: "UTC".into(),
                windows: vec![],
                cap,
                max_price: None,
                slots: Some(1),
                permission: id("grant"),
            }],
        };
        let name = format!("limits-{}", self.machine.now());
        let entry: Entry =
            decode(&owner_call(&mut self.host, &name, "budget.limits.change", &change).0);
        assert_eq!(entry.change, change);
        assert_eq!(entry.signed.who.id, owner);
        self.machine.later(10);
        let read: Snapshot = decode(
            &owner_call(
                &mut self.host,
                &format!("read-{name}"),
                "budget.limits.read",
                &(),
            )
            .0,
        );
        assert_eq!(read.history.last(), Some(&entry));
        if let Some(prior) = replaces {
            assert!(read.history.contains(prior));
        }
        entry
    }
}
