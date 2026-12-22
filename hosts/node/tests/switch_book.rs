//! One book of a scope across a switch of its writer: real Gates on real folders, a wire that only
//! counts what leaves, and an authority outside the vault that signs who may write. The providers'
//! bills come in through the host's own mapping.
use core_base::{
    Id, Purpose,
    register::{Name, Refusal},
};
use core_gate::{
    CallAnswer, CallId, CallReq, Gate, Ports, Receipt, Times,
    core_body::part_b::{line::*, people},
    effect::{LookUp, OutsidePort, SendOutcome},
    meter::{Admission, End, Mode, Quote, Reconciliation, Restriction, Scope},
    open::{FORMAT_STAMP, FreshSource, OpenArgs, SecretFresh, Start, StoreAt},
    switch::{
        Account, Booking, CutProof, Fence, Finding, Frontier, Part, Readback, ScopedSpend, Sealed,
        State, Statement, Usage, readback,
    },
    tick::TickBudget,
};
use core_line::{HandOnBasis, HeldFor, HoldRequest, IssuerRequest, LineId, LineSpec};
use core_line::{ThisMachine, Unit, UnitClass};
use core_machine::MachineId;
use core_pack_api::decls::{
    grant::Holder,
    setting::{CompareRule, KeyDecl, Loss, PlaceKind, SettingPlace, SlotValue, Value},
};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version,
};
use core_people::PersonId;
use core_rows::{
    scope::{Moment, Place},
    store::{Draft, KindDecl, RowKey, Shape, View},
};
use core_secret::{KeyHandle, Keystore};
use core_store::{FolderFiles, Relaxed, Store};
use host_node::program::statement::{
    self, Books, Keys, PURPOSE_CUT, PURPOSE_FENCE, PURPOSE_STATEMENT, Reading, Recipient,
    Restricted, Signed, Stop, Zone,
};
use pack_budget_presets::policy;
use serde::{Serialize, de::DeserializeOwned};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::{Arc, Mutex};

const PACK: Name = Name::new("bill");
const WINDOW: Name = Name::new("bill.window");
const NOTE: Name = Name::new("bill.note");
const EDIT: Name = Name::new("bill.edit");
const SEE: Name = Name::new("bill.see");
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

// --- A pack that buys, stops and keeps a policy document -----------------------------------------

fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    let empty = || Value::Map(Default::default());
    let window = KeyDecl::new(WINDOW, empty(), empty(), CompareRule::NotComparable);
    d.keys.push(window.at(&[PlaceKind::Item]).risky());
    d.effects = vec![EffectDecl {
        name: USE,
        guarded: false,
    }];
    let mut send =
        core_pack_api::PortOperation::new(SEND, core_pack_api::Reach::EffectOutside, FORM, FORM);
    send.look_up = true;
    send.safe_to_repeat = true;
    d.ports_offered = vec![core_pack_api::PortDecl::new(WIRE, FORM, FORM).with(send)];
    use core_checkin::classes::{OUTBOUND_SEND, REVERSIBLE_WORK};
    let write = |name, class| VerbDecl::write(name, FORM, FORM, class, Undo::OneWay, &[USE]);
    let mut buy = write(BUY, OUTBOUND_SEND).calling(WIRE, SEND);
    buy.losses = vec![Loss::MoneyLeaving];
    buy.money = Some(core_pack_api::MoneyOut {
        quote: core_pack_api::Quote::Input { unit: UNIT },
        payer: core_pack_api::PayerLine::Input,
    });
    d.kinds = vec![KindDecl::new(NOTE, NOTE, Shape::Table)];
    d.verbs = vec![
        buy,
        write(STOP, REVERSIBLE_WORK).calling(WIRE, SEND),
        write(EDIT, REVERSIBLE_WORK),
        VerbDecl::read(SEE, FORM, FORM),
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
        let mut answer = Answer::default();
        if *name == SEE {
            let key: RowKey = decode(&args);
            answer.output = encode(&view.get(&key).map(|r| r.version()));
        } else if *name == EDIT {
            let row = Draft::new(note("policy"), NOTE, cx.place, args);
            answer.batch = answer.batch.put(row);
        } else if *name == STOP || args.starts_with(b"send") {
            core.call_port(&core_pack_api::PortCall::new(WIRE, SEND), &args, None)
                .journalled()?;
        } else {
            let row = Draft::of(note("order"), NOTE, cx.place, &args);
            answer.batch = answer.batch.put(row);
        }
        Ok(answer)
    }
}

/// Counts what leaves and what is asked about. It answers neither, as a lost provider would.
#[derive(Default)]
struct Wire {
    sent: Mutex<Vec<String>>,
    asked: Mutex<usize>,
}
impl OutsidePort for Wire {
    fn send(&self, _: Id, wire: &[u8]) -> SendOutcome {
        let said = String::from_utf8_lossy(wire).into_owned();
        self.sent.lock().unwrap().push(said);
        SendOutcome::Unknown
    }
    fn look_up(&self, _: Id, _: &[u8]) -> LookUp {
        *self.asked.lock().unwrap() += 1;
        LookUp::CannotTell
    }
}
impl Wire {
    fn sent(&self, what: &str) -> usize {
        let sent = self.sent.lock().unwrap();
        sent.iter().filter(|s| s.contains(what)).count()
    }
    fn asked(&self) -> usize {
        *self.asked.lock().unwrap()
    }
}

// --- Small helpers -------------------------------------------------------------------------------

fn id(s: &str) -> Id {
    Id::of(Purpose::new("test.switch"), &[s.as_bytes()])
}
fn ids(names: &[&str]) -> BTreeSet<Id> {
    names.iter().map(|n| id(n)).collect()
}
fn at(n: u64) -> Times {
    Times {
        authority: Moment(n),
        recording: Moment(n),
    }
}
fn utc(day: &str) -> u64 {
    Zone::Utc.interval(day).unwrap().0.0
}
fn home() -> Place {
    Place::whole_world(id("home"))
}
fn frame(args: Vec<u8>) -> Vec<u8> {
    ActInput {
        args,
        ..Default::default()
    }
    .encode()
}
fn encode<T: Serialize>(a: &T) -> Vec<u8> {
    postcard::to_allocvec(a).unwrap()
}
fn decode<T: DeserializeOwned>(b: &[u8]) -> T {
    postcard::from_bytes(b).unwrap()
}
fn done(a: CallAnswer) -> (Vec<u8>, Receipt) {
    match a {
        CallAnswer::Done { output, receipt } => (output, receipt),
        other => panic!("{other:?}"),
    }
}
#[track_caller]
fn refused(answer: CallAnswer, word: &str) {
    match answer {
        CallAnswer::Refused { refusal, .. } => assert_eq!(refusal.word.as_str(), word, "{refusal}"),
        other => panic!("{other:?}"),
    }
}
#[track_caller]
fn word<T: std::fmt::Debug>(answer: Result<T, Refusal>, word: &str) {
    let refusal = answer.expect_err(word);
    assert_eq!(refusal.word.as_str(), word, "{refusal}");
}

// --- The outside: an authority, an old writer and the providers, none of them in the vault -------

struct Outside {
    keys: Keystore,
    authority: KeyHandle,
    writer: KeyHandle,
    billing: KeyHandle,
}
impl Outside {
    fn new() -> Self {
        let mut keys = Keystore::in_memory();
        let (authority, writer, billing) = (keys.generate(), keys.generate(), keys.generate());
        Self {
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
        let of = |p: Of| (p.0.to_owned(), bills);
        Keys {
            providers: [of(GOOGLE), of(AWS), of(MODAL)].into(),
            books: self.keys.public(&self.writer).unwrap(),
        }
    }
    fn books(&self) -> Arc<Books> {
        Arc::new(Books::new(self.keys.public(&self.authority).unwrap()))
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
    /// The old writer's signed last book, as the host reads it.
    fn cut(&self, proof: CutProof) -> CutProof {
        let signed = self.sign(&self.writer, PURPOSE_CUT, encode(&proof));
        statement::cut(&self.pinned(), &signed).unwrap()
    }
    fn document(&self, of: Of, (from, until): (u64, u64), told: &Told) -> Signed {
        let document = json!({
            "source": format!("{}.billing", of.0),
            "provider": of.0,
            "from": from,
            "until": until,
            "at": until,
            "mark": told.charges.len() + told.live.len(),
            "charges": told.charges,
            "live": told.live,
        });
        let document = document.to_string().into_bytes();
        self.sign(&self.billing, PURPOSE_STATEMENT, document)
    }
    /// What all three providers say up to `until`.
    fn statement(&self, until: u64, told: [&Told; 3]) -> Statement {
        let of = [GOOGLE, AWS, MODAL];
        let part = |(of, told): (Of, &Told)| {
            let signed = self.document(of, (utc("2026-09-01"), until), told);
            let periods = statement::periods(&campaign(id("owner")), of.0).unwrap();
            statement::part(&self.pinned(), of.0, &signed, &periods).unwrap()
        };
        Statement {
            parts: of.into_iter().zip(told).map(part).collect(),
        }
    }
}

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
    ) -> Self {
        self.charges.push(json!({
            "event": event, "resource": resource, "account": account,
            "from": from, "until": until, "amount": amount, "terminal": terminal,
        }));
        self
    }
    /// The provider's own split of the newest charge.
    fn split(mut self, shares: &[(u64, u64, i64)]) -> Self {
        let share = |s: &(u64, u64, i64)| json!({"from": s.0, "until": s.1, "amount": s.2});
        let shares: Vec<_> = shares.iter().map(share).collect();
        self.charges.last_mut().unwrap()["shares"] = json!(shares);
        self
    }
    fn runs(
        mut self,
        (resource, account): Of,
        since: u64,
        accrued: i64,
        bound: Option<i64>,
    ) -> Self {
        self.live.push(json!({
            "resource": resource, "account": account,
            "since": since, "accrued": accrued, "bound": bound,
        }));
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
        policy::Limit {
            scope: policy::Scope {
                line: policy::LineKey {
                    provider: of.0.into(),
                    payer: owner,
                    class: policy::Class::Credit,
                    unit: UNIT,
                },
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
    let entry = policy::Entry {
        signed: core_pack_api::SigningAct {
            act: id("the campaign act"),
            who: Holder::person(PersonId(owner)),
            at: Moment(utc("2026-09-01")),
        },
        change: policy::Change {
            source: "campaign".into(),
            place: home(),
            revision: 1,
            replaces: None,
            words: "the campaign".into(),
            spoken_at: Moment(utc("2026-09-01")),
            limits: vec![
                limit(GOOGLE, Zone::Pacific, "America/Los_Angeles"),
                limit(AWS, Zone::Utc, "UTC"),
                limit(MODAL, Zone::Utc, "UTC"),
            ],
        },
    };
    policy::Snapshot {
        history: vec![entry],
    }
}

// --- A vault, its folder and one open Gate --------------------------------------------------------

struct Folder(tempfile::TempDir);
impl Folder {
    fn new() -> Self {
        Self(tempfile::tempdir().unwrap())
    }
    fn vault(&self) -> std::path::PathBuf {
        self.0.path().join("vault")
    }
    fn keystore(&self) -> Keystore {
        Keystore::open(&self.0.path().join("keys")).unwrap()
    }
    /// A backup of the whole folder, restored elsewhere.
    fn copy(&self) -> Self {
        let to = Self::new();
        copy_folder(self.0.path(), to.0.path());
        to
    }
    /// The store itself. Its key is only read: the open Gate holds the keystore's own lock.
    fn store(&self, how: Relaxed) -> (Store, core_store::WriteHandle) {
        let name = self.vault().join(core_secret::FILE_KEY_NAME_FILE);
        let name = std::fs::read_to_string(name).unwrap();
        let name = core_secret::FileKeyName::from_text(&name).unwrap();
        let keys = Keystore::read(&self.0.path().join("keys")).unwrap();
        let key = keys.file_key_named(&name).unwrap();
        let files = FolderFiles::new(&self.vault());
        Store::open_on_relaxed(Arc::new(files), Arc::new(key), FORMAT_STAMP, how).unwrap()
    }
    fn disk(&self) -> core_store::Snapshot {
        let reader = Relaxed {
            second_reader: true,
            ..Default::default()
        };
        self.store(reader).0.snapshot()
    }
    fn open(&self, ms: u64, books: &Arc<Books>, wire: &Arc<Wire>, same: bool) -> Gate {
        let mut ports = Ports::default();
        ports.outside.insert(WIRE, wire.clone());
        ports.book_authority = Some(books.clone());
        let args = OpenArgs {
            store: StoreAt::Folder(self.vault()),
            keystore: self.keystore(),
            compiled: vec![declaration()],
            bodies: vec![Arc::new(Body)],
            ports,
            start: Start::OwnersKey,
            first_person: "Anne".into(),
            times: at(ms),
        };
        if same {
            args.fresh(Arc::new(SamePerson)).open().unwrap()
        } else {
            args.open().unwrap()
        }
    }
}

fn copy_folder(from: &Path, to: &Path) {
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let path = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            std::fs::create_dir(&path).unwrap();
            copy_folder(&entry.path(), &path);
        } else {
            std::fs::copy(entry.path(), path).unwrap();
        }
    }
}

/// The same Owner on a second machine.
struct SamePerson;
impl FreshSource for SamePerson {
    fn draw(&self, usage: &[u8]) -> [u8; 32] {
        match usage {
            b"first person" => [1; 32],
            _ => SecretFresh.draw(usage),
        }
    }
}

struct World {
    folder: Folder,
    g: Gate,
    books: Arc<Books>,
    wire: Arc<Wire>,
    line: LineId,
    generation: u64,
    now: u64,
    calls: u32,
    slots: u32,
    limits: Vec<Restriction>,
}

type Key = (PersonId, Keystore, KeyHandle);

impl World {
    fn new(o: &Outside, ms: u64) -> Self {
        let (books, wire) = (o.books(), Arc::new(Wire::default()));
        let folder = Folder::new();
        let g = folder.open(ms, &books, &wire, true);
        let mut w = Self {
            folder,
            g,
            books,
            wire,
            line: LineId(id("none yet")),
            generation: 1,
            now: ms,
            calls: 0,
            slots: 9,
            limits: vec![],
        };
        w.host("pack.install", declaration().encode());
        assert!(w.tick().is_empty());
        w.line = w.open_line(home());
        w.keep_policy(1000);
        w
    }

    /// The same folder's copy, opened as a restore elsewhere.
    fn restored(&self, folder: Folder, calls: u32) -> Self {
        let books = self.books.clone();
        let wire = Arc::new(Wire::default());
        let g = folder.open(self.now, &books, &wire, false);
        Self {
            folder,
            g,
            books,
            wire,
            line: self.line,
            generation: self.generation,
            now: self.now,
            calls,
            slots: self.slots,
            limits: self.limits.clone(),
        }
    }

    fn t(&mut self) -> Times {
        self.now += 1000;
        at(self.now)
    }
    fn owner(&self) -> PersonId {
        self.g.first_person().unwrap()
    }

    fn request(&mut self, verb: &Name, input: Vec<u8>) -> (CallReq, Times) {
        self.calls += 1;
        let t = self.t();
        let call = CallId::of(&[b"host", &self.calls.to_be_bytes()]);
        let ours = verb.as_str().starts_with("bill.") || *verb == SPEND;
        let req = CallReq {
            call,
            verb: verb.clone(),
            input,
            presented: self.g.present_signing_key(call, t).unwrap(),
            place: if ours {
                home()
            } else {
                core_vault::log::log_place()
            },
            for_whom: None,
        };
        (req, t)
    }
    fn host(&mut self, verb: &str, args: Vec<u8>) -> Vec<u8> {
        let (req, t) = self.request(&Name::parse(verb).unwrap(), frame(args));
        done(self.g.call(req, t)).0
    }
    fn tick(&mut self) -> Vec<String> {
        let t = self.t();
        let report = self.g.tick(t, TickBudget::default());
        report
            .refused
            .iter()
            .map(|r| r.word.as_str().to_owned())
            .collect()
    }

    fn open_line(&mut self, place: Place) -> LineId {
        let spec = LineSpec {
            payer: self.owner().0,
            unit: Unit::new(UnitClass::Credit, UNIT),
            place,
            issuer: Some(MachineId(self.g.machine())),
        };
        decode(&self.host("line.open", encode(&spec)))
    }
    /// The signed campaign as a row of this vault, and the lifetime limit pinned to it.
    fn keep_policy(&mut self, lifetime: u64) {
        let history = campaign(self.owner().0).history;
        self.host(EDIT.as_str(), encode(&history));
        let version: Option<Id> = decode(&self.host(SEE.as_str(), encode(&note("policy"))));
        self.limits.retain(|r| r.row != note("policy"));
        self.limits.push(Restriction {
            scope: Scope::Provider,
            row: note("policy"),
            version: version.unwrap(),
            cap: lifetime,
        });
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
        let slot = SlotValue {
            key: WINDOW,
            place,
            value: Value::Map(map.into()),
        };
        self.host("setting.set", encode(&slot));
        let row = core_setting::value_row_key(&WINDOW, &place);
        let version = self.folder.disk().get(&row).unwrap().version();
        self.limits.retain(|r| r.row != row);
        self.limits.push(Restriction {
            scope: Scope::Provider,
            row,
            version,
            cap,
        });
    }

    fn order(&mut self, of: Of, name: &str, amount: u64) -> (CallReq, Quote, Times) {
        let input = ActInput {
            payer: Some(self.line.0),
            amount: Some(amount),
            args: name.as_bytes().to_vec(),
            ..Default::default()
        };
        let (req, t) = self.request(&BUY, input.encode());
        let issuer = MachineId(self.g.machine());
        let quote = Quote {
            request: IssuerRequest {
                issuer,
                generation: self.generation,
                hold: HoldRequest {
                    line: self.line,
                    amount,
                    unit: Unit::new(UnitClass::Credit, UNIT),
                    held_for: HeldFor::Act(req.call.0),
                },
            },
            effect: id(name),
            client: issuer,
            person: self.owner().0,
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
        self.g.reserve_metered(&req, &quote, t)
    }
    /// Reserves and calls. A name that begins with "send" leaves an intent for the next tick.
    fn start(&mut self, of: Of, name: &str, amount: u64) -> Admission {
        let (req, quote, t) = self.order(of, name, amount);
        let admission = self.g.reserve_metered(&req, &quote, t).unwrap();
        done(self.g.call_metered(req, &quote, &admission, t));
        admission
    }
    fn unsent(&mut self, admission: &Admission, proof: &str) -> Receipt {
        let t = self.t();
        let end = End::NotSent {
            evidence: id(proof),
        };
        self.g.finish_metered(&admission.lease, &end, t).unwrap()
    }

    fn seen(&mut self) -> LineSeen {
        let line = self.line;
        decode(&self.host("line.read", encode(&line)))
    }
    fn count(&mut self) -> (u64, u64) {
        let seen = self.seen();
        (seen.held, seen.spent)
    }
    /// Every page of the Owner's own reads, two entries at a time.
    fn spend(&mut self) -> ScopedSpend {
        let seen = self.seen();
        let periods = self.g.book_periods(&self.line).unwrap();
        ScopedSpend::read(seen, &periods, |ask| {
            let (req, t) = self.request(&SPEND, frame(encode(&small(ask))));
            Ok(decode(&done(self.g.call(req, t)).0))
        })
        .unwrap()
    }
    fn entries(&mut self) -> Vec<SpendEntry> {
        let line = self.line;
        let mut all = vec![];
        for (from, to) in self.g.book_periods(&line).unwrap() {
            let ask = SpendAsk {
                line,
                from,
                to,
                under: None,
                after: None,
                size: 500,
            };
            let (req, t) = self.request(&SPEND, frame(encode(&ask)));
            let page: SpendPage = decode(&done(self.g.call(req, t)).0);
            all.extend(page.entries);
        }
        all
    }
    fn usage(&self, of: Of, window: (Moment, Moment)) -> (u64, u64) {
        let all = self.g.book_usage(&self.line, window).unwrap();
        let mine = all
            .iter()
            .find(|u| (u.provider.as_str(), u.account.as_str()) == of);
        mine.map_or((0, 0), |u| (u.held, u.spent))
    }

    fn fenced(&mut self, o: &Outside, epoch: u64, writer: Option<Id>, sealed: Sealed) {
        let stands = (self.now, self.now + 90 * DAY);
        let proof = o.proof(self.line, (epoch, writer), sealed, stands);
        self.books.accept(&proof).unwrap();
    }
    fn freeze(&mut self) {
        let (line, t) = (self.line, self.t());
        self.g.freeze_book(&line, t).unwrap();
    }
    fn export(&mut self, ran: &[(&str, &str)]) -> CutProof {
        let ran: BTreeMap<Id, Vec<String>> = ran
            .iter()
            .map(|(name, vm)| (id(name), vec![vm.to_string()]))
            .collect();
        let (line, t) = (self.line, self.t());
        self.g
            .export_book(&line, &inventory(), &ran, t.authority)
            .unwrap()
    }
    fn import(&mut self, proof: &CutProof, bills: &Statement) -> Result<Vec<Id>, Refusal> {
        let t = self.t();
        let receipts = self.g.import_cut(proof, bills, t)?;
        Ok(receipts.iter().map(|r| r.0).collect())
    }
    fn compare(&mut self, proof: &CutProof, bills: &Statement) -> Readback {
        let spend = self.spend();
        readback(proof, bills, &spend)
    }
    fn open(&mut self, frontier: &Frontier, adopt: &[&str]) -> Result<Receipt, Refusal> {
        let t = self.t();
        self.g.open_book(frontier, &ids(adopt), t)
    }
    /// One whole turn of the book to this Gate, from the sealed last book of the writer before.
    fn turn(&mut self, o: &Outside, epoch: u64, cut: (&CutProof, &Statement), adopt: &[&str]) {
        self.fenced(o, epoch, None, cut.0.seal());
        self.import(cut.0, cut.1).unwrap();
        let read = self.compare(cut.0, cut.1);
        assert_eq!(read.differences, vec![]);
        let me = self.g.book_writer();
        self.fenced(o, epoch + 1, Some(me), cut.0.seal());
        self.open(&read.frontier.unwrap(), adopt).unwrap();
    }
    fn old_book(&self, at: u64, bookings: Vec<Booking>) -> CutProof {
        CutProof {
            line: self.line,
            epoch: 1,
            at: Moment(at),
            payer: self.owner().0,
            unit: Unit::new(UnitClass::Credit, UNIT),
            accounts: inventory(),
            mark: 0,
            bookings,
            head: id("not sealed"),
        }
        .sealed()
    }

    fn invite(&mut self) -> Key {
        let invitation = people::InviteArgs {
            kind: core_people::PersonKind::Human,
            label: "Bob".into(),
            lasts: DAY,
            by_link: true,
            asks_account: false,
        };
        let offer = self.host("people.invite", encode(&invitation));
        let link: core_gate::call::HandedValue = decode(&offer);
        let bob: people::Invited = decode(&link.answer);
        let secret = link.value.try_into().unwrap();
        let mut keys = Keystore::in_memory();
        let key = keys.generate();
        let (call, t) = (CallId::of(&[b"accept"]), self.t());
        let challenge = self.g.challenge_for(call, t);
        let message = core_people::invitee::invitee_message(&challenge, &bob.invitation);
        let purpose = core_people::invitee::PURPOSE_INVITEE_PROOF;
        let presented = core_people::Presented::Key {
            key: keys.public(&key).unwrap(),
            signature: keys.sign(&key, purpose, &message).unwrap(),
        };
        let accept = |signed| CallReq {
            call,
            verb: people::ACCEPT_INVITE,
            presented: presented.clone(),
            input: frame(encode(&people::AcceptArgs {
                invitation: bob.invitation,
                secret,
                with: people::AcceptWith::Key {
                    class: core_people::acts::KeyClass::Device,
                    signed,
                },
            })),
            for_whom: None,
            place: core_vault::log::log_place(),
        };
        let body = self.g.prepare_invitee_accept(&accept(None), t).unwrap();
        let signed = core_vault::SignedAct::sign(body, &keys, &key).unwrap();
        done(self.g.call(accept(Some(signed)), t));
        let give = core_grant::fold::Give {
            holder: Holder::person(bob.person),
            role: None,
            powers: [SPEND].into_iter().collect(),
            reach: core_grant::Reach::At(home()),
            kind: core_grant::GrantKind::Ordinary,
            line_maxima: Default::default(),
            widens: None,
        };
        self.host("grant.give", encode(&give));
        (bob.person, keys, key)
    }
    /// What someone else is shown of the line's spend.
    fn shown_to(&mut self, key: &Key) -> Vec<SpendEntry> {
        let line = self.line;
        let mut all = vec![];
        for (from, to) in self.g.book_periods(&line).unwrap() {
            let ask = SpendAsk {
                line,
                from,
                to,
                under: None,
                after: None,
                size: 500,
            };
            let (mut req, t) = self.request(&SPEND, frame(encode(&ask)));
            let message = self.g.challenge_for(req.call, t).message();
            let purpose = core_people::proof::PURPOSE_CALLER_PROOF;
            req.presented = core_people::Presented::Key {
                key: key.1.public(&key.2).unwrap(),
                signature: key.1.sign(&key.2, purpose, &message).unwrap(),
            };
            let page: SpendPage = decode(&done(self.g.call(req, t)).0);
            all.extend(page.entries);
        }
        all
    }
}

fn small(ask: &SpendAsk) -> SpendAsk {
    SpendAsk {
        size: 2,
        ..ask.clone()
    }
}

// --- The switch from the old book ------------------------------------------------------------------

#[test]
fn fenced_cut() {
    let o = Outside::new();
    let t0 = utc("2026-10-20");
    let mut w = World::new(&o, t0);
    let bob = w.invite();

    // A line whose book is switched starts nothing by itself. Another scope goes on as it was.
    w.books.manage(w.line);
    word(w.reserve(GOOGLE, "early", 5), "gate.book_frozen");
    let seat = w.line;
    w.line = w.open_line(Place::whole_world(id("beside")));
    w.reserve(("hetzner", "h1"), "beside", 5).unwrap();
    w.line = seat;

    // The old book: a live job, one that ended with a fee on its bill, one that never left, use
    // that was no job, and one that cost more than was reserved.
    let hour = |n: u64| t0 + n * HOUR;
    let live = Booking {
        person: Some(bob.0.0),
        ..booked("op-1", GOOGLE, hour(1), 40, State::Sent)
    };
    let returned = Booking {
        resources: vec![],
        ..booked("op-3", GOOGLE, hour(2), 10, State::Returned)
    };
    let storage = Booking {
        job: false,
        ..booked("op-4", AWS, hour(1), 8, State::Ended { spent: 8 })
    };
    let over = Booking {
        person: Some(id("carol")),
        ..booked("op-5", MODAL, hour(1), 10, State::Ended { spent: 10 })
    };
    let ended = booked("op-2", GOOGLE, hour(2), 20, State::Ended { spent: 12 });
    let seal = hour(10);
    let cut = o.cut(w.old_book(seal, vec![live, ended, returned, storage, over]));

    // The bills name one account by its alias, and have two resources no book knows.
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
    let forged = Sealed {
        head: id("a bit of this copy"),
        ..cut.seal()
    };
    w.fenced(&o, 2, None, forged);
    word(w.import(&cut, &bills), "gate.book_unproved");
    w.fenced(&o, 3, None, cut.seal());
    word(w.import(&cut, &bills), "line.book_not_frozen");
    w.freeze();

    // What is owed is past today's cap and is held and spent all the same.
    w.cap(60);
    let receipts = w.import(&cut, &bills).unwrap();
    assert_eq!(w.count(), (40 + 9, 15 + 8 + 14 + 5));
    assert_eq!(
        w.import(&cut, &bills).unwrap(),
        receipts,
        "a replay gives the first receipts"
    );

    // The evidence keeps who numbered an event, when it was, and when its lease ran out.
    let kept = core_line::events_of(&w.folder.disk(), &seat).unwrap();
    let event = |name: &str| kept.iter().find(|e| e.name == name).unwrap();
    let fee = event("b-2");
    let from = (fee.source.as_str(), fee.from, fee.effect);
    assert_eq!(from, ("google.billing", Moment(hour(3)), id("op-2")));
    let booked = event("op-1");
    let from = (booked.source.as_str(), booked.from, booked.expires);
    assert_eq!(from, ("house.book", Moment(hour(1)), Some(Moment(hour(7)))));

    // Another page order, another day and another alias: the same events, and no second debit.
    let again = Told {
        charges: google.charges.iter().rev().cloned().collect(),
        ..google.clone()
    };
    let later = o.statement(hour(12), [&again, &aws, &modal]);
    w.now = hour(13);
    let same: BTreeSet<Id> = w.import(&cut, &later).unwrap().into_iter().collect();
    assert_eq!(same, receipts.iter().copied().collect());
    assert_eq!(w.count(), (49, 42));

    // The same event with other bytes blocks, though the total is the same.
    let mut changed = google.clone();
    changed.charges[0]["amount"] = json!(11);
    changed.charges[1]["amount"] = json!(4);
    let changed = o.statement(hour(12), [&changed, &aws, &modal]);
    word(w.import(&cut, &changed), "line.event_changed");
    assert_eq!(w.count(), (49, 42));

    // The receipts keep the reservation, the exposure and the correction apart, and who may read.
    let entries = w.entries();
    let of = |name: &str, t: Transition| {
        let mut all = entries
            .iter()
            .filter(|e| e.effect == id(name) && e.transition == t);
        let one = all.next().unwrap_or_else(|| panic!("{name} {t:?}")).clone();
        assert!(all.next().is_none(), "{name} {t:?} twice");
        one
    };
    let open = of("op-1", Transition::Reserved);
    assert_eq!((open.amount, open.exposure, open.charged), (40, 40, 0));
    assert!(open.occupied);
    let paid = of("op-2", Transition::Settled);
    assert_eq!(
        (paid.amount, paid.charged, paid.returned, paid.exposure),
        (20, 15, 5, 0)
    );
    assert_eq!(paid.occupied_ms, None, "a bill is no measured time");
    let (capped, more) = (
        of("op-5", Transition::Settled),
        of("op-5", Transition::Adjusted),
    );
    assert_eq!(
        (capped.charged, more.charged, more.reported),
        (10, 4, Some(14))
    );
    assert_eq!(more.corrects, Some(capped.receipt));
    assert!(more.suspended);
    let shown: BTreeSet<Id> = w.shown_to(&bob).iter().map(|e| e.effect).collect();
    assert_eq!(
        shown,
        ids(&["op-1"]),
        "use nobody is named for is the Owner's to read"
    );
    assert!(entries.iter().filter(|e| e.provider == "aws").count() >= 2);

    // The unchanged comparison agrees; every defect alone blocks the scope.
    let spend = w.spend();
    let read = readback(&cut, &bills, &spend);
    assert_eq!(read.differences, vec![]);
    let frontier = read.frontier.unwrap();
    assert_eq!((frontier.count().held, frontier.count().spent), (49, 42));
    assert_eq!(
        frontier.suspended().copied().collect::<BTreeSet<_>>(),
        ids(&["op-5"])
    );
    defects(&o, &w, &spend, &cut, [&google, &aws, &modal], hour(11));

    // Only the writer the outside names opens it, and work of another writer is never adopted.
    w.fenced(&o, 4, Some(id("somebody else")), cut.seal());
    word(w.open(&frontier, &[]), "gate.book_unproved");
    let me = w.g.book_writer();
    w.fenced(&o, 5, Some(me), cut.seal());
    // The book names the newest cut that came in whole, so that one is compared.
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
    let sent = w.start(GOOGLE, "send first", 4);
    assert!(w.tick().is_empty());
    assert_eq!(w.wire.sent("send first"), 1);
    w.start(GOOGLE, "send second", 5);
    word(w.reserve(GOOGLE, "over", 1), "gate.meter_no_room");

    // The account that cost more waits for the Owner's own word about it.
    w.cap(200);
    word(w.reserve(MODAL, "suspended", 1), "gate.meter_no_room");
    let t = w.t();
    let lease =
        w.g.read_metered(id("op-5"), t)
            .unwrap()
            .unwrap()
            .admission
            .lease;
    let resolve = Reconciliation::Resolve {
        adjustment: more.receipt,
        evidence: id("the owner looked"),
    };
    w.g.reconcile_metered(&lease, &resolve, t).unwrap();
    let resolved = w.reserve(MODAL, "resolved", 1).unwrap();
    w.unsent(&resolved, "resolved");

    // The final bill of the live job closes its one hold once, for the exact amount.
    let t = w.t();
    let lease =
        w.g.read_metered(id("op-1"), t)
            .unwrap()
            .unwrap()
            .admission
            .lease;
    let last = |amount| End::Invoiced {
        evidence: id("the last bill"),
        amount,
    };
    word(
        w.g.finish_metered(&lease, &last(41), t),
        "gate.meter_invalid_end",
    );
    let closed = w.g.finish_metered(&lease, &last(33), t).unwrap();
    assert_eq!(
        w.g.finish_metered(&lease, &last(33), t).unwrap().id,
        closed.id
    );
    word(
        w.g.finish_metered(&lease, &last(32), t),
        "gate.meter_conflict",
    );
    assert_eq!(w.count(), (9 + 9, 42 + 33));

    let (req, quote, t) = w.order(GOOGLE, "send third", 1);
    let third = w.g.reserve_metered(&req, &quote, t).unwrap();

    // Another writer holds the book now. Nothing new is held, and what was reserved does not leave;
    // what left is still asked about, and a stop goes out.
    w.fenced(&o, 6, Some(id("somebody else")), cut.seal());
    word(w.reserve(GOOGLE, "late", 1), "gate.book_unproved");
    let t = w.t();
    refused(
        w.g.call_metered(req, &quote, &third, t),
        "gate.book_unproved",
    );
    let asked = w.wire.asked();
    w.tick();
    assert_eq!(w.wire.sent("send second"), 0);
    w.host(STOP.as_str(), b"stop the first".to_vec());
    w.tick();
    assert_eq!(w.wire.sent("stop the first"), 1);
    assert!(w.wire.asked() > asked, "a look-up is never held back");
    assert_eq!(w.wire.sent("send second"), 0);
    let t = w.t();
    let stage = w.g.read_metered(id("send first"), t).unwrap().unwrap();
    assert_eq!(stage.admission, sent);
}

/// One defect at a time in an otherwise whole cut: each is found, and none leaves a frontier.
fn defects(
    o: &Outside,
    w: &World,
    spend: &ScopedSpend,
    cut: &CutProof,
    told: [&Told; 3],
    until: u64,
) {
    let hour = until - 11 * HOUR;
    let hour = |n: u64| hour + n * HOUR;
    let bills = |google: Told| o.statement(until, [&google, told[1], told[2]]);
    let whole = bills(told[0].clone());
    let book = |change: &dyn Fn(&mut CutProof)| {
        let mut cut = cut.clone();
        change(&mut cut);
        cut.head = cut.digest();
        (cut, whole.clone())
    };
    let part = |change: &dyn Fn(&mut Part)| {
        let mut bills = whole.clone();
        change(&mut bills.parts[0]);
        bills.parts[0] = bills.parts[0].clone().sealed();
        (cut.clone(), bills)
    };
    let google = |change: &dyn Fn(Told) -> Told| (cut.clone(), bills(change(told[0].clone())));
    let mut torn = whole.clone();
    torn.parts[0].charges[0].amount += 1;
    let mut absent = whole.clone();
    absent.parts.remove(1);
    let cases = [
        ("another head", Finding::Corrupt, {
            let mut cut = cut.clone();
            cut.bookings[0].reserved += 1;
            (cut, whole.clone())
        }),
        (
            "a booking fewer than its mark",
            Finding::Incomplete,
            book(&|c| {
                c.bookings.pop();
            }),
        ),
        (
            "another payer",
            Finding::Scope,
            book(&|c| c.payer = id("another payer")),
        ),
        ("a torn bill", Finding::Corrupt, (cut.clone(), torn)),
        (
            "a provider that says nothing",
            Finding::Incomplete,
            (cut.clone(), absent),
        ),
        (
            "a page fewer than its mark",
            Finding::Incomplete,
            part(&|p| p.mark += 1),
        ),
        (
            "a bill from before the seal",
            Finding::Stale,
            part(&|p| {
                p.until = Moment(p.until.0 - 2 * HOUR);
                p.charges.retain(|c| c.until <= p.until);
            }),
        ),
        (
            "no signed interval",
            Finding::Unverified,
            part(&|p| p.periods.clear()),
        ),
        (
            "an unknown account",
            Finding::UnknownAccount,
            google(&|t| t.bill(("n-1", "vm-n", "projects/78"), (hour(4), hour(5)), 1, true)),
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
            google(&|mut t| {
                t.live.clear();
                t
            }),
        ),
        (
            "a bill that did not come in",
            Finding::Missing,
            google(&|t| t.bill(("n-1", "vm-n", "proj"), (hour(4), hour(5)), 1, true)),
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
        (
            "work here that no book has",
            Finding::UnknownOperation,
            book(&|c| {
                c.bookings.retain(|b| b.operation != "op-5");
                c.mark -= 1;
            }),
        ),
    ];
    for (why, found, (cut, bills)) in &cases {
        let read = readback(cut, bills, spend);
        assert!(read.frontier.is_none(), "{why}");
        let has = read.differences.iter().any(|d| d.found == *found);
        assert!(has, "{why}: {:?}", read.differences);
    }

    // The host takes no document that is unsigned, signed for another use, or negative.
    let negative = Told::default().bill(("n-1", "vm-n", "proj"), (hour(4), hour(5)), -1, true);
    let negative = o.document(GOOGLE, (hour(0), until), &negative);
    let part = |signed: &Signed| statement::part(&o.pinned(), "google", signed, &[]);
    word(part(&negative), "host.book_not_whole");
    let mut altered = o.document(GOOGLE, (hour(0), until), told[0]);
    altered.document[10] ^= 1;
    word(part(&altered), "host.book_unsigned");
    let other = o.sign(&o.authority, PURPOSE_STATEMENT, altered.document);
    word(part(&other), "host.book_unsigned");
    let own = o.proof(w.line, (9, None), cut.seal(), (0, until));
    let vault_key = o.sign(&o.writer, PURPOSE_FENCE, own.document);
    word(w.books.accept(&vault_key), "host.book_unsigned");
}

// --- Billing time ----------------------------------------------------------------------------------

#[test]
fn periods_and_lifetime() {
    calendars();
    let o = Outside::new();
    let pacific = |label: &str| Zone::Pacific.interval(label).unwrap();
    let (october, november, december) =
        (pacific("2026-10"), pacific("2026-11"), pacific("2026-12"));
    let change = november.0.0;
    let mut w = World::new(&o, change - 6 * HOUR);
    w.limits.clear();
    w.keep_policy(60);
    w.freeze();

    // A job runs across the end of October in the provider's own time.
    let seal = change - 2 * HOUR;
    let cut = w.old_book(seal, vec![]);
    let running = Told::default().runs(("vm-l", "proj"), change - 4 * HOUR, 3, Some(30));
    let none = Told::default();
    let bills = o.statement(change - HOUR, [&running, &none, &none]);
    w.now = change - HOUR;
    w.turn(&o, 2, (&cut, &bills), &[]);

    // Its whole exposure stands in each month it could still reach, and once on the line.
    assert_eq!(w.usage(GOOGLE, october), (30, 0));
    assert_eq!(w.usage(GOOGLE, november), (30, 0));
    assert_eq!(w.usage(GOOGLE, december), (30, 0));
    assert_eq!(w.count(), (30, 0));

    // Real admission in November counts it too.
    w.now = change + HOUR;
    w.window("google", november, 40);
    word(w.reserve(GOOGLE, "eleven", 11), "gate.meter_no_room");
    let ten = w.start(GOOGLE, "send ten", 10);
    word(w.reserve(GOOGLE, "one", 1), "gate.meter_no_room");

    // The last bill splits it by month. A bill for October that comes in November is October's.
    w.freeze();
    let own = w.export(&[]);
    let (begun, over) = (change - 4 * HOUR, change + 30 * 60_000);
    let final_bill = Told::default()
        .bill(("l-1", "vm-l", "proj"), (begun, over), 25, true)
        .split(&[(begun, change, 10), (change, over, 15)])
        .bill(
            ("late", "vm-late", "proj"),
            (october.0.0 + DAY, october.0.0 + 2 * DAY),
            4,
            true,
        );
    let midnight = utc("2026-11-01");
    let aws = Told::default()
        .bill(
            ("a-1", "vm-1", "acct"),
            (midnight - HOUR, midnight),
            2,
            true,
        )
        .bill(("a-2", "vm-2", "acct"), (midnight, midnight), 3, true);
    let bills = o.statement(w.now + HOUR, [&final_bill, &aws, &none]);
    w.now += 2 * HOUR;
    w.turn(&o, 4, (&own, &bills), &["send ten"]);
    assert_eq!(w.usage(GOOGLE, october), (0, 10 + 4));
    assert_eq!(w.usage(GOOGLE, november), (10, 15));
    assert_eq!(w.usage(GOOGLE, december), (0, 0));
    assert_eq!(w.count(), (10, 25 + 4 + 5));
    // The same midnight parts two months for one provider and is still October for the other.
    let in_utc = |label: &str| Zone::Utc.interval(label).unwrap();
    assert_eq!(w.usage(AWS, in_utc("2026-10")), (0, 2));
    assert_eq!(w.usage(AWS, in_utc("2026-11")), (0, 3));
    assert!(october.0.0 < midnight && midnight < october.1.0);
    let entries = w.entries();
    let of = |vm: &str| {
        let mut all = entries
            .iter()
            .filter(|e| e.charged > 0 && e.reported == Some(e.charged));
        let amount = if vm == "vm-late" { 4 } else { 25 };
        all.find(|e| e.charged == amount).unwrap().clone()
    };
    let late = of("vm-late");
    assert_eq!(
        (late.period.as_str(), late.from, late.until),
        ("2026-10", october.0, october.1)
    );
    assert!(late.at.0 > october.1.0, "it arrived in November");
    assert_eq!(of("vm-l").period, "2026-10", "it began there");

    // 25 of 40 are used in November, 39 of 60 in the campaign.
    word(w.reserve(GOOGLE, "sixteen", 16), "gate.meter_no_room");
    let fifteen = w.reserve(GOOGLE, "fifteen", 15).unwrap();
    w.unsent(&fifteen, "fifteen");
    // A wider window, and then a new month with a window of its own, give the campaign no room.
    w.window("google", november, 400);
    word(w.reserve(GOOGLE, "wide", 22), "gate.meter_no_room");
    w.now = december.0.0 + HOUR;
    w.window("google", december, 400);
    word(w.reserve(GOOGLE, "new month", 22), "gate.meter_no_room");
    let rest = w.reserve(GOOGLE, "the rest", 21).unwrap();
    w.unsent(&rest, "the rest");
    w.unsent(&ten, "ten");

    let mut w = next_issuer(&o, w);
    assert_eq!(
        w.count(),
        (0, 34),
        "nothing is counted twice on the next machine"
    );
    word(w.reserve(GOOGLE, "next issuer", 32), "gate.meter_no_room");
    w.reserve(GOOGLE, "all of it", 31).unwrap();
    grouped(&w, november);
}

/// The line goes to another machine of the same Owner, once the first is no longer one of the
/// vault. The line brings its holds and its count; the first writer's book is still compared.
fn next_issuer(o: &Outside, mut w: World) -> World {
    w.freeze();
    let last = w.export(&[]);
    let mut next = World::new(o, w.now - HOUR);
    next.now = w.now;
    let machine = MachineId(next.g.machine());
    assert_ne!(machine.0, w.g.machine());
    assert_eq!(next.owner(), w.owner());
    let (folder, books) = (next.folder, w.books.clone());
    drop(next.g);
    let from = w.folder.disk();
    let gate = Name::new("gate.budget");
    let tables = [
        core_line::TABLE_LINE,
        core_line::TABLE_COUNT,
        core_line::TABLE_HOLD,
    ];
    let more = [
        core_line::TABLE_BOOK,
        core_line::TABLE_CUT,
        gate,
        core_setting::TABLE_VALUE,
    ];
    for table in tables.into_iter().chain(more) {
        let put = |(key, row)| core_store::Op::Put {
            key: RowKey::new(table.clone(), key),
            row,
        };
        let ops = from.scan(&table, b"").into_iter().map(put).collect();
        let (_store, mut handle) = folder.store(Relaxed::default());
        let expects = vec![];
        handle.apply(core_store::Change { expects, ops }).unwrap();
    }
    let machines = core_machine::MachinePart::one_machine(machine.0);
    let here = ThisMachine {
        machine,
        machines: &machines,
    };
    let taken = HandOnBasis::IssuerRemoved;
    let batch = core_line::move_issuer(&folder.disk(), &here, &w.line, machine, taken).unwrap();
    let stamp = core_store::Stamp {
        machine: machine.0,
        who: machine.0,
        when: Moment(w.now),
        basis: id("the first machine was removed"),
    };
    let (store, mut handle) = folder.store(Relaxed::default());
    handle
        .apply(core_store::Change::from_batch(batch, &stamp))
        .unwrap();
    drop((store, handle));

    let wire = Arc::new(Wire::default());
    let g = folder.open(w.now, &books, &wire, true);
    let mut next = World {
        folder,
        g,
        books,
        wire,
        line: w.line,
        generation: 2,
        now: w.now,
        calls: 5000,
        slots: 9,
        limits: w.limits.clone(),
    };
    next.keep_policy(60);
    let december = Zone::Pacific.interval("2026-12").unwrap();
    next.window("google", december, 400);
    word(next.reserve(GOOGLE, "before", 1), "gate.book_frozen");
    let none = Told::default();
    let bills = {
        // The providers tell the whole time again, in one more statement.
        let begun = Zone::Pacific.interval("2026-11").unwrap().0.0 - 4 * HOUR;
        let october = Zone::Pacific.interval("2026-10").unwrap().0.0;
        let change = begun + 4 * HOUR;
        let over = change + 30 * 60_000;
        let google = Told::default()
            .bill(("l-1", "vm-l", "proj"), (begun, over), 25, true)
            .split(&[(begun, change, 10), (change, over, 15)])
            .bill(
                ("late", "vm-late", "proj"),
                (october + DAY, october + 2 * DAY),
                4,
                true,
            );
        let midnight = utc("2026-11-01");
        let aws = Told::default()
            .bill(
                ("a-1", "vm-1", "acct"),
                (midnight - HOUR, midnight),
                2,
                true,
            )
            .bill(("a-2", "vm-2", "acct"), (midnight, midnight), 3, true);
        o.statement(next.now + HOUR, [&google, &aws, &none])
    };
    next.now += 2 * HOUR;
    let sealed = last.epoch + 1;
    next.freeze();
    next.turn(o, sealed, (&last, &bills), &[]);
    next
}

fn calendars() {
    let hours = |zone: Zone, label: &str| {
        let (from, until) = zone.interval(label).unwrap();
        (
            (from.0 - utc(&label[..10.min(label.len())])) / HOUR,
            (until.0 - from.0) / HOUR,
        )
    };
    // Both days the clocks move on, and the days beside them.
    assert_eq!(hours(Zone::Pacific, "2026-10-31"), (7, 24));
    assert_eq!(hours(Zone::Pacific, "2026-11-01"), (7, 25));
    assert_eq!(hours(Zone::Pacific, "2026-11-02"), (8, 24));
    assert_eq!(hours(Zone::Pacific, "2026-03-08"), (8, 23));
    assert_eq!(hours(Zone::Pacific, "2026-03-09"), (7, 24));
    assert_eq!(hours(Zone::Utc, "2026-11-01"), (0, 24));
    let month = |zone: Zone, label: &str| zone.interval(label).unwrap();
    let days = |(from, until): (Moment, Moment)| (until.0 - from.0) / HOUR;
    assert_eq!(days(month(Zone::Pacific, "2026-11")), 30 * 24 + 1);
    assert_eq!(days(month(Zone::Pacific, "2026-03")), 31 * 24 - 1);
    assert_eq!(
        month(Zone::Pacific, "2026-10").1,
        month(Zone::Pacific, "2026-11").0
    );
    assert_eq!(days(month(Zone::Utc, "2028-02")), 29 * 24);
    for wrong in [
        "2026-13",
        "2026-02-30",
        "2026-1",
        "campaign",
        "2026-10-20-1",
    ] {
        assert_eq!(Zone::Utc.interval(wrong), None, "{wrong}");
    }

    // A signed month in another provider's time is refused, not moved.
    let signed = campaign(id("owner"));
    assert_eq!(statement::periods(&signed, "google").unwrap().len(), 4);
    assert_eq!(statement::periods(&signed, "nobody").unwrap(), vec![]);
    let with = |change: &dyn Fn(&mut policy::Limit)| {
        let mut signed = signed.clone();
        change(&mut signed.history[0].change.limits[0]);
        statement::periods(&signed, "google")
    };
    word(with(&|l| l.zone = "UTC".into()), "host.book_wrong_window");
    word(
        with(&|l| l.zone = "Europe/Paris".into()),
        "host.book_wrong_window",
    );
    let utc_month = Zone::Utc.interval("2026-10").unwrap();
    word(
        with(&|l| (l.windows[0].from, l.windows[0].until) = utc_month),
        "host.book_wrong_window",
    );
}

/// The digest read of 09:15 in Japan: one exception for the orchestrator, in one order, with each
/// kind of stop told as itself.
fn grouped(w: &World, november: (Moment, Moment)) {
    let read_at = Moment(utc("2026-12-02") + 15 * 60_000);
    assert_eq!((read_at.0 + 9 * HOUR) % DAY, 9 * HOUR + 15 * 60_000);
    let usage = w.g.book_usage(&w.line, november).unwrap();
    let october = Zone::Pacific.interval("2026-10").unwrap();
    let october = w.g.book_usage(&w.line, october).unwrap();
    let in_utc = Zone::Utc.interval("2026-11").unwrap();
    let in_utc = w.g.book_usage(&w.line, in_utc).unwrap();
    let agrees = Readback {
        frontier: None,
        differences: vec![],
    };
    let of = |of: Of, period: &'static str, kind, cap| Restricted {
        provider: of.0,
        account: of.1,
        period,
        id: w.line,
        kind,
        cap,
    };
    let read = |r: Restricted<'_>, usage: Option<&[Usage]>, compared: Option<&Readback>| {
        statement::reading(&r, usage, compared)
    };
    use policy::Kind::{Authority, Pause};
    let healthy = || {
        read(
            of(GOOGLE, "2026-11", Authority, 15),
            Some(&usage),
            Some(&agrees),
        )
    };
    assert_eq!(statement::digest(read_at, [healthy()]), None);

    // One provider sent nothing, one book differs in a way nobody can explain.
    let missing = |found, provider: &str| {
        let what = "statement".into();
        core_gate::switch::Difference {
            provider: provider.into(),
            account: String::new(),
            what,
            found,
            here: None,
            there: None,
        }
    };
    let part = Readback {
        frontier: None,
        differences: vec![
            missing(Finding::Incomplete, "aws"),
            missing(Finding::SecondWriter, "modal"),
        ],
    };
    let readings = [
        read(
            of(MODAL, "2026-11", Authority, 9),
            Some(&usage),
            Some(&part),
        ),
        read(of(GOOGLE, "2026-12", Authority, 9), None, Some(&agrees)),
        read(
            of(GOOGLE, "2026-11", Pause, 15),
            Some(&usage),
            Some(&agrees),
        ),
        healthy(),
        read(of(AWS, "2026-11", Authority, 9), Some(&in_utc), Some(&part)),
        read(
            of(GOOGLE, "2026-10", Authority, 13),
            Some(&october),
            Some(&agrees),
        ),
    ];
    let one = statement::digest(read_at, readings).unwrap();
    assert_eq!((one.to, one.at), (Recipient::Orchestrator, read_at));
    let row = |r: &Reading| (r.provider.clone(), r.period.clone());
    let order: Vec<_> = one.readings.iter().map(row).collect();
    let name = |a: &str, b: &str| (a.to_owned(), b.to_owned());
    let all = [
        name("aws", "2026-11"),
        name("google", "2026-10"),
        name("google", "2026-11"),
        name("google", "2026-12"),
        name("modal", "2026-11"),
    ];
    assert_eq!(order, all);
    let stops: Vec<&Stop> = one
        .readings
        .iter()
        .filter_map(|r| r.stop.as_ref())
        .collect();
    assert!(matches!(stops[0], Stop::Partial { known: 3, missing } if missing.len() == 1));
    assert_eq!(stops[1], &Stop::Measured { used: 14, cap: 13 });
    assert_eq!(stops[2], &Stop::Paused { used: 15, cap: 15 });
    assert!(matches!(stops[3], Stop::Unknown { .. }));
    assert!(matches!(stops[4], Stop::Unknown { .. }));
}

// --- A restore, and the way back ----------------------------------------------------------------------

#[test]
fn restore_and_reverse() {
    let o = Outside::new();
    let t0 = utc("2026-10-20");
    let mut a = World::new(&o, t0);
    let before_the_switch = a.folder.copy();
    let none = Told::default();
    a.freeze();
    a.now = t0 + 2 * HOUR;
    let empty = a.old_book(t0 + HOUR, vec![]);
    let quiet = o.statement(t0 + 2 * HOUR, [&none, &none, &none]);
    a.turn(&o, 2, (&empty, &quiet), &[]);
    a.cap(100);

    // Sent and not answered; ended by measure; and two that are written and have not left.
    a.start(GOOGLE, "send n2", 20);
    a.tick();
    assert_eq!(a.wire.sent("send n2"), 1);
    let n3 = a.start(GOOGLE, "n3", 10);
    let (start, empty_at) = (a.now, a.now + 7000);
    a.now += 10_000;
    let t = a.t();
    let measured = End::Measured {
        evidence: id("n3 measured"),
        start: Moment(start),
        empty: Moment(empty_at),
    };
    a.g.finish_metered(&n3.lease, &measured, t).unwrap();
    a.start(GOOGLE, "send n1", 6);
    let n5 = a.start(GOOGLE, "send n5", 3);
    let (req, quote, t) = a.order(GOOGLE, "send n7", 2);
    let n7 = a.g.reserve_metered(&req, &quote, t).unwrap();
    assert_eq!(a.count(), (31, 7));

    // A backup now. Its rows say that the book is open here; and the first copy knows no book.
    let backup = a.folder.copy();
    let mut b = a.restored(backup, 1000);
    let mut c = a.restored(before_the_switch, 2000);
    assert_ne!(b.g.book_writer(), a.g.book_writer());
    let room = 100 - 38;
    word(b.reserve(GOOGLE, "n6", 1), "gate.book_frozen");
    word(c.reserve(GOOGLE, "n6", 1), "gate.book_frozen");
    let asked = b.wire.asked();
    b.tick();
    b.tick();
    assert_eq!(
        b.wire.sent("send"),
        0,
        "a restored copy sends nothing it has written"
    );
    assert!(b.wire.asked() > asked, "and asks about what had left");

    // The first writer goes on after the backup: only one of the two ever issues.
    a.start(GOOGLE, "send n4", 30);
    a.wire.sent.lock().unwrap().clear();
    let gone = a.unsent(&n5, "n5 never left");
    assert_eq!(gone.id, a.unsent(&n5, "n5 never left").id);
    word(b.reserve(GOOGLE, "n6", 1), "gate.book_frozen");
    assert_eq!(a.count(), (20 + 6 + 2 + 30, 7));
    a.freeze();
    word(a.reserve(GOOGLE, "n7", 1), "gate.book_frozen");
    a.tick();
    assert_eq!(
        a.wire.sent("send"),
        0,
        "a frozen writer sends nothing either"
    );

    // Its last book: n1 never left, n4 is taken as gone out, n2 ran as a machine the bill names.
    let mut last = a.export(&[("send n2", "vm-2"), ("n3", "vm-3"), ("send n4", "vm-4")]);
    for booking in last
        .bookings
        .iter_mut()
        .filter(|b| b.effect == id("send n4"))
    {
        booking.state = State::Sent;
    }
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

    // The backup alone does not agree: what came after it is missing here.
    b.freeze();
    let short = b.compare(&last, &bills);
    assert!(short.frontier.is_none());
    let missing = |r: &Readback| {
        r.differences
            .iter()
            .filter(|d| d.found == Finding::Missing)
            .count()
    };
    assert_eq!(missing(&short), 2, "{:?}", short.differences);

    // Brought in, it does: n4 as real exposure, n2 closed once by its bill with the fee, the use
    // nobody booked as the Owner's, and the returned hold given back.
    b.fenced(&o, 4, None, last.seal());
    let receipts = b.import(&last, &bills).unwrap();
    assert_eq!(b.import(&last, &bills).unwrap(), receipts);
    assert_eq!(b.count(), (6 + 2 + 30, 7 + 19 + 5));
    let read = b.compare(&last, &bills);
    assert_eq!(read.differences, vec![]);
    let frontier = read.frontier.unwrap();
    let me = b.g.book_writer();
    let proof = o.proof(
        b.line,
        (5, Some(me)),
        last.seal(),
        (b.now, b.now + 2 * HOUR),
    );
    b.books.accept(&proof).unwrap();
    word(
        b.open(&frontier, &["send n1", "send n4"]),
        "gate.book_not_adoptable",
    );
    b.open(&frontier, &["send n1"]).unwrap();

    // The same proof is no proof for the first writer or for the older copy.
    word(a.open(&frontier, &["send n1"]), "gate.book_unproved");
    word(c.reserve(GOOGLE, "n6", 1), "gate.book_frozen");
    b.tick();
    a.tick();
    b.tick();
    assert_eq!(
        (a.wire.sent("send n1"), b.wire.sent("send n1")),
        (0, 1),
        "adopted once"
    );
    assert_eq!(b.wire.sent("send n4") + b.wire.sent("send n2"), 0);

    // What was open and is not adopted does not go on: it is drained by proof, and its room returns.
    let t = b.t();
    let again = CallReq {
        presented: b.g.present_signing_key(req.call, t).unwrap(),
        ..req
    };
    refused(b.g.call_metered(again, &quote, &n7, t), "gate.book_muted");
    b.tick();
    assert_eq!(b.wire.sent("send n7"), 0);
    b.unsent(&n7, "n7 never left");

    // Real room after the restore is the room before it, less what was spent and held since.
    let left = room - 30 - 5 + 3 + 1 + 2;
    word(
        b.reserve(GOOGLE, "too much", left + 1),
        "gate.meter_no_room",
    );
    let all = b.reserve(GOOGLE, "all that is left", left).unwrap();
    b.unsent(&all, "all");
    // A proof ends by itself, also where nobody can be asked.
    b.now += 3 * HOUR;
    word(b.reserve(GOOGLE, "n8", 1), "gate.book_unproved");

    // A restart of the very same folder is another writer: it is frozen until compared again.
    let n9 = {
        b.fenced(&o, 6, Some(me), last.seal());
        word(b.reserve(GOOGLE, "n9", 2), "gate.book_unproved");
        b.freeze();
        let own = b.export(&[("send n1", "vm-1"), ("send n2", "vm-2"), ("n3", "vm-3")]);
        let google = google
            .clone()
            .runs(("vm-1", "proj"), b.now - 4 * HOUR, 1, None);
        let bills = o.statement(b.now + HOUR, [&google, &none, &none]);
        b.now += 2 * HOUR;
        b.turn(&o, 7, (&own, &bills), &[]);
        b.reserve(GOOGLE, "send n9", 2).unwrap()
    };
    let World { folder, g, now, .. } = b;
    drop(g);
    a.now = now + HOUR;
    let mut b = a.restored(folder, 3000);
    word(b.reserve(GOOGLE, "n10", 1), "gate.book_frozen");

    // The way back: freeze, export with what is unresolved, compare, and only then one writer.
    b.freeze();
    let export = b.export(&[("send n1", "vm-1"), ("send n2", "vm-2"), ("n3", "vm-3")]);
    let state = |name: &str| {
        let of = export.bookings.iter().find(|b| b.effect == id(name));
        of.map(|b| (b.state, b.reserved))
    };
    assert_eq!(state("send n9"), Some((State::Reserved, 2)));
    assert_eq!(state("send n1"), Some((State::Sent, 6)));
    assert_eq!(state("send n4"), Some((State::Sent, 30)));
    assert_eq!(state("send n2"), Some((State::Ended { spent: 19 }, 20)));
    let theirs = |keep: &dyn Fn(&Booking) -> bool| {
        let mut book = export.clone();
        book.bookings.retain(keep);
        // Their own holds and stages, for the same operations.
        for booking in &mut book.bookings {
            booking.hold = None;
            if booking.state == State::Reserved {
                booking.state = State::Sent;
            }
        }
        book.epoch = 0;
        book.sealed()
    };
    let whole = theirs(&|_| true);
    let short = theirs(&|b| b.effect != n9.lease.effect);
    b.fenced(&o, export.epoch + 1, None, export.seal());
    let t = b.t();
    word(b.g.hand_back_book(&export, &short, t), "gate.book_differs");
    b.g.hand_back_book(&export, &whole, t).unwrap();
    word(
        b.g.hand_back_book(&export, &whole, t),
        "line.book_not_frozen",
    );
    b.fenced(
        &o,
        export.epoch + 2,
        Some(id("the old writer")),
        export.seal(),
    );
    word(b.reserve(GOOGLE, "n11", 1), "gate.book_frozen");
    b.tick();
    assert_eq!(b.wire.sent("send"), 0);
}
