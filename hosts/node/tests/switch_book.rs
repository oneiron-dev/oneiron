//! One book of a scope across a switch of its writer: real Gates on real folders, a wire that only counts what
//! leaves, and an authority outside the vault that signs who may write. The providers' bills come in through the
//! host's own mapping (`program::statement`).
use core_base::register::{Name, Refusal};
use core_base::{Id, Purpose};
use core_gate::core_body::part_b::line::{
    GIVE_BACK, GiveBackArgs, LineSeen, SPEND, SpendAsk, SpendEntry, SpendPage, Transition,
    WRITE_OFF, WriteOffArgs,
};
use core_gate::effect::{LookUp, OutsidePort, SendOutcome};
use core_gate::meter::{Admission, End, Mode, Quote, Reconciliation, Restriction, Scope};
use core_gate::open::{FORMAT_STAMP, FreshSource, SecretFresh};
use core_gate::open::{OpenArgs, Start, StoreAt};
use core_gate::switch::{
    Account, Booking, CutProof, Difference, Fence, Finding, Frontier, Readback, ScopedSpend,
    Sealed, State, Statement, Usage, readback,
};
use core_gate::{CallAnswer, CallId, CallReq, Gate, Ports, Receipt, Times, tick::TickBudget};
use core_line::{HandOnBasis, HoldId, HoldRow, HoldStage, NotHappened, ThisMachine};
use core_line::{HeldFor, HoldRequest, IssuerRequest, LineId, LineSpec, Unit, UnitClass};
use core_machine::MachineId;
use core_pack_api::decls::setting::{
    CompareRule, KeyDecl, Loss, PlaceKind, SettingPlace, SlotValue, Value,
};
use core_pack_api::decls::{checkin::classes, grant::Holder};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    HookOutcome, HookPoint, MoneyOut, PayerLine, Pin, PortCall, PortDecl, PortOperation, Reach,
    Undo, VerbDecl, Version,
};
use core_people::PersonId;
use core_secret::{KeyHandle, Keystore};
use host_node::program::statement::{
    self, Books, Keys, PURPOSE_CUT, PURPOSE_FENCE, PURPOSE_STATEMENT, Restricted, Signed, Stop,
    Zone,
};
use pack_budget_presets::policy;
use proofs_host::{Machine, decode, done, frame};
use serde::Serialize;
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::{Arc, Mutex};

const WINDOW: Name = Name::new("bill.window");
const NOTE: Name = Name::new("bill.note");
const EDIT: Name = Name::new("bill.edit");
const BUY: Name = Name::new("bill.buy");
const STOP: Name = Name::new("bill.stop");
const WIRE: Name = Name::new("bill.wire");
const SEND: Name = Name::new("bill.wire.send");
const UNIT: Name = Name::new("bill.seconds");
const FORM: Name = Name::new("bill.payload");
const USE: Name = Name::new("bill.use");
const TOO_EARLY: Name = Name::new("bill.too_early");
const HOUR: u64 = 3_600_000;
const DAY: u64 = 24 * HOUR;

type Of = (&'static str, &'static str);
const GOOGLE: Of = ("google", "proj");
const AWS: Of = ("aws", "acct");
const MODAL: Of = ("modal", "team");

/// A pack that buys, stops and keeps a policy document. What is to be bought afterwards it refuses until it has
/// bought something at once.
fn declaration() -> Declaration {
    let mut d = Declaration::new(Name::new("bill"), Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    let empty = || Value::Map(Default::default());
    d.keys.push(
        KeyDecl::new(WINDOW, empty(), empty(), CompareRule::NotComparable)
            .at(&[PlaceKind::Item])
            .risky(),
    );
    d.effects = vec![EffectDecl {
        name: USE,
        guarded: false,
    }];
    let mut send = PortOperation::new(SEND, Reach::EffectOutside, FORM, FORM);
    (send.look_up, send.safe_to_repeat) = (true, true);
    d.ports_offered = vec![PortDecl::new(WIRE, FORM, FORM).with(send)];
    let write = |name, class| VerbDecl::write(name, FORM, FORM, class, Undo::OneWay, &[USE]);
    let mut buy = write(BUY, classes::OUTBOUND_SEND).calling(WIRE, SEND);
    buy.losses = vec![Loss::MoneyLeaving];
    buy.money = Some(MoneyOut {
        quote: core_pack_api::Quote::Input { unit: UNIT },
        payer: PayerLine::Input,
    });
    d.kinds = vec![KindDecl::new(NOTE, NOTE, Shape::Table)];
    d.verbs = vec![
        buy,
        write(STOP, classes::REVERSIBLE_WORK).calling(WIRE, SEND),
        write(EDIT, classes::REVERSIBLE_WORK),
    ];
    d
}

fn note(key: &str) -> RowKey {
    RowKey::new(NOTE, key.as_bytes().to_vec())
}

struct Body;

impl CompiledBody for Body {
    fn pin(&self) -> Pin {
        declaration().pin()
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
    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let args = decode::<ActInput>(input).args;
        if args.ends_with(b"afterwards") && view.get(&note("order")).is_none() {
            return Err(Refusal::new(TOO_EARLY, "nothing was bought here yet"));
        }
        let mut answer = Answer::default();
        if *name == STOP || args.starts_with(b"send") {
            core.call_port(&PortCall::new(WIRE, SEND), &args, None)
                .journalled()?;
        } else {
            let key = if *name == EDIT { "policy" } else { "order" };
            answer.batch = answer
                .batch
                .put(Draft::new(note(key), NOTE, cx.place, args));
        }
        Ok(answer)
    }
}

/// Keeps what leaves, counts what is asked about, and answers neither, as a lost provider would.
#[derive(Default)]
struct Wire {
    sent: Mutex<Vec<String>>,
    asked: Mutex<usize>,
}

impl OutsidePort for Wire {
    fn send(&self, _: Id, wire: &[u8]) -> SendOutcome {
        self.sent
            .lock()
            .unwrap()
            .push(String::from_utf8_lossy(wire).into_owned());
        SendOutcome::Unknown
    }
    fn look_up(&self, _: Id, _: &[u8]) -> LookUp {
        *self.asked.lock().unwrap() += 1;
        LookUp::CannotTell
    }
}

impl Wire {
    fn sent(&self, what: &str) -> usize {
        self.sent
            .lock()
            .unwrap()
            .iter()
            .filter(|said| said.contains(what))
            .count()
    }
}

fn id(s: &str) -> Id {
    Id::of(Purpose::new("test.switch"), &[s.as_bytes()])
}

fn utc(day: &str) -> u64 {
    Zone::Utc.interval(day).unwrap().0.0
}

fn home() -> Place {
    Place::whole_world(id("home"))
}

fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).unwrap()
}

#[track_caller]
fn word<T: std::fmt::Debug>(answer: Result<T, Refusal>, word: &str) {
    assert_eq!(answer.expect_err(word).word.as_str(), word);
}

/// The outside: an authority, an old writer and the providers' billing, none of them in the vault.
struct Outside {
    keys: Keystore,
    authority: KeyHandle,
    writer: KeyHandle,
    billing: KeyHandle,
}

impl Outside {
    fn new() -> Outside {
        let mut keys = Keystore::in_memory();
        let (authority, writer, billing) = (keys.generate(), keys.generate(), keys.generate());
        Outside {
            keys,
            authority,
            writer,
            billing,
        }
    }
    fn sign(&self, key: &KeyHandle, purpose: Purpose, document: Vec<u8>) -> Signed {
        let signature = self.keys.sign(key, purpose, &document).unwrap();
        Signed {
            document,
            signature,
        }
    }
    fn pinned(&self) -> Keys {
        let bills = self.keys.public(&self.billing).unwrap();
        let providers = [GOOGLE, AWS, MODAL]
            .map(|of| (of.0.to_owned(), bills))
            .into();
        Keys {
            providers,
            books: self.keys.public(&self.writer).unwrap(),
        }
    }
    fn proof(
        &self,
        line: LineId,
        (epoch, writer): (u64, Option<Id>),
        sealed: Sealed,
        (from, until): (u64, u64),
    ) -> Signed {
        let fence = Fence {
            line,
            epoch,
            writer,
            sealed,
            from: Moment(from),
            until: Moment(until),
        };
        self.sign(&self.authority, PURPOSE_FENCE, encode(&fence))
    }
    fn document(&self, of: Of, (from, until): (u64, u64), told: &Told) -> Signed {
        let mark = told.charges.len() + told.live.len();
        let document = json!({"source": format!("{}.billing", of.0), "provider": of.0, "from": from, "until": until, "at": until, "mark": mark, "charges": told.charges, "live": told.live});
        self.sign(
            &self.billing,
            PURPOSE_STATEMENT,
            document.to_string().into_bytes(),
        )
    }
    /// What all three providers say up to `until`.
    fn statement(&self, until: u64, told: [&Told; 3]) -> Statement {
        let part = |(of, told): (Of, &Told)| {
            let periods = statement::periods(&campaign(id("owner")), of.0).unwrap();
            let signed = self.document(of, (utc("2026-09-01"), until), told);
            statement::part(&self.pinned(), of.0, &signed, &periods).unwrap()
        };
        Statement {
            parts: [GOOGLE, AWS, MODAL]
                .into_iter()
                .zip(told)
                .map(part)
                .collect(),
        }
    }
}

/// What one provider tells: ended charges, and what still runs.
#[derive(Clone, Default)]
struct Told {
    charges: Vec<serde_json::Value>,
    live: Vec<serde_json::Value>,
}

impl Told {
    fn bill(
        mut self,
        (event, resource, account): (&str, &str, &str),
        (from, until): (u64, u64),
        amount: i64,
        terminal: bool,
    ) -> Told {
        self.charges.push(json!({"event": event, "resource": resource, "account": account, "from": from, "until": until, "amount": amount, "terminal": terminal}));
        self
    }
    /// The provider's own split of the newest charge.
    fn split(mut self, shares: &[(u64, u64, i64)]) -> Told {
        let shares: Vec<_> = shares
            .iter()
            .map(|s| json!({"from": s.0, "until": s.1, "amount": s.2}))
            .collect();
        self.charges.last_mut().unwrap()["shares"] = json!(shares);
        self
    }
    fn runs(
        mut self,
        (resource, account): (&str, &str),
        since: u64,
        accrued: i64,
        bound: Option<i64>,
    ) -> Told {
        self.live.push(json!({"resource": resource, "account": account, "since": since, "accrued": accrued, "bound": bound}));
        self
    }
}

fn inventory() -> Vec<Account> {
    let account = |of: Of, aliases: &[&str]| Account {
        provider: of.0.into(),
        account: of.1.into(),
        aliases: aliases.iter().map(|a| a.to_string()).collect(),
    };
    vec![
        account(GOOGLE, &["projects/77"]),
        account(AWS, &[]),
        account(MODAL, &[]),
    ]
}

fn booked(name: &str, of: Of, at: u64, reserved: u64, state: State) -> Booking {
    Booking {
        source: "house.book".into(),
        operation: name.into(),
        effect: id(name),
        provider: of.0.into(),
        account: of.1.into(),
        person: None,
        parents: vec![],
        policy: id("the old policy act"),
        resources: vec![format!("vm-{name}")],
        reserved,
        at: Moment(at),
        expires: Some(Moment(at + 6 * HOUR)),
        job: true,
        hold: None,
        outside: false,
        state,
    }
}

/// The Owner's signed campaign: calendar months in each provider's own time, and its whole time.
fn campaign(owner: Id) -> policy::Snapshot {
    let limit = |of: Of, zone: Zone, name: &str| {
        let window = |label: &str| {
            let (from, until) = zone.interval(label).unwrap();
            policy::Window {
                label: label.into(),
                from,
                until,
                cap: 500,
            }
        };
        let line = policy::LineKey {
            provider: of.0.into(),
            payer: owner,
            class: policy::Class::Credit,
            unit: UNIT,
        };
        policy::Limit {
            scope: policy::Scope {
                line,
                place: home(),
                account: None,
                person: None,
                tree: None,
                project: None,
                purpose: None,
            },
            aliases: vec![],
            owner,
            kind: policy::Kind::Authority,
            from: Moment(utc("2026-09-01")),
            until: Moment(utc("2027-02-01")),
            zone: name.into(),
            windows: ["2026-10", "2026-11", "2026-12"].map(window).into(),
            cap: 1000,
            max_price: None,
            slots: None,
            permission: id("permission"),
        }
    };
    let at = Moment(utc("2026-09-01"));
    let limits = vec![
        limit(GOOGLE, Zone::Pacific, "America/Los_Angeles"),
        limit(AWS, Zone::Utc, "UTC"),
        limit(MODAL, Zone::Utc, "UTC"),
    ];
    let change = policy::Change {
        source: "campaign".into(),
        place: home(),
        revision: 1,
        replaces: None,
        words: "the campaign".into(),
        spoken_at: at,
        limits,
    };
    let signed = core_pack_api::SigningAct {
        act: id("the campaign act"),
        who: Holder::person(PersonId(owner)),
        at,
    };
    policy::Snapshot {
        history: vec![policy::Entry { signed, change }],
    }
}

fn copy_folder(from: &Path, to: &Path) {
    for entry in std::fs::read_dir(from).unwrap().flatten() {
        let path = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            std::fs::create_dir_all(&path).unwrap();
            copy_folder(&entry.path(), &path);
        } else {
            std::fs::copy(entry.path(), path).unwrap();
        }
    }
}

/// One open vault whose scope is managed by the authority outside.
struct World {
    machine: Machine,
    h: Gate,
    books: Arc<Books>,
    wire: Arc<Wire>,
    line: LineId,
    now: u64,
    calls: u32,
    slots: u32,
    limits: Vec<Restriction>,
}

impl World {
    fn opened(
        machine: Machine,
        books: Arc<Books>,
        line: LineId,
        now: u64,
        calls: u32,
        limits: Vec<Restriction>,
    ) -> World {
        let wire = Arc::new(Wire::default());
        let mut ports = Ports::default();
        ports.outside.insert(WIRE, wire.clone());
        ports.book_authority = Some(books.clone());
        let args = OpenArgs {
            store: StoreAt::Folder(machine.data()),
            keystore: Keystore::open(&machine.keys()).unwrap(),
            compiled: vec![declaration()],
            bodies: vec![Arc::new(Body)],
            ports,
            start: Start::OwnersKey,
            first_person: "Anne".into(),
            times: Times {
                authority: Moment(now),
                recording: Moment(now),
            },
        };
        let h = args.open().unwrap();
        World {
            machine,
            h,
            books,
            wire,
            line,
            now,
            calls,
            slots: 9,
            limits,
        }
    }
    fn new(o: &Outside, now: u64) -> World {
        let books = Arc::new(Books::new(o.keys.public(&o.authority).unwrap()));
        let mut w = World::opened(
            Machine::new(),
            books,
            LineId(id("none yet")),
            now,
            0,
            vec![],
        );
        w.host("pack.install", declaration().encode());
        w.tick();
        w.line = w.open_line(home());
        w.keep_policy(1000);
        w
    }
    /// A backup of the folder as it is now.
    fn backup(&self) -> Machine {
        let to = Machine::new();
        copy_folder(self.machine.folder(), to.folder());
        to
    }
    /// A folder opened as a restore elsewhere.
    fn restored(&self, machine: Machine, calls: u32) -> World {
        World::opened(
            machine,
            self.books.clone(),
            self.line,
            self.now,
            calls,
            self.limits.clone(),
        )
    }
    fn g(&mut self) -> &mut Gate {
        &mut self.h
    }
    fn t(&mut self) -> Times {
        self.now += 1000;
        Times {
            authority: Moment(self.now),
            recording: Moment(self.now),
        }
    }
    fn owner(&mut self) -> Id {
        self.g().first_person().unwrap().0
    }
    fn request(&mut self, verb: &Name, input: Vec<u8>) -> (CallReq, Times) {
        self.calls += 1;
        let t = self.t();
        let call = CallId::of(&[b"host", &self.calls.to_be_bytes()]);
        let ours = verb.as_str().starts_with("bill.") || *verb == SPEND;
        let presented = self.g().present_signing_key(call, t).unwrap();
        let place = if ours {
            home()
        } else {
            core_vault::log::log_place()
        };
        (
            CallReq {
                call,
                verb: verb.clone(),
                input,
                presented,
                place,
                for_whom: None,
            },
            t,
        )
    }
    fn host(&mut self, verb: &str, args: Vec<u8>) -> Vec<u8> {
        let verb = Name::parse(verb).unwrap();
        let (req, t) = self.request(&verb, frame(args));
        done(self.g().call(req, t), &verb).0
    }
    fn tick(&mut self) {
        let t = self.t();
        self.g().tick(t, TickBudget::default());
    }
    fn open_line(&mut self, place: Place) -> LineId {
        let issuer = Some(MachineId(self.g().machine()));
        let spec = LineSpec {
            payer: self.owner(),
            unit: Unit::new(UnitClass::Credit, UNIT),
            place,
            issuer,
        };
        decode(&self.host("line.open", encode(&spec)))
    }
    /// Does something on another line of this vault. A line pays one provider.
    fn on<T>(&mut self, line: LineId, act: impl FnOnce(&mut World) -> T) -> T {
        let own = std::mem::replace(&mut self.line, line);
        let out = act(self);
        self.line = own;
        out
    }
    /// Pins a limit to the row that says it, at the row's version now.
    fn pinned(&mut self, row: RowKey, cap: u64) {
        let version = self.g().store_snapshot().get(&row).unwrap().version();
        self.limits.retain(|r| r.row != row);
        self.limits.push(Restriction {
            scope: Scope::Provider,
            row,
            version,
            cap,
        });
    }
    /// The signed campaign as a row of this vault, and the lifetime limit pinned to it.
    fn keep_policy(&mut self, lifetime: u64) {
        let history = campaign(self.owner()).history;
        self.host(EDIT.as_str(), encode(&history));
        self.pinned(note("policy"), lifetime);
    }
    fn cap(&mut self, n: i64) {
        let slot = SlotValue {
            key: core_line::KEY_CAP,
            place: core_line::cap_place(&self.line),
            value: Value::Int(n),
        };
        self.host("setting.set", encode(&slot));
    }
    /// Binds the line to one signed billing interval.
    fn window(&mut self, provider: &str, (from, until): (Moment, Moment), cap: u64) {
        let map = [
            ("from".into(), Value::Int(from.0 as i64)),
            ("until".into(), Value::Int(until.0 as i64)),
            ("cap".into(), Value::Int(cap as i64)),
            ("provider".into(), Value::Text(provider.into())),
        ];
        let place = SettingPlace::Item(self.line.0);
        self.host(
            "setting.set",
            encode(&SlotValue {
                key: WINDOW,
                place,
                value: Value::Map(map.into()),
            }),
        );
        self.pinned(core_setting::value_row_key(&WINDOW, &place), cap);
    }

    fn order(&mut self, of: Of, name: &str, amount: u64) -> (CallReq, Quote, Times) {
        let input = ActInput {
            payer: Some(self.line.0),
            amount: Some(amount),
            args: name.as_bytes().to_vec(),
            ..Default::default()
        };
        let (req, t) = self.request(&BUY, input.encode());
        let issuer = MachineId(self.g().machine());
        let hold = HoldRequest {
            line: self.line,
            amount,
            unit: Unit::new(UnitClass::Credit, UNIT),
            held_for: HeldFor::Act(req.call.0),
        };
        let quote = Quote {
            request: IssuerRequest {
                issuer,
                generation: 1,
                hold,
            },
            effect: id(name),
            client: issuer,
            person: self.owner(),
            provider: of.0.into(),
            account: of.1.into(),
            parents: vec![],
            mode: Mode::Job {
                maximum_ms: amount * 1000,
                slots: self.slots,
            },
            quantum_ms: 1000,
            units: 1,
            restrictions: self.limits.clone(),
        };
        (req, quote, t)
    }
    fn reserve(&mut self, of: Of, name: &str, amount: u64) -> Result<Admission, Refusal> {
        let (req, quote, t) = self.order(of, name, amount);
        self.g().reserve_metered(&req, &quote, t)
    }
    /// Reserves and calls. A name that begins with "send" leaves an intent for the next tick.
    fn start(&mut self, of: Of, name: &str, amount: u64) -> Admission {
        let (req, quote, t) = self.order(of, name, amount);
        let admission = self.g().reserve_metered(&req, &quote, t).unwrap();
        done(self.g().call_metered(req, &quote, &admission, t), &BUY);
        admission
    }
    fn finish(&mut self, effect: &str, end: End) -> Result<Receipt, Refusal> {
        let t = self.t();
        let lease = self
            .g()
            .read_metered(id(effect), t)?
            .unwrap()
            .admission
            .lease;
        self.g().finish_metered(&lease, &end, t)
    }
    fn unsent(&mut self, effect: &str) {
        self.finish(
            effect,
            End::NotSent {
                evidence: id(&format!("{effect} never left")),
            },
        )
        .unwrap();
    }

    fn seen(&mut self) -> LineSeen {
        let line = self.line;
        decode(&self.host("line.read", encode(&line)))
    }
    /// What is held and what is spent.
    fn count(&mut self) -> (u64, u64) {
        let seen = self.seen();
        (seen.held, seen.spent)
    }
    fn page(&mut self, ask: &SpendAsk) -> SpendPage {
        let (req, t) = self.request(&SPEND, frame(encode(ask)));
        decode(&done(self.g().call(req, t), &SPEND).0)
    }
    /// Every page of the Owner's own reads, two entries at a time.
    fn spend(&mut self) -> ScopedSpend {
        let (seen, line) = (self.seen(), self.line);
        let periods = self.g().book_periods(&line).unwrap();
        ScopedSpend::read(seen, &periods, |ask| {
            Ok(self.page(&SpendAsk {
                size: 2,
                ..ask.clone()
            }))
        })
        .unwrap()
    }
    fn entries(&mut self) -> Vec<SpendEntry> {
        let line = self.line;
        let periods = self.g().book_periods(&line).unwrap();
        periods
            .into_iter()
            .flat_map(|(from, to)| {
                self.page(&SpendAsk {
                    line,
                    from,
                    to,
                    under: None,
                    after: None,
                    size: 500,
                })
                .entries
            })
            .collect()
    }
    fn usage(&mut self, window: (Moment, Moment)) -> Vec<Usage> {
        let line = self.line;
        self.g().book_usage(&line, window).unwrap()
    }
    fn used(&mut self, of: Of, window: (Moment, Moment)) -> (u64, u64) {
        let all = self.usage(window);
        all.iter()
            .find(|u| (u.provider.as_str(), u.account.as_str()) == of)
            .map_or((0, 0), |u| (u.held, u.spent))
    }

    fn fenced(&mut self, o: &Outside, epoch: u64, writer: Option<Id>, sealed: Sealed) {
        let proof = o.proof(
            self.line,
            (epoch, writer),
            sealed,
            (self.now, self.now + 90 * DAY),
        );
        self.books.accept(&proof).unwrap();
    }
    fn freeze(&mut self) {
        let (line, t) = (self.line, self.t());
        self.g().freeze_book(&line, t).unwrap();
    }
    fn export(&mut self, ran: &[(&str, &str)]) -> CutProof {
        let ran: BTreeMap<Id, Vec<String>> = ran
            .iter()
            .map(|(name, vm)| (id(name), vec![vm.to_string()]))
            .collect();
        let (line, t) = (self.line, self.t());
        self.g()
            .export_book(&line, &inventory(), &ran, t.authority)
            .unwrap()
    }
    fn import(&mut self, proof: &CutProof, bills: &Statement) -> Result<BTreeSet<Id>, Refusal> {
        let t = self.t();
        Ok(self
            .g()
            .import_cut(proof, bills, t)?
            .iter()
            .map(|r| r.0)
            .collect())
    }
    fn compare(&mut self, proof: &CutProof, bills: &Statement) -> Readback {
        readback(proof, bills, &self.spend())
    }
    fn open(&mut self, frontier: &Frontier, adopt: &[&str]) -> Result<Receipt, Refusal> {
        let t = self.t();
        self.g()
            .open_book(frontier, &adopt.iter().map(|name| id(name)).collect(), t)
    }
    /// One whole turn of the book to this Gate, from the sealed last book of the writer before.
    fn turn(&mut self, o: &Outside, epoch: u64, cut: (&CutProof, &Statement), adopt: &[&str]) {
        self.fenced(o, epoch, None, cut.0.seal());
        self.import(cut.0, cut.1).unwrap();
        let read = self.compare(cut.0, cut.1);
        assert_eq!(read.differences, vec![]);
        let me = self.g().book_writer();
        self.fenced(o, epoch + 1, Some(me), cut.0.seal());
        self.open(&read.frontier.unwrap(), adopt).unwrap();
    }
    fn old_book(&mut self, at: u64, bookings: Vec<Booking>) -> CutProof {
        let (payer, unit) = (self.owner(), Unit::new(UnitClass::Credit, UNIT));
        CutProof {
            line: self.line,
            epoch: 1,
            at: Moment(at),
            payer,
            unit,
            accounts: inventory(),
            mark: 0,
            bookings,
            head: id("not sealed"),
        }
        .sealed()
    }
}

/// A book comes in once, whole and proved; only then does the one writer that the outside names hold and spend on it.
#[test]
fn fenced_cut() {
    let o = Outside::new();
    let t0 = utc("2026-10-20");
    let mut w = World::new(&o, t0);
    // A line whose book is switched starts nothing by itself. Another scope goes on as it was.
    w.books.manage(w.line);
    word(w.reserve(GOOGLE, "early", 5), "gate.book_frozen");
    let line = w.line;
    w.line = w.open_line(Place::whole_world(id("beside")));
    w.reserve(("hetzner", "h1"), "beside", 5).unwrap();
    w.line = line;

    // The old books, one for each provider, since a line pays one. Google's: a live job, one that ended with a fee on
    // its bill, and one that never left. Amazon's: use that was no job. Modal's: one that cost more than was reserved.
    // The bills name one account by its alias and two resources no book knows.
    let hour = |n: u64| t0 + n * HOUR;
    let sealed = |w: &mut World, bookings: Vec<Booking>| {
        let old = w.old_book(hour(10), bookings);
        statement::cut(&o.pinned(), &o.sign(&o.writer, PURPOSE_CUT, encode(&old))).unwrap()
    };
    let cut = sealed(
        &mut w,
        vec![
            booked("op-1", GOOGLE, hour(1), 40, State::Sent),
            booked("op-2", GOOGLE, hour(2), 20, State::Ended { spent: 12 }),
            Booking {
                resources: vec![],
                ..booked("op-3", GOOGLE, hour(2), 10, State::Returned)
            },
        ],
    );
    let used = Booking {
        job: false,
        ..booked("op-4", AWS, hour(1), 8, State::Ended { spent: 8 })
    };
    let over = booked("op-5", MODAL, hour(1), 10, State::Ended { spent: 10 });
    let on_aws = w.open_line(Place::whole_world(id("aws")));
    let aws_cut = w.on(on_aws, |w| sealed(w, vec![used]));
    let on_modal = w.open_line(Place::whole_world(id("modal")));
    let modal_cut = w.on(on_modal, |w| sealed(w, vec![over]));
    let none = Told::default();
    let google = Told::default()
        .bill(("b-1", "vm-op-2", "proj"), (hour(2), hour(3)), 12, false)
        .bill(
            ("b-2", "vm-op-2", "projects/77"),
            (hour(3), hour(3)),
            3,
            true,
        )
        .bill(("x-1", "vm-x", "projects/77"), (hour(4), hour(5)), 5, true)
        .runs(("vm-op-1", "proj"), hour(1), 7, None);
    let aws = Told::default()
        .bill(("d-1", "vm-op-4", "acct"), (t0, hour(9)), 8, true)
        .runs(("vm-y", "acct"), hour(6), 2, Some(9));
    let modal = Told::default().bill(("e-1", "vm-op-5", "team"), (hour(1), hour(2)), 14, true);
    let bills = o.statement(hour(11), [&google, &none, &none]);
    w.now = hour(12);

    // Nothing is brought in before the outside says that this very book is the old writer's last.
    word(w.import(&cut, &bills), "gate.book_unproved");
    w.fenced(
        &o,
        2,
        None,
        Sealed {
            head: id("another"),
            ..cut.seal()
        },
    );
    word(w.import(&cut, &bills), "gate.book_unproved");
    w.fenced(&o, 3, None, cut.seal());
    word(w.import(&cut, &bills), "line.book_not_frozen");
    w.freeze();
    // What is owed is past today's cap and is held and spent all the same.
    w.cap(50);
    let receipts = w.import(&cut, &bills).unwrap();
    assert_eq!(w.count(), (40, 15 + 5));
    // Another page order and another day: the same events, and no second debit. The same event with other bytes blocks.
    let again = Told {
        charges: google.charges.iter().rev().cloned().collect(),
        ..google.clone()
    };
    let later = o.statement(hour(12), [&again, &none, &none]);
    w.now = hour(13);
    assert_eq!(w.import(&cut, &later).unwrap(), receipts);
    let mut changed = google.clone();
    (changed.charges[0]["amount"], changed.charges[1]["amount"]) = (json!(11), json!(4));
    word(
        w.import(&cut, &o.statement(hour(12), [&changed, &none, &none])),
        "line.event_changed",
    );
    assert_eq!(w.count(), (40, 20));
    // The same for the other two on their own lines: the use and the run that the bill alone tells of, and the cost
    // over its reservation.
    let others = [
        (on_aws, &aws_cut, [&none, &aws, &none], (9, 8)),
        (on_modal, &modal_cut, [&none, &none, &modal], (0, 14)),
    ];
    for (line, cut, told, out) in others {
        w.on(line, |w| {
            w.fenced(&o, 3, None, cut.seal());
            w.freeze();
            w.cap(10);
            let receipts = w.import(cut, &o.statement(hour(11), told)).unwrap();
            assert_eq!(w.count(), out);
            let later = o.statement(hour(12), told);
            assert_eq!(w.import(cut, &later).unwrap(), receipts);
            assert_eq!(w.count(), out);
        });
    }

    // The receipts keep the reservation, the exposure and the correction apart.
    let mut entries = w.entries();
    entries.extend(w.on(on_modal, World::entries));
    let of = |name: &str, t: Transition| {
        let [one] = entries
            .iter()
            .filter(|e| e.effect == id(name) && e.transition == t)
            .collect::<Vec<_>>()
            .try_into()
            .unwrap();
        one
    };
    let open = of("op-1", Transition::Reserved);
    assert_eq!(
        (open.amount, open.exposure, open.charged, open.occupied),
        (40, 40, 0, true)
    );
    let paid = of("op-2", Transition::Settled);
    assert_eq!(
        (
            paid.amount,
            paid.charged,
            paid.returned,
            paid.exposure,
            paid.occupied_ms
        ),
        (20, 15, 5, 0, None)
    );
    let (capped, more) = (
        of("op-5", Transition::Settled),
        of("op-5", Transition::Adjusted),
    );
    assert_eq!(
        (
            capped.charged,
            more.charged,
            more.reported,
            more.corrects,
            more.suspended
        ),
        (10, 4, Some(14), Some(capped.receipt), true)
    );

    // The unchanged comparison agrees; every defect alone blocks the scope.
    let spend = w.spend();
    let read = readback(&cut, &bills, &spend);
    assert_eq!(read.differences, vec![]);
    let frontier = read.frontier.unwrap();
    assert_eq!((frontier.count().held, frontier.count().spent), (40, 20));
    assert_eq!(frontier.suspended().count(), 0);
    defects(&o, &spend, &cut, [&google, &none, &none], t0);
    for ((line, cut, told, out), suspended) in others.into_iter().zip([vec![], vec![id("op-5")]]) {
        let read = w.on(line, |w| w.compare(cut, &o.statement(hour(12), told)));
        assert_eq!(read.differences, vec![]);
        let frontier = read.frontier.unwrap();
        assert_eq!((frontier.count().held, frontier.count().spent), out);
        let waits: Vec<Id> = frontier.suspended().copied().collect();
        assert_eq!(waits, suspended);
    }

    // Only the writer the outside names opens it, on the newest cut that came in, and work of another is not adopted.
    w.fenced(&o, 4, Some(id("somebody else")), cut.seal());
    word(w.open(&frontier, &[]), "gate.book_unproved");
    let me = w.g().book_writer();
    w.fenced(&o, 5, Some(me), cut.seal());
    word(w.open(&frontier, &[]), "line.cut_owed");
    let frontier = w.compare(&cut, &later).frontier.unwrap();
    word(w.open(&frontier, &["op-1"]), "gate.book_not_adoptable");
    word(w.reserve(GOOGLE, "too soon", 1), "gate.book_frozen");
    w.open(&frontier, &[]).unwrap();
    word(w.import(&cut, &later), "line.book_not_frozen");
    for (line, cut, told, _) in others {
        w.on(line, |w| {
            w.turn(&o, 4, (cut, &o.statement(hour(12), told)), &[])
        });
    }

    // Real admission from here on: 60 is out against a cap of 50, then of 69.
    word(w.reserve(GOOGLE, "no room", 1), "gate.meter_no_room");
    w.cap(69);
    w.slots = 1;
    word(w.reserve(GOOGLE, "no slot", 1), "gate.meter_no_room");
    w.slots = 9;
    w.start(GOOGLE, "send first", 4);
    w.tick();
    assert_eq!(w.wire.sent("send first"), 1);
    w.start(GOOGLE, "send second", 5);
    word(w.reserve(GOOGLE, "over", 1), "gate.meter_no_room");
    // The account that cost more waits for the Owner's own word about it.
    w.cap(200);
    w.line = on_modal;
    w.cap(200);
    word(w.reserve(MODAL, "suspended", 1), "gate.meter_no_room");
    let t = w.t();
    let lease = w
        .g()
        .read_metered(id("op-5"), t)
        .unwrap()
        .unwrap()
        .admission
        .lease;
    let resolve = Reconciliation::Resolve {
        adjustment: more.receipt,
        evidence: id("the owner looked"),
    };
    w.g().reconcile_metered(&lease, &resolve, t).unwrap();
    w.reserve(MODAL, "resolved", 1).unwrap();
    w.unsent("resolved");
    w.line = line;
    // The final bill of the live job closes its one hold once, for the exact amount.
    let last = |amount| End::Invoiced {
        evidence: id("the last bill"),
        amount,
    };
    word(w.finish("op-1", last(41)), "gate.meter_invalid_end");
    let closed = w.finish("op-1", last(33)).unwrap();
    assert_eq!(w.finish("op-1", last(33)).unwrap().id, closed.id);
    word(w.finish("op-1", last(32)), "gate.meter_conflict");
    assert_eq!(w.count(), (9, 20 + 33));
    for (line, _, _, out) in others {
        assert_eq!(w.on(line, World::count), out);
    }

    // Another writer holds the book now. Nothing new is held and what was reserved does not leave; what left is still
    // asked about, and a stop goes out.
    let (req, quote, t) = w.order(GOOGLE, "send third", 1);
    let third = w.g().reserve_metered(&req, &quote, t).unwrap();
    w.fenced(&o, 6, Some(id("somebody else")), cut.seal());
    word(w.reserve(GOOGLE, "late", 1), "gate.book_unproved");
    let t = w.t();
    let late = proofs_host::refused(w.g().call_metered(req, &quote, &third, t));
    assert_eq!(late.word.as_str(), "gate.book_unproved");
    let asked = *w.wire.asked.lock().unwrap();
    w.tick();
    w.host(STOP.as_str(), b"stop the first".to_vec());
    w.tick();
    assert_eq!(
        (w.wire.sent("stop the first"), w.wire.sent("send second")),
        (1, 0)
    );
    assert!(
        *w.wire.asked.lock().unwrap() > asked,
        "a look-up is never held back"
    );
}

/// One defect at a time in an otherwise whole cut or bill: each is found, and none leaves a frontier.
fn defects(o: &Outside, spend: &ScopedSpend, cut: &CutProof, told: [&Told; 3], t0: u64) {
    let hour = |n: u64| t0 + n * HOUR;
    let bills = |google: Told| o.statement(hour(11), [&google, told[1], told[2]]);
    let whole = bills(told[0].clone());
    let book = |change: &dyn Fn(&mut CutProof)| {
        let mut cut = cut.clone();
        change(&mut cut);
        cut.head = cut.digest();
        (cut, whole.clone())
    };
    let part = |change: &dyn Fn(&mut Statement)| {
        let mut bills = whole.clone();
        change(&mut bills);
        bills.parts[0] = bills.parts[0].clone().sealed();
        (cut.clone(), bills)
    };
    let google = |change: &dyn Fn(Told) -> Told| (cut.clone(), bills(change(told[0].clone())));
    let (mut torn, mut other_head) = (whole.clone(), cut.clone());
    torn.parts[0].charges[0].amount += 1;
    other_head.bookings[0].reserved += 1;
    let unknown = |account: &'static str, at: u64| {
        move |t: Told| t.bill(("n-1", "vm-n", account), (at, at + HOUR), 1, true)
    };
    for (why, found, (cut, bills)) in [
        (
            "another head",
            Finding::Corrupt,
            (other_head, whole.clone()),
        ),
        (
            "a booking fewer than its mark",
            Finding::Incomplete,
            book(&|c| drop(c.bookings.pop())),
        ),
        (
            "another payer",
            Finding::Scope,
            book(&|c| c.payer = id("another payer")),
        ),
        (
            "work here that no book has",
            Finding::UnknownOperation,
            book(&|c| {
                c.bookings.retain(|b| b.operation != "op-2");
                c.mark -= 1;
            }),
        ),
        ("a torn bill", Finding::Corrupt, (cut.clone(), torn)),
        (
            "a provider that says nothing",
            Finding::Incomplete,
            part(&|b| drop(b.parts.remove(1))),
        ),
        (
            "a page fewer than its mark",
            Finding::Incomplete,
            part(&|b| b.parts[0].mark += 1),
        ),
        (
            "no signed interval",
            Finding::Unverified,
            part(&|b| b.parts[0].periods.clear()),
        ),
        (
            "a bill from before the seal",
            Finding::Stale,
            part(&|b| {
                b.parts[0].until = Moment(hour(9));
                b.parts[0].charges.retain(|c| c.until <= Moment(hour(9)));
            }),
        ),
        (
            "an unknown account",
            Finding::UnknownAccount,
            google(&unknown("projects/78", hour(4))),
        ),
        (
            "a bill that did not come in",
            Finding::Missing,
            google(&unknown("proj", hour(4))),
        ),
        (
            "a run nothing bounds",
            Finding::UnknownOperation,
            google(&|t| t.runs(("vm-n", "proj"), hour(4), 1, None)),
        ),
        (
            "a run begun after the seal",
            Finding::SecondWriter,
            google(&|t| t.runs(("vm-n", "proj"), hour(10), 0, Some(3))),
        ),
        (
            "a job no bill tells of",
            Finding::Missing,
            google(&|t| Told { live: vec![], ..t }),
        ),
        (
            "another amount",
            Finding::Amount,
            google(&|mut t| {
                t.charges[2]["amount"] = json!(6);
                t
            }),
        ),
        (
            "a resource billed twice as final",
            Finding::Corrupt,
            google(&|t| t.bill(("x-2", "vm-x", "proj"), (hour(5), hour(6)), 1, true)),
        ),
    ] {
        let read = readback(&cut, &bills, spend);
        assert!(
            read.frontier.is_none() && read.differences.iter().any(|d| d.found == found),
            "{why}: {:?}",
            read.differences
        );
    }
}

/// Use counts in the provider's own month that it was used in, whenever its bill comes, and once in the campaign.
#[test]
fn periods_and_lifetime() {
    let o = Outside::new();
    let pacific = |label: &str| Zone::Pacific.interval(label).unwrap();
    let (october, november, december) =
        (pacific("2026-10"), pacific("2026-11"), pacific("2026-12"));
    let change = november.0.0;
    let mut w = World::new(&o, change - 6 * HOUR);
    w.keep_policy(60);
    w.freeze();
    // A job runs across the end of October: its whole exposure stands in each month it could still reach.
    let cut = w.old_book(change - 2 * HOUR, vec![]);
    let running = Told::default().runs(("vm-l", "proj"), change - 4 * HOUR, 3, Some(30));
    let none = Told::default();
    let bills = o.statement(change - HOUR, [&running, &none, &none]);
    w.now = change - HOUR;
    w.turn(&o, 2, (&cut, &bills), &[]);
    for month in [october, november, december] {
        assert_eq!(w.used(GOOGLE, month), (30, 0));
    }
    assert_eq!(w.count(), (30, 0));
    // Real admission in November counts it too.
    w.now = change + HOUR;
    w.window("google", november, 40);
    word(w.reserve(GOOGLE, "eleven", 11), "gate.meter_no_room");
    w.start(GOOGLE, "send ten", 10);
    word(w.reserve(GOOGLE, "one", 1), "gate.meter_no_room");

    // The last bill splits it by month. A bill for October that comes in November is October's, and the same midnight
    // parts two months for one provider and is still October for the other.
    w.freeze();
    let own = w.export(&[]);
    let (begun, over, midnight) = (change - 4 * HOUR, change + HOUR / 2, utc("2026-11-01"));
    let google = Told::default()
        .bill(("l-1", "vm-l", "proj"), (begun, over), 25, true)
        .split(&[(begun, change, 10), (change, over, 15)])
        .bill(
            ("late", "vm-late", "proj"),
            (october.0.0 + DAY, october.0.0 + 2 * DAY),
            4,
            true,
        );
    let aws = Told::default()
        .bill(
            ("a-1", "vm-1", "acct"),
            (midnight - HOUR, midnight),
            2,
            true,
        )
        .bill(("a-2", "vm-2", "acct"), (midnight, midnight), 3, true);
    // Each provider has a line of its own, and its own bill of the same day.
    let on_google = w.line;
    let on_aws = w.open_line(Place::whole_world(id("aws")));
    let empty = w.on(on_aws, |w| w.old_book(own.at.0, vec![]));
    let bills = o.statement(w.now + HOUR, [&google, &none, &none]);
    let others = o.statement(w.now + HOUR, [&none, &aws, &none]);
    w.now += 2 * HOUR;
    w.turn(&o, 4, (&own, &bills), &["send ten"]);
    w.on(on_aws, |w| {
        w.freeze();
        w.turn(&o, 2, (&empty, &others), &[]);
    });
    let in_utc = |label: &str| Zone::Utc.interval(label).unwrap();
    for (line, of, month, counts) in [
        (on_google, GOOGLE, october, (0, 10 + 4)),
        (on_google, GOOGLE, november, (10, 15)),
        (on_google, GOOGLE, december, (0, 0)),
        (on_aws, AWS, in_utc("2026-10"), (0, 2)),
        (on_aws, AWS, in_utc("2026-11"), (0, 3)),
    ] {
        assert_eq!(w.on(line, |w| w.used(of, month)), counts, "{of:?}");
    }
    assert_eq!(w.count(), (10, 25 + 4));
    assert_eq!(w.on(on_aws, World::count), (0, 5));
    let late = w
        .entries()
        .into_iter()
        .find(|e| e.reported == Some(4) && e.charged == 4)
        .unwrap();
    assert_eq!(
        (late.period.as_str(), late.from, late.until),
        ("2026-10", october.0, october.1)
    );
    assert!(late.at.0 > october.1.0, "it arrived in November");

    // 25 of 40 are used in November, 39 of 60 in the campaign: neither a wider window nor a new month gives it room.
    word(w.reserve(GOOGLE, "sixteen", 16), "gate.meter_no_room");
    w.reserve(GOOGLE, "fifteen", 15).unwrap();
    w.unsent("fifteen");
    w.window("google", november, 400);
    word(w.reserve(GOOGLE, "wide", 22), "gate.meter_no_room");
    w.now = december.0.0 + HOUR;
    w.window("google", december, 400);
    word(w.reserve(GOOGLE, "new month", 22), "gate.meter_no_room");
    w.reserve(GOOGLE, "the rest", 21).unwrap();

    // The line goes to another machine only once this one is out of the vault.
    let (line, view) = (w.line, w.g().store_snapshot());
    let (this, next) = (w.g().machine(), id("the next machine"));
    let moved = |in_the_vault: Id| {
        let machines = core_machine::MachinePart::one_machine(in_the_vault);
        let here = core_line::ThisMachine {
            machine: MachineId(in_the_vault),
            machines: &machines,
        };
        let basis = core_line::HandOnBasis::IssuerRemoved;
        core_line::move_issuer(&view, &here, &line, MachineId(next), basis)
    };
    moved(next).unwrap();
    word(moved(this), "line.issuer_not_in");
}

/// The host's calendar, what it takes as a signed document, and the one exception of a digest read.
#[test]
fn statements_and_readings() {
    let hours = |zone: Zone, label: &str| {
        zone.interval(label)
            .map(|(from, until)| (from.0 / HOUR % 24, (until.0 - from.0) / HOUR))
    };
    for (zone, label, wanted) in [
        (Zone::Pacific, "2026-10-31", Some((7, 24))),
        (Zone::Pacific, "2026-11-01", Some((7, 25))),
        (Zone::Pacific, "2026-11-02", Some((8, 24))),
        (Zone::Pacific, "2026-03-08", Some((8, 23))),
        (Zone::Pacific, "2026-03", Some((8, 31 * 24 - 1))),
        (Zone::Utc, "2028-02", Some((0, 29 * 24))),
        (Zone::Utc, "2026-13", None),
        (Zone::Utc, "2026-02-30", None),
        (Zone::Utc, "2026-1", None),
        (Zone::Utc, "2026-10-20-1", None),
    ] {
        assert_eq!(hours(zone, label), wanted, "{label}");
    }
    // A signed month in another provider's time is refused, not moved.
    let signed = campaign(id("owner"));
    assert_eq!(statement::periods(&signed, "google").unwrap().len(), 4);
    let changes: [fn(&mut policy::Limit); 3] = [
        |l| l.zone = "UTC".into(),
        |l| l.zone = "Europe/Paris".into(),
        |l| (l.windows[0].from, l.windows[0].until) = Zone::Utc.interval("2026-10").unwrap(),
    ];
    for change in changes {
        let mut signed = signed.clone();
        change(&mut signed.history[0].change.limits[0]);
        word(
            statement::periods(&signed, "google"),
            "host.book_wrong_window",
        );
    }
    // No document that is unsigned, signed by another key or for another use, or negative.
    let o = Outside::new();
    let part = |signed: &Signed| statement::part(&o.pinned(), "google", signed, &[]);
    let negative = Told::default().bill(("n-1", "vm-n", "proj"), (0, 1), -1, true);
    word(
        part(&o.document(GOOGLE, (0, 2), &negative)),
        "host.book_not_whole",
    );
    let mut altered = o.document(GOOGLE, (0, 2), &Told::default());
    part(&altered).unwrap();
    altered.document[10] ^= 1;
    word(part(&altered), "host.book_unsigned");
    word(
        part(&o.sign(&o.authority, PURPOSE_STATEMENT, altered.document)),
        "host.book_unsigned",
    );
    // The authority's proofs only go forward, and two of one epoch that differ shut the line.
    let (line, books) = (
        LineId(id("a line")),
        Books::new(o.keys.public(&o.authority).unwrap()),
    );
    let sealed = Sealed {
        head: id("a book"),
        ..World::new(&o, utc("2026-10-20")).old_book(1, vec![]).seal()
    };
    let proof =
        |epoch, writer: &str, until| o.proof(line, (epoch, Some(id(writer))), sealed, (0, until));
    word(
        books.accept(&o.sign(&o.writer, PURPOSE_FENCE, proof(2, "a", 5).document)),
        "host.book_unsigned",
    );
    books.accept(&proof(2, "a", 5)).unwrap();
    books.accept(&proof(2, "a", 9)).unwrap();
    for old in [proof(1, "a", 9), proof(2, "a", 5), proof(2, "b", 9)] {
        word(books.accept(&old), "host.book_old_proof");
    }
    use core_gate::switch::Authority as _;
    assert!(books.manages(&line) && books.fence(&line).is_none());

    // Each kind of stop is told as itself, in one order, to the orchestrator.
    use policy::Kind::{Authority, Pause};
    let used = |of: Of, held, spent| Usage {
        provider: of.0.into(),
        account: of.1.into(),
        held,
        spent,
    };
    let usage = [used(GOOGLE, 5, 10), used(AWS, 0, 3)];
    let missing = |found, provider: &str| Difference {
        provider: provider.into(),
        account: String::new(),
        what: "statement".into(),
        found,
        here: None,
        there: None,
    };
    let agrees = Readback {
        frontier: None,
        differences: vec![],
    };
    let differs = Readback {
        frontier: None,
        differences: vec![
            missing(Finding::Incomplete, "aws"),
            missing(Finding::SecondWriter, "modal"),
        ],
    };
    let reading = |of: Of, period: &str, kind, cap, usage: Option<&[Usage]>, compared| {
        statement::reading(
            &Restricted {
                provider: of.0,
                account: of.1,
                period,
                id: line,
                kind,
                cap,
            },
            usage,
            Some(compared),
        )
    };
    let healthy = || reading(GOOGLE, "2026-11", Authority, 15, Some(&usage), &agrees);
    assert_eq!(statement::digest(Moment(1), [healthy()]), None);
    let told = [
        reading(MODAL, "2026-11", Authority, 9, Some(&usage), &differs),
        reading(GOOGLE, "2026-12", Authority, 9, None, &agrees),
        reading(GOOGLE, "2026-11", Pause, 15, Some(&usage), &agrees),
        healthy(),
        reading(AWS, "2026-11", Authority, 9, Some(&usage), &differs),
        reading(GOOGLE, "2026-10", Authority, 13, Some(&usage), &agrees),
    ];
    let one = statement::digest(Moment(1), told).unwrap();
    let order: Vec<_> = one
        .readings
        .iter()
        .map(|r| (&*r.provider, &*r.period))
        .collect();
    assert_eq!(
        order,
        [
            ("aws", "2026-11"),
            ("google", "2026-10"),
            ("google", "2026-11"),
            ("google", "2026-12"),
            ("modal", "2026-11")
        ]
    );
    let stops: Vec<Stop> = one.readings.into_iter().map(|r| r.stop.unwrap()).collect();
    assert!(matches!(&stops[0], Stop::Partial { known: 3, missing } if missing.len() == 1));
    assert_eq!(
        stops[1..3],
        [
            Stop::Measured { used: 15, cap: 13 },
            Stop::Paused { used: 15, cap: 15 }
        ]
    );
    assert!(
        stops[3..]
            .iter()
            .all(|stop| matches!(stop, Stop::Unknown { .. }))
    );
}

/// A restored copy issues nothing until the book is proved its own; then it alone does, and hands the book back whole.
#[test]
fn restore_and_reverse() {
    let o = Outside::new();
    let t0 = utc("2026-10-20");
    let mut a = World::new(&o, t0);
    let before_the_switch = a.backup();
    let none = Told::default();
    a.freeze();
    a.now = t0 + 2 * HOUR;
    let empty = a.old_book(t0 + HOUR, vec![]);
    a.turn(
        &o,
        2,
        (&empty, &o.statement(t0 + 2 * HOUR, [&none, &none, &none])),
        &[],
    );
    a.cap(100);
    // Sent and not answered; ended by measure; two that are written and have not left; and one only reserved.
    a.start(GOOGLE, "send n2", 20);
    a.tick();
    assert_eq!(a.wire.sent("send n2"), 1);
    a.start(GOOGLE, "n3", 10);
    let (start, empty_at) = (a.now, a.now + 7000);
    a.now += 10_000;
    a.finish(
        "n3",
        End::Measured {
            evidence: id("n3 measured"),
            start: Moment(start),
            empty: Moment(empty_at),
        },
    )
    .unwrap();
    a.start(GOOGLE, "send n1", 6);
    a.start(GOOGLE, "send n5", 3);
    let (req, quote, t) = a.order(GOOGLE, "send n7", 2);
    let n7 = a.g().reserve_metered(&req, &quote, t).unwrap();
    assert_eq!(a.count(), (31, 7));

    // A backup now: its rows say that the book is open here. The first copy knows no book.
    let mut b = a.restored(a.backup(), 1000);
    let mut c = a.restored(before_the_switch, 2000);
    assert_ne!(b.g().book_writer(), a.g().book_writer());
    word(b.reserve(GOOGLE, "n6", 1), "gate.book_frozen");
    word(c.reserve(GOOGLE, "n6", 1), "gate.book_frozen");
    b.tick();
    b.tick();
    assert_eq!(
        b.wire.sent("send"),
        0,
        "a restored copy sends nothing it has written"
    );
    assert!(
        *b.wire.asked.lock().unwrap() > 0,
        "and asks about what had left"
    );

    // The first writer goes on after the backup, then freezes: it sends nothing either.
    a.start(GOOGLE, "send n4", 30);
    a.wire.sent.lock().unwrap().clear();
    a.unsent("send n5");
    assert_eq!(a.count(), (20 + 6 + 2 + 30, 7));
    a.freeze();
    word(a.reserve(GOOGLE, "n8", 1), "gate.book_frozen");
    a.tick();
    assert_eq!(a.wire.sent("send"), 0);
    // Its last book: n1 never left, n4 is taken as gone out, n2 ran as a machine the bill names.
    let mut last = a.export(&[("send n2", "vm-2"), ("n3", "vm-3"), ("send n4", "vm-4")]);
    last.bookings
        .iter_mut()
        .filter(|b| b.effect == id("send n4"))
        .for_each(|b| b.state = State::Sent);
    let last = last.sealed();
    let hour = a.now;
    let google = Told::default()
        .bill(("i-2", "vm-2", "proj"), (t0 + 2 * HOUR, hour), 17, false)
        .bill(("fee-2", "vm-2", "proj"), (hour, hour), 2, true)
        .bill(("i-3", "vm-3", "proj"), (start, empty_at), 7, true)
        .bill(("i-p", "vm-p", "proj"), (hour - 1000, hour), 5, true)
        .runs(("vm-4", "proj"), hour - 1000, 1, None);
    let bills = o.statement(hour + HOUR, [&google, &none, &none]);
    b.now = hour + 2 * HOUR;
    // The backup alone does not agree. Brought in, it does: n4 as real exposure, n2 closed once by its bill with the
    // fee, the use nobody booked as the Owner's, and the returned hold given back.
    b.freeze();
    let short = b.compare(&last, &bills);
    assert!(
        short.frontier.is_none()
            && short
                .differences
                .iter()
                .any(|d| d.found == Finding::Missing)
    );
    b.fenced(&o, 4, None, last.seal());
    b.import(&last, &bills).unwrap();
    assert_eq!(b.count(), (6 + 2 + 30, 7 + 19 + 5));
    let read = b.compare(&last, &bills);
    assert_eq!(read.differences, vec![]);
    let (frontier, me) = (read.frontier.unwrap(), b.g().book_writer());
    b.books
        .accept(&o.proof(
            b.line,
            (5, Some(me)),
            last.seal(),
            (b.now, b.now + 2 * HOUR),
        ))
        .unwrap();
    word(
        b.open(&frontier, &["send n1", "send n4"]),
        "gate.book_not_adoptable",
    );
    b.open(&frontier, &["send n1"]).unwrap();
    // The same proof is no proof for the first writer or for the older copy: n1 leaves once.
    word(a.open(&frontier, &["send n1"]), "gate.book_unproved");
    word(c.reserve(GOOGLE, "n6", 1), "gate.book_frozen");
    b.tick();
    a.tick();
    b.tick();
    assert_eq!(
        (
            a.wire.sent("send n1"),
            b.wire.sent("send n1"),
            b.wire.sent("send")
        ),
        (0, 1, 1)
    );
    // What was open and is not adopted does not go on; it is drained by proof, and its room returns.
    let t = b.t();
    let presented = b.g().present_signing_key(req.call, t).unwrap();
    let muted = b
        .g()
        .call_metered(CallReq { presented, ..req }, &quote, &n7, t);
    assert!(
        matches!(muted, CallAnswer::Refused { refusal, .. } if refusal.word.as_str() == "gate.book_muted")
    );
    b.unsent("send n7");
    let left = 100 - (6 + 30) - (7 + 19 + 5);
    word(
        b.reserve(GOOGLE, "too much", left + 1),
        "gate.meter_no_room",
    );
    b.reserve(GOOGLE, "all that is left", left).unwrap();
    b.unsent("all that is left");
    // A proof ends by itself, also where nobody can be asked.
    b.now += 3 * HOUR;
    word(b.reserve(GOOGLE, "n9", 1), "gate.book_unproved");

    // The way back: freeze, export with what is unresolved, compare, and only then one writer.
    b.fenced(&o, 5, Some(me), last.seal());
    b.freeze();
    let export = b.export(&[("send n1", "vm-1"), ("send n2", "vm-2"), ("n3", "vm-3")]);
    let state = |name: &str| {
        export
            .bookings
            .iter()
            .find(|b| b.effect == id(name))
            .map(|b| (b.state, b.reserved))
    };
    assert_eq!(
        (state("send n1"), state("send n4")),
        (Some((State::Sent, 6)), Some((State::Sent, 30)))
    );
    assert_eq!(state("send n2"), Some((State::Ended { spent: 19 }, 20)));
    let theirs = |keep: &dyn Fn(&Booking) -> bool| {
        let mut book = CutProof {
            epoch: 0,
            ..export.clone()
        };
        book.bookings.retain(keep);
        book.bookings.iter_mut().for_each(|b| b.hold = None);
        book.sealed()
    };
    b.fenced(&o, export.epoch + 1, None, export.seal());
    let t = b.t();
    word(
        b.g()
            .hand_back_book(&export, &theirs(&|b| b.effect != id("send n1")), t),
        "gate.book_differs",
    );
    b.g()
        .hand_back_book(&export, &theirs(&|_| true), t)
        .unwrap();
    word(
        b.g().hand_back_book(&export, &theirs(&|_| true), t),
        "line.book_not_frozen",
    );
    b.fenced(
        &o,
        export.epoch + 2,
        Some(id("the old writer")),
        export.seal(),
    );
    word(b.reserve(GOOGLE, "n11", 1), "gate.book_frozen");
}

// --- A book that goes round --------------------------------------------------------------------------

impl World {
    /// Opens the line from the old writer's last book and the bills of that time.
    fn begun(&mut self, o: &Outside, bookings: Vec<Booking>, told: [&Told; 3]) {
        self.freeze();
        let seal = self.now + 2 * HOUR;
        self.now += 4 * HOUR;
        let book = self.old_book(seal, bookings);
        self.reopened(o, &book, told);
    }
    fn last_book(&mut self, ran: &[(&str, &str)]) -> CutProof {
        self.freeze();
        self.export(ran)
    }
    /// Opens a frozen line from a last book and what the providers say by then.
    fn reopened(&mut self, o: &Outside, last: &CutProof, told: [&Told; 3]) {
        let bills = o.statement(self.now + HOUR, told);
        self.now += 2 * HOUR;
        self.turn(o, last.epoch + 1, (last, &bills), &[]);
    }
    /// Paid work of the line that no quote of a provider meters, and the hold it takes.
    fn ordinary(&mut self, name: &str, amount: u64) -> HoldId {
        let (req, _, t) = self.order(GOOGLE, name, amount);
        let hold = HeldFor::Act(req.call.0).hold_id();
        done(self.g().call(req, t), &BUY);
        hold
    }
    /// Asks from the call of this number on what was asked before: they are the same acts.
    fn again<T>(&mut self, call: u32, ask: impl FnOnce(&mut World) -> T) -> T {
        let calls = std::mem::replace(&mut self.calls, call - 1);
        let out = ask(self);
        self.calls = calls;
        out
    }
    fn row(&mut self, hold: HoldId) -> HoldRow {
        core_line::read_hold_row(&self.g().store_snapshot(), &hold).unwrap()
    }
    fn writes_off(&mut self, hold: HoldId) {
        let args = WriteOffArgs { hold, bound: 0 };
        self.host(WRITE_OFF.as_str(), encode(&args));
    }
    /// Reserves in the generation that the line is in by now.
    fn goes_on(&mut self, name: &str, amount: u64) -> Result<Admission, Refusal> {
        let (line, view) = (self.line, self.g().store_snapshot());
        let (req, mut quote, t) = self.order(GOOGLE, name, amount);
        quote.request.generation = core_line::read_line(&view, &line).unwrap().generation;
        self.g().reserve_metered(&req, &quote, t)
    }
    /// The amount and the charge of every row of the line that holds or cost anything.
    fn rows(&mut self) -> Vec<(u64, u64)> {
        let (line, view) = (self.line, self.g().store_snapshot());
        let rows = view.scan(&core_line::TABLE_HOLD, b"");
        let rows = rows
            .iter()
            .filter_map(|(_, row)| core_line::hold_row_of(row));
        let mut rows: Vec<_> = rows
            .filter(|r| r.line == line)
            .filter(|r| r.stage == HoldStage::Held || r.charged > 0)
            .map(|r| (r.amount, r.charged))
            .collect();
        rows.sort_unstable();
        rows
    }
    fn lease(&mut self, effect: Id) -> core_gate::meter::Lease {
        let t = self.t();
        let read = self.g().read_metered(effect, t).unwrap();
        read.unwrap().admission.lease
    }
    /// The one receipt that charged more for an operation than was reserved.
    fn corrected(&mut self, name: &str) -> SpendEntry {
        let over = |e: &SpendEntry| e.effect == id(name) && e.transition == Transition::Adjusted;
        let mut more = self.entries().into_iter().filter(over);
        let one = more.next().unwrap();
        assert!(more.next().is_none(), "{name} was corrected twice");
        one
    }
    /// The Owner's own word about it: its account goes on.
    fn looked_at(&mut self, name: &str) {
        let resolve = Reconciliation::Resolve {
            adjustment: self.corrected(name).receipt,
            evidence: id(&format!("the owner looked at {name}")),
        };
        let (lease, t) = (self.lease(id(name)), self.t());
        self.g().reconcile_metered(&lease, &resolve, t).unwrap();
    }
}

/// The same Owner on every machine of a test.
struct SameOwner;

impl FreshSource for SameOwner {
    fn draw(&self, usage: &[u8]) -> [u8; 32] {
        match usage {
            b"first person" => [1; 32],
            _ => SecretFresh.draw(usage),
        }
    }
}

/// As [`World::new`], for a line that can go to another machine of its Owner.
fn owned(o: &Outside, now: u64) -> World {
    let machine = Machine::new();
    let args = OpenArgs {
        store: StoreAt::Folder(machine.data()),
        keystore: Keystore::open(&machine.keys()).unwrap(),
        compiled: vec![declaration()],
        bodies: vec![Arc::new(Body)],
        ports: Ports::default(),
        start: Start::OwnersKey,
        first_person: "Anne".into(),
        times: Times {
            authority: Moment(now),
            recording: Moment(now),
        },
    };
    drop(args.fresh(Arc::new(SameOwner)).open().unwrap());
    let books = Arc::new(Books::new(o.keys.public(&o.authority).unwrap()));
    let mut w = World::opened(machine, books, LineId(id("none yet")), now, 0, vec![]);
    w.host("pack.install", declaration().encode());
    w.tick();
    w.line = w.open_line(home());
    w.keep_policy(1000);
    w
}

/// The same folder opened again, as after a crash: every row is there, and nothing is cleared.
fn restarted(w: World) -> World {
    let World { machine, h, .. } = w;
    drop(h);
    World::opened(machine, w.books, w.line, w.now, w.calls, w.limits)
}

/// The line on another machine of the same Owner, once the first one is gone. All that travels came
/// along; the first issuer's own record of its operations did not.
fn moved(o: &Outside, mut w: World) -> World {
    let mut next = owned(o, w.now - HOUR);
    let to = MachineId(next.g().machine());
    assert_ne!(to.0, w.g().machine());
    let World { machine, h, .. } = next;
    drop(h);
    let from = w.g().store_snapshot();
    let tables = [
        core_line::TABLE_LINE,
        core_line::TABLE_COUNT,
        core_line::TABLE_HOLD,
        core_line::TABLE_BOOK,
        core_line::TABLE_CUT,
        Name::new("gate.budget"),
        core_setting::TABLE_VALUE,
    ];
    let mut ops = vec![];
    for table in &tables {
        let put = |(key, row)| core_store::Op::Put {
            key: RowKey::new(table.clone(), key),
            row,
        };
        ops.extend(from.scan(table, b"").into_iter().map(put));
    }
    let mut keystore = Keystore::open(&machine.keys()).unwrap();
    let (_, key) = keystore.file_key_for_folder(&machine.data()).unwrap();
    let store = core_store::Store::open(&machine.data(), Arc::new(key), FORMAT_STAMP);
    let (store, mut handle) = store.unwrap();
    let expects = vec![];
    handle.apply(core_store::Change { expects, ops }).unwrap();
    let machines = core_machine::MachinePart::one_machine(to.0);
    let here = ThisMachine {
        machine: to,
        machines: &machines,
    };
    let taken = HandOnBasis::IssuerRemoved;
    let batch = core_line::move_issuer(&store.snapshot(), &here, &w.line, to, taken).unwrap();
    let stamp = core_store::Stamp {
        machine: to.0,
        who: to.0,
        when: Moment(w.now),
        basis: id("the machine before it was removed"),
    };
    let change = core_store::Change::from_batch(batch, &stamp);
    handle.apply(change).unwrap();
    drop((store, handle, keystore));

    let calls = w.calls + 1000;
    let mut next = World::opened(machine, w.books, w.line, w.now, calls, vec![]);
    next.keep_policy(1000);
    next
}

/// Use that its provider bills at nothing comes in as paid, and every later book tells it: after a
/// restart, in a copy from before it, and on the next issuer. A booking of nothing that is open, or
/// that cost something, stays corrupt.
#[test]
fn a_free_resource_goes_round() {
    let o = Outside::new();
    let (t0, none) = (utc("2026-10-20"), Told::default());
    let ran = (t0, t0 + HOUR);
    let google = Told::default()
        .bill(("f-1", "vm-free", "proj"), ran, 0, true)
        .bill(("p-1", "vm-paid", "proj"), ran, 5, true);
    let told = [&google, &none, &none];
    let mut a = owned(&o, t0);
    let before = a.backup();
    a.begun(&o, vec![], told);
    assert_eq!(a.count(), (0, 5));
    let free = |last: &CutProof| {
        let of = |b: &Booking| b.resources == ["vm-free"];
        last.bookings.iter().position(of).unwrap()
    };
    let last = a.last_book(&[]);
    let booking = &last.bookings[free(&last)];
    let has = (booking.outside, booking.reserved, booking.state);
    assert_eq!(has, (true, 0, State::Ended { spent: 0 }));

    let mut a = restarted(a);
    a.reopened(&o, &last, told);
    assert_eq!(a.count(), (0, 5));
    let last = a.last_book(&[]);
    let mut b = a.restored(before, 2000);
    b.freeze();
    b.reopened(&o, &last, told);
    assert_eq!(b.count(), (0, 5));
    let last = b.last_book(&[]);
    let mut c = moved(&o, b);
    c.reopened(&o, &last, told);
    assert_eq!(c.count(), (0, 5));

    let (bills, spend) = (o.statement(c.now, told), c.spend());
    assert_eq!(readback(&last, &bills, &spend).differences, vec![]);
    for state in [State::Reserved, State::Sent, State::Ended { spent: 1 }] {
        let mut wrong = last.clone();
        wrong.bookings[free(&last)].state = state;
        let read = readback(&wrong.sealed(), &bills, &spend);
        assert!(read.frontier.is_none(), "{state:?}");
        let found = read.differences.iter().any(|d| d.found == Finding::Corrupt);
        assert!(found, "{state:?}: {:?}", read.differences);
    }
    c.goes_on("the line goes on", 3).unwrap();
}

/// Reserved at 10 and billed at 14, and a cut brought it in. The next issuer finds the hold and the
/// charge over it on the line and joins them by the bill's own event; so does the one after it, and
/// one that takes the first cut again because no issuer opened a book from it.
#[test]
fn an_excess_a_cut_brought_in_is_charged_once() {
    let o = Outside::new();
    let (t0, none) = (utc("2026-10-20"), Told::default());
    let modal = Told::default().bill(("e-1", "vm-over", "team"), (t0, t0 + HOUR), 14, true);
    let told = [&none, &none, &modal];
    let mut w = owned(&o, t0);
    let over = booked("over", MODAL, t0, 10, State::Ended { spent: 10 });
    w.begun(&o, vec![over.clone()], told);
    let exact = |w: &mut World| {
        assert_eq!(w.count(), (0, 14));
        assert_eq!(w.rows(), vec![(4, 4), (10, 10)]);
        let more = w.corrected("over");
        let event = core_line::EventId::at("modal.billing", "e-1");
        let has = (more.charged, more.reported, more.evidence);
        assert_eq!(has, (4, Some(14), Some(event.0)));
    };
    exact(&mut w);
    for _ in 0..2 {
        let last = w.last_book(&[]);
        let has = (last.bookings[0].reserved, last.bookings[0].state);
        assert_eq!(
            (last.bookings.len(), has),
            (1, (10, State::Ended { spent: 14 }))
        );
        w = moved(&o, w);
        w.reopened(&o, &last, told);
        exact(&mut w);
        let last = w.last_book(&[]);
        w = restarted(w);
        w.reopened(&o, &last, told);
        exact(&mut w);
    }

    let mut w = owned(&o, t0);
    w.freeze();
    w.now += 4 * HOUR;
    let first = w.old_book(t0 + 2 * HOUR, vec![over]);
    let bills = o.statement(t0 + 3 * HOUR, told);
    w.fenced(&o, 2, None, first.seal());
    w.import(&first, &bills).unwrap();
    exact(&mut w);
    let mut w = moved(&o, w);
    w.turn(&o, 3, (&first, &bills), &[]);
    exact(&mut w);
}

/// Reserved at 10 and reported at 14 by the first issuer, under evidence no bill names. The next
/// issuer joins the charge by the cost the book tells, and it is that very report from there on.
#[test]
fn an_excess_the_issuer_reported_is_charged_once() {
    let o = Outside::new();
    let (t0, none) = (utc("2026-10-20"), Told::default());
    let mut w = owned(&o, t0);
    w.begun(&o, vec![], [&none, &none, &none]);
    let one = w.start(GOOGLE, "n1", 10);
    let report = Reconciliation::Excess {
        evidence: id("the invoice of n1"),
        reported: 14,
    };
    let t = w.t();
    w.g().reconcile_metered(&one.lease, &report, t).unwrap();
    let exact = |w: &mut World| {
        assert_eq!(w.count(), (0, 14));
        assert_eq!(w.rows(), vec![(4, 4), (10, 10)]);
        let more = w.corrected("n1");
        let has = (more.charged, more.reported, more.evidence);
        assert_eq!(has, (4, Some(14), Some(id("the invoice of n1"))));
        more.receipt
    };
    exact(&mut w);

    let google = Told::default().bill(("g-1", "vm-n1", "proj"), (t0, t0 + HOUR), 14, true);
    let told = [&google, &none, &none];
    let last = w.last_book(&[("n1", "vm-n1")]);
    w = moved(&o, w);
    w.reopened(&o, &last, told);
    let more = exact(&mut w);
    // The report again is the one the line has, and the Owner is still to look at it.
    let (lease, t) = (w.lease(id("n1")), w.t());
    let again = w.g().reconcile_metered(&lease, &report, t).unwrap();
    assert_eq!(again.id, more);
    exact(&mut w);
    word(w.goes_on("too soon", 1), "gate.meter_no_room");
    w.looked_at("n1");
    w.goes_on("after it", 1).unwrap();
    w.unsent("after it");

    let last = w.last_book(&[]);
    w = restarted(w);
    w.reopened(&o, &last, told);
    exact(&mut w);
    let last = w.last_book(&[]);
    w = moved(&o, w);
    w.reopened(&o, &last, told);
    exact(&mut w);
}

/// Two operations cost the same over their reservations, and that same amount was paid by hand. Each
/// charge goes where it belongs. A book that keeps quiet about one, or that does not say which holds
/// its operations stand on, brings nothing in: it would be charged a second time.
#[test]
fn charges_that_are_alike_are_not_mixed_up() {
    let o = Outside::new();
    let (t0, none) = (utc("2026-10-20"), Told::default());
    let mut w = owned(&o, t0);
    w.begun(&o, vec![], [&none, &none, &none]);
    let both = [w.start(GOOGLE, "n1", 10), w.start(GOOGLE, "n2", 10)];
    w.ordinary("by hand", 4);
    for (one, evidence) in both.iter().zip(["invoice 1", "invoice 2"]) {
        let report = Reconciliation::Excess {
            evidence: id(evidence),
            reported: 14,
        };
        let t = w.t();
        w.g().reconcile_metered(&one.lease, &report, t).unwrap();
    }
    let rows = vec![(4, 4), (4, 4), (4, 4), (10, 10), (10, 10)];
    assert_eq!((w.count(), w.rows()), ((0, 32), rows.clone()));
    let last = w.last_book(&[("n1", "vm-n1"), ("n2", "vm-n2")]);
    let mut w = moved(&o, w);

    let ran = (t0, t0 + HOUR);
    let google = Told::default()
        .bill(("g-1", "vm-n1", "proj"), ran, 14, true)
        .bill(("g-2", "vm-n2", "proj"), ran, 14, true);
    let bills = o.statement(w.now + HOUR, [&google, &none, &none]);
    w.now += 2 * HOUR;
    let (mut quiet, mut blind) = (last.clone(), last.clone());
    for booking in quiet.bookings.iter_mut().filter(|b| b.reserved == 10) {
        booking.state = State::Ended { spent: 10 };
    }
    for booking in &mut blind.bookings {
        booking.hold = None;
    }
    for (turn, short) in [(1, quiet.sealed()), (2, blind.sealed())] {
        w.fenced(&o, last.epoch + turn, None, short.seal());
        word(w.import(&short, &bills), "gate.book_differs");
        assert_eq!((w.count(), w.rows()), ((0, 32), rows.clone()));
    }

    w.turn(&o, last.epoch + 3, (&last, &bills), &[]);
    assert_eq!((w.count(), w.rows()), ((0, 32), rows));
    assert_eq!(w.corrected("n1").evidence, Some(id("invoice 1")));
    assert_eq!(w.corrected("n2").evidence, Some(id("invoice 2")));
}

/// The hold of work that no quote meters, and what was paid by hand, are in the last book beside the
/// metered operations. No writer takes the book over without them, and after a restart and on the
/// next issuer the line opens with the count it had.
#[test]
fn ordinary_holds_are_told_and_never_dropped() {
    let o = Outside::new();
    let (t0, none) = (utc("2026-10-20"), Told::default());
    let told = [&none, &none, &none];
    let mut w = owned(&o, t0);
    w.begun(&o, vec![], told);
    let sent = w.ordinary("send one", 5);
    w.tick();
    assert_eq!(w.wire.sent("send one"), 1);
    let written = w.ordinary("send two", 7);
    let paid = w.ordinary("at once", 3);
    w.start(GOOGLE, "send metered", 6);
    let out = (5 + 7 + 6, 3);
    let rows = vec![(3, 3), (5, 0), (6, 0), (7, 0)];
    assert_eq!((w.count(), w.rows()), (out, rows.clone()));

    let last = w.last_book(&[]);
    let of = |hold: HoldId| {
        let one = last.bookings.iter().find(|b| b.hold == Some(hold));
        one.map(|b| (b.reserved, b.state)).unwrap()
    };
    assert_eq!(of(sent), (5, State::Sent));
    assert_eq!(of(written), (7, State::Sent));
    assert_eq!(of(paid), (3, State::Ended { spent: 3 }));

    // Neither their book nor this one's export may leave one out.
    w.fenced(&o, last.epoch + 1, None, last.seal());
    for hold in [sent, written, paid] {
        let mut short = last.clone();
        short.bookings.retain(|b| b.hold != Some(hold));
        let short = short.sealed();
        let t = w.t();
        word(w.g().hand_back_book(&last, &short, t), "gate.book_differs");
        word(w.g().hand_back_book(&short, &short, t), "gate.book_differs");
    }

    let mut w = restarted(w);
    let bills = o.statement(w.now + HOUR, told);
    w.now += 2 * HOUR;
    w.turn(&o, last.epoch + 2, (&last, &bills), &[]);
    assert_eq!((w.count(), w.rows()), (out, rows.clone()));
    w.tick();
    assert_eq!(w.wire.sent("send"), 0, "what was open is drained, not sent");

    let last = w.last_book(&[]);
    let mut w = moved(&o, w);
    // A line whose other book has the same amounts on other holds is not the one that was told.
    let mut other = owned(&o, t0);
    assert_eq!(other.line, w.line);
    other.calls = 700;
    other.begun(&o, vec![], told);
    for amount in [5, 6, 7] {
        other.ordinary("send other", amount);
    }
    other.ordinary("at once", 3);
    let other = other.last_book(&[]);
    let bills = o.statement(w.now + HOUR, told);
    w.now += 2 * HOUR;
    let read = w.compare(&other, &bills);
    assert_eq!(read.differences, vec![]);
    let me = w.g().book_writer();
    w.fenced(&o, last.epoch + 1, Some(me), other.seal());
    word(w.open(&read.frontier.unwrap(), &[]), "gate.book_differs");

    w.turn(&o, last.epoch + 2, (&last, &bills), &[]);
    assert_eq!((w.count(), w.rows()), (out, rows));
    let last = w.last_book(&[]);
    w.fenced(&o, last.epoch + 1, None, last.seal());
    let t = w.t();
    w.g().hand_back_book(&last, &last, t).unwrap();
}

/// A copy takes ordinary work as the last book has it, on the very hold of its act and at its take:
/// ended at its cost, given back, or held for as long as nobody ends it. The same act asked again
/// there holds and sends nothing more, and the line goes on. What the Owner ends by hand is in the
/// next book, and another copy tells it alike.
#[test]
fn a_copy_takes_ordinary_holds_as_told() {
    let o = Outside::new();
    let (t0, none) = (utc("2026-10-20"), Told::default());
    let told = [&none, &none, &none];
    let mut a = owned(&o, t0);
    let (before, earlier) = (a.backup(), a.backup());
    a.begun(&o, vec![], told);
    let first = a.calls + 1;
    let (one, two) = (a.ordinary("send one", 5), a.ordinary("send two", 7));
    // Refused at first, this one gives its hold back. After the backup it is asked again, and holds again.
    let (req, _, t) = a.order(GOOGLE, "send afterwards", 2);
    assert_eq!(proofs_host::refused(a.g().call(req, t)).word, TOO_EARLY);
    let backup = a.backup();
    a.ordinary("at once", 3);
    let twice = a.again(first + 2, |a| a.ordinary("send afterwards", 2));
    assert_eq!(a.row(twice).take, 1);
    let last = a.last_book(&[]);
    let bills = o.statement(a.now + HOUR, told);
    a.now += 2 * HOUR;

    // After the backup the first one cost 2 and the second never left.
    let mut later = last.clone();
    for booking in &mut later.bookings {
        match booking.hold {
            Some(hold) if hold == one => booking.state = State::Ended { spent: 2 },
            Some(hold) if hold == two => booking.state = State::Returned,
            _ => {}
        }
    }
    let later = later.sealed();
    let mut b = a.restored(backup, 1000);
    b.freeze();
    b.turn(&o, last.epoch + 1, (&later, &bills), &[]);
    let rows = vec![(2, 0), (3, 3), (5, 2)];
    assert_eq!((b.count(), b.rows()), ((2, 5), rows));
    assert_eq!(b.row(twice).take, 1);
    b.tick();
    assert_eq!(b.wire.sent("send"), 0);

    let mut c = a.restored(before, 2000);
    c.freeze();
    c.turn(&o, last.epoch + 3, (&last, &bills), &[]);
    let rows = vec![(2, 0), (3, 3), (5, 0), (7, 0)];
    assert_eq!((c.count(), c.rows()), ((14, 3), rows.clone()));
    assert_eq!(c.row(twice).take, 1);
    let again = c.again(first, |c| {
        [c.ordinary("send one", 5), c.ordinary("send two", 7)]
    });
    assert_eq!(again, [one, two]);
    c.tick();
    assert_eq!(c.wire.sent("send"), 0);
    assert_eq!((c.count(), c.rows()), ((14, 3), rows));
    c.goes_on("the line goes on", 1).unwrap();
    c.unsent("the line goes on");

    let why = NotHappened::SurelyNotSent;
    let back = GiveBackArgs { hold: one, why };
    c.host(GIVE_BACK.as_str(), encode(&back));
    c.writes_off(two);
    assert_eq!(c.count(), (2, 3));
    let own = c.last_book(&[]);
    let bills = o.statement(c.now + HOUR, told);
    c.now += 2 * HOUR;
    let mut d = c.restored(earlier, 3000);
    d.freeze();
    d.fenced(&o, own.epoch + 1, None, own.seal());
    d.import(&own, &bills).unwrap();
    assert_eq!((d.count(), d.rows()), ((2, 3), vec![(2, 0), (3, 3)]));
    let theirs = d.last_book(&[]);
    c.now = d.now;
    let t = c.t();
    c.g().hand_back_book(&own, &theirs, t).unwrap();
}

/// What a line of the test carries: where it came from, and what it cost or holds.
#[derive(Clone, Copy, Debug)]
enum Carried {
    /// In the old book, reserved at 3 and billed at this.
    Booked(u64),
    /// Only on a bill.
    Billed(u64),
    /// Metered here, reserved at 3, and reported at this.
    Metered(u64),
    /// Paid at once with no quote.
    Paid(u64),
    /// Sent with no quote, and without an answer.
    Waiting(u64),
    /// The same, and the Owner wrote it off.
    WrittenOff(u64),
}

fn carried() -> impl proptest::strategy::Strategy<Value = Vec<Carried>> {
    use Carried::*;
    use proptest::prelude::*;
    let one = prop_oneof![
        (0..7u64).prop_map(Booked),
        (0..7u64).prop_map(Billed),
        (0..7u64).prop_map(Metered),
        (1..5u64).prop_map(Paid),
        (1..5u64).prop_map(Waiting),
        (1..5u64).prop_map(WrittenOff),
    ];
    proptest::collection::vec(one, 1..7)
}

proptest::proptest! {
    #![proptest_config(proptest::prelude::ProptestConfig {
        cases: 5,
        max_shrink_iters: 32,
        failure_persistence: None,
        ..Default::default()
    })]
    /// Whatever a line carries, and whichever way its book goes, the book adds up to the count and
    /// opens with that very count: nothing is left out, and nothing is charged a second time. A copy
    /// from before all of it goes on from there, and its own book is the one that was handed over.
    /// The amounts are small, so that charges of one amount meet.
    #[test]
    fn a_book_goes_round_with_its_count(
        carried in carried(),
        moves in proptest::collection::vec(proptest::prelude::any::<bool>(), 1..4),
    ) {
        round(&carried, &moves);
    }
}

fn round(carried: &[Carried], moves: &[bool]) {
    let o = Outside::new();
    let t0 = utc("2026-10-20");
    let ran = (t0, t0 + HOUR);
    let name = |n: usize| format!("n{n}");
    let vm = |n: usize| format!("vm-n{n}");
    let (mut bookings, mut resources) = (vec![], vec![]);
    let (mut first, mut all, none) = (Told::default(), Told::default(), Told::default());
    let (mut held, mut spent) = (0, 0);
    for (n, one) in carried.iter().enumerate() {
        match *one {
            Carried::Booked(cost) | Carried::Billed(cost) | Carried::Metered(cost) => {
                let (event, vm) = (format!("e-{n}"), vm(n));
                let bill = |told: Told| told.bill((&event, &vm, "proj"), ran, cost as i64, true);
                all = bill(all);
                match one {
                    Carried::Metered(_) => resources.push((name(n), vm.clone())),
                    _ => first = bill(first),
                }
                if let Carried::Booked(_) = one {
                    let state = State::Ended { spent: cost.min(3) };
                    bookings.push(booked(&name(n), GOOGLE, t0, 3, state));
                }
                spent += cost;
            }
            Carried::Paid(amount) => spent += amount,
            Carried::Waiting(amount) => held += amount,
            Carried::WrittenOff(_) => {}
        }
    }
    let mut w = owned(&o, t0);
    let before = w.backup();
    w.begun(&o, bookings, [&first, &none, &none]);
    for (n, one) in carried.iter().enumerate() {
        if let Carried::Booked(4..) = one {
            w.looked_at(&name(n));
        }
    }
    let (mut open, mut ordinary) = (vec![], vec![]);
    for (n, one) in carried.iter().enumerate() {
        match *one {
            Carried::Metered(cost) => open.push((n, cost, w.start(GOOGLE, &name(n), 3).lease)),
            Carried::Paid(amount) => ordinary.push(w.ordinary(&name(n), amount)),
            Carried::Waiting(amount) => ordinary.push(w.ordinary(&format!("send {n}"), amount)),
            Carried::WrittenOff(amount) => {
                let hold = w.ordinary(&format!("send {n}"), amount);
                w.writes_off(hold);
                ordinary.push(hold);
            }
            Carried::Booked(_) | Carried::Billed(_) => {}
        }
    }
    for (n, cost, lease) in open {
        let (evidence, t) = (id(&format!("report {n}")), w.t());
        if cost > 3 {
            let reported = cost;
            let report = Reconciliation::Excess { evidence, reported };
            w.g().reconcile_metered(&lease, &report, t).unwrap();
        } else {
            let amount = cost;
            let end = End::Invoiced { evidence, amount };
            w.g().finish_metered(&lease, &end, t).unwrap();
        }
    }
    let out = ((held, spent), w.rows());
    assert_eq!(w.count(), out.0);

    let ran: Vec<_> = resources.iter().map(|(n, vm)| (&**n, &**vm)).collect();
    let told = [&all, &none, &none];
    let mut last = w.last_book(&ran);
    for to_the_next in moves {
        w = if *to_the_next {
            moved(&o, w)
        } else {
            restarted(w)
        };
        let bills = o.statement(w.now + HOUR, told);
        w.now += 2 * HOUR;
        // A book that does not say which holds it stands on is taken in or not, and adds nothing.
        let mut blind = last.clone();
        for booking in &mut blind.bookings {
            booking.hold = None;
        }
        let blind = blind.sealed();
        w.fenced(&o, last.epoch + 1, None, blind.seal());
        if let Err(refusal) = w.import(&blind, &bills) {
            assert_eq!(refusal.word.as_str(), "gate.book_differs", "{refusal}");
        }
        assert_eq!((w.count(), w.rows()), out);

        w.turn(&o, last.epoch + 2, (&last, &bills), &[]);
        assert_eq!((w.count(), w.rows()), out);
        last = w.last_book(&[]);
    }
    let mut copy = w.restored(before, 9000);
    copy.freeze();
    copy.reopened(&o, &last, told);
    assert_eq!(copy.count(), out.0, "a copy from before all of it");
    let is = |w: &mut World, hold: HoldId| {
        let row = w.row(hold);
        let open = row.stage == HoldStage::Held;
        (row.line, row.take, row.amount, row.charged, open)
    };
    for hold in ordinary {
        assert_eq!(is(&mut copy, hold), is(&mut w, hold));
    }
    copy.keep_policy(1000);
    for (n, one) in carried.iter().enumerate() {
        if let Carried::Booked(4..) | Carried::Metered(4..) = one {
            copy.looked_at(&name(n));
        }
    }
    copy.goes_on("after all of it", 1).unwrap();
    copy.unsent("after all of it");
    let theirs = copy.last_book(&[]);
    w.now = copy.now;
    let t = w.t();
    w.g().hand_back_book(&last, &theirs, t).unwrap();
}
