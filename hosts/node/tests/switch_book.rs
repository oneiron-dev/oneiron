//! One book of a scope across a switch of its writer: real Gates on real folders, a wire that only counts what
//! leaves, and an authority outside the vault that signs who may write. The providers' bills come in through the
//! host's own mapping (`program::statement`).
use core_base::register::{Name, Refusal};
use core_base::{Id, Purpose};
use core_gate::core_body::part_b::line::{
    LineSeen, SPEND, SpendAsk, SpendEntry, SpendPage, Transition,
};
use core_gate::effect::{LookUp, OutsidePort, SendOutcome};
use core_gate::meter::{Admission, End, Mode, Quote, Reconciliation, Restriction, Scope};
use core_gate::open::{OpenArgs, Start, StoreAt};
use core_gate::switch::{
    Account, Booking, CutProof, Difference, Fence, Finding, Frontier, Readback, ScopedSpend,
    Sealed, State, Statement, Usage, readback,
};
use core_gate::{CallAnswer, CallId, CallReq, Gate, Ports, Receipt, Times, tick::TickBudget};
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
const HOUR: u64 = 3_600_000;
const DAY: u64 = 24 * HOUR;

type Of = (&'static str, &'static str);
const GOOGLE: Of = ("google", "proj");
const AWS: Of = ("aws", "acct");
const MODAL: Of = ("modal", "team");

/// A pack that buys, stops and keeps a policy document.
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
        _: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let args = decode::<ActInput>(input).args;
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

    // The old book: a live job, one that ended with a fee on its bill, one that never left, use that was no job, and
    // one that cost more than was reserved. The bills name one account by its alias and two resources no book knows.
    let hour = |n: u64| t0 + n * HOUR;
    let old = w.old_book(
        hour(10),
        vec![
            booked("op-1", GOOGLE, hour(1), 40, State::Sent),
            booked("op-2", GOOGLE, hour(2), 20, State::Ended { spent: 12 }),
            Booking {
                resources: vec![],
                ..booked("op-3", GOOGLE, hour(2), 10, State::Returned)
            },
            Booking {
                job: false,
                ..booked("op-4", AWS, hour(1), 8, State::Ended { spent: 8 })
            },
            booked("op-5", MODAL, hour(1), 10, State::Ended { spent: 10 }),
        ],
    );
    let cut = statement::cut(&o.pinned(), &o.sign(&o.writer, PURPOSE_CUT, encode(&old))).unwrap();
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
    let bills = o.statement(hour(11), [&google, &aws, &modal]);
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
    w.cap(60);
    let receipts = w.import(&cut, &bills).unwrap();
    assert_eq!(w.count(), (40 + 9, 15 + 8 + 14 + 5));
    // Another page order and another day: the same events, and no second debit. The same event with other bytes blocks.
    let again = Told {
        charges: google.charges.iter().rev().cloned().collect(),
        ..google.clone()
    };
    let later = o.statement(hour(12), [&again, &aws, &modal]);
    w.now = hour(13);
    assert_eq!(w.import(&cut, &later).unwrap(), receipts);
    let mut changed = google.clone();
    (changed.charges[0]["amount"], changed.charges[1]["amount"]) = (json!(11), json!(4));
    word(
        w.import(&cut, &o.statement(hour(12), [&changed, &aws, &modal])),
        "line.event_changed",
    );
    assert_eq!(w.count(), (49, 42));

    // The receipts keep the reservation, the exposure and the correction apart.
    let entries = w.entries();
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
    assert_eq!((frontier.count().held, frontier.count().spent), (49, 42));
    assert_eq!(
        frontier.suspended().copied().collect::<Vec<_>>(),
        [id("op-5")]
    );
    defects(&o, &spend, &cut, [&google, &aws, &modal], t0);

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

    // Real admission from here on: 91 is out against a cap of 60, then of 100.
    word(w.reserve(GOOGLE, "no room", 1), "gate.meter_no_room");
    w.cap(100);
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
    // The final bill of the live job closes its one hold once, for the exact amount.
    let last = |amount| End::Invoiced {
        evidence: id("the last bill"),
        amount,
    };
    word(w.finish("op-1", last(41)), "gate.meter_invalid_end");
    let closed = w.finish("op-1", last(33)).unwrap();
    assert_eq!(w.finish("op-1", last(33)).unwrap().id, closed.id);
    word(w.finish("op-1", last(32)), "gate.meter_conflict");
    assert_eq!(w.count(), (9 + 9, 42 + 33));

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
                c.bookings.retain(|b| b.operation != "op-5");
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
    let bills = o.statement(w.now + HOUR, [&google, &aws, &none]);
    w.now += 2 * HOUR;
    w.turn(&o, 4, (&own, &bills), &["send ten"]);
    let in_utc = |label: &str| Zone::Utc.interval(label).unwrap();
    for (of, month, counts) in [
        (GOOGLE, october, (0, 10 + 4)),
        (GOOGLE, november, (10, 15)),
        (GOOGLE, december, (0, 0)),
        (AWS, in_utc("2026-10"), (0, 2)),
        (AWS, in_utc("2026-11"), (0, 3)),
    ] {
        assert_eq!(w.used(of, month), counts, "{of:?}");
    }
    assert_eq!(w.count(), (10, 25 + 4 + 5));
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
