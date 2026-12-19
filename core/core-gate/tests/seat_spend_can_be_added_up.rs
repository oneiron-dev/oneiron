//! CPU-only issuer and an unknown port. Policy and removable order text
//! are plain pack rows; only the issuer owns the evidence.
use core_base::{
    Id, Purpose,
    register::{Name, Refusal},
};
use core_decls::grant::Holder;
use core_gate::{
    CallAnswer, CallId, CallReq, Gate, Ports, Receipt, ReceiptId, Times,
    core_body::part_b::{line::*, people, vault::ReceiptsCursor},
    effect::{LookUp, OutsidePort, SendOutcome},
    meter::*,
    open::{OpenArgs, Start, StoreAt},
    tick::TickBudget,
};
use core_line::{HeldFor, HoldRequest, IssuerRequest, LineId, LineSpec, Unit, UnitClass};
use core_machine::MachineId;
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    HookOutcome, HookPoint, InnerCall, Pin, Undo, VerbDecl, Version,
};
use core_people::PersonId;
use core_rows::{
    scope::{Moment, Place},
    store::{Draft, KindDecl, RowKey, Shape, View},
};
use core_secret::Keystore;
use serde::{Serialize, de::DeserializeOwned};
use std::sync::Arc;
const WINDOW: Name = Name::new("bill.window");
const NOTE: Name = Name::new("bill.note");
const EDIT: Name = Name::new("bill.edit");
const SEE: Name = Name::new("bill.see");
const PACK: Name = Name::new("bill");
const BUY: Name = Name::new("bill.buy");
const INNER: Name = Name::new("bill.inner");

const WIRE: Name = Name::new("bill.wire");
const SEND: Name = Name::new("bill.wire.send");
const UNIT: Name = Name::new("bill.seconds");
const FORM: Name = Name::new("bill.payload");
const USE: Name = Name::new("bill.use");

fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    use core_decls::setting::{CompareRule, KeyDecl, PlaceKind, Value};
    d.keys.push(
        KeyDecl::new(
            WINDOW,
            Value::Map(Default::default()),
            Value::Map(Default::default()),
            CompareRule::NotComparable,
        )
        .at(&[PlaceKind::Item])
        .risky(),
    );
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
    buy.losses = vec![core_decls::setting::Loss::MoneyLeaving];
    buy.money = Some(core_pack_api::MoneyOut {
        quote: core_pack_api::Quote::Input { unit: UNIT },
        payer: core_pack_api::PayerLine::Input,
    });

    d.grant_asked.powers.insert(INNER);
    d.kinds = vec![KindDecl::new(NOTE, NOTE, Shape::Table)];
    d.verbs = vec![
        buy,
        write(INNER, REVERSIBLE_WORK).calling(WIRE, SEND),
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
        match *name {
            _ if *name == SEE => {
                let key: RowKey = decode(&args);
                answer.output = encode(&view.get(&key).map(|r| r.version()));
            }
            _ if *name == EDIT && args.is_empty() => {
                answer.batch = answer.batch.delete(note("order"))
            }
            _ if *name == EDIT => {
                let (key, body) = match postcard::from_bytes::<(RowKey, Vec<u8>)>(&args) {
                    Ok(pair) => pair,
                    Err(_) => (note("policy"), args),
                };
                answer.batch = answer.batch.put(Draft::new(key, NOTE, cx.place, body));
            }
            _ if *name == BUY && args == b"nested" => match core.call_verb(&INNER, &frame(args)) {
                InnerCall::Held(h) => answer.waits_on = Some(h),
                InnerCall::Refused(r) => return Err(r),
                InnerCall::Done(_) | InnerCall::DoneNotAtHand(_) => {}
            },
            _ if *name == INNER || args == b"unknown" => {
                core.call_port(&core_pack_api::PortCall::new(WIRE, SEND), &args, None)
                    .journalled()?;
            }
            _ => {
                answer.batch = answer
                    .batch
                    .put(Draft::of(note("order"), NOTE, cx.place, &args))
            }
        }
        Ok(answer)
    }
}
impl OutsidePort for Body {
    fn send(&self, _: Id, _: &[u8]) -> SendOutcome {
        SendOutcome::Unknown
    }
    fn look_up(&self, _: Id, _: &[u8]) -> LookUp {
        LookUp::CannotTell
    }
}
fn id(s: &str) -> Id {
    Id::of(Purpose::new("test.meter"), &[s.as_bytes()])
}
fn at(n: u64) -> Times {
    Times {
        authority: Moment(n),
        recording: Moment(n),
    }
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
fn denied(a: CallAnswer, word: &str) {
    match a {
        CallAnswer::Refused { refusal, .. } => assert_eq!(refusal.word.as_str(), word, "{refusal}"),
        other => panic!("{other:?}"),
    }
}
fn host(g: &mut Gate, name: &str, verb: &str, args: Vec<u8>, ms: u64) -> Vec<u8> {
    let call = CallId::of(&[name.as_bytes()]);
    let req = CallReq {
        call,
        verb: Name::parse(verb).unwrap(),
        input: frame(args),
        presented: g.present_signing_key(call, at(ms)).unwrap(),
        place: if verb.starts_with("bill.") {
            home()
        } else {
            core_vault::log::log_place()
        },
        for_whom: None,
    };
    done(g.call(req, at(ms))).0
}
fn tick(g: &mut Gate, t: u64) {
    let report = g.tick(at(t), TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
}

struct Fixture(tempfile::TempDir);
impl Fixture {
    fn open(&self, t: u64) -> Gate {
        let mut ports = Ports::default();
        ports.outside.insert(WIRE, Arc::new(Body));
        Gate::open(OpenArgs {
            store: StoreAt::Folder(self.0.path().join("vault")),
            keystore: Keystore::open(&self.0.path().join("keys")).unwrap(),
            compiled: vec![declaration()],
            bodies: vec![Arc::new(Body)],
            ports,
            start: Start::OwnersKey,
            first_person: "Anne".into(),
            times: at(t),
        })
        .unwrap()
    }
}
fn line(g: &mut Gate, payer: Id, class: UnitClass) -> LineId {
    let spec = LineSpec {
        payer,
        unit: Unit::new(class, UNIT),
        place: home(),
        issuer: Some(MachineId(g.machine())),
    };
    decode(&host(g, "line", "line.open", encode(&spec), 1700))
}
fn seen(g: &mut Gate, l: LineId) -> LineSeen {
    decode(&host(g, "count", "line.read", encode(&l), 9000))
}

type Key = (PersonId, Keystore, core_secret::KeyHandle);
fn invite(g: &mut Gate) -> Key {
    let invitation = people::InviteArgs {
        kind: core_people::PersonKind::Human,
        label: "Bob".into(),
        lasts: 86_400_000,
        by_link: true,
        asks_account: false,
    };
    let offer = host(g, "invite", "people.invite", encode(&invitation), 1200);
    let link: core_gate::call::HandedValue = decode(&offer);
    let bob: people::Invited = decode(&link.answer);
    let secret = link.value.try_into().unwrap();
    let mut keys = Keystore::in_memory();
    let key = keys.generate();
    let call = CallId::of(&[b"accept"]);
    let msg =
        core_people::invitee::invitee_message(&g.challenge_for(call, at(1300)), &bob.invitation);
    let presented = core_people::Presented::Key {
        key: keys.public(&key).unwrap(),
        signature: keys
            .sign(&key, core_people::invitee::PURPOSE_INVITEE_PROOF, &msg)
            .unwrap(),
    };
    let accept = |signed| {
        let args = people::AcceptArgs {
            invitation: bob.invitation,
            secret,
            with: people::AcceptWith::Key {
                class: core_people::acts::KeyClass::Device,
                signed,
            },
        };
        CallReq {
            call,
            verb: people::ACCEPT_INVITE,
            presented: presented.clone(),
            input: frame(encode(&args)),
            for_whom: None,
            place: core_vault::log::log_place(),
        }
    };
    let body = g.prepare_invitee_accept(&accept(None), at(1300)).unwrap();
    let signed = core_vault::SignedAct::sign(body, &keys, &key).unwrap();
    done(g.call(accept(Some(signed)), at(1300)));
    let give = core_grant::fold::Give {
        holder: core_decls::grant::Holder::person(bob.person),
        role: None,
        powers: [BUY, SPEND].into_iter().collect(),
        reach: core_grant::Reach::At(home()),
        kind: core_grant::GrantKind::Ordinary,
        line_maxima: Default::default(),
        widens: None,
    };
    host(g, "grant", "grant.give", encode(&give), 1400);

    (bob.person, keys, key)
}
fn sign(g: &Gate, call: CallId, key: &Key, ms: u64) -> core_people::Presented {
    let msg = g.challenge_for(call, at(ms)).message();
    let purpose = core_people::proof::PURPOSE_CALLER_PROOF;
    core_people::Presented::Key {
        key: key.1.public(&key.2).unwrap(),
        signature: key.1.sign(&key.2, purpose, &msg).unwrap(),
    }
}
// Postcard of the host's trusted M1 Snapshot: one authority, one window.
fn snapshot(g: &Gate, class: UnitClass) -> Vec<u8> {
    let owner = g.first_person().unwrap();
    let signed = core_pack_api::SigningAct {
        act: id("authority"),
        who: Holder::person(owner),
        at: Moment(1200),
    };
    let line = ("recording", owner.0, class, UNIT);
    let (any, anyone) = (None::<&str>, None::<Id>);
    let scope = (line, home(), any, anyone, anyone, any, any);
    let windows = vec![("morning", Moment(1500), Moment(5000), 30u64)];
    let limit = (
        scope,
        Vec::<String>::new(),
        owner.0,
        2u8,
        Moment(1200),
        Moment(6000),
        "UTC",
        windows,
        30u64,
        Some((1000u64, 1u64)),
        Some(5u32),
        id("permission"),
    );
    let change = (
        "plan",
        home(),
        3u64,
        None::<Id>,
        "policy",
        Moment(1200),
        vec![limit],
    );
    encode(&vec![(signed, change)])
}
fn single_entry(g: &Gate, class: UnitClass) -> Vec<u8> {
    let owner = g.first_person().unwrap();
    let signed = core_pack_api::SigningAct {
        act: id("entry-authority"),
        who: Holder::person(owner),
        at: Moment(1200),
    };
    let line = ("recording", owner.0, class, UNIT);
    let (any, anyone) = (None::<&str>, None::<Id>);
    let scope = (line, home(), any, anyone, anyone, any, any);
    let windows = vec![("window-one", Moment(1500), Moment(5000), 30u64)];
    let limit = (
        scope,
        Vec::<String>::new(),
        owner.0,
        3u8,
        Moment(1200),
        Moment(6000),
        "UTC",
        windows,
        30u64,
        Some((1000u64, 1u64)),
        Some(5u32),
        id("permission"),
    );
    let change = (
        "single-plan",
        home(),
        7u64,
        None::<Id>,
        "policy",
        Moment(1200),
        vec![limit],
    );
    encode(&(signed, change))
}
fn version(g: &mut Gate, key: &str, name: &str, t: u64) -> Option<Id> {
    decode(&host(g, name, "bill.see", encode(&note(key)), t))
}
struct Run {
    fixture: Fixture,
    g: Gate,
    line: LineId,
    version: Id,
    class: UnitClass,
    lead: Key,
}
impl Run {
    fn new(class: UnitClass) -> Self {
        let fixture = Fixture(tempfile::tempdir().unwrap());
        let mut g = fixture.open(1000);
        let pack = declaration().encode();
        host(&mut g, "install", "pack.install", pack, 1100);
        tick(&mut g, 1110);
        let lead = invite(&mut g);
        let doc = snapshot(&g, class);
        host(&mut g, "authority", "bill.edit", doc, 1500);
        let version = version(&mut g, "policy", "version", 1600).unwrap();
        let payer = g.first_person().unwrap().0;
        let line = line(&mut g, payer, class);
        Self {
            fixture,
            g,
            line,
            version,
            class,
            lead,
        }
    }
    fn ask(&self) -> SpendAsk {
        SpendAsk {
            line: self.line,
            from: Moment(1500),
            to: Moment(5000),
            under: None,
            after: None,
            size: 500,
        }
    }
    fn order(&self, action: &str, amount: u64, ms: u64, lead: bool) -> (CallReq, Quote) {
        let g = &self.g;
        let l = self.line;
        let client = "cpu";
        let call = CallId::of(&[client.as_bytes(), action.as_bytes()]);
        let input = ActInput {
            payer: Some(l.0),
            amount: Some(amount),
            args: action.as_bytes().to_vec(),
            ..Default::default()
        }
        .encode();
        let beneficiary = if lead {
            self.lead.0
        } else {
            g.first_person().unwrap()
        };
        let req = CallReq {
            call,
            verb: BUY,
            input,
            place: home(),
            presented: g.present_signing_key(call, at(ms)).unwrap(),
            for_whom: lead.then(|| Holder::person(beneficiary)),
        };
        let request = IssuerRequest {
            issuer: MachineId(g.machine()),
            generation: 1,
            hold: HoldRequest {
                line: l,
                amount,
                unit: Unit::new(self.class, UNIT),
                held_for: HeldFor::Act(call.0),
            },
        };
        let restriction = |scope, cap| Restriction {
            scope,
            row: note("policy"),
            version: self.version,
            cap,
        };
        let quote = Quote {
            request,
            effect: id(&format!("{client}:{action}")),
            client: MachineId(id(client)),
            person: beneficiary.0,
            provider: "recording".into(),
            account: "shared".into(),
            parents: vec![id("team"), id("root")],
            mode: if self.class == UnitClass::Cash {
                Mode::Measured
            } else {
                Mode::Job {
                    maximum_ms: amount * 1000,
                    slots: 5,
                }
            },
            quantum_ms: 1000,
            units: 1,
            restrictions: vec![
                restriction(Scope::Provider, 30),
                restriction(Scope::Account, 25),
            ],
        };

        (req, quote)
    }
    fn reserve(&mut self, action: &str, amount: u64, lead: bool) -> Admission {
        let (req, q) = self.order(action, amount, 2000, lead);
        self.g.reserve_metered(&req, &q, at(2000)).unwrap()
    }
    fn start(&mut self, action: &str, amount: u64, turn: bool) -> Admission {
        let (req, mut q) = self.order(action, amount, 2000, false);
        if turn {
            q.mode = Mode::Turn {
                until: Moment(2000 + amount * 1000),
                slots: 5,
            };
        }
        let a = self.g.reserve_metered(&req, &q, at(2000)).unwrap();
        done(self.g.call_metered(req, &q, &a, at(2000)));
        a
    }
    fn call(&mut self, name: &str, lead: bool, args: Vec<u8>, place: Place) -> CallAnswer {
        let call = CallId::of(&[name.as_bytes()]);
        let presented = if lead {
            sign(&self.g, call, &self.lead, 9200)
        } else {
            self.g.present_signing_key(call, at(9200)).unwrap()
        };
        self.g.call(
            CallReq {
                call,
                verb: SPEND,
                input: frame(args),
                presented,
                place,
                for_whom: None,
            },
            at(9200),
        )
    }
    fn reconcile(
        &mut self,
        a: &Admission,
        report: &Reconciliation,
        ms: u64,
    ) -> Result<Receipt, Refusal> {
        self.g.reconcile_metered(&a.lease, report, at(ms))
    }
    fn return_unsent(&mut self, a: &Admission, proof: &str, ms: u64) -> Receipt {
        let end = End::NotSent {
            evidence: id(proof),
        };
        self.g.finish_metered(&a.lease, &end, at(ms)).unwrap()
    }
    fn page(&mut self, name: &str, lead: bool, ask: &SpendAsk) -> SpendPage {
        decode(&done(self.call(name, lead, encode(ask), home())).0)
    }
    fn reopen(mut self) -> Self {
        drop(self.g);
        let copy = Fixture(tempfile::tempdir().unwrap());
        copy_folder(self.fixture.0.path(), copy.0.path());
        self.fixture = copy;
        self.g = self.fixture.open(9100);
        self
    }
}

fn copy_folder(from: &std::path::Path, to: &std::path::Path) {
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
fn end(name: &str, start: u64, empty: u64) -> End {
    End::Measured {
        evidence: id(name),
        start: Moment(start),
        empty: Moment(empty),
    }
}

fn entry(page: &SpendPage, id: ReceiptId) -> &SpendEntry {
    page.entries.iter().find(|e| e.receipt == id).unwrap()
}
fn total_of<'a>(page: &'a SpendPage, group: &Group) -> &'a SpendTotal {
    page.totals.iter().find(|t| &t.group == group).unwrap()
}
fn cursor(e: &SpendEntry) -> ReceiptsCursor {
    ReceiptsCursor {
        at: e.at,
        receipt: e.receipt,
    }
}
fn invalid(r: &mut Run, name: &str, ask: &SpendAsk) {
    denied(
        r.call(name, true, encode(ask), home()),
        "gate.verb_input_unreadable",
    );
}
#[test]
fn pages_order_by_time_and_id() {
    let mut r = Run::new(UnitClass::Credit);
    // Two writes to the same Line count advance the replica stamp. Tie a
    // reservation with its acceptance instead, and check the real receipt times.
    let (req, quote) = r.order("first", 7, 2000, true);
    let a = r.g.reserve_metered(&req, &quote, at(2000)).unwrap();
    let (_, b) = done(r.g.call_metered(req, &quote, &a, at(2000)));
    let issued = r.g.read_metered(quote.effect, at(2000)).unwrap().unwrap();
    assert_eq!(issued.receipts[0].id, a.receipt);
    assert_eq!(issued.receipts[0].at, b.at);
    assert_ne!(a.receipt, b.id);
    let hidden = r.reserve("private", 5, false);
    let other =
        r.g.read_metered(hidden.lease.effect, at(2000))
            .unwrap()
            .unwrap();
    let mut ask = r.ask();
    ask.size = 1;
    let p = r.page("first page", true, &ask);
    assert_eq!(p.entries.len(), 1);
    assert_eq!(p.next, Some(cursor(&p.entries[0])));
    assert_eq!(p.entries[0].at, b.at);
    assert_eq!(p.entries[0].receipt, a.receipt.min(b.id));
    assert_eq!(p.totals[0].exposure, 7);
    ask.after = p.next;
    let q = r.page("second page", true, &ask);
    assert_eq!(q.totals, p.totals);
    assert_eq!(q.entries[0].at, b.at);
    assert_eq!(q.entries[0].receipt, a.receipt.max(b.id));
    assert_eq!(q.next, None);
    ask.after = Some(ReceiptsCursor {
        at: other.receipts[0].at,
        receipt: hidden.receipt,
    });
    invalid(&mut r, "hidden cursor", &ask);
    let last = r.page("owner after hidden", false, &ask);
    assert_eq!(last.next, None);
    assert!(last.entries.is_empty());
    assert_eq!(last.totals[0].exposure, 12);
    ask.after = None;
    ask.size = 501;
    invalid(&mut r, "large", &ask);
    ask.size = 0;
    invalid(&mut r, "zero", &ask);
    ask.size = 500;
    let mut extra = encode(&ask);
    extra.push(0);
    denied(
        r.call("trailing", true, extra, home()),
        "gate.verb_input_unreadable",
    );
    ask.from = Moment(1501);
    assert!(r.page("wrong period", false, &ask).entries.is_empty());
    ask.from = ask.to;
    invalid(&mut r, "empty interval", &ask);
}

#[test]
fn scoped_totals_match_receipts() {
    let mut r = Run::new(UnitClass::Credit);
    let a = r.reserve("lead", 6, true);
    let b = r.start("other", 4, false);
    let returned = r.return_unsent(&a, "positive", 6100);
    let paid =
        r.g.finish_metered(&b.lease, &end("other empty", 2000, 3200), at(6200))
            .unwrap();
    let mut ask = r.ask();
    let owner = r.page("all", false, &ask);
    assert_eq!(owner.entries.len(), 5);
    assert_eq!(entry(&owner, paid.id).charged, 2);
    assert_eq!(owner.totals.len(), 7);
    for t in &owner.totals {
        let mut charged = 0;
        let mut released = 0;
        for e in &owner.entries {
            let matches = match &t.group {
                Group::Line => true,
                Group::Person(p) => *p == e.person,
                Group::Provider(p) => *p == e.provider,
                Group::Account { provider, account } => {
                    provider == &e.provider && account == &e.account
                }
                Group::Job(j) => e.held_for.id() == *j,
            };
            if matches {
                charged += e.charged;
                released += e.returned;
            }
        }
        assert_eq!(
            (t.actual, t.returned, t.exposure, t.slots, t.cash),
            (charged, released, 0, 0, Some(0))
        );
    }
    let lead = r.page("only mine", true, &ask);
    assert_eq!(lead.entries.len(), 2);
    assert_eq!(lead.entries[1].receipt, returned.id);
    assert_eq!(lead.entries[1].returned, 6);
    assert_eq!(lead.totals[0].remaining, None);
    assert!(
        lead.entries
            .iter()
            .all(|e| e.parents.is_empty() && e.person == r.lead.0.0)
    );
    let grant = lead.entries[0].under[0];
    ask.under = Some(grant);
    assert_eq!(r.page("my grant", true, &ask), lead);
    let filtered = r.page("owner filter", false, &ask);
    assert_eq!(filtered.entries.len(), 2);
    assert!(filtered.totals.iter().all(|t| t.remaining.is_none()));
    ask.after = Some(cursor(entry(&owner, b.receipt)));
    denied(
        r.call("outside filtered page", false, encode(&ask), home()),
        "gate.verb_input_unreadable",
    );
    ask.after = None;
    ask.under = Some(entry(&owner, b.receipt).under[0]);
    let none = r.page("foreign grant", true, &ask);
    assert_eq!(
        none,
        SpendPage {
            entries: vec![],
            totals: vec![],
            next: None
        }
    );
    let elsewhere = Place::whole_world(id("elsewhere"));
    assert!(matches!(
        r.call("foreign place", true, encode(&ask), elsewhere),
        CallAnswer::Refused { .. }
    ));
    ask.line = LineId(id("missing"));
    denied(
        r.call("no line", true, encode(&ask), home()),
        "gate.row_missing",
    );
}

#[test]
fn only_an_explicit_tree_includes_a_descendant() {
    let mut r = Run::new(UnitClass::Credit);
    let lead = r.lead.0.0;
    let chain = vec![id("team"), lead, id("root")];
    let (req, mut personal) = r.order("ancestry alone", 2, 2000, false);
    personal.parents = chain.clone();
    let hidden = r.g.reserve_metered(&req, &personal, at(2000)).unwrap();
    r.return_unsent(&hidden, "not started", 2100);

    let (req, mut delegated) = r.order("delegated", 4, 2200, false);
    delegated.parents = chain.clone();
    delegated.restrictions.push(Restriction {
        scope: Scope::Tree(lead),
        cap: 9,
        ..delegated.restrictions[0].clone()
    });
    let visible = r.g.reserve_metered(&req, &delegated, at(2200)).unwrap();
    let mut ask = r.ask();
    let owner = r.page("whole tree", false, &ask);
    assert_eq!(entry(&owner, visible.receipt).parents, chain);
    let page = r.page("my subtree", true, &ask);
    assert_eq!(page.entries.len(), 1);
    let e = entry(&page, visible.receipt);
    assert_eq!(e.parents, [id("team"), lead]);
    assert!(e.under.is_empty());
    assert_eq!(total_of(&page, &Group::Line).remaining, None);
    assert_eq!(
        total_of(&page, &Group::Provider("recording".into())).remaining,
        None
    );
    assert_eq!(
        total_of(
            &page,
            &Group::Account {
                provider: "recording".into(),
                account: "shared".into(),
            },
        )
        .remaining,
        None
    );
    let person = total_of(&page, &Group::Person(r.g.first_person().unwrap().0));
    assert_eq!(
        (person.exposure, person.returned, person.remaining),
        (4, 0, Some(5))
    );
    ask.after = Some(cursor(entry(&owner, hidden.receipt)));
    invalid(&mut r, "ancestor cannot resume hidden history", &ask);
}

#[test]
fn nested_transitions_name_the_call_on_each_receipt() {
    let mut r = Run::new(UnitClass::Credit);
    let a = r.start("nested", 4, false);
    tick(&mut r.g, 2100);
    let returned = r.return_unsent(&a, "confirmed absent", 2200);
    let reading = r.g.read_metered(a.lease.effect, at(2300)).unwrap().unwrap();
    let page = r.page("nested spend", false, &r.ask());
    assert_ne!(returned.call, reading.receipts[0].call);
    assert_eq!(page.totals[0].returned, 4);
    assert_eq!(page.totals[0].exposure, 0);
    for e in &page.entries {
        let receipt = reading.receipts.iter().find(|r| r.id == e.receipt).unwrap();
        assert_eq!((e.at, e.call), (receipt.at, receipt.call));
        assert_eq!(e.hold, a.lease.hold);
    }
}

#[test]
fn suspension_blocks_starting_a_previous_reservation() {
    let mut r = Run::new(UnitClass::Credit);
    let active = r.start("active", 4, false);
    let (req, quote) = r.order("queued", 2, 2100, false);
    let queued = r.g.reserve_metered(&req, &quote, at(2100)).unwrap();
    let report = Reconciliation::Excess {
        evidence: id("verified excess"),
        reported: 7,
    };
    r.reconcile(&active, &report, 2200).unwrap();
    let attempt = r.g.call_metered(req, &quote, &queued, at(2300));
    denied(attempt, "gate.meter_no_room");
    let reading = r.g.read_metered(quote.effect, at(2400)).unwrap().unwrap();
    assert_eq!(reading.stage, Stage::Held);
}

#[test]
fn actual_exposure_slots_and_room() {
    let mut r = Run::new(UnitClass::Credit);
    let cap = core_decls::setting::SlotValue {
        key: core_line::KEY_CAP,
        place: core_line::cap_place(&r.line),
        value: core_decls::setting::Value::Int(40),
    };
    host(&mut r.g, "line cap", "setting.set", encode(&cap), 1750);
    let a = r.start("home", 6, false);
    let b = r.start("unknown", 5, true);
    tick(&mut r.g, 2100);
    let unknown = r.g.read_metered(b.lease.effect, at(2200)).unwrap().unwrap();
    assert_eq!(unknown.stage, Stage::Unknown);
    let settlement =
        r.g.finish_metered(&a.lease, &end("empty", 2000, 4001), at(7000))
            .unwrap();
    let page = r.page("room", false, &r.ask());
    let total = &page.totals[0];
    assert_eq!(total.group, Group::Line);
    assert_eq!(
        (total.actual, total.returned, total.exposure, total.slots),
        (3, 3, 5, 1)
    );
    assert_eq!((total.remaining, total.cash), (Some(32), Some(0)));
    assert_eq!(
        total_of(&page, &Group::Provider("recording".into())).remaining,
        Some(22)
    );
    assert_eq!(
        total_of(
            &page,
            &Group::Account {
                provider: "recording".into(),
                account: "shared".into(),
            },
        )
        .remaining,
        Some(17)
    );
    assert_eq!(
        total_of(&page, &Group::Person(r.g.first_person().unwrap().0)).remaining,
        None
    );
    let e = entry(&page, settlement.id);
    assert_eq!(
        (e.quote, e.policy, e.policy_revision),
        (a.receipt.0, id("authority"), 3)
    );
    assert_eq!(e.period, "morning");
    assert_eq!(
        (e.charged, e.occupied_ms, e.evidence),
        (3, Some(2001), Some(id("empty")))
    );
    assert_eq!(
        e.operation,
        SpendOperation::Job {
            order: e.call.0,
            attempt: 1
        }
    );
    assert!(!e.occupied);
    let u = page
        .entries
        .iter()
        .find(|e| e.transition == Transition::Unknown)
        .unwrap();
    assert_eq!(u.operation, SpendOperation::Turn(b.lease.effect));
    let outcome = unknown.receipts.last().unwrap();
    assert_eq!(
        (u.at, u.receipt, u.call),
        (outcome.at, outcome.id, outcome.call)
    );
    assert_eq!(outcome.end, core_gate::ReceiptEnd::Held);
    assert_eq!(
        (u.effect, u.charged, u.exposure, u.occupied),
        (b.lease.effect, 0, 5, true)
    );
    let old = seen(&mut r.g, r.line);
    assert_eq!((old.held, old.spent), (5, 3));
}

#[test]
fn late_report_closes_an_unknown_once_in_its_booked_period() {
    let mut r = Run::new(UnitClass::Credit);
    let a = r.start("unknown", 5, true);
    tick(&mut r.g, 2100);
    let before = r.g.read_metered(a.lease.effect, at(7000)).unwrap().unwrap();
    assert_eq!((before.stage, before.slots_used), (Stage::Unknown, 1));
    let excess = Reconciliation::Excess {
        evidence: id("terminal usage"),
        reported: 8,
    };
    let adjustment = r.reconcile(&a, &excess, 7100).unwrap();
    let mut r = r.reopen();
    assert_eq!(r.reconcile(&a, &excess, 9200).unwrap(), adjustment);
    let after = r.g.read_metered(a.lease.effect, at(9200)).unwrap().unwrap();
    assert_eq!((after.stage, after.slots_used), (Stage::Settled, 0));
    assert_eq!((after.count.spent, after.count.held), (8, 0));
    let page = r.page("late report", false, &r.ask());
    let correction = entry(&page, adjustment.id);
    let settled = entry(&page, correction.corrects.unwrap());
    assert_eq!((settled.charged, correction.charged), (5, 3));
    assert_eq!(settled.reported, Some(8));
    let t = &page.totals[0];
    assert_eq!((t.actual, t.exposure, t.slots, t.cash), (8, 0, 0, Some(0)));
    assert!(t.suspended);
}

#[test]
fn evidence_survives_text_removal() {
    let mut r = Run::new(UnitClass::Credit);
    let a = r.start("order", 4, false);
    assert!(version(&mut r.g, "order", "before", 2100).is_some());
    let prior = r.g.read_metered(a.lease.effect, at(2200)).unwrap().unwrap();
    let collision = Reconciliation::Excess {
        evidence: prior.hold.held_for.id(),
        reported: 7,
    };
    let refused = r.reconcile(&a, &collision, 2300).unwrap_err();
    assert_eq!(refused.word.as_str(), "gate.meter_conflict");
    assert_eq!(
        r.g.read_metered(a.lease.effect, at(2400)).unwrap(),
        Some(prior)
    );
    let report = Reconciliation::Excess {
        evidence: id("verified invoice"),
        reported: 7,
    };
    let adjustment = r.reconcile(&a, &report, 3000).unwrap();
    let (req, q) = r.order("blocked", 1, 3100, false);
    assert_eq!(
        r.g.reserve_metered(&req, &q, at(3100))
            .unwrap_err()
            .word
            .as_str(),
        "gate.meter_no_room"
    );
    let page = r.page("suspended", false, &r.ask());
    let reading = r.g.read_metered(a.lease.effect, at(9200)).unwrap().unwrap();
    for receipt in &reading.receipts {
        let entry = entry(&page, receipt.id);
        assert_eq!((entry.at, entry.call), (receipt.at, receipt.call));
    }
    let d = entry(&page, adjustment.id);
    let debit = entry(&page, d.corrects.unwrap());
    assert_eq!((d.charged, debit.charged, debit.reported), (3, 4, Some(7)));
    assert_eq!(debit.transition, Transition::Settled);
    assert_eq!(d.transition, Transition::Adjusted);
    assert!(page.totals[0].suspended);
    assert_eq!(page.totals[0].actual, 7);
    host(&mut r.g, "delete", "bill.edit", vec![], 9300);
    assert!(version(&mut r.g, "order", "after", 9400).is_none());
    let mut r = r.reopen();
    assert_eq!(r.page("replayed", false, &r.ask()), page);
    assert_eq!(r.reconcile(&a, &report, 9500).unwrap(), adjustment);
    let resolve = Reconciliation::Resolve {
        adjustment: adjustment.id,
        evidence: id("owner resolution"),
    };
    let resolved = r.reconcile(&a, &resolve, 9600).unwrap();
    assert_eq!(r.reconcile(&a, &report, 9700).unwrap(), adjustment);
    assert_eq!(r.reconcile(&a, &resolve, 9800).unwrap(), resolved);
    let final_page = r.page("resolved", false, &r.ask());
    assert_eq!(final_page.entries.len(), page.entries.len() + 1);
    assert!(!final_page.totals[0].suspended);
    assert_eq!(final_page.totals[0].actual, 7);
    assert_eq!(seen(&mut r.g, r.line).spent, 7);
    let (req, q) = r.order("allowed", 1, 4000, false);
    r.g.reserve_metered(&req, &q, at(4000)).unwrap();
}

#[test]
fn correction_preserves_a_prior_cash_settlement() {
    let mut r = Run::new(UnitClass::Cash);
    let a = r.start("cash", 5, false);
    let b = r.start("distinct", 5, false);
    let original = end("measured", 2000, 3100);
    let paid = r.g.finish_metered(&a.lease, &original, at(3200)).unwrap();
    let circular = Reconciliation::Excess {
        evidence: paid.id.0,
        reported: 9,
    };
    let refused = r.reconcile(&a, &circular, 3250).unwrap_err();
    assert_eq!(refused.word.as_str(), "gate.meter_conflict");
    let excess = Reconciliation::Excess {
        evidence: id("late invoice"),
        reported: 9,
    };
    let adjusted = r.reconcile(&a, &excess, 3300).unwrap();
    assert_eq!(
        r.g.finish_metered(&a.lease, &original, at(3400)).unwrap(),
        paid
    );
    let conflict = r.reconcile(&b, &excess, 3400).unwrap_err();
    assert_eq!(conflict.word.as_str(), "gate.meter_conflict");
    let wrong = Reconciliation::Resolve {
        adjustment: paid.id,
        evidence: id("resolution"),
    };
    let denied = r.reconcile(&a, &wrong, 3400).unwrap_err();
    assert_eq!(denied.word.as_str(), "gate.meter_conflict");
    let page = r.page("cash page", false, &r.ask());
    let correction = entry(&page, adjusted.id);
    assert_eq!(
        (correction.corrects, correction.charged, correction.cash),
        (Some(paid.id), 7, Some(7))
    );
    assert_eq!(page.totals[0].cash, Some(9));
    assert_eq!(page.totals[0].exposure, 5);
    assert_eq!(seen(&mut r.g, r.line).spent, 9);
}

#[test]
fn single_entry_policy_and_group_remaining_caps() {
    let mut r = Run::new(UnitClass::Credit);
    let cap = core_decls::setting::SlotValue {
        key: core_line::KEY_CAP,
        place: core_line::cap_place(&r.line),
        value: core_decls::setting::Value::Int(50),
    };
    host(&mut r.g, "cap", "setting.set", encode(&cap), 1750);
    let key = RowKey::by_id(NOTE, id("entry-authority"));
    let body = single_entry(&r.g, UnitClass::Credit);
    host(
        &mut r.g,
        "entry policy",
        "bill.edit",
        encode(&(key.clone(), body)),
        1800,
    );
    let ver: Option<Id> = decode(&host(&mut r.g, "entry ver", "bill.see", encode(&key), 1850));
    let ver = ver.unwrap();

    let (req, mut q) = r.order("lead-turn", 4, 2000, true);
    q.mode = Mode::Turn {
        until: Moment(6000),
        slots: 5,
    };
    q.restrictions = vec![
        Restriction {
            scope: Scope::Provider,
            row: key.clone(),
            version: ver,
            cap: 40,
        },
        Restriction {
            scope: Scope::Account,
            row: key.clone(),
            version: ver,
            cap: 30,
        },
        Restriction {
            scope: Scope::Person(r.lead.0.0),
            row: key.clone(),
            version: ver,
            cap: 15,
        },
    ];
    let a = r.g.reserve_metered(&req, &q, at(2000)).unwrap();

    let mut missing = a.receipt.0.to_stored();
    missing[1..].fill(0);
    for (evidence, reported) in [
        (id("not-excess"), 4),
        (Id::from_stored(&missing).unwrap(), 7),
    ] {
        let report = Reconciliation::Excess { evidence, reported };
        let err = r.reconcile(&a, &report, 2100).unwrap_err();
        assert_eq!(err.word.as_str(), "gate.meter_invalid_end");
    }

    let (req2, mut q2) = r.order("owner-measured", 6, 2050, false);
    q2.mode = Mode::Measured;
    q2.restrictions = vec![
        Restriction {
            scope: Scope::Provider,
            row: key.clone(),
            version: ver,
            cap: 40,
        },
        Restriction {
            scope: Scope::Account,
            row: key.clone(),
            version: ver,
            cap: 30,
        },
    ];
    let b = r.g.reserve_metered(&req2, &q2, at(2050)).unwrap();

    let owner = r.page("entry owner", false, &r.ask());
    let lead_entry = entry(&owner, a.receipt);
    assert_eq!(
        (lead_entry.policy, lead_entry.policy_revision),
        (id("entry-authority"), 7)
    );
    assert_eq!(
        (
            lead_entry.period.as_str(),
            lead_entry.from,
            lead_entry.until
        ),
        ("window-one", Moment(1500), Moment(5000))
    );
    assert_eq!(lead_entry.operation, SpendOperation::Turn(a.lease.effect));
    assert_eq!(lead_entry.cash, Some(0));
    let measured_entry = entry(&owner, b.receipt);
    assert_eq!(measured_entry.cash, None);

    assert_eq!(total_of(&owner, &Group::Line).remaining, Some(40));
    assert_eq!(total_of(&owner, &Group::Line).cash, None);
    assert_eq!(
        total_of(&owner, &Group::Provider("recording".into())).remaining,
        Some(30)
    );
    assert_eq!(
        total_of(
            &owner,
            &Group::Account {
                provider: "recording".into(),
                account: "shared".into(),
            },
        )
        .remaining,
        Some(20)
    );
    assert_eq!(
        total_of(&owner, &Group::Person(r.lead.0.0)).remaining,
        Some(11)
    );
    assert_eq!(
        total_of(&owner, &Group::Person(r.g.first_person().unwrap().0)).remaining,
        None
    );

    let lead = r.page("entry lead", true, &r.ask());
    assert_eq!(total_of(&lead, &Group::Line).remaining, None);
    assert_eq!(
        total_of(&lead, &Group::Provider("recording".into())).remaining,
        None
    );
    assert_eq!(
        total_of(
            &lead,
            &Group::Account {
                provider: "recording".into(),
                account: "shared".into(),
            },
        )
        .remaining,
        None
    );
    assert_eq!(
        total_of(&lead, &Group::Person(r.lead.0.0)).remaining,
        Some(11)
    );
    assert_eq!(total_of(&lead, &Group::Line).cash, Some(0));

    // The terminal report itself is evidence, even without a recorded start.
    let evidence = id("verified held usage");
    let report = Reconciliation::Excess {
        evidence,
        reported: 7,
    };
    let adjustment = r.reconcile(&a, &report, 9300).unwrap();
    let page = r.page("held correction", true, &r.ask());
    assert_eq!(page.entries.len(), 3);
    let adjusted = entry(&page, adjustment.id);
    let settled = entry(&page, adjusted.corrects.unwrap());
    assert_eq!(settled.transition, Transition::Settled);
    assert_eq!(settled.evidence, Some(evidence));
    assert_eq!((settled.charged, settled.reported), (4, Some(7)));
    assert_eq!(settled.occupied_ms, None);
    assert_eq!(adjusted.transition, Transition::Adjusted);
    assert_eq!((adjusted.charged, adjusted.returned), (3, 0));
    assert!(adjusted.suspended);
    let person = total_of(&page, &Group::Person(q.person));
    assert_eq!((person.actual, person.exposure, person.slots), (7, 0, 0));
    assert_eq!((person.remaining, person.cash), (Some(8), Some(0)));
    assert!(person.suspended);

    let mut r = r.reopen();
    assert_eq!(r.reconcile(&a, &report, 9400).unwrap(), adjustment);
    let reading = r.g.read_metered(q.effect, at(9500)).unwrap().unwrap();
    assert_eq!(reading.stage, Stage::Settled);
    assert_eq!((reading.count.spent, reading.count.held), (7, 6));
    assert_eq!((reading.hold.charged, reading.hold.reported), (4, Some(7)));
    assert_eq!(r.page("held replay", true, &r.ask()), page);
}

#[test]
fn pinned_entry_at_log_place_and_vault_reach_lead_and_conflict_order() {
    let mut r = Run::new(UnitClass::Cash);
    // Give the lead a Vault-reach SPEND grant so a call at log_place reaches the line at home().
    let give = core_grant::fold::Give {
        holder: core_decls::grant::Holder::person(r.lead.0),
        role: None,
        powers: [SPEND].into_iter().collect(),
        reach: core_grant::Reach::Vault,
        kind: core_grant::GrantKind::Ordinary,
        line_maxima: Default::default(),
        widens: None,
    };
    host(
        &mut r.g,
        "vault-spend-grant",
        "grant.give",
        encode(&give),
        1720,
    );

    // Build a single postcard Entry whose Limit uses log_place() and Class::Credit on a Cash line.
    let owner = r.g.first_person().unwrap();
    let signed = core_pack_api::SigningAct {
        act: id("log-place-entry"),
        who: Holder::person(owner),
        at: Moment(1200),
    };
    let line_key = ("recording", owner.0, UnitClass::Credit, UNIT);
    let (any, anyone) = (None::<&str>, None::<Id>);
    let scope = (
        line_key,
        core_vault::log::log_place(),
        any,
        anyone,
        anyone,
        any,
        any,
    );
    let windows = vec![("w-log", Moment(1500), Moment(5000), 30u64)];
    let limit = (
        scope,
        Vec::<String>::new(),
        owner.0,
        3u8,
        Moment(1200),
        Moment(6000),
        "UTC",
        windows,
        30u64,
        Some((1000u64, 1u64)),
        Some(5u32),
        id("permission"),
    );
    let change = (
        "log-plan",
        core_vault::log::log_place(),
        9u64,
        None::<Id>,
        "policy",
        Moment(1200),
        vec![limit],
    );
    let key = RowKey::by_id(NOTE, id("log-place-entry"));
    host(
        &mut r.g,
        "log entry",
        "bill.edit",
        encode(&(key.clone(), encode(&(signed, change)))),
        1800,
    );
    let ver: Id =
        decode::<Option<Id>>(&host(&mut r.g, "log ver", "bill.see", encode(&key), 1850)).unwrap();

    let (req1, mut q1) = r.order("cash-lead", 4, 2000, true);
    q1.restrictions = vec![
        Restriction {
            scope: Scope::Provider,
            row: key.clone(),
            version: ver,
            cap: 20,
        },
        Restriction {
            scope: Scope::Account,
            row: key.clone(),
            version: ver,
            cap: 18,
        },
        Restriction {
            scope: Scope::Person(r.lead.0.0),
            row: key.clone(),
            version: ver,
            cap: 12,
        },
    ];
    let a = r.g.reserve_metered(&req1, &q1, at(2000)).unwrap();
    done(r.g.call_metered(req1, &q1, &a, at(2000)));

    let (req2, mut q2) = r.order("cash-owner", 10, 2050, false);
    q2.restrictions = vec![
        Restriction {
            scope: Scope::Provider,
            row: key.clone(),
            version: ver,
            cap: 20,
        },
        Restriction {
            scope: Scope::Account,
            row: key.clone(),
            version: ver,
            cap: 18,
        },
    ];
    let b = r.g.reserve_metered(&req2, &q2, at(2050)).unwrap();
    done(r.g.call_metered(req2, &q2, &b, at(2050)));

    // Lead calling at log_place() with Reach::Vault still sees its own entries and Person remaining.
    let lead_page: SpendPage = decode(
        &done(r.call(
            "lead at log",
            true,
            encode(&r.ask()),
            core_vault::log::log_place(),
        ))
        .0,
    );
    assert_eq!(lead_page.entries.len(), 2);
    let e = entry(&lead_page, a.receipt);
    assert_eq!((e.policy, e.policy_revision), (id("log-place-entry"), 9));
    assert_eq!(
        (e.period.as_str(), e.from, e.until),
        ("w-log", Moment(1500), Moment(5000))
    );
    assert_eq!(total_of(&lead_page, &Group::Line).remaining, None);
    assert_eq!(
        total_of(&lead_page, &Group::Person(r.lead.0.0)).remaining,
        Some(8)
    );

    // Reusing lease a excess evidence on lease b (even where reported <= b.amount) is meter_conflict.
    let excess = Reconciliation::Excess {
        evidence: id("shared-excess-proof"),
        reported: 7,
    };
    r.reconcile(&a, &excess, 2200).unwrap();
    let reused = r.reconcile(&b, &excess, 2300).unwrap_err();
    assert_eq!(reused.word.as_str(), "gate.meter_conflict");
}

#[test]
fn balances_use_the_cap_of_each_dimension_even_when_the_line_is_full() {
    let mut r = Run::new(UnitClass::Credit);
    let cap = core_decls::setting::SlotValue {
        key: core_line::KEY_CAP,
        place: core_line::cap_place(&r.line),
        value: core_decls::setting::Value::Int(5),
    };
    host(&mut r.g, "cap", "setting.set", encode(&cap), 1750);
    let (req, mut q) = r.order("bounded", 5, 2000, true);
    q.restrictions[0].cap = 12;
    q.restrictions.push(Restriction {
        scope: Scope::Person(q.person),
        cap: 20,
        ..q.restrictions[0].clone()
    });
    let a = r.g.reserve_metered(&req, &q, at(2000)).unwrap();
    done(r.g.call_metered(req, &q, &a, at(2000)));
    let report = Reconciliation::Excess {
        evidence: id("final usage"),
        reported: 8,
    };
    let adjustment = r.reconcile(&a, &report, 7000).unwrap();
    let mut ask = r.ask();
    ask.size = 1;
    let page = r.page("separate caps", false, &ask);
    assert_eq!(page.entries.len(), 1);
    assert!(page.next.is_some());
    let balances: Vec<_> = page.totals.iter().map(|t| t.remaining).collect();
    assert_eq!(balances, [Some(0), Some(4), Some(17), Some(12), None]);
    for t in page.totals {
        assert_eq!((t.actual, t.exposure, t.slots, t.cash), (8, 0, 0, Some(0)));
        assert!(t.suspended);
    }
    let mut r = r.reopen();
    let lead = r.page("personal cap", true, &ask);
    let balances: Vec<_> = lead.totals.iter().map(|t| t.remaining).collect();
    assert_eq!(balances, [None, None, None, Some(12), None]);
    let resolve = Reconciliation::Resolve {
        adjustment: adjustment.id,
        evidence: id("owner accepts"),
    };
    let receipt = r.reconcile(&a, &resolve, 9300).unwrap();
    ask.size = 500;
    let page = r.page("after resolution", true, &ask);
    let e = entry(&page, receipt.id);
    assert_eq!(e.transition, Transition::Resolved);
    assert_eq!((e.charged, e.returned, e.exposure), (0, 0, 0));
    assert!(page.totals.iter().all(|t| !t.suspended && t.actual == 8));
}

#[test]
fn booked_period_and_person_limit_survive_grant_paging() {
    let mut r = Run::new(UnitClass::Credit);
    let cap = core_decls::setting::SlotValue {
        key: core_line::KEY_CAP,
        place: core_line::cap_place(&r.line),
        value: core_decls::setting::Value::Int(35),
    };
    host(&mut r.g, "cap", "setting.set", encode(&cap), 1750);
    let (req, mut q) = r.order("before boundary", 4, 2000, true);
    q.restrictions.push(Restriction {
        scope: Scope::Person(q.person),
        cap: 12,
        ..q.restrictions[0].clone()
    });
    let a = r.g.reserve_metered(&req, &q, at(2000)).unwrap();
    done(r.g.call_metered(req, &q, &a, at(2000)));
    let (later, other) = r.order("at boundary", 8, 5000, false);
    let b = r.g.reserve_metered(&later, &other, at(5000)).unwrap();
    let e = end("confirmed late", 2000, 4001);
    let paid = r.g.finish_metered(&a.lease, &e, at(6200)).unwrap();
    let mut ask = r.ask();
    let owner = r.page("earlier", false, &ask);
    let line = &owner.totals[0];
    assert_eq!(
        (line.actual, line.exposure, line.remaining),
        (3, 0, Some(24))
    );
    let receipt =
        r.g.read_metered(q.effect, at(7100))
            .unwrap()
            .unwrap()
            .receipts
            .remove(0);
    assert_eq!(entry(&owner, paid.id).under, receipt.under);
    let lead = r.page("personal", true, &ask);
    let grant = entry(&lead, a.receipt).under[0];
    ask.under = Some(grant);
    ask.size = 1;
    let filtered = r.page("personal grant", true, &ask);
    assert_eq!(filtered.totals, lead.totals);
    assert!(filtered.next.is_some());
    assert_eq!(
        total_of(&filtered, &Group::Person(q.person)).remaining,
        Some(9)
    );
    assert_eq!(filtered.totals[0].remaining, None);
    let owner_grant = r.page("owner by grant", false, &ask);
    assert_eq!(owner_grant.entries.len(), 1);
    assert_eq!(owner_grant.next, filtered.next);
    assert_eq!(total_of(&owner_grant, &Group::Line), line);
    let by_grant = ask.clone();
    ask.under = None;
    ask.from = Moment(1200);
    ask.to = Moment(6000);
    let later = r.page("effective interval", false, &ask);
    assert_eq!(entry(&later, b.receipt).period, "plan");
    assert_eq!(later.totals[0].remaining, Some(24));
    assert_eq!(later.totals[0].exposure, 8);

    // A plain paid call uses line room but adds no metered receipt to either period.
    let (legacy, _) = r.order("unmetered", 5, 9200, false);
    done(r.g.call(legacy, at(9200)));
    let count = seen(&mut r.g, r.line);
    assert_eq!((count.spent, count.held), (8, 8));
    let mut r = r.reopen();
    assert_eq!(seen(&mut r.g, r.line), count);
    for (name, query, mut expected) in [
        ("earlier after charge", r.ask(), owner),
        ("later after charge", ask, later),
        ("grant after charge", by_grant, owner_grant),
    ] {
        expected.totals[0].remaining = Some(19);
        assert_eq!(r.page(name, false, &query), expected);
    }
    assert_eq!(r.page("still personal", true, &r.ask()), lead);
}

#[test]
fn adjusted_use_stays_in_the_issuers_signed_window() {
    use core_decls::setting::{SettingPlace, SlotValue, Value};
    use core_store::{FolderFiles, Store};

    let mut r = Run::new(UnitClass::Credit);
    let place = SettingPlace::Item(r.line.0);
    let slot = SlotValue {
        key: WINDOW,
        place,
        value: Value::Map(
            [
                ("from".into(), Value::Int(1800)),
                ("until".into(), Value::Int(3000)),
                ("cap".into(), Value::Int(10)),
                ("provider".into(), Value::Text("recording".into())),
            ]
            .into(),
        ),
    };
    host(
        &mut r.g,
        "signed window",
        "setting.set",
        encode(&slot),
        1800,
    );
    drop(r.g);
    let row = core_setting::value_row_key(&WINDOW, &place);
    let version = {
        let root = r.fixture.0.path();
        let vault = root.join("vault");
        let mut keys = Keystore::open(&root.join("keys")).unwrap();
        let (_, key) = keys.file_key_for_folder(&vault).unwrap();
        let (store, _) = Store::open_on(
            Arc::new(FolderFiles::new(&vault)),
            key,
            core_gate::open::FORMAT_STAMP,
        )
        .unwrap();
        store.snapshot().get(&row).unwrap().version()
    };
    r.g = r.fixture.open(1900);
    let (req, mut q) = r.order("signed draw", 4, 2000, false);
    q.restrictions = vec![Restriction {
        scope: Scope::Provider,
        row,
        version,
        cap: 10,
    }];
    let a = r.g.reserve_metered(&req, &q, at(2000)).unwrap();
    let report = Reconciliation::Excess {
        evidence: id("signed usage"),
        reported: 7,
    };
    let correction = r.reconcile(&a, &report, 2200).unwrap();
    let mut r = r.reopen();
    let (attempt, mut next) = r.order("another draw", 1, 2500, false);
    next.restrictions = q.restrictions.clone();
    let blocked = r.g.reserve_metered(&attempt, &next, at(2500)).unwrap_err();
    assert_eq!(blocked.word.as_str(), "gate.meter_no_room");
    let resolve = Reconciliation::Resolve {
        adjustment: correction.id,
        evidence: id("window resolution"),
    };
    r.reconcile(&a, &resolve, 2600).unwrap();
    let (attempt, mut next) = r.order("above room", 4, 2700, false);
    next.restrictions = q.restrictions.clone();
    let short = r.g.reserve_metered(&attempt, &next, at(2700)).unwrap_err();
    assert_eq!(short.word.as_str(), "gate.meter_no_room");
    let (req, mut next) = r.order("fills window", 3, 2800, false);
    next.restrictions = q.restrictions;
    let fits = r.g.reserve_metered(&req, &next, at(2800)).unwrap();
    r.return_unsent(&fits, "late release", 3400);
    let ask = SpendAsk {
        from: Moment(1800),
        to: Moment(3000),
        ..r.ask()
    };
    let page = r.page("same window", false, &ask);
    let total = total_of(&page, &Group::Provider(q.provider));
    assert_eq!((total.actual, total.remaining), (7, Some(3)));
    assert_eq!(total.returned, 3);
    assert!(!total.suspended);
}
