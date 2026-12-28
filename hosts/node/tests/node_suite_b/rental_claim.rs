//! One attempt of an order a lead authorised, for which a home and a rented box compete: the real placing and
//! serving loops, the real Gate with its meter and the signed limits, and a provider that records every create that
//! leaves for it. No row is written by hand, and no test says that a box is placed.

use core_base::hex;
use core_checkin::Reply;
use core_gate::core_body::part_a::scope;
use core_gate::core_body::part_b::grant::{GIVE, SHOW, Shown, TAKE_BACK};
use core_gate::core_body::part_b::line::LineSeen;
use core_gate::effect::{LookUp, OutsidePort, SendOutcome, WireRequest};
use core_gate::meter::Stage;
use core_gate::types::{CallAnswer, CallId, CallReq, HeldId, ReceiptEnd, Times};
use core_grant::fold::{Give, TakeBack};
use core_grant::{GrantId, GrantKind, GrantState, Reach};
use core_pack_api::base::fingerprint::{Id, Purpose, file_hash};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::{REVERSIBLE_WORK, STANDING_GRANT_WORK};
use core_pack_api::decls::grant::{Holder, pack_holder, powers};
use core_pack_api::decls::schedule::Trigger;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{
    EntityId, NewEntity, Source, TABLE_ENTITY, WriteContext, Writer, WriterClass,
};
use core_pack_api::rows::scope::{Axis, Moment, Place, level};
use core_pack_api::rows::store::{
    Batch, BlobHash, DocumentForm, Draft, KindDecl, ReaderRule, RowKey, Shape, View,
};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, Callers, CompiledBody, CoreCalls, Declaration,
    EffectDecl, FarAnswer, HookOutcome, HookPoint, OutcomeTold, OutsideOutcome, Pin, PortAnswer,
    PortCall, PortDecl, PortOperation, Reach as PortReach, Undo, VerbDecl, Version,
};
use host_node::rental::{self, Admitted, Attempt};
use pack_budget_presets::policy;
use pack_gpu_jobs::declaration::UNIT_OF_PAYER;
use pack_gpu_jobs::fleet::boxes::{self, Cooldown, RefusalSeen, Refused};
use pack_gpu_jobs::fleet::window::{Authorisation, JobOptions};
use pack_gpu_jobs::forms::all_in::{self, Ask, Offer, Up};
use pack_gpu_jobs::forms::{names as form, *};
use pack_gpu_jobs::{self as gpu, keys, kinds, ports, scope_bounds, verbs, words};
use proofs_host::{Build, LetIn, LineId, Unit, UnitClass, Vault, decode, done, refused};
use serde::{Serialize, de::DeserializeOwned};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

const SECOND: u64 = 1_000;
/// What everything of one box may bill. Over the run's 600 s it is no whole number of units by the second.
const MAXIMUM: u64 = 137;
const CUTOFF: u64 = 600 * SECOND;
/// How long an order looks for a home.
const WINDOW: u64 = 3_600 * SECOND;

fn id(text: &str) -> Id {
    Id::of(Purpose::new("test.rental_claim"), &[text.as_bytes()])
}

fn place() -> Place {
    Place {
        relationship: Axis::One(id("relationship axis")),
        ..Place::whole_world(id("work"))
    }
}

fn vault_place() -> Place {
    core_vault::log::log_place()
}

fn enc<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data")
}

fn under(pack: &str, last: &str) -> Name {
    Name::parse(&format!("{pack}.{last}")).expect("a name under its pack's")
}

fn unread() -> Refusal {
    Refusal::new(
        Name::new("rental-test.unread"),
        "a stand-in reads no such input",
    )
}

fn args_of<T: DeserializeOwned>(input: &[u8]) -> Result<T, Refusal> {
    let frame: ActInput = postcard::from_bytes(input).map_err(|_| unread())?;
    postcard::from_bytes(&frame.args).map_err(|_| unread())
}

fn answer<T: Serialize>(value: &T, batch: Batch) -> Result<Answer, Refusal> {
    Ok(Answer {
        output: enc(value),
        batch,
        ..Answer::default()
    })
}

fn stand_in(pack: &str) -> Declaration {
    let mut d = Declaration::new(Name::parse(pack).unwrap(), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl {
        name: under(pack, "rows"),
        guarded: false,
    }];
    d
}

fn write(pack: &str, last: &str, input: Name, output: Name) -> VerbDecl {
    let rows = [under(pack, "rows")];
    let name = under(pack, last);
    VerbDecl::write(name, input, output, REVERSIBLE_WORK, Undo::Unstated, &rows)
}

macro_rules! no_hook {
    () => {
        fn pin(&self) -> Pin {
            self.0.pin()
        }
        fn hook(
            &self,
            _: &Name,
            _: &ActContext,
            _: &dyn View,
            _: &HookPoint,
        ) -> Result<Vec<HookOutcome>, Refusal> {
            Ok(Vec::new())
        }
    };
}

// ---- The request note and the task a ticket is bound to, in the forms the real packs keep them in ----

type Brief = (
    String,
    String,
    Vec<String>,
    Vec<String>,
    Vec<String>,
    Vec<String>,
);
type Fact = (Id, Id, Id, Brief);

struct Desk(Declaration);

fn entity(kind: &'static str) -> KindDecl {
    let document = Some(DocumentForm::Text);
    KindDecl::new(Name::new(kind), TABLE_ENTITY, Shape::Entity { document })
}

fn notes() -> Declaration {
    let mut d = stand_in("notes");
    d.kinds = vec![entity("notes.note")];
    let any = Name::new("notes.any");
    d.verbs = vec![write("notes", "put", any.clone(), any)];
    d
}

fn tasks() -> Declaration {
    let mut d = stand_in("tasks");
    let any = Name::new("tasks.any");
    d.kinds = vec![entity("tasks.task")];
    for table in ["tasks.fact", "tasks.report", "tasks.result"].map(Name::new) {
        let kind = KindDecl::new(table.clone(), table, Shape::Table);
        d.kinds.push(kind.read_by(ReaderRule::AnyoneInThePlace));
    }
    d.verbs = vec![
        write("tasks", "put", any.clone(), any.clone()),
        VerbDecl::read(under("tasks", "get"), any.clone(), any.clone()),
        VerbDecl::read(under("tasks", "brief"), any.clone(), any),
    ];
    d
}

impl Desk {
    fn entity(
        &self,
        (cx, view, core): (&ActContext, &dyn View, &dyn CoreCalls),
        (label, fields, document): (String, BTreeMap<String, String>, Option<String>),
    ) -> Result<(Id, Batch), Refusal> {
        let writer = Writer {
            id: cx.actor.id,
            class: WriterClass::Human,
        };
        let new = NewEntity {
            origin: [b"act/".as_slice(), &cx.act.to_stored()].concat(),
            place: cx.place,
            label,
            fields,
            level: level::PRIVATE,
            document,
            source: Source::UserStated,
            written_from: Vec::new(),
        };
        let at = WriteContext { writer, at: cx.at };
        let (EntityId(id), batch) = core.memory().put_entity(view, &self.0.kinds[0], &at, new)?;
        Ok((id, batch))
    }
}

fn fact_of(view: &dyn View, task: Id) -> Option<Fact> {
    let rows = view.scan(&Name::new("tasks.fact"), &task.to_stored());
    rows.last()?.1.read_in_form().ok()
}

impl CompiledBody for Desk {
    no_hook!();

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        match name.as_str() {
            "notes.put" => {
                let text: String = args_of(input)?;
                let fields = [("tags", "request\nrequest-job"), ("kind", "observation")];
                let fields = fields.map(|(name, value)| (name.to_owned(), value.to_owned()));
                let label = format!("request job: {text}");
                let new = (label, BTreeMap::from(fields), Some(text));
                let (note, batch) = self.entity((cx, view, core), new)?;
                answer(&note, batch)
            }
            "tasks.put" => {
                let (given, by, to): (Id, Id, Id) = args_of(input)?;
                let line = |text: &str| vec![text.to_owned()];
                let brief: Brief = (
                    "Score the rows".into(),
                    "One number the lead can check".into(),
                    line("no network"),
                    Vec::new(),
                    line("a score"),
                    Vec::new(),
                );
                let new = ("Score the rows".to_owned(), BTreeMap::new(), None);
                let (task, batch) = self.entity((cx, view, core), new)?;
                let table = Name::new("tasks.fact");
                let key = RowKey::new(table.clone(), [&task.to_stored()[..], b"/1"].concat());
                let fact: Fact = (given, by, to, brief);
                let fact = Draft::in_form(key, table, cx.place, &fact).map_err(|_| unread())?;
                answer(&task, batch.put(fact))
            }
            "tasks.get" => {
                let DispatchQuery { task, .. } = args_of(input)?;
                let (given, by, to, brief) = fact_of(view, task).ok_or_else(unread)?;
                let mut keys = BTreeSet::from([RowKey::by_id(TABLE_ENTITY, task)]);
                for table in [
                    "tasks.fact",
                    "tasks.result",
                    "tasks.report",
                    "memory.document",
                ] {
                    let table = Name::new(table);
                    let rows = view.scan(&table, &task.to_stored()).into_iter();
                    keys.extend(rows.map(|(key, _)| RowKey::new(table.clone(), key)));
                }
                let version = |key: RowKey| view.get(&key).map(|row| (key, row.version()));
                let versions = keys.into_iter().map(version).collect::<Option<_>>();
                let seen = DispatchSeen {
                    task,
                    place: cx.place,
                    given,
                    by,
                    to,
                    attempt: None,
                    revision: 1,
                    digest: file_hash(&enc(&brief)),
                    versions: versions.ok_or_else(unread)?,
                };
                let tail = enc(&Some(seen));
                let length = (tail.len() as u32).to_le_bytes();
                Ok(Answer {
                    output: [&tail[..], &length].concat(),
                    ..Answer::default()
                })
            }
            _ => {
                let (task, _): (Id, u32) = args_of(input)?;
                let (_, _, _, brief) = fact_of(view, task).ok_or_else(unread)?;
                answer(&(task, 1u32, 1u32, brief, None::<u8>), Batch::new())
            }
        }
    }
}

// ---- A machine behind the port `gpu.scope`: one device, and what was launched on it ----

const FORM: Name = Name::new("rental-test.form");
type Runs = Arc<Mutex<BTreeMap<Id, ScopeState>>>;

struct Machine(Declaration, Id, Runs);

fn machine(pack: &str) -> Id {
    id(&format!("the machine of {pack}"))
}

fn scope_of(pack: &'static str) -> (Machine, Runs) {
    let mut d = stand_in(pack);
    let read = |last: &str, operation: Name, input: Name, output: Name| {
        VerbDecl::read(under(pack, last), input, output).filling(ports::SCOPE, operation)
    };
    let act = |last: &str, operation: Name, input: Name| {
        write(pack, last, input, form::SCOPE_STATE).filling(ports::SCOPE, operation)
    };
    d.verbs = vec![
        read(
            "describe",
            ports::SCOPE_DESCRIBE,
            form::NOTHING,
            form::SCOPE_FACTS,
        ),
        read(
            "look_up",
            ports::SCOPE_LOOK_UP,
            form::SCOPE_KEY,
            form::SCOPE_STATE,
        ),
        read(
            "output",
            ports::SCOPE_OUTPUT,
            form::SCOPE_OUTPUT_ASK,
            form::SCOPE_OUTPUT_BYTES,
        ),
        act("launch", ports::SCOPE_LAUNCH, form::SCOPE_LAUNCH),
        act("signal", ports::SCOPE_SIGNAL, form::SCOPE_SIGNAL),
        act("stop", ports::SCOPE_STOP, form::SCOPE_KEY),
        act("forget", ports::SCOPE_FORGET, form::SCOPE_KEY),
    ];
    d.ports_filled = vec![ports::SCOPE];
    d.grant_asked.powers = d.verbs.iter().map(|verb| verb.power.clone()).collect();
    let runs = Runs::default();
    (Machine(d, machine(pack), runs.clone()), runs)
}

const RESULT: &[u8] = b"a score";

fn ended(cause: Name) -> ScopeState {
    let end = End {
        cause,
        occupied_ms: 5 * SECOND,
        exit: Some(0),
        checkpoint: None,
    };
    let output = ScopeOutput {
        name: "score.txt".into(),
        hash: BlobHash::of(RESULT),
        bytes: RESULT.len() as u64,
    };
    let outputs = vec![output];
    ScopeState::Ended { end, outputs }
}

impl CompiledBody for Machine {
    no_hook!();

    fn call(
        &self,
        name: &Name,
        _: &ActContext,
        _: &dyn View,
        input: &[u8],
        _: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let mut runs = self.2.lock().unwrap();
        let state = match name.as_str().rsplit_once('.').unwrap().1 {
            "describe" => {
                let running = |state: &ScopeState| matches!(state, ScopeState::Running { .. });
                let here: Vec<Id> = runs
                    .iter()
                    .filter_map(|(key, state)| running(state).then_some(*key))
                    .collect();
                let device = DeviceFacts {
                    id: "gpu0".into(),
                    kind: Name::new("gpu"),
                    memory_mib: 24_000,
                    features: Vec::new(),
                    held_by: here.first().copied(),
                    busy_until: None,
                };
                let bounds = REQUIRE_DEFAULT.iter().chain(scope_bounds::MINIMUM_CONTRACT);
                let run = |key| RunningHere {
                    key,
                    cutoff_at: None,
                };
                let ended = runs.iter().filter(|(_, state)| !running(state));
                let facts = ScopeFacts {
                    machine: self.1,
                    scopes: vec![FORM],
                    bounds: bounds.cloned().collect(),
                    tools: Vec::new(),
                    warm: Vec::new(),
                    devices: vec![device],
                    threads_total: 16,
                    threads_free: 16,
                    memory_total_mib: 64_000,
                    memory_free_mib: 64_000,
                    disk_free_mib: 100_000,
                    ended: ended.map(|(key, _)| *key).collect(),
                    running: here.into_iter().map(run).collect(),
                    ready: true,
                    drained_since: None,
                };
                return answer(&facts, Batch::new());
            }
            "output" => {
                let ask: ScopeOutputAsk = args_of(input)?;
                let output = RESULT[ask.from as usize..(ask.from + ask.len) as usize].to_vec();
                return Ok(Answer {
                    output,
                    ..Answer::default()
                });
            }
            "launch" => {
                let ask: ScopeLaunch = args_of(input)?;
                let cutoff_at = ask.cutoff_at;
                let run = runs.entry(ask.key);
                run.or_insert(ScopeState::Running { cutoff_at }).clone()
            }
            last => {
                let key = match last {
                    "signal" => args_of::<ScopeSignal>(input)?.key,
                    _ => args_of::<ScopeKey>(input)?.key,
                };
                match last {
                    "stop" => runs.insert(key, ended(words::STOPPED)),
                    "forget" => runs.remove(&key),
                    _ => None,
                };
                runs.get(&key).cloned().unwrap_or(ScopeState::NotKnown)
            }
        };
        answer(&state, Batch::new())
    }
}

// ---- The provider: the managed codec and no other, and one request that leaves ----

const RENTER: &str = "rec-rent";
const WIRE: Name = Name::new("rec-rent.wire");
const CREATE: Name = Name::new("rec-rent.wire.create");
const TOLD: Name = Name::new("rec-rent.told");
const BOOK: Name = Name::new("rec-rent.book");

fn account() -> Id {
    id("the account at the provider")
}

/// The far side: its price, whether it answers a create and with which status, what it quoted, every create that
/// reached it, and what it shows of each key.
struct Far {
    maximum: u64,
    silent: bool,
    status: u16,
    quoted: Vec<Offer>,
    sent: Vec<Up>,
    shows: BTreeMap<Id, RentState>,
    downs: Vec<Id>,
}

#[derive(Clone)]
struct Provider(Declaration, Arc<Mutex<Far>>);

fn provider() -> Provider {
    let mut d = stand_in(RENTER);
    d.kinds = vec![KindDecl::new(BOOK, BOOK, Shape::Table)];
    let bytes = Name::new("rec-rent.bytes");
    let mut create = PortOperation::new(
        CREATE,
        PortReach::EffectOutside,
        bytes.clone(),
        bytes.clone(),
    );
    create.look_up = true;
    d.ports_offered = vec![PortDecl::new(WIRE, bytes.clone(), bytes.clone()).with(create)];
    d.never_sent_again = vec![(WIRE, CREATE)];
    d.effects.push(EffectDecl {
        name: CREATE,
        guarded: true,
    });
    let read = |last: &str, operation: Name, input: Name, output: Name| {
        VerbDecl::read(under(RENTER, last), input, output).filling(ports::RENT, operation)
    };
    let act = |last: &str, operation: Name, input: Name| {
        write(RENTER, last, input, form::RENT_STATE).filling(ports::RENT, operation)
    };
    let mut up = act("up", ports::RENT_UP, form::RENT_UP).calling(WIRE, CREATE);
    up.effects.push(CREATE);
    up.on_outcome = Some(TOLD);
    let told = VerbDecl::write(
        TOLD,
        bytes.clone(),
        bytes,
        STANDING_GRANT_WORK,
        Undo::Unstated,
        &[under(RENTER, "rows")],
    );
    d.verbs = vec![
        read(
            "quote",
            ports::RENT_QUOTE,
            form::RENT_QUOTE_ASK,
            form::RENT_TERMS,
        ),
        read(
            "look_up",
            ports::RENT_LOOK_UP,
            form::RENT_LOOK_UP,
            form::RENT_STATE,
        ),
        act("down", ports::RENT_DOWN, form::RENT_DOWN),
        up,
        VerbDecl {
            callers: Callers::CoreOnly,
            ..told
        }
        .calling(ports::RENT, ports::RENT_UP_TOLD),
    ];
    d.ports_filled = vec![ports::RENT];
    d.grant_asked.powers = d.verbs.iter().map(|verb| verb.power.clone()).collect();
    let far = Far {
        maximum: MAXIMUM,
        silent: false,
        status: 200,
        quoted: Vec::new(),
        sent: Vec::new(),
        shows: BTreeMap::new(),
        downs: Vec::new(),
    };
    Provider(d, Arc::new(Mutex::new(far)))
}

impl CompiledBody for Provider {
    no_hook!();

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let raw = postcard::from_bytes::<ActInput>(input)
            .map_err(|_| unread())?
            .args;
        match name.as_str().rsplit_once('.').unwrap().1 {
            "quote" => {
                let ask: Ask = all_in::decode(&raw).ok_or_else(unread)?;
                let mut far = self.1.lock().unwrap();
                let ends_at = Moment(cx.at.0 + 12 * 3_600 * SECOND);
                let offer = Offer {
                    pack: Name::new(RENTER),
                    class: "one-card".into(),
                    region: "region-one".into(),
                    read_at: cx.at,
                    expires: Moment(cx.at.0 + 300 * SECOND),
                    ends_at,
                    tariff: id("the price list"),
                    opening: 40,
                    maximum: far.maximum,
                    supported: true,
                    custody_until: Moment(ends_at.0 + CUTOFF),
                    terms: b"spot, ended by the provider".to_vec(),
                    ask,
                };
                far.quoted.push(offer.clone());
                Ok(Answer {
                    output: all_in::encode(&offer),
                    ..Answer::default()
                })
            }
            "up" => {
                let up: Up = all_in::decode(&raw).ok_or_else(unread)?;
                if !self.1.lock().unwrap().quoted.contains(&up.offer) {
                    let word = words::RENT_TERMS_CHANGED;
                    return answer(&RentState::Refused { word }, Batch::new());
                }
                let request = core
                    .call_port(&PortCall::new(WIRE, CREATE), &raw, None)
                    .journalled()?;
                let key = RowKey::by_id(BOOK, up.key);
                let row = Draft::of(key, BOOK, cx.place, &(request.act, request.number));
                answer(&RentState::Asked, Batch::new().put(row))
            }
            "told" => {
                let told: OutcomeTold = args_of(input)?;
                let request = (told.act, told.request);
                let of_this = |(key, row): (Vec<u8>, core_rows::store::Row)| {
                    (row.read::<(Id, u32)>() == Some(request)).then(|| Id::from_stored(&key))?
                };
                let rows = view.scan(&BOOK, &[]).into_iter();
                let key = rows.filter_map(of_this).next().ok_or_else(unread)?;
                let word = UpTold {
                    key,
                    sent: matches!(told.outcome, OutsideOutcome::Sent { .. }),
                    word: String::new(),
                    not_confirmed: matches!(told.outcome, OutsideOutcome::NotConfirmed),
                };
                let tell = PortCall::new(ports::RENT, ports::RENT_UP_TOLD).filled_by(gpu::PACK);
                // Delivery itself can wait for an answer. Resume the same call when it arrives.
                match core.call_port(&tell, &enc(&word), None) {
                    PortAnswer::Held(held) => Ok(Answer::waiting_on(held)),
                    other => other.answered().map(|_| Answer::default()),
                }
            }
            "look_up" => {
                let RentLookUp { key, .. } = args_of(input)?;
                let far = self.1.lock().unwrap();
                let shown = far.shows.get(&key).cloned();
                answer(&shown.unwrap_or(RentState::CannotTell), Batch::new())
            }
            _ => {
                let RentDown { key, .. } = args_of(input)?;
                self.1.lock().unwrap().downs.push(key);
                answer(&RentState::Gone { billed_ms: None }, Batch::new())
            }
        }
    }
}

impl OutsidePort for Provider {
    fn send(&self, _: Id, request: &[u8]) -> SendOutcome {
        let wire: WireRequest = decode(request);
        let up: Up = all_in::decode(&wire.payload).expect("a create is a managed frame");
        let mut far = self.1.lock().unwrap();
        far.shows.entry(up.key).or_insert(RentState::Asked);
        far.sent.push(up);
        if far.silent {
            return SendOutcome::Unknown;
        }
        let answered = FarAnswer {
            status: far.status,
            ..FarAnswer::default()
        };
        SendOutcome::Sent {
            answer: answered.encode(),
        }
    }

    fn look_up(&self, _: Id, _: &[u8]) -> LookUp {
        LookUp::CannotTell
    }
}

// ---- The vault, with a home that works on something else ----

struct Rig {
    vault: Vault,
    lead: LetIn,
    carrier: LetIn,
    /// The lead's Grant for orders, and the one for a rented box.
    grants: (Id, Id),
    room: Id,
    line: LineId,
    far: Arc<Mutex<Far>>,
    home: Runs,
    on_the_box: Runs,
    signed: Vec<Id>,
}

const HOME: &str = "home-scope";
const PAIRED: &str = "box-scope";

impl Rig {
    fn new() -> Rig {
        let (home, runs) = scope_of(HOME);
        let (paired, on_the_box) = scope_of(PAIRED);
        let provider = provider();
        let far = provider.1.clone();
        let build = Build::default()
            .with_pack(
                pack_budget_presets::declaration(),
                pack_budget_presets::body(),
            )
            .with_pack(gpu::declaration(), gpu::body())
            .with_pack(notes(), Desk(notes()))
            .with_pack(tasks(), Desk(tasks()))
            .with_pack(home.0.clone(), home)
            .with_pack(paired.0.clone(), paired)
            .with_pack(provider.0.clone(), provider.clone())
            .with_outside(WIRE, Arc::new(provider));
        let mut vault = Vault::open(build);
        for declaration in vault.build.compiled.clone() {
            vault.install(&declaration);
        }
        vault.never_ask_for_reversible_work();
        let owner = vault.owner_person();
        let unit = Unit::new(UnitClass::Cash, UNIT_OF_PAYER);
        let line = vault.open_line_with_cap(owner, unit, place(), 1_000);
        let (lead, carrier) = (vault.let_in("Lead", None), vault.let_in("Carrier", None));
        let mut rig = Rig {
            vault,
            lead,
            carrier,
            grants: (id("none yet"), id("none yet")),
            room: id("none yet"),
            line,
            far,
            home: runs,
            on_the_box,
            signed: Vec::new(),
        };
        let every = |period_ms| {
            let first = None;
            Trigger::Every { period_ms, first }.to_value()
        };
        rig.set(keys::LOOP_PLACE_EVERY, every(500));
        rig.set(keys::LOOP_SERVE_EVERY, every(500));
        rig.set(keys::SCOPE_FILLED_BY, Value::Text(HOME.into()));
        rig.set(keys::MACHINE_EXECUTION, Value::Name(Name::new("on")));
        rig.name_accounts(&[account()]);
        rig.sign_limit(1_000);
        rig.seats();
        rig
    }

    fn set(&mut self, key: Name, value: Value) {
        let answer = self.vault.set(None, key, value);
        self.vault
            .done_or_confirmed(answer, &Name::new("setting.set"));
    }

    fn name_accounts(&mut self, accounts: &[Id]) {
        let line = Value::List(vec![Value::Text(self.line.0.to_hex())]);
        let entry = |account: &Id| (format!("{RENTER}/{}", account.to_hex()), line.clone());
        let named = accounts.iter().map(entry).collect();
        self.set(keys::RENT_ACCOUNTS, Value::Map(named));
    }

    /// The Owner signs how much this provider may take of the line: his own direct act.
    fn sign_limit(&mut self, cap: u64) {
        let owner = self.vault.owner_person().0;
        let line = policy::LineKey {
            provider: RENTER.into(),
            payer: owner,
            class: policy::Class::Cash,
            unit: UNIT_OF_PAYER,
        };
        let limit = policy::Limit {
            scope: policy::Scope {
                line,
                place: place(),
                account: None,
                person: None,
                tree: None,
                project: None,
                purpose: None,
            },
            aliases: Vec::new(),
            owner,
            kind: policy::Kind::Authority,
            from: Moment(0),
            until: Moment(u64::MAX / 4),
            zone: "UTC".into(),
            windows: Vec::new(),
            cap,
            max_price: None,
            slots: None,
            permission: id("the Owner's word"),
        };
        let change = policy::Change {
            source: "rented boxes".into(),
            place: place(),
            revision: self.signed.len() as u64 + 1,
            replaces: self.signed.last().copied(),
            words: format!("up to {cap} for rented boxes"),
            spoken_at: Moment(self.vault.now()),
            limits: vec![limit],
        };
        let verb = pack_budget_presets::verbs::LIMITS_CHANGE;
        let (_, receipt) = done(
            self.vault.owner_answer(verb.clone(), &change, place()),
            &verb,
        );
        self.signed.push(receipt.call.0);
    }

    fn grants_of(&mut self, holder: Holder) -> BTreeSet<Id> {
        let shown: Shown = self.vault.owner(SHOW, &(), vault_place());
        let standing = shown
            .grants
            .into_iter()
            .filter(|(grant, state)| grant.holder == holder && *state == GrantState::Standing);
        standing.map(|(grant, _)| grant.id.0).collect()
    }

    /// The id of the one Grant this gives: the shown ones are in the order of their ids, not of their making.
    fn give(&mut self, holder: Holder, named: &[Name], maxima: BTreeMap<Id, u64>) -> Id {
        let before = self.grants_of(holder);
        let named = named.iter().cloned().collect();
        let reach = Reach::At(place());
        let given = Give {
            line_maxima: maxima,
            ..Give::new(holder, None, named, reach, GrantKind::Ordinary)
        };
        let answer = self.vault.owner_answer(GIVE, &given, vault_place());
        self.vault.done_or_confirmed(answer, &GIVE);
        let after = self.grants_of(holder);
        let [given] = after.difference(&before).copied().collect::<Vec<_>>()[..] else {
            panic!("one new Grant stands")
        };
        given
    }

    /// The lead may order and, by another Grant, rent. The carrier may carry both and pay from the line.
    fn seats(&mut self) {
        let [put, get, brief] = ["put", "get", "brief"].map(|last| under("tasks", last));
        let reads = [powers::READ, get, brief];
        self.give(pack_holder(&gpu::PACK), &reads, BTreeMap::new());
        let rents = [verbs::BOX_QUOTE, verbs::BOX_RENT];
        let orders = [
            put,
            under("notes", "put"),
            verbs::WORKLOAD_PIN,
            verbs::ORDER_AUTHORIZE,
            verbs::ORDER_READ,
            verbs::ORDER_BOUND,
            verbs::ORDER_CANCEL,
        ];
        let lead = Holder::person(self.lead.person);
        let orders = self.give(lead, &[&reads[..], &orders].concat(), BTreeMap::new());
        let rent = self.give(lead, &rents, BTreeMap::new());
        self.grants = (orders, rent);
        let carried = [&reads[..], &rents, &[verbs::ORDER_PLACE_BOUND]].concat();
        let pays = BTreeMap::from([(self.line.0, 500)]);
        self.give(Holder::person(self.carrier.person), &carried, pays);

        let here = |args: Vec<u8>| ActInput {
            place: Some(place()),
            args,
            ..ActInput::default()
        };
        let made = here(enc(&()));
        let made = self.vault.owner_frame(scope::MAKE_ROOM, made, place());
        self.room = decode(&done(made, &scope::MAKE_ROOM).0);
        let add = scope::RoomAdd {
            room: self.room,
            who: self.lead.person.0,
            history: scope::History::Full,
            role: None,
        };
        let added = self
            .vault
            .owner_frame(scope::ADD_TO_ROOM, here(enc(&add)), place());
        done(added, &scope::ADD_TO_ROOM);
    }

    fn pin(&mut self, who: Option<LetIn>, label: &str, args: Vec<String>) -> Id {
        let device = DeviceClaim {
            kind: Name::new("gpu"),
            count: 1,
            memory_mib: 16_000,
            features: Vec::new(),
            sharing: Sharing::Exclusive,
        };
        let pin = WorkloadPin {
            spec: label.as_bytes().to_vec(),
            scope_form: FORM,
            args,
            request: Request {
                threads: 4,
                memory_mib: 8_000,
                disk_mib: 1_000,
                devices: vec![device],
                ..Request::default()
            },
            network: NETWORK_NONE,
            require: Vec::new(),
            outputs: vec!["score.txt".into()],
            retry_safe: false,
            resumable: false,
        };
        let who = who.map(|who| who.key);
        let pinned: WorkloadRef = self.vault.done_by(who, verbs::WORKLOAD_PIN, &pin, place());
        pinned.workload
    }

    /// An order of the Owner's own that names no lead: it takes the home's one device and keeps it.
    fn occupy(&mut self, label: &str) {
        let args = PlaceArgs {
            wait: Wait::Open,
            cutoff_ms: None,
            ..self.request(label, None, None)
        };
        let placed: OrderOutcome = self.vault.owner(verbs::ORDER_PLACE, &args, place());
        self.pass(3);
        assert_eq!(self.placement(placed.order).unwrap().machine, machine(HOME));
        assert_eq!(self.running().len(), 1, "it runs on the home's one device");
    }

    fn running(&self) -> Vec<Id> {
        let runs = self.home.lock().unwrap();
        let running = runs
            .iter()
            .filter(|(_, state)| matches!(state, ScopeState::Running { .. }));
        running.map(|(key, _)| *key).collect()
    }

    /// What runs at home ends there.
    fn home_ends_its_run(&mut self) {
        let [key] = self.running().try_into().expect("one run at home");
        let end = ended(words::EXITED);
        self.home.lock().unwrap().insert(key, end);
    }

    fn request(&mut self, label: &str, rent_from: Option<Id>, note: Option<Id>) -> PlaceArgs {
        let who = note.map(|_| self.lead);
        let inputs = hex::encode(&file_hash(b"the rows"));
        let args = ["score", "scorer", "local-1", "higher", "rows", &inputs];
        PlaceArgs {
            workload: self.pin(who, label, args.map(String::from).to_vec()),
            request: None,
            cutoff_ms: Some(CUTOFF),
            limits: Limits::default(),
            wishes: Wishes::default(),
            class: OrderClass::Normal,
            wait: Wait::Until(Moment(self.vault.now() + WINDOW)),
            retry_on: Vec::new(),
            rent_from,
            after: None,
            output_to: note,
        }
    }

    /// An order the lead authorises over his own dispatch and the carrier places: H2's, by its own verbs.
    fn bound(&mut self, label: &str, rent_from: Option<Id>) -> BoundOrder {
        self.bound_with(label, rent_from, None)
    }

    /// The same, with what the lead binds beside the ticket.
    fn bound_with(
        &mut self,
        label: &str,
        rent_from: Option<Id>,
        options: Option<JobOptions>,
    ) -> BoundOrder {
        self.bound_with_budget(label, rent_from, options, 500)
    }

    /// The same, with the budget the lead binds in his ticket.
    fn bound_with_budget(
        &mut self,
        label: &str,
        rent_from: Option<Id>,
        options: Option<JobOptions>,
        budget: u64,
    ) -> BoundOrder {
        let (lead, carrier) = (self.lead, self.carrier);
        let by_lead = Some(lead.key);
        let dispatch = id(&format!("the dispatch of {label}"));
        let ticket = id(&format!("the ticket of {label}"));
        let [put, get] = ["put", "get"].map(|last| under("tasks", last));
        let give = (dispatch, lead.person.0, carrier.person.0);
        let task: Id = self.vault.done_by(by_lead, put, &give, place());
        let query = DispatchQuery {
            task,
            dispatch_view: true,
        };
        let seen = self.vault.call_as(&lead.key, get.clone(), &query, place());
        let (seen, _) = done(seen, &get);
        let (body, len) = seen.split_last_chunk::<4>().unwrap();
        let tail = body.len() - u32::from_le_bytes(*len) as usize;
        let assignment: Option<DispatchSeen> = decode(&body[tail..]);
        let reference = format!("ticket:{}", ticket.to_hex());
        let note = under("notes", "put");
        let request: Id = self.vault.done_by(by_lead, note, &reference, place());
        let order = self.request(label, rent_from, Some(request));
        let ticket = JobTicket {
            ticket,
            target: ReturnPath {
                place: place(),
                lead: lead.person.0,
                carrier: carrier.person.0,
                room: self.room,
                request,
                task,
                dispatch,
                attempt: None,
                grant: self.grants.0,
            },
            assignment: assignment.unwrap(),
            need: "One number the lead can check".into(),
            prompt: format!("score {label}"),
            difficulty: Difficulty::Easy,
            deliverable: "score.txt".into(),
            budget,
            unit: UNIT_OF_PAYER.to_string(),
            deadline: Moment(self.vault.now() + 24 * WINDOW),
            entry: "score".into(),
            inputs: vec![("rows".into(), file_hash(b"the rows"))],
            model: "scorer".into(),
            revision: "local-1".into(),
            rule: "higher".into(),
            verdict_file: "score.txt".into(),
            recipient: lead.person.0,
            order,
        };
        let told = Box::new(ticket.clone());
        let told = match options.map(Box::new) {
            None => Authorisation::Ticket(told),
            Some(options) => Authorisation::Job {
                ticket: told,
                options,
            },
        };
        let authorised: Id = self
            .vault
            .done_by(by_lead, verbs::ORDER_AUTHORIZE, &told, place());
        let redeem = Redemption {
            ticket: authorised,
            request,
            expected: Some(ticket),
        };
        let place_bound = verbs::ORDER_PLACE_BOUND;
        let by_carrier = Some(carrier.key);
        let placed: OrderOutcome = self
            .vault
            .done_by(by_carrier, place_bound, &redeem, place());
        let order = OrderRef {
            order: placed.order,
        };
        self.vault
            .done_by(by_lead, verbs::ORDER_BOUND, &order, place())
    }

    // ---- What the store holds ----

    fn row<T: Serialize + DeserializeOwned>(&mut self, key: &RowKey) -> Option<T> {
        let view = self.vault.host().gate().store_snapshot();
        view.get(key).and_then(|row| row.read_in_form().ok())
    }

    fn claim(&mut self, bound: &BoundOrder) -> Option<ClaimRow> {
        self.row(&ClaimRow::key(bound.order.order, 1))
    }

    fn state(&mut self, bound: &BoundOrder) -> ClaimState {
        self.claim(bound).expect("the attempt has a claim").state
    }

    fn placement(&mut self, order: Id) -> Option<PlacementRow> {
        let table = kinds::PLACEMENT;
        self.row(&RowKey {
            table,
            ..ClaimRow::key(order, 1)
        })
    }

    fn blocked(&mut self, bound: &BoundOrder) -> Vec<Name> {
        let order = OrderRef {
            order: bound.order.order,
        };
        let seen: OrderSeen = self.vault.owner(verbs::ORDER_READ, &order, place());
        match seen.state.state {
            OrderState::Open { blocked, .. } => blocked.into_iter().map(|b| b.word).collect(),
            other => panic!("the order is held open: {other:?}"),
        }
    }

    /// What the line holds and what it spent.
    fn counted(&mut self) -> (u64, u64) {
        let line = self.line;
        let seen: LineSeen = self
            .vault
            .owner(Name::new("line.read"), &line, vault_place());
        (seen.held, seen.spent)
    }

    /// The provider shows this box up under the attempt's key, as the paired machine.
    fn shows(&mut self, attempt: &Attempt, resource: &str) {
        let up = RentState::Up {
            resource: resource.into(),
            rate: 1,
            machine: Some(machine(PAIRED)),
        };
        let mut far = self.far.lock().unwrap();
        far.shows.insert(attempt.box_id, up);
    }

    fn sent(&self) -> usize {
        self.far.lock().unwrap().sent.len()
    }

    // ---- Time ----

    fn pass(&mut self, times: usize) {
        for _ in 0..times {
            self.vault.tick_after(SECOND);
        }
    }

    /// Passes of both loops up to exactly `at`, close enough together that no offer grows old.
    fn until(&mut self, at: u64) {
        while self.vault.now() < at {
            let step = (at - self.vault.now()).min(20 * SECOND);
            self.vault.tick_after(step);
        }
        assert_eq!(self.vault.now(), at);
    }

    /// An order that may rent, with the home busy since the moment this gives.
    fn waiting(label: &str) -> (Rig, BoundOrder, u64) {
        let mut rig = Rig::new();
        rig.occupy("what the home works on");
        let line = rig.line.0;
        let bound = rig.bound(label, Some(line));
        rig.pass(1);
        let claim = rig.claim(&bound).expect("the wait for capacity is kept");
        assert_eq!(claim.state, ClaimState::Waiting);
        assert_eq!(claim.busy_since.0, rig.vault.now());
        (rig, bound, claim.busy_since.0)
    }

    /// The same order after ten minutes: a box is proposed for it.
    fn proposed(label: &str) -> (Rig, BoundOrder) {
        let (mut rig, bound, since) = Rig::waiting(label);
        rig.until(since + 600 * SECOND);
        assert_eq!(rig.state(&bound), ClaimState::Proposed);
        (rig, bound)
    }

    // ---- The carrier ----

    /// The Owner says yes to this held act, and to what it asks for once it goes on: what was refused then.
    fn yes(&mut self, held: HeldId) -> Vec<Name> {
        self.vault.answer_the_ask_of(held);
        let (_, mut refusals) = self.vault.ticks_and_refusals(4);
        refusals.extend(self.vault.confirm_every_open_ask().1);
        refusals.into_iter().map(|refusal| refusal.word).collect()
    }

    /// The carrier's reversible work waits for an answer, which the lead may not give without asking either.
    fn the_owner_is_asked(&mut self) {
        for person in [self.carrier.person, self.lead.person] {
            self.vault.always_ask_for_reversible_work_of(person);
        }
    }

    fn args(bound: &BoundOrder) -> RentArgs {
        RentArgs {
            order: bound.order.order,
            n: 1,
            provider: Name::new(RENTER),
            account: account(),
            class: String::new(),
            region: String::new(),
        }
    }

    fn quote(&mut self, bound: &BoundOrder) -> Result<Offer, Refusal> {
        let prove = self.vault.signer(self.carrier.key);
        rental::quote(self.vault.host(), bound, &Rig::args(bound), &prove)
    }

    fn admit(&mut self, bound: &BoundOrder, offer: &Offer) -> Admitted {
        let prove = self.vault.signer(self.carrier.key);
        rental::admit(self.vault.host(), bound, 1, offer, &prove)
    }

    fn claimed(&mut self, bound: &BoundOrder, offer: &Offer) -> Attempt {
        match self.admit(bound, offer) {
            Admitted::Claimed(attempt) => attempt,
            other => panic!("the box takes the attempt: {other:?}"),
        }
    }

    fn held(&mut self, bound: &BoundOrder, offer: &Offer) -> Name {
        match self.admit(bound, offer) {
            Admitted::Held {
                why,
                provider,
                account: at,
            } => {
                assert_eq!((provider.as_str(), at), (RENTER, account()));
                why.word
            }
            other => panic!("the order stays held: {other:?}"),
        }
    }

    /// The rent of a box at this account's offer waits for an answer, and its maximum is held.
    fn asked_at(&mut self, bound: &BoundOrder, account: Id) -> (Offer, Attempt) {
        let prove = self.vault.signer(self.carrier.key);
        let args = RentArgs {
            account,
            ..Rig::args(bound)
        };
        let offer = rental::quote(self.vault.host(), bound, &args, &prove).unwrap();
        match self.admit(bound, &offer) {
            Admitted::Asked { attempt, .. } => (offer, attempt),
            other => panic!("the rent waits for an answer: {other:?}"),
        }
    }

    fn cancel(&mut self, bound: &BoundOrder) {
        let cancel = CancelArgs {
            order: bound.order.order,
            why: words::STOPPED,
            key: None,
        };
        let stopped: OrderOutcome = self.vault.owner(verbs::ORDER_CANCEL, &cancel, place());
        assert_eq!(stopped.state, OrderState::Cancelled);
    }

    /// The home is switched off, which takes a claim that nobody has away, and on again: it is busy as before, and
    /// after a whole new wait a box is proposed under the round this gives.
    fn proposed_again(&mut self, bound: &BoundOrder) -> u32 {
        let [off, on] = ["off", "on"].map(|word| Value::Name(Name::new(word)));
        self.set(keys::MACHINE_EXECUTION, off);
        self.pass(6);
        assert_eq!(self.claim(bound), None);
        self.set(keys::MACHINE_EXECUTION, on);
        self.pass(2);
        let again = self.claim(bound).expect("the home is busy again");
        self.until(again.busy_since.0 + 600 * SECOND);
        let claim = self.claim(bound).unwrap();
        assert_eq!(claim.state, ClaimState::Proposed);
        claim.round
    }

    /// `gpu.box.rent` as a plain call of the carrier for the lead: no reservation of the issuer's stands under it.
    fn direct(&mut self, args: Vec<u8>, amount: u64) -> CallAnswer {
        let input = ActInput {
            payer: Some(self.line.0),
            amount: Some(amount),
            args,
            ..ActInput::default()
        }
        .encode();
        let now = self.vault.now().to_le_bytes();
        let call = CallId::of(&[b"a direct rent", &input, &now]);
        let prove = self.vault.signer(self.carrier.key);
        let lead = Holder::person(self.lead.person);
        let host = self.vault.host();
        let presented = prove(&host.challenge(call));
        host.call(CallReq {
            call,
            verb: verbs::BOX_RENT,
            input,
            presented,
            for_whom: Some(lead),
            place: place(),
        })
    }

    /// A box was claimed and its provider refused to make it. The home is free by then, and has the attempt.
    fn home_after_a_refused_create(label: &str) -> (Rig, BoundOrder, Offer, Attempt) {
        let (mut rig, bound) = Rig::proposed(label);
        rig.far.lock().unwrap().status = 422;
        let offer = rig.quote(&bound).unwrap();
        let attempt = rig.claimed(&bound, &offer);
        rig.home_ends_its_run();
        rig.pass(6);
        assert_eq!(rig.sent(), 1, "the create left, and was refused");
        (rig, bound, offer, attempt)
    }

    /// The home has the attempt while the line still holds the box's maximum. The carrier that asks again is told of
    /// the home and never of a box, and all of it goes back.
    fn asked_again_all_goes_back(&mut self, bound: &BoundOrder, offer: &Offer, attempt: &Attempt) {
        let machine = machine(HOME);
        assert_eq!(self.state(bound), ClaimState::Home { machine });
        assert_eq!(self.counted(), (MAXIMUM, 0));
        assert_eq!(self.held(bound, offer), words::ORDER_CLAIMED);
        assert_eq!(self.counted(), (0, 0));
        assert_eq!(self.stage(attempt), Stage::Returned);
        let round = self.claim(bound).unwrap().round;
        assert_eq!(round, 2, "the home ended the round it found");
    }

    fn stage(&mut self, attempt: &Attempt) -> Stage {
        let now = Moment(self.vault.now());
        let times = Times {
            recording: now,
            authority: now,
        };
        let gate = self.vault.host().gate();
        let reading = gate.read_metered(attempt.lease.effect, times).unwrap();
        let reading = reading.expect("the reservation is on record");
        assert_eq!(reading.admission.lease, attempt.lease);
        reading.stage
    }
}

/// A home that is only busy has ten minutes, by a Setting. Whoever takes the attempt first has it: the home before
/// the box, or the box before the home, also when nobody can tell whether its create arrived.
#[test]
fn home_or_rent() {
    home_wins();
    rent_wins(false);
    rent_wins(true);
}

fn home_wins() {
    let (mut rig, bound, since) = Rig::waiting("home first");
    let order = bound.order.order;
    let never = rig.bound("never rents", None);

    rig.until(since + 599 * SECOND);
    assert_eq!(rig.state(&bound), ClaimState::Waiting);
    let early = rig.quote(&bound).unwrap_err();
    assert_eq!(early.word, words::INVALID_BINDING, "{early}");
    rig.until(since + 600 * SECOND);
    assert_eq!(rig.state(&bound), ClaimState::Proposed);

    // The Setting moves the boundary of the same wait.
    rig.set(keys::RENT_OVERFLOW_AFTER_SECS, Value::Int(900));
    rig.until(since + 899 * SECOND);
    assert_eq!(rig.state(&bound), ClaimState::Waiting);
    rig.until(since + 900 * SECOND);
    assert_eq!(rig.state(&bound), ClaimState::Proposed);
    let offer = rig.quote(&bound).expect("a proposal is quoted");
    assert_eq!(offer.maximum, MAXIMUM);

    // A home that is switched off is no busy home: the wait is gone, and starts again from nothing.
    rig.set(keys::MACHINE_EXECUTION, Value::Name(Name::new("off")));
    rig.pass(2);
    assert_eq!(rig.claim(&bound), None);
    assert!(rig.quote(&bound).is_err());
    rig.set(keys::MACHINE_EXECUTION, Value::Name(Name::new("on")));
    rig.pass(2);
    let again = rig.claim(&bound).expect("the home is busy again");
    assert_eq!(again.state, ClaimState::Waiting);
    assert!(again.busy_since.0 > since + 900 * SECOND);
    rig.until(again.busy_since.0 + 900 * SECOND);
    let offer = rig.quote(&bound).expect("a proposal is quoted");

    // The home is free before anything was reserved: it has the attempt, and the offer is worth nothing.
    rig.home_ends_its_run();
    rig.pass(4);
    let home = machine(HOME);
    assert_eq!(rig.state(&bound), ClaimState::Home { machine: home });
    let placed = rig.placement(order).expect("the attempt is placed");
    assert_eq!(
        (placed.machine, placed.box_id, placed.hold),
        (home, None, None)
    );
    assert_eq!(rig.held(&bound, &offer), words::ORDER_CLAIMED);
    assert_eq!(
        rig.claim(&never),
        None,
        "an order that names no line never rents"
    );
    assert_eq!((rig.counted(), rig.sent()), ((0, 0), 0));
}

fn rent_wins(silent: bool) {
    let (mut rig, bound) = Rig::proposed("box first");
    let order = bound.order.order;
    rig.far.lock().unwrap().silent = silent;
    let offer = rig.quote(&bound).unwrap();
    let attempt = rig.claimed(&bound, &offer);

    // The claim is in the store with its lease before anything left; the paid effect is not the launch's key.
    let ClaimState::Rented(rental) = rig.state(&bound) else {
        panic!("the box has the attempt")
    };
    assert_eq!(
        (rental.box_id, rental.attempt),
        (attempt.box_id, attempt.key)
    );
    let lease = &attempt.lease;
    let kept = (rental.lease.hold, rental.lease.effect, rental.lease.line);
    assert_eq!(kept, (lease.hold.0, lease.effect, rig.line.0));
    assert_eq!(
        (rental.offer.clone(), rental.lease.amount),
        (offer.clone(), MAXIMUM)
    );
    assert!(!rental.under.is_empty() && !rental.restrictions.is_empty());
    assert!(![attempt.key, attempt.box_id].contains(&lease.effect));
    assert_eq!((rig.counted(), rig.sent()), ((MAXIMUM, 0), 0));
    let box_key = RowKey::by_id(kinds::BOX, attempt.box_id);
    let made: BoxRow = rig.row(&box_key).expect("the box has its row");
    assert_eq!((made.state, made.ends_at), (BoxState::Asked, offer.ends_at));
    assert_eq!(made.hold, Some(lease.hold.0));

    // One create leaves, exactly as it was authorised, and the home that is free by then gets nothing, long after
    // the order stopped looking for a home, and after a restart.
    rig.pass(2);
    let up = Up {
        key: attempt.box_id,
        offer: offer.clone(),
    };
    assert_eq!(rig.far.lock().unwrap().sent, vec![up]);
    rig.home_ends_its_run();
    let Wait::Until(window) = bound.ticket.order.wait else {
        panic!("a bound order waits up to a moment")
    };
    rig.until(window.0 + 60 * SECOND);
    rig.vault.reopen();
    rig.pass(4);
    assert_eq!((rig.placement(order), rig.running()), (None, Vec::new()));
    assert_eq!(rig.blocked(&bound), vec![words::BOX_STANDS]);
    assert_eq!((rig.counted(), rig.sent()), ((MAXIMUM, 0), 1));
    assert_eq!(rig.claimed(&bound, &offer), attempt);
    let made: BoxRow = rig.row(&box_key).unwrap();
    if silent {
        assert_eq!(rig.stage(&attempt), Stage::Unknown);
        assert_eq!(made.state, BoxState::UpNotTold);
        return;
    }
    assert_eq!((made.state, made.up_told), (BoxState::Asked, Some(true)));

    // The provider shows the box up. That alone places nothing: the box's own machine has to offer itself.
    rig.shows(&attempt, "box-0017");
    rig.pass(3);
    let made: BoxRow = rig.row(&box_key).unwrap();
    assert_eq!((made.state, made.ends_at), (BoxState::Up, offer.ends_at));
    assert_eq!(rig.placement(order), None);

    // Another box under the same key is set apart, and its machine gets nothing.
    rig.shows(&attempt, "box-0018");
    rig.set(keys::SCOPE_FILLED_BY, Value::Text(PAIRED.into()));
    rig.pass(4);
    let made: BoxRow = rig.row(&box_key).unwrap();
    let apart = (made.state, made.resource.as_deref());
    assert_eq!(apart, (BoxState::UpNotTold, Some("box-0017")));
    assert_eq!(rig.placement(order), None);
    rig.shows(&attempt, "box-0017");
    rig.pass(4);
    let placed = rig.placement(order).expect("the box runs the attempt");
    let on_the_box = (placed.machine, placed.key, placed.devices);
    let expected = (machine(PAIRED), attempt.key, vec!["gpu0".to_string()]);
    assert_eq!(on_the_box, expected);
    let paid = (placed.box_id, placed.hold);
    assert_eq!(paid, (Some(attempt.box_id), Some(lease.hold.0)));
    assert_eq!((rig.counted(), rig.sent()), ((MAXIMUM, 0), 1));

    // The box is let go once the output of its run is held here, and not before.
    rig.pass(4);
    assert!(rig.far.lock().unwrap().downs.is_empty());
    let end = ended(words::EXITED);
    rig.on_the_box.lock().unwrap().insert(attempt.key, end);
    rig.pass(8);
    let output = [ClaimRow::key(order, 1).key, b"/score.txt".to_vec()].concat();
    let held: Option<OutputStored> = rig.row(&RowKey::new(kinds::OUTPUT, output));
    assert_eq!(held.expect("the output is held").hash, BlobHash::of(RESULT));
    let downs = rig.far.lock().unwrap().downs.clone();
    assert!(!downs.is_empty() && downs.iter().all(|key| *key == attempt.box_id));
    let made: BoxRow = rig.row(&box_key).unwrap();
    assert_eq!((made.state, made.ends_at), (BoxState::Gone, offer.ends_at));
    assert_eq!((rig.counted(), rig.sent()), ((MAXIMUM, 0), 1));
}

/// Money is asked for on authority that stands now, by the issuer's own reservation, once: a plain call, a Grant
/// that is gone, a second offer and an answer that comes after a home took the attempt all get nothing.
#[test]
fn live_authority_one_take() {
    let (mut rig, bound) = Rig::proposed("one take");
    let offer = rig.quote(&bound).unwrap();
    let args = Rig::args(&bound);
    let exact = [enc(&args), enc(&offer)].concat();

    // A plain call, with the exact offer or in the ordinary form, has no reservation of the issuer's.
    for args in [exact.clone(), enc(&args)] {
        let refusal = refused(rig.direct(args, offer.maximum));
        assert_eq!(refusal.word, words::INVALID_BINDING, "{refusal}");
    }
    let frame = ActInput {
        payer: Some(rig.line.0),
        amount: Some(offer.maximum),
        args: exact,
        ..ActInput::default()
    };
    let owner = rig.vault.owner_frame(verbs::BOX_RENT, frame, place());
    assert_eq!(refused(owner).word, words::INVALID_BINDING);
    rig.pass(1);
    assert_eq!((rig.counted(), rig.sent()), ((0, 0), 0));

    // The lead's Grant for a rent is taken back: the proposal and the offer are worth nothing without it.
    let taken = TakeBack {
        grant: GrantId(rig.grants.1),
    };
    let answer = rig.vault.owner_answer(TAKE_BACK, &taken, vault_place());
    rig.vault.done_or_confirmed(answer, &TAKE_BACK);
    let Admitted::Held { .. } = rig.admit(&bound, &offer) else {
        panic!("no live Grant, no box")
    };
    rig.pass(1);
    assert_eq!((rig.counted(), rig.sent()), ((0, 0), 0));
    let lead = Holder::person(rig.lead.person);
    rig.give(lead, &[verbs::BOX_QUOTE, verbs::BOX_RENT], BTreeMap::new());

    // One take: asked again it is the same one, and another offer finds the box there.
    let attempt = rig.claimed(&bound, &offer);
    assert_eq!(rig.claimed(&bound, &offer), attempt);
    let other = Offer {
        maximum: offer.maximum - 1,
        ..offer.clone()
    };
    assert_eq!(rig.held(&bound, &other), words::BOX_STANDS);
    rig.pass(4);
    assert_eq!((rig.counted(), rig.sent()), ((MAXIMUM, 0), 1));
    assert_eq!(rig.stage(&attempt), Stage::Accepted);

    asked_first();
}

fn asking(label: &str) -> (Rig, BoundOrder) {
    let (mut rig, bound) = Rig::proposed(label);
    rig.the_owner_is_asked();
    (rig, bound)
}

fn asked_first() {
    // Room is held while the Owner is asked, nothing leaves, and his one yes is for this one act.
    let (mut rig, bound) = asking("a yes");
    let offer = rig.quote(&bound).unwrap();
    let Admitted::Asked { held, attempt } = rig.admit(&bound, &offer) else {
        panic!("the rent waits for an answer")
    };
    rig.pass(3);
    assert_eq!(rig.state(&bound), ClaimState::Proposed);
    assert_eq!((rig.counted(), rig.sent()), ((MAXIMUM, 0), 0));
    assert_eq!(rig.stage(&attempt), Stage::Held);
    assert_eq!(rig.yes(held), Vec::<Name>::new());
    rig.pass(3);
    assert_eq!(rig.claimed(&bound, &offer), attempt);
    assert_eq!((rig.counted(), rig.sent()), ((MAXIMUM, 0), 1));

    // A home that is free during the question takes the attempt; the yes that comes after it buys nothing.
    let (mut rig, bound) = asking("a home meanwhile");
    let offer = rig.quote(&bound).unwrap();
    let Admitted::Asked { held, .. } = rig.admit(&bound, &offer) else {
        panic!("the rent waits for an answer")
    };
    rig.home_ends_its_run();
    rig.pass(4);
    let machine = machine(HOME);
    assert_eq!(rig.state(&bound), ClaimState::Home { machine });
    rig.vault.answer_the_ask_of(held);
    let (_, refusals) = rig.vault.ticks_and_refusals(4);
    let refusals: Vec<Name> = refusals.into_iter().map(|refusal| refusal.word).collect();
    assert_eq!(refusals, vec![words::ORDER_CLAIMED]);
    assert_eq!(rig.held(&bound, &offer), words::ORDER_CLAIMED);
    assert_eq!((rig.counted(), rig.sent()), ((0, 0), 0));
}

/// After approval of `gpu.box.rent` and `rec-rent.up`, `rec-rent.told` must deliver the create
/// outcome through `RENT_UP_TOLD` without opening another Check-in ask.
#[test]
fn an_approved_rent_records_the_create_outcome() {
    let (mut rig, bound) = asking("the provider's word");
    let offer = rig.quote(&bound).unwrap();
    let Admitted::Asked { held, attempt } = rig.admit(&bound, &offer) else {
        panic!("the rent waits for an answer")
    };
    rig.vault.answer_the_ask_of(held);
    let (_, refusals) = rig.vault.ticks_and_refusals(4);
    assert!(refusals.is_empty(), "unexpected refusals: {refusals:?}");

    let asks = rig.vault.open_asks();
    assert_eq!(asks.len(), 1, "expected only rec-rent.up: {asks:?}");
    assert_eq!(asks[0].verb, Some(Name::new("rec-rent.up")));
    let answer = rig.vault.answer_ask_with(&asks[0], Reply::ApproveOnce);
    assert!(matches!(answer, CallAnswer::Done { .. }), "{answer:?}");

    let (receipts, refusals) = rig.vault.ticks_and_refusals(8);
    assert!(refusals.is_empty(), "unexpected refusals: {refusals:?}");
    assert!(
        rig.vault.open_asks().is_empty(),
        "RENT_UP_TOLD delivery must not leave another open ask: {:?}",
        rig.vault.open_asks()
    );
    assert!(
        receipts
            .iter()
            .any(|r| r.verb == TOLD && r.end != ReceiptEnd::Held)
    );
    assert!(
        !receipts
            .iter()
            .any(|r| r.verb == TOLD && r.end == ReceiptEnd::Held)
    );
    let key = RowKey::by_id(kinds::BOX, attempt.box_id);
    let made: BoxRow = rig.row(&key).expect("the approved box");
    assert_eq!(made.up_told, Some(true));
    assert_eq!((rig.counted(), rig.sent()), ((MAXIMUM, 0), 1));
}

/// An explicit Check-in on the provider's GPU write holds the delivery, not the create.
#[test]
fn a_held_create_outcome_stays_pending() {
    let (mut rig, bound) = Rig::proposed("held delivery");
    let provider = pack_holder(&Name::new(RENTER));
    rig.vault
        .always_ask_for_effect_of(gpu::effects::ROWS, provider.id);
    let offer = rig.quote(&bound).unwrap();
    let attempt = rig.claimed(&bound, &offer);
    let receipts = rig.vault.ticks(4);
    let told = receipts.iter().find(|r| r.verb == TOLD).unwrap();
    assert_eq!(told.end, ReceiptEnd::Held);
    let key = RowKey::by_id(kinds::BOX, attempt.box_id);
    let made: BoxRow = rig.row(&key).expect("the claimed box");
    assert_eq!(made.up_told, None);
    assert_eq!((rig.counted(), rig.sent()), ((MAXIMUM, 0), 1));
}

/// What is authorised is one exact offer. A frame of the older form buys nothing, and a changed offer, a cheaper one
/// too, is authorised again under a new reservation while the earlier one goes back.
#[test]
fn quote_upgrade() {
    let (mut rig, bound) = Rig::proposed("exactly this");

    // The ordinary form reaches this provider from no order: neither its quote nor its create.
    let line = rig.line.0;
    let ordinary = PlaceArgs {
        wait: Wait::Open,
        ..rig.request("an ordinary order", Some(line), None)
    };
    let placed: OrderOutcome = rig.vault.owner(verbs::ORDER_PLACE, &ordinary, place());
    let args = RentArgs {
        order: placed.order,
        ..Rig::args(&bound)
    };
    let quote = rig.vault.owner_answer(verbs::BOX_QUOTE, &args, place());
    assert!(matches!(quote, CallAnswer::Refused { .. }), "{quote:?}");
    let frame = ActInput {
        payer: Some(line),
        amount: Some(MAXIMUM),
        args: enc(&args),
        ..ActInput::default()
    };
    let rent = rig.vault.owner_frame(verbs::BOX_RENT, frame, place());
    assert!(matches!(rent, CallAnswer::Refused { .. }), "{rent:?}");
    assert_eq!((rig.counted(), rig.sent()), ((0, 0), 0));

    // Every field of the offer is part of what is authorised.
    type Change = fn(&mut Offer);
    let changes: [(&str, Change); 9] = [
        ("cheaper", |offer| offer.maximum -= 1),
        ("dearer", |offer| offer.maximum += 1),
        ("another price list", |offer| offer.tariff = id("another")),
        ("another unit", |offer| {
            offer.ask.currency = Name::new("line.other")
        }),
        ("a later end", |offer| offer.ends_at.0 += 1),
        ("a later expiry", |offer| offer.expires.0 += 1),
        ("another class", |offer| offer.class = "two-cards".into()),
        ("another attempt", |offer| offer.ask.job = id("another")),
        ("other terms", |offer| offer.terms.push(0)),
    ];
    for (what, change) in changes {
        let mut offer = rig.quote(&bound).unwrap();
        change(&mut offer);
        let word = rig.held(&bound, &offer);
        assert_eq!(word, words::RENT_TERMS_CHANGED, "{what}");
        assert_eq!((rig.counted(), rig.sent()), ((0, 0), 0), "{what}");
        rig.pass(1);
    }
    let old = rig.quote(&bound).unwrap();
    rig.until(old.expires.0);
    assert_eq!(rig.held(&bound, &old), words::RENT_TERMS_CHANGED);
    rig.pass(1);

    // The price falls while the Owner is asked about the first offer.
    rig.the_owner_is_asked();
    let first = rig.quote(&bound).unwrap();
    let Admitted::Asked { held: one, .. } = rig.admit(&bound, &first) else {
        panic!("the first offer waits for an answer")
    };
    assert_eq!(rig.counted(), (MAXIMUM, 0));
    rig.far.lock().unwrap().maximum = 99;
    let second = rig.quote(&bound).unwrap();
    assert_eq!(rig.held(&bound, &second), words::RENT_TERMS_CHANGED);
    assert_eq!(rig.counted(), (0, 0), "what the first one held is back");
    let round = rig.claim(&bound).unwrap().round;
    rig.pass(1);
    assert_eq!(rig.claim(&bound).unwrap().round, round + 1);
    let Admitted::Asked { held: two, attempt } = rig.admit(&bound, &second) else {
        panic!("the cheaper offer is asked about by itself")
    };
    assert_ne!(one, two);
    assert_eq!(rig.counted(), (99, 0));

    // The yes to the first one buys nothing; the yes to the second buys the second.
    rig.vault.answer_the_ask_of(one);
    let (_, refusals) = rig.vault.ticks_and_refusals(4);
    let refusals: Vec<Name> = refusals.into_iter().map(|refusal| refusal.word).collect();
    assert_eq!(refusals, vec![Name::new("gate.meter_conflict")]);
    assert_eq!((rig.counted(), rig.sent()), ((99, 0), 0));
    assert_eq!(rig.yes(two), Vec::<Name>::new());
    rig.pass(3);
    assert_eq!(rig.claimed(&bound, &second), attempt);
    let up = Up {
        key: attempt.box_id,
        offer: second,
    };
    assert_eq!(rig.far.lock().unwrap().sent, vec![up]);
    assert_eq!(rig.counted(), (99, 0));
}

/// A draw that does not fit holds the order at that account, with the reason in its state. No other account is
/// tried, and after another full wait under a raised limit it is a new round.
#[test]
fn a_failed_draw_holds_the_order_at_its_account() {
    let (mut rig, bound) = Rig::proposed("no room");
    rig.sign_limit(MAXIMUM - 1);
    rig.name_accounts(&[account(), id("another account")]);
    rig.pass(1);
    let offer = rig.quote(&bound).unwrap();
    assert_eq!(rig.held(&bound, &offer), words::RENTED_CAP_REACHED);
    rig.pass(1);
    let since = rig.vault.now();
    let capped = ClaimState::CapReached {
        provider: Name::new(RENTER),
        account: account(),
        at: Moment(since),
    };
    assert_eq!(rig.state(&bound), capped);
    assert!(rig.blocked(&bound).contains(&words::RENTED_CAP_REACHED));
    rig.sign_limit(1_000);
    rig.until(since + 599 * SECOND);
    assert_eq!(rig.state(&bound), capped);
    assert_eq!((rig.counted(), rig.sent()), ((0, 0), 0));
    rig.until(since + 600 * SECOND);
    let claim = rig.claim(&bound).unwrap();
    assert_eq!((claim.state, claim.round), (ClaimState::Proposed, 2));
    let offer = rig.quote(&bound).unwrap();
    rig.claimed(&bound, &offer);
    rig.pass(2);
    assert_eq!((rig.counted(), rig.sent()), ((MAXIMUM, 0), 1));
}

/// The carrier saw a box of the account refuse its disk. The account rents no box for the next order either, by quote
/// or by claim, before the moment he gave, and nothing is held for one.
#[test]
fn an_account_whose_box_failed_rents_no_next_box_before_the_moment_said() {
    let (mut rig, bound) = Rig::proposed("on the box");
    let offer = rig.quote(&bound).unwrap();
    let attempt = rig.claimed(&bound, &offer);
    rig.pass(2);
    rig.shows(&attempt, "box-0017");
    rig.set(keys::SCOPE_FILLED_BY, Value::Text(PAIRED.into()));
    rig.pass(4);
    let order = bound.order.order;
    let placed = rig.placement(order).expect("the box runs the attempt");
    assert_eq!(placed.machine, machine(PAIRED));

    let carrier = rig.carrier;
    let holder = Holder::person(carrier.person);
    rig.give(holder, &[boxes::REFUSAL], BTreeMap::new());
    let hold_until = Moment(rig.vault.now() + 1_200 * SECOND);
    let told = RefusalSeen {
        order,
        n: 1,
        refused: Refused::Disk,
        hold_until,
    };
    let by_carrier = Some(carrier.key);
    let said: Cooldown = rig
        .vault
        .done_by(by_carrier, boxes::REFUSAL, &told, place());
    assert_eq!(said.account, Some((Name::new(RENTER), account())));

    // The home is busy as before, and the next order waits its full time for it.
    rig.set(keys::SCOPE_FILLED_BY, Value::Text(HOME.into()));
    rig.pass(2);
    let next = rig.bound("the next order", Some(rig.line.0));
    rig.pass(1);
    let since = rig.claim(&next).expect("it waits for the home").busy_since;
    rig.until(since.0 + 600 * SECOND);
    assert_eq!(rig.state(&next), ClaimState::Proposed);
    assert_eq!(rig.held(&next, &offer), boxes::DISK_REFUSAL);
    let refusal = rig.quote(&next).unwrap_err();
    assert_eq!(refusal.word, boxes::DISK_REFUSAL, "{refusal}");
    assert_eq!((rig.counted(), rig.sent()), ((MAXIMUM, 0), 1));

    rig.until(hold_until.0);
    let offer = rig.quote(&next).expect("the hold is over");
    rig.claimed(&next, &offer);
    rig.pass(2);
    assert_eq!((rig.counted(), rig.sent()), ((2 * MAXIMUM, 0), 2));
}

/// The lead bound an end sooner than his ticket's deadline. The box is asked for by that end, and an offer that may
/// bill past it is not taken, though the ticket alone would allow it.
#[test]
fn a_box_is_paid_no_longer_than_the_end_its_lead_bound() {
    let mut rig = Rig::new();
    rig.occupy("what the home works on");
    let end = Moment(rig.vault.now() + 6 * WINDOW);
    let options = JobOptions {
        end: Some(end),
        ..JobOptions::of_kind(Name::new("score"))
    };
    let line = rig.line.0;
    let bound = rig.bound_with("a sooner end", Some(line), Some(options));
    assert!(end < bound.ticket.deadline);
    rig.pass(1);
    let since = rig.claim(&bound).expect("it waits for the home").busy_since;
    rig.until(since.0 + 600 * SECOND);
    let claim = rig.claim(&bound).unwrap();
    let stands = (claim.state, claim.facts.deadline);
    assert_eq!(stands, (ClaimState::Proposed, end));

    let refusal = rig.quote(&bound).unwrap_err();
    assert_eq!(refusal.word, words::RENT_TERMS_CHANGED, "{refusal}");
    let offer = rig.far.lock().unwrap().quoted.last().unwrap().clone();
    assert_eq!(offer.ask.limit, end);
    assert!(end < offer.custody_until && offer.custody_until < bound.ticket.deadline);
    assert_eq!((rig.counted(), rig.sent()), ((0, 0), 0));
}

/// The claim is written and its create is not sent yet when the lead stops the order, or the Owner signs a lower
/// limit: nothing leaves, and the money is back when the issuer is asked again.
#[test]
fn the_create_of_an_order_stopped_before_it_left_does_not_leave() {
    let (mut rig, bound) = Rig::proposed("stopped");
    let offer = rig.quote(&bound).unwrap();
    let attempt = rig.claimed(&bound, &offer);
    let cancel = CancelArgs {
        order: bound.order.order,
        why: words::STOPPED,
        key: None,
    };
    let by_lead = Some(rig.lead.key);
    let stopped: OrderOutcome = rig
        .vault
        .done_by(by_lead, verbs::ORDER_CANCEL, &cancel, place());
    assert_eq!(stopped.state, OrderState::Cancelled);
    rig.vault.ticks_and_refusals(4);
    assert_eq!((rig.counted(), rig.sent()), ((MAXIMUM, 0), 0));
    assert_eq!(rig.held(&bound, &offer), words::RENT_TERMS_CHANGED);
    assert_eq!((rig.counted(), rig.sent()), ((0, 0), 0));
    assert_eq!(rig.stage(&attempt), Stage::Returned);

    // The order that is not stopped waits its full time again and is authorised under another round.
    let (mut rig, bound) = Rig::proposed("a lower limit");
    let offer = rig.quote(&bound).unwrap();
    let attempt = rig.claimed(&bound, &offer);
    rig.sign_limit(MAXIMUM - 1);
    rig.vault.ticks_and_refusals(4);
    rig.pass(4);
    assert_eq!(rig.sent(), 0);
    let claim = rig.claim(&bound).expect("the attempt is open again");
    assert_eq!((claim.state, claim.round), (ClaimState::Waiting, 2));
    assert!(rig.quote(&bound).is_err());
    assert_eq!(rig.held(&bound, &offer), words::INVALID_BINDING);
    assert_eq!(
        (rig.counted(), rig.stage(&attempt)),
        ((0, 0), Stage::Returned)
    );
}

/// The provider refuses the create, and the home that is free by then takes the attempt. The same offer asked again,
/// under the same limits, is no claim of the box that was never made.
#[test]
fn a_box_that_was_never_made_is_not_claimed_once_a_home_has_the_attempt() {
    let (mut rig, bound, offer, attempt) = Rig::home_after_a_refused_create("a refused create");
    rig.asked_again_all_goes_back(&bound, &offer, &attempt);
}

/// The same, and the Owner signed the limit anew before the carrier asks again.
#[test]
fn a_limit_signed_after_a_refused_create_strands_no_reservation() {
    let (mut rig, bound, offer, attempt) = Rig::home_after_a_refused_create("then a new limit");
    rig.sign_limit(900);
    rig.asked_again_all_goes_back(&bound, &offer, &attempt);
}

/// The home takes the attempt while the rent waits in Check-in, and the Owner signs the limit anew before the carrier
/// asks again.
#[test]
fn a_limit_signed_after_a_home_overtook_a_question_strands_no_reservation() {
    let (mut rig, bound) = asking("a home, then a new limit");
    let offer = rig.quote(&bound).unwrap();
    let Admitted::Asked { attempt, .. } = rig.admit(&bound, &offer) else {
        panic!("the rent waits for an answer")
    };
    rig.home_ends_its_run();
    rig.pass(4);
    rig.sign_limit(900);
    rig.asked_again_all_goes_back(&bound, &offer, &attempt);
}

/// A longer wait set during a question takes the proposal back, and nobody has the attempt: the round is still the
/// one that reserved. Asked again under a new limit, the rent is held and its reservation goes back.
#[test]
fn a_proposal_that_was_taken_back_keeps_nothing_reserved() {
    let (mut rig, bound) = asking("a longer wait");
    let offer = rig.quote(&bound).unwrap();
    let Admitted::Asked { attempt, .. } = rig.admit(&bound, &offer) else {
        panic!("the rent waits for an answer")
    };
    rig.set(keys::RENT_OVERFLOW_AFTER_SECS, Value::Int(900));
    rig.pass(1);
    let claim = rig.claim(&bound).unwrap();
    assert_eq!((claim.state, claim.round), (ClaimState::Waiting, 1));
    rig.sign_limit(900);
    assert_eq!(rig.held(&bound, &offer), words::INVALID_BINDING);
    assert_eq!(
        (rig.counted(), rig.stage(&attempt)),
        ((0, 0), Stage::Returned)
    );
}

/// The order is cancelled, or the home is switched off, while the rent waits in Check-in: the proposal goes and nobody
/// has the attempt. The carrier that asks again is held, and the maximum is back on the line.
#[test]
fn forgotten_proposed_claim_returns_reservation_on_cancel_and_machine_off() {
    for cancelled in [true, false] {
        let (mut rig, bound) = asking("a question nobody waits for");
        let (offer, attempt) = rig.asked_at(&bound, account());
        assert_eq!(rig.claim(&bound).unwrap().round, 1);
        if cancelled {
            rig.cancel(&bound);
        } else {
            rig.set(keys::MACHINE_EXECUTION, Value::Name(Name::new("off")));
        }
        rig.pass(2);
        assert_eq!(rig.claim(&bound), None, "cancelled: {cancelled}");
        assert_eq!(
            (rig.counted(), rig.stage(&attempt)),
            ((MAXIMUM, 0), Stage::Held)
        );

        assert_eq!(rig.held(&bound, &offer), words::INVALID_BINDING);
        assert_eq!(
            (rig.counted(), rig.stage(&attempt)),
            ((0, 0), Stage::Returned),
            "cancelled: {cancelled}"
        );
    }
}

/// The rounds of an attempt go up through every claim that goes. The offer of a box that was never made buys no claim
/// of it later, and what a question of any round held goes back, whether a box is proposed again by then or not.
#[test]
fn forgotten_claim_preserves_monotonic_round_and_prevents_replay_or_stranding() {
    // The provider refuses the create, and the home is off when the attempt is open again: the box's claim goes.
    let (mut rig, bound) = Rig::proposed("a box that was never made");
    rig.far.lock().unwrap().status = 422;
    let offer = rig.quote(&bound).unwrap();
    let never_made = rig.claimed(&bound, &offer);
    assert_eq!(rig.proposed_again(&bound), 2);
    assert_eq!((rig.counted(), rig.sent()), ((MAXIMUM, 0), 1));
    assert_eq!(rig.held(&bound, &offer), words::RENT_TERMS_CHANGED);
    assert_eq!(
        (rig.counted(), rig.stage(&never_made)),
        ((0, 0), Stage::Returned)
    );

    // A question of the third round goes unanswered with its claim. The next round asks, and gives back what it held.
    rig.the_owner_is_asked();
    rig.pass(1);
    let (_, third) = rig.asked_at(&bound, account());
    assert_eq!(rig.claim(&bound).unwrap().round, 3);
    assert_eq!(rig.proposed_again(&bound), 4);
    let (offer, fourth) = rig.asked_at(&bound, account());
    assert_eq!(
        (rig.stage(&third), rig.stage(&fourth)),
        (Stage::Returned, Stage::Held)
    );
    assert_eq!(rig.counted(), (MAXIMUM, 0));

    // No box is proposed again after the fourth: the carrier that asks finds its round all the same.
    rig.cancel(&bound);
    assert_eq!(rig.held(&bound, &offer), words::INVALID_BINDING);
    assert_eq!(
        (rig.counted(), rig.stage(&fourth)),
        ((0, 0), Stage::Returned)
    );
    rig.pass(2);
    assert_eq!(rig.sent(), 1, "only the refused create ever left");
}

/// A question waits at one account when a box is rented at another, under the same round. Its carrier, asking again, is
/// told of the box, and the line holds the box's maximum alone.
#[test]
fn a_box_rented_at_one_account_leaves_nothing_reserved_at_another() {
    let (mut rig, bound) = Rig::proposed("two accounts");
    let other = id("another account");
    rig.name_accounts(&[account(), other]);
    let asks = [rig.carrier.person, rig.lead.person]
        .map(|person| rig.vault.always_ask_for_reversible_work_of(person));
    let (elsewhere, question) = rig.asked_at(&bound, other);
    for row in asks {
        rig.vault.take_back_mode_row(row);
    }
    let offer = rig.quote(&bound).unwrap();
    let attempt = rig.claimed(&bound, &offer);
    assert_eq!(rig.counted(), (2 * MAXIMUM, 0));

    let Admitted::Held { why, .. } = rig.admit(&bound, &elsewhere) else {
        panic!("the box has the attempt")
    };
    assert_eq!(why.word, words::BOX_STANDS);
    assert_eq!(
        (rig.counted(), rig.stage(&question)),
        ((MAXIMUM, 0), Stage::Returned)
    );
    assert_eq!(rig.claimed(&bound, &offer), attempt);
}

/// A signed limit has room for one box and not for two. The round after a refused create is authorised under it: what
/// the first one held goes back in the same call, and is not counted against the second.
#[test]
fn a_round_is_not_counted_against_what_the_one_before_it_gave_back() {
    let (mut rig, bound) = Rig::proposed("room for one box");
    rig.sign_limit(2 * MAXIMUM - 1);
    rig.far.lock().unwrap().status = 422;
    let offer = rig.quote(&bound).unwrap();
    rig.claimed(&bound, &offer);
    rig.pass(6);
    let claim = rig.claim(&bound).unwrap();
    assert_eq!((claim.state, claim.round), (ClaimState::Waiting, 2));
    assert_eq!(rig.counted(), (MAXIMUM, 0));

    rig.far.lock().unwrap().status = 200;
    rig.until(claim.busy_since.0 + 600 * SECOND);
    let offer = rig.quote(&bound).unwrap();
    rig.claimed(&bound, &offer);
    assert_eq!(rig.counted(), (MAXIMUM, 0));
}

// Guards against a carrier renting past the budget the lead set for this order.
#[test]
fn a_rent_whose_maximum_is_above_the_tickets_budget_is_refused() {
    let mut rig = Rig::new();
    rig.occupy("what the home works on");
    let line = rig.line.0;
    let bound = rig.bound_with_budget("over the ticket budget", Some(line), None, MAXIMUM - 1);
    rig.pass(1);
    let since = rig
        .claim(&bound)
        .expect("the wait for capacity is kept")
        .busy_since
        .0;
    rig.until(since + 600 * SECOND);
    assert_eq!(rig.state(&bound), ClaimState::Proposed);
    let offer = rig.quote(&bound).unwrap();
    assert_eq!(offer.maximum, MAXIMUM);
    assert!(
        offer.maximum > bound.ticket.budget,
        "the offer is above the ticket's budget: {offer:?}"
    );
    let args = Rig::args(&bound);
    let exact = [enc(&args), enc(&offer)].concat();
    let refusal = refused(rig.direct(exact, offer.maximum));
    assert_eq!(refusal.word, words::QUOTE_SHORT, "{refusal:?}");
    assert_eq!(
        (rig.counted(), rig.sent()),
        ((0, 0), 0),
        "nothing was charged and no create left"
    );
}
