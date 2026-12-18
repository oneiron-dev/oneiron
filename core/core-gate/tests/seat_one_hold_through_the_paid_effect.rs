//! A CPU-only issuer with an installed pack and a biller that reads the journal at send.
use core_base::{
    Id, Purpose,
    register::{Name, Refusal},
};
use core_gate::core_body::part_b::{checkin, line::LineSeen, people};
use core_gate::effect::{IntentKey, IntentState, LookUp, OutsidePort, SendOutcome};
use core_gate::meter::*;
use core_gate::open::{FORMAT_STAMP, OpenArgs, Start, StoreAt};
use core_gate::tick::TickBudget;
use core_gate::{CallAnswer, CallId, CallReq, Gate, Ports, Receipt, ReceiptEnd, Times};
use core_line::{
    HeldFor, HoldRequest, HoldStage, IssuerRequest, LineId, LineSpec, Unit, UnitClass,
};
use core_machine::MachineId;
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    HookOutcome, HookPoint, InnerCall, Pin, Undo, VerbDecl, Version,
};
use core_rows::{
    scope::{Moment, Place},
    store::{Expected, RowKey, View},
};
use core_secret::Keystore;
use core_store::{FolderFiles, Relaxed, Store};
use serde::{Serialize, de::DeserializeOwned};
use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};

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
    d.effects = vec![EffectDecl {
        name: USE,
        guarded: false,
    }];
    let mut send =
        core_pack_api::PortOperation::new(SEND, core_pack_api::Reach::EffectOutside, FORM, FORM);
    send.look_up = true;
    send.safe_to_repeat = true;
    d.ports_offered = vec![core_pack_api::PortDecl::new(WIRE, FORM, FORM).with(send)];
    let mut buy = VerbDecl::write(
        BUY,
        FORM,
        FORM,
        core_checkin::classes::OUTBOUND_SEND,
        Undo::OneWay,
        &[USE],
    )
    .calling(WIRE, SEND);
    buy.losses = vec![core_decls::setting::Loss::MoneyLeaving];
    buy.money = Some(core_pack_api::MoneyOut {
        quote: core_pack_api::Quote::Input { unit: UNIT },
        payer: core_pack_api::PayerLine::Input,
    });
    let inner = VerbDecl::write(
        INNER,
        FORM,
        FORM,
        core_checkin::classes::REVERSIBLE_WORK,
        Undo::OneWay,
        &[USE],
    )
    .calling(WIRE, SEND);
    d.grant_asked.powers.insert(INNER);
    d.verbs = vec![buy, inner];
    d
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
        _: &ActContext,
        _: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let args = decode::<ActInput>(input).args;
        let mut answer = Answer::default();
        if name == &BUY && args == b"nested" {
            match core.call_verb(
                &INNER,
                &ActInput {
                    args,
                    ..Default::default()
                }
                .encode(),
            ) {
                InnerCall::Held(h) => answer.waits_on = Some(h),
                InnerCall::Refused(r) => return Err(r),
                InnerCall::Done(_) | InnerCall::DoneNotAtHand(_) => {}
            }
        } else if args != b"local" {
            let n = if args == b"twice" { 2 } else { 1 };
            for _ in 0..n {
                core.call_port(&core_pack_api::PortCall::new(WIRE, SEND), &args, None)
                    .journalled()?;
            }
            if args == b"fault" {
                // Force the Store's compare at the intent commit to fail.
                answer.batch = answer.batch.expect(
                    RowKey::by_id(Name::new("bill.missing"), id("absent")),
                    Expected::Present,
                );
            }
        }
        answer.output = b"started".to_vec();
        Ok(answer)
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
        input: ActInput {
            args,
            ..Default::default()
        }
        .encode(),
        presented: g.present_signing_key(call, at(ms)).unwrap(),
        place: core_vault::log::log_place(),
        for_whom: None,
    };
    done(g.call(req, at(ms))).0
}
fn tick(g: &mut Gate, t: u64) {
    let report = g.tick(at(t), TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
}

struct Biller {
    root: PathBuf,
    key: Arc<core_secret::FileKey>,
    sent: Mutex<Vec<core_line::HoldRow>>,
    lookup: AtomicUsize,
}
impl Biller {
    fn sends(&self) -> usize {
        self.sent.lock().unwrap().len()
    }
    fn answer() -> Vec<u8> {
        core_pack_api::FarAnswer {
            status: 200,
            body: b"accepted".to_vec(),
            ..Default::default()
        }
        .encode()
    }
    fn disk(&self) -> core_store::Snapshot {
        let folder = self.root.join("vault");
        let key = self.key.clone();
        let reader = Relaxed {
            second_reader: true,
            ..Default::default()
        };
        let (store, _) = Store::open_on_relaxed(
            Arc::new(FolderFiles::new(&folder)),
            key,
            FORMAT_STAMP,
            reader,
        )
        .unwrap();
        store.snapshot()
    }
}
impl OutsidePort for Biller {
    fn send(&self, act: Id, _request: &[u8]) -> SendOutcome {
        let view = self.disk();
        let key = IntentKey {
            call: CallId(act),
            number: 0,
        };
        let intent = core_gate::effect::rows::read_intent(&view, &key)
            .unwrap()
            .unwrap();
        assert_eq!(
            (intent.tries, intent.state),
            (1, IntentState::IntentWritten)
        );
        let hold = core_line::read_hold_row(&view, &intent.hold.unwrap()).unwrap();
        let count = core_line::read_line_count(&view, &hold.line).unwrap();
        assert_eq!(hold.stage, HoldStage::Held);
        assert_eq!(count.held, hold.amount);
        self.sent.lock().unwrap().push(hold);
        if self.lookup.load(Ordering::SeqCst) < 2 {
            SendOutcome::Unknown
        } else {
            SendOutcome::Sent {
                answer: Self::answer(),
            }
        }
    }
    fn look_up(&self, _: Id, _: &[u8]) -> LookUp {
        match self.lookup.load(Ordering::SeqCst) {
            0 => LookUp::NotThere,
            1 => LookUp::CannotTell,
            _ => LookUp::Sent {
                answer: Self::answer(),
            },
        }
    }
}
struct Fixture {
    _dir: tempfile::TempDir,
    bill: Arc<Biller>,
}
impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let mut keys = Keystore::open(&dir.path().join("keys")).unwrap();
        let (_, key) = keys.file_key_for_folder(&dir.path().join("vault")).unwrap();
        let bill = Arc::new(Biller {
            key: Arc::new(key),
            root: dir.path().into(),
            sent: Mutex::new(vec![]),
            lookup: AtomicUsize::new(2),
        });
        Self { _dir: dir, bill }
    }
    fn open(&self, t: u64) -> Gate {
        let mut ports = Ports::default();
        ports.outside.insert(WIRE, self.bill.clone());
        Gate::open(OpenArgs {
            store: StoreAt::Folder(self.bill.root.join("vault")),
            keystore: Keystore::open(&self.bill.root.join("keys")).unwrap(),
            compiled: vec![declaration()],
            bodies: vec![Arc::new(Body)],
            ports,
            start: Start::OwnersKey,
            first_person: "Anne".into(),
            times: at(t),
        })
        .unwrap()
    }
    fn installed(&self) -> Gate {
        let mut g = self.open(1000);
        host(
            &mut g,
            "install",
            "pack.install",
            declaration().encode(),
            1100,
        );
        tick(&mut g, 1110);
        g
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
fn setup(class: UnitClass) -> (Fixture, Gate, LineId) {
    let f = Fixture::new();
    let mut g = f.installed();
    let person = g.first_person().unwrap().0;
    let l = line(&mut g, person, class);
    (f, g, l)
}
fn order(
    g: &Gate,
    l: LineId,
    client: &str,
    action: &str,
    amount: u64,
    ms: u64,
) -> (CallReq, Quote) {
    let call = CallId::of(&[client.as_bytes(), action.as_bytes()]);
    let input = ActInput {
        payer: Some(l.0),
        amount: Some(amount),
        args: action.as_bytes().to_vec(),
        ..Default::default()
    }
    .encode();
    let req = CallReq {
        call,
        verb: BUY,
        input,
        place: home(),
        presented: g.present_signing_key(call, at(ms)).unwrap(),
        for_whom: None,
    };
    let request = IssuerRequest {
        issuer: MachineId(g.machine()),
        generation: 1,
        hold: HoldRequest {
            line: l,
            amount,
            unit: Unit::new(UnitClass::Cash, UNIT),
            held_for: HeldFor::Act(call.0),
        },
    };
    let quote = Quote {
        request,
        effect: id(&format!("{client}:{action}")),
        client: MachineId(id(client)),
        person: g.first_person().unwrap().0,
        provider: "recording".into(),
        account: "shared".into(),
        parents: vec![],
        mode: Mode::Measured,
        quantum_ms: 1000,
        units: 1,
        restrictions: vec![],
    };
    (req, quote)
}
fn read(g: &Gate, a: &Admission) -> Reading {
    let r = g.read_metered(a.lease.effect, at(9000)).unwrap().unwrap();
    assert_eq!(&r.admission, a);
    assert_eq!(
        (r.hold.line, r.hold.generation, r.hold.hold, r.hold.take),
        (a.lease.line, a.lease.generation, a.lease.hold, a.lease.take)
    );
    assert_eq!(r.receipts[0].id, a.receipt);
    assert!(
        r.receipts[0]
            .changed
            .contains(&core_line::hold_key(&a.lease.hold))
    );
    r
}
fn live(g: &Gate, a: &Admission, stage: Stage, held: u64, spent: u64) -> Reading {
    let r = read(g, a);
    assert_eq!(r.stage, stage);
    assert_eq!(r.hold.stage, HoldStage::Held);
    assert_eq!((r.count.held, r.count.spent), (held, spent));
    assert_eq!(
        (r.hold.charged, r.hold.reported, r.hold.given_back),
        (0, None, None)
    );
    r
}
fn end(name: &str, start: u64, empty: u64) -> End {
    End::Measured {
        evidence: id(name),
        start: Moment(start),
        empty: Moment(empty),
    }
}
fn settle(g: &mut Gate, a: &Admission, e: &End, cost: u64) -> Reading {
    let receipt = g.finish_metered(&a.lease, e, at(8000)).unwrap();
    assert!(
        receipt
            .changed
            .contains(&core_line::hold_key(&a.lease.hold))
    );
    let r = read(g, a);
    assert_eq!(r.receipts.last(), Some(&receipt));
    assert_eq!(r.stage, Stage::Settled);
    assert_eq!(
        (r.hold.stage, r.hold.charged, r.hold.reported),
        (HoldStage::Spent, cost, Some(cost))
    );
    assert_eq!(r.count.held, 0);
    assert!(!r.indexed);
    assert_eq!(g.finish_metered(&a.lease, e, at(8100)).unwrap(), receipt);
    assert_eq!(read(g, a), r);
    r
}

#[test]
fn issuer_race_and_commit_fault() {
    let (f, mut g, l) = setup(UnitClass::Cash);
    let cap = core_decls::setting::SlotValue {
        key: core_line::KEY_CAP,
        place: core_line::cap_place(&l),
        value: core_decls::setting::Value::Int(10),
    };
    host(&mut g, "cap", "setting.set", encode(&cap), 1800);
    let (bad, q) = order(&g, l, "A", "fault", 7, 1900);
    let a = g.reserve_metered(&bad, &q, at(1900)).unwrap();
    denied(g.call_metered(bad, &q, &a, at(1900)), "gate.stale");
    tick(&mut g, 1950);
    assert_eq!(f.bill.sends(), 0);
    assert!(live(&g, &a, Stage::Held, 7, 0).intents.is_empty());
    let unsent = End::NotSent {
        evidence: id("rejected before commit"),
    };
    g.finish_metered(&a.lease, &unsent, at(1960)).unwrap();
    assert_eq!(read(&g, &a).stage, Stage::Returned);
    // Race authenticated issuer clients; Gate serializes the draws, not the clients.
    let seven = order(&g, l, "A", "seven", 7, 2000);
    let five = order(&g, l, "B", "five", 5, 2000);
    assert_ne!(seven.1.client, five.1.client);
    let (tx, rx) = std::sync::mpsc::channel();
    let barrier = std::sync::Barrier::new(2);
    std::thread::scope(|scope| {
        for (req, q) in [seven, five] {
            let tx = tx.clone();
            let start = &barrier;
            scope.spawn(move || {
                let wire = encode(&q);
                start.wait();
                tx.send((req, wire)).unwrap();
            });
        }
    });
    let (r1, wire) = rx.recv().unwrap();
    let q: Quote = decode(&wire);
    let a: Admission = decode(&encode(&g.reserve_metered(&r1, &q, at(2000)).unwrap()));
    let (r2, wire) = rx.recv().unwrap();
    let q2: Quote = decode(&wire);
    assert_eq!(
        g.reserve_metered(&r2, &q2, at(2000))
            .unwrap_err()
            .word
            .as_str(),
        "gate.meter_no_room"
    );
    assert!(g.read_metered(q2.effect, at(2000)).unwrap().is_none());
    denied(g.call(r1.clone(), at(2000)), "gate.meter_conflict");
    denied(g.call_metered(r2, &q2, &a, at(2000)), "gate.meter_conflict");
    let other = Admission {
        receipt: core_gate::ReceiptId(id("forged")),
        ..a.clone()
    };
    denied(
        g.call_metered(r1.clone(), &q, &other, at(2000)),
        "gate.meter_conflict",
    );
    done(g.call_metered(r1, &q, &a, at(2000)));
    tick(&mut g, 2100);
    let r = live(&g, &a, Stage::Accepted, q.request.hold.amount, 0);
    assert_eq!(f.bill.sent.lock().unwrap().as_slice(), &[r.hold]);
    assert_eq!(seen(&mut g, l).held, q.request.hold.amount);
}

fn invite(g: &mut Gate) -> (core_people::PersonId, Keystore, core_secret::KeyHandle) {
    let invitation = people::InviteArgs {
        kind: core_people::PersonKind::Human,
        label: "Bob".into(),
        lasts: 86_400_000,
        by_link: true,
        asks_account: false,
    };
    let link: core_gate::call::HandedValue = decode(&host(
        g,
        "invite",
        "people.invite",
        encode(&invitation),
        1200,
    ));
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
            input: ActInput {
                args: encode(&args),
                ..Default::default()
            }
            .encode(),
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
        powers: [BUY, INNER].into_iter().collect(),
        reach: core_grant::Reach::At(home()),
        kind: core_grant::GrantKind::Ordinary,
        line_maxima: Default::default(),
        widens: None,
    };
    host(g, "grant", "grant.give", encode(&give), 1400);
    let author = core_checkin::Author::PolicyHolder(g.first_person().unwrap());
    let about = core_checkin::Subject::Class(core_checkin::classes::OUTBOUND_SEND);
    let whom = core_checkin::Whom::Person(bob.person);
    let reach = core_grant::Reach::Vault;
    let mode = core_checkin::ModeRow {
        id: core_checkin::mode_row_id(&about, &reach, &whom, &author),
        about,
        at: reach,
        whom,
        author,
        mode: core_checkin::Mode::NeverAsk,
    };
    host(
        g,
        "mode",
        "checkin.write_mode_row",
        encode(&checkin::ModeChange::Put(mode)),
        1500,
    );
    (bob.person, keys, key)
}

#[test]
fn metered_reopen_chain() {
    let f = Fixture::new();
    let mut g = f.installed();
    let (bob, keys, key) = invite(&mut g);
    let l = line(&mut g, bob.0, UnitClass::Cash);
    let (mut req, mut q) = order(&g, l, "remote", "nested", 8, 2000);
    let challenge = g.challenge_for(req.call, at(2000));
    req.presented = core_people::Presented::Key {
        key: keys.public(&key).unwrap(),
        signature: keys
            .sign(
                &key,
                core_people::proof::PURPOSE_CALLER_PROOF,
                &challenge.message(),
            )
            .unwrap(),
    };
    q.person = bob.0;
    let a = g.reserve_metered(&req, &q, at(2000)).unwrap();
    drop(g);
    let mut g = f.open(2010);
    assert_eq!(g.reserve_metered(&req, &q, at(2010)).unwrap(), a);
    assert_eq!(live(&g, &a, Stage::Held, 8, 0).receipts.len(), 1);
    let held = g.call_metered(req.clone(), &q, &a, at(2050));
    assert!(matches!(held, CallAnswer::Held { .. }), "{held:?}");
    let waiting = live(&g, &a, Stage::Held, 8, 0);
    assert!(
        waiting
            .receipts
            .iter()
            .any(|r| r.verb == INNER && r.end == ReceiptEnd::Held)
    );
    assert!(matches!(
        g.call_metered(req.clone(), &q, &a, at(2051)),
        CallAnswer::Held { .. }
    ));
    assert_eq!(read(&g, &a), waiting);
    drop(g);
    let mut g = f.open(2100);
    let asks: Vec<checkin::OpenAskSeen> =
        decode(&host(&mut g, "asks", "checkin.open_asks", vec![], 2200));
    let ask = asks.iter().find(|a| a.asker == bob).unwrap();
    let go = checkin::AnswerArgs {
        ask: ask.ask,
        effect: ask.effect,
        reply: core_checkin::Reply::ApproveOnce,
        proof: core_checkin::ProofKind::ConfirmByHand,
    };
    f.bill.lookup.store(0, Ordering::SeqCst);
    host(&mut g, "approve", "checkin.answer", encode(&go), 2300);
    tick(&mut g, 2400);
    assert_eq!(f.bill.sends(), 1, "{:?}", read(&g, &a));
    let unknown = live(&g, &a, Stage::Unknown, 8, 0);
    assert_eq!(unknown.intents[0].1, IntentState::Unknown);
    assert_eq!(unknown.hold, f.bill.sent.lock().unwrap()[0]);
    // Run indexes Done tries, not a still-running sender.
    assert!(!unknown.indexed);
    let sender = core_run::open_try_of(&f.bill.disk(), unknown.intents[0].0.work()).unwrap();
    assert_eq!(sender.record().hold, Some(a.lease.hold));
    f.bill.lookup.store(1, Ordering::SeqCst);
    drop(g);
    let mut g = f.open(2450);
    tick(&mut g, 2500);
    live(&g, &a, Stage::Unknown, 8, 0);
    f.bill.lookup.store(2, Ordering::SeqCst);
    tick(&mut g, 2600);
    let accepted = live(&g, &a, Stage::Accepted, 8, 0);
    assert!(accepted.indexed);
    drop(g);
    let mut g = f.open(2700);
    tick(&mut g, 2800);
    done(g.call_metered(req, &q, &a, at(2900)));
    assert_eq!(f.bill.sends(), 1);
    let e = end("empty", 3000, 4001);
    let r = settle(&mut g, &a, &e, 2);
    drop(g);
    let mut g = f.open(8200);
    assert_eq!(read(&g, &a), r);
    assert_eq!(
        g.finish_metered(&a.lease, &e, at(8300)).unwrap(),
        *r.receipts.last().unwrap()
    );
    assert_eq!(seen(&mut g, l).spent, 2);
}

#[test]
fn subscription_start_and_end() {
    let (f, mut g, l) = setup(UnitClass::Credit);
    let (turn, mut q) = order(&g, l, "A", "turn", 6, 2000);
    let row = core_line::line_key(&l);
    let version = f.bill.disk().get(&row).unwrap().version();
    let parent = id("subscription group");
    q.parents.push(parent);
    q.restrictions.push(Restriction {
        scope: Scope::Tree(parent),
        row,
        version,
        cap: 6,
    });
    let (job, mut jq) = order(&g, l, "B", "job", 4, 2000);
    q.request.hold.unit.class = UnitClass::Credit;
    jq.request.hold.unit.class = UnitClass::Credit;
    q.mode = Mode::Turn {
        until: Moment(7001),
        slots: 1,
    };
    jq.mode = Mode::Job {
        maximum_ms: 3100,
        slots: 1,
    };
    let mut stale = q.clone();
    stale.restrictions[0].version = id("old");
    assert_eq!(
        g.reserve_metered(&turn, &stale, at(2000))
            .unwrap_err()
            .word
            .as_str(),
        "gate.meter_unavailable"
    );
    let a = g.reserve_metered(&turn, &q, at(2000)).unwrap();
    done(g.call_metered(turn, &q, &a, at(2000)));
    tick(&mut g, 2100);
    drop(g);
    let mut g = f.open(2200);
    tick(&mut g, 2300);
    let r = live(&g, &a, Stage::Accepted, 6, 0);
    assert_eq!((r.slots_used, r.cash), (1, Some(0)));
    let mut job = job;
    job.presented = g.present_signing_key(job.call, at(2400)).unwrap();
    assert_eq!(
        g.reserve_metered(&job, &jq, at(2400))
            .unwrap_err()
            .word
            .as_str(),
        "gate.meter_no_room"
    );
    let e = end("turn empty", 2100, 3101);
    let r = g.finish_metered(&a.lease, &e, at(3200)).unwrap();
    assert_eq!(g.finish_metered(&a.lease, &e, at(3300)).unwrap(), r);
    let r = read(&g, &a);
    assert_eq!((r.slots_used, r.count.spent, r.cash), (0, 2, Some(0)));
    job.presented = g.present_signing_key(job.call, at(3400)).unwrap();
    jq.parents = q.parents.clone();
    assert_eq!(
        g.reserve_metered(&job, &jq, at(3400))
            .unwrap_err()
            .word
            .as_str(),
        "gate.meter_unavailable"
    );
    jq.restrictions = q.restrictions.clone();
    let a = g.reserve_metered(&job, &jq, at(3400)).unwrap();
    done(g.call_metered(job, &jq, &a, at(3400)));
    tick(&mut g, 3500);
    assert_eq!(live(&g, &a, Stage::Accepted, 4, 2).slots_used, 1);
    let r = settle(&mut g, &a, &end("job empty", 3500, 4500), 1);
    assert_eq!((r.count.spent, r.slots_used, r.cash), (3, 0, Some(0)));
    assert_eq!(f.bill.sends(), 2);
}

#[test]
fn measured_hold_survives_all_settlers() {
    let (f, mut g, l) = setup(UnitClass::Cash);
    let (multi, mq) = order(&g, l, "A", "twice", 5, 1800);
    let ma = g.reserve_metered(&multi, &mq, at(1800)).unwrap();
    denied(
        g.call_metered(multi, &mq, &ma, at(1800)),
        "gate.meter_conflict",
    );
    tick(&mut g, 1900);
    assert_eq!(f.bill.sends(), 0);
    assert!(live(&g, &ma, Stage::Held, 5, 0).intents.is_empty());
    g.finish_metered(
        &ma.lease,
        &End::NotSent {
            evidence: id("no double"),
        },
        at(1910),
    )
    .unwrap();
    let (req, q) = order(&g, l, "A", "local", 7, 2000);
    let a = g.reserve_metered(&req, &q, at(2000)).unwrap();
    done(g.call_metered(req, &q, &a, at(2000)));
    tick(&mut g, 2100);
    let r = live(&g, &a, Stage::Accepted, 7, 0);
    assert!(!r.indexed && r.intents.is_empty());
    for bad in [
        end("inverted", 2100, 2099),
        end("early", 1500, 2000),
        end("future", 2100, 4000),
    ] {
        assert_eq!(
            g.finish_metered(&a.lease, &bad, at(2200))
                .unwrap_err()
                .word
                .as_str(),
            "gate.meter_invalid_end"
        );
    }
    assert_eq!(read(&g, &a), r);
    assert_eq!(
        g.finish_metered(&a.lease, &end("none", 2100, 2100), at(2200))
            .unwrap()
            .end,
        ReceiptEnd::OutcomeRecorded
    );
    assert_eq!(read(&g, &a).cash, Some(0));
    let (req, mut q) = order(&g, l, "B", "outside", 9, 2300);
    q.units = 2;
    let a = g.reserve_metered(&req, &q, at(2300)).unwrap();
    done(g.call_metered(req, &q, &a, at(2300)));
    drop(g);
    let mut g = f.open(2350);
    let r = live(&g, &a, Stage::Intended, 9, 0);
    assert_eq!(r.intents[0].1, IntentState::IntentWritten);
    assert_eq!(f.bill.sends(), 0);
    tick(&mut g, 2400);
    assert!(live(&g, &a, Stage::Accepted, 9, 0).indexed);
    drop(g);
    let mut g = f.open(2500);
    tick(&mut g, 2600);
    let r = live(&g, &a, Stage::Accepted, 9, 0);
    assert!(r.indexed);
    assert_eq!(r.intents[0].1, IntentState::Closed);
    let over = end("over", 2400, 7400);
    assert_eq!(
        g.finish_metered(&a.lease, &over, at(7500))
            .unwrap_err()
            .word
            .as_str(),
        "gate.meter_invalid_end"
    );
    let stale = Lease {
        take: a.lease.take + 1,
        ..a.lease.clone()
    };
    let e = end("bill", 2400, 3401);
    assert_eq!(
        g.finish_metered(&stale, &e, at(7500))
            .unwrap_err()
            .word
            .as_str(),
        "gate.meter_conflict"
    );
    assert_eq!(read(&g, &a), r);
    let r = settle(&mut g, &a, &e, 4);
    assert_eq!((r.cash, r.count.spent), (Some(4), 4));
    assert_eq!(
        g.finish_metered(&a.lease, &end("different", 2400, 3401), at(8200))
            .unwrap_err()
            .word
            .as_str(),
        "gate.meter_conflict"
    );
    assert_eq!(read(&g, &a), r);
    let (fixed, _) = order(&g, l, "C", "fixed", 3, 8300);
    done(g.call(fixed, at(8300)));
    tick(&mut g, 8400);
    let final_line = seen(&mut g, l);
    assert_eq!((final_line.held, final_line.spent), (0, 7));
    assert_eq!(f.bill.sends(), 2);
}
