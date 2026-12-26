//! Real issuer receipts, not a synthetic call to the hook.
use core_base::{
    Id, Purpose,
    register::{Name, Refusal},
};
use core_gate::core_body::part_b::{checkin, people};
use core_gate::meter::*;
use core_gate::open::{FORMAT_STAMP, OpenArgs, Start, StoreAt};
use core_gate::{
    CallAnswer, CallId, CallReq, Gate, Ports, Receipt, ReceiptEnd, Times, tick::TickBudget,
};
use core_line::{HeldFor, HoldRequest, IssuerRequest, LineId, LineSpec, Unit, UnitClass};
use core_machine::MachineId;
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    HookOutcome, HookPoint, MoneyOut, PayerLine, Pin, Undo, VerbDecl, Version,
};
use core_rows::{
    scope::{Moment, Place},
    store::{Expected, RowKey, View},
};
use core_secret::Keystore;
use core_store::{FolderFiles, Relaxed, Store};
use serde::{Serialize, de::DeserializeOwned};
use std::sync::Arc;
const BUY: Name = Name::new("charge.buy");
const PACK: Name = Name::new("charge");
const FORM: Name = Name::new("charge.payload");
const UNIT: Name = Name::new("charge.cents");
const EFFECT: Name = Name::new("charge.consume");
const WINDOW: Name = Name::new("charge.window");
const EXTRAS: Name = Name::new("charge.extras");
fn declaration() -> Declaration {
    let mut pack = Declaration::new(PACK, Version::new(1, 0, 0));
    pack.body = BodyForm::Compiled;
    pack.effects = vec![EffectDecl {
        name: EFFECT,
        guarded: false,
    }];
    let mut buy = VerbDecl::write(
        BUY,
        FORM,
        FORM,
        core_pack_api::decls::checkin::classes::REVERSIBLE_WORK,
        Undo::ByVerb { verb: BUY },
        &[EFFECT],
    );
    buy.losses = vec![core_pack_api::decls::setting::Loss::MoneyLeaving];
    buy.money = Some(MoneyOut {
        quote: core_pack_api::Quote::Input { unit: UNIT },
        payer: PayerLine::Input,
    });
    pack.verbs = vec![buy];
    pack.keys = [WINDOW, EXTRAS]
        .into_iter()
        .map(|key| {
            core_decls::setting::KeyDecl::new(
                key,
                core_decls::setting::Value::Map(Default::default()),
                core_decls::setting::Value::Map(Default::default()),
                core_decls::setting::CompareRule::NotComparable,
            )
            .at(&[core_decls::setting::PlaceKind::Item])
            .risky()
        })
        .collect();
    pack
}

const JOB: Name = Name::new("charge.job");
fn with_job() -> Declaration {
    use core_decls::{
        grant::powers,
        schedule::{JobDecl, When},
        setting::{CompareRule, KeyDecl, Value},
    };
    let mut d = declaration();
    let price = Name::new("charge.price");
    d.keys.push(KeyDecl::new(
        price.clone(),
        Value::Int(5),
        Value::Int(0),
        CompareRule::SmallerIsStricter,
    ));
    let mut job = d.verbs[0].clone();
    job.name = JOB;
    job.money = Some(MoneyOut {
        quote: core_pack_api::Quote::Setting {
            key: price,
            unit: UNIT,
        },
        payer: PayerLine::OfPlace,
    });
    d.verbs.push(job);
    d.jobs = vec![
        JobDecl::new(JOB, When::Every { period_ms: 3600000 })
            .under_power(powers::WORK)
            .paid()
            .may_be_taken_again(),
    ];
    d.grant_asked.powers.insert(powers::WORK);
    d
}
struct Body(bool);
impl CompiledBody for Body {
    fn pin(&self) -> Pin {
        if self.0 { with_job() } else { declaration() }.pin()
    }
    fn reads_input(&self, _: &Name, input: &[u8]) -> bool {
        decode::<ActInput>(input).args != b"malformed"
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
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        input: &[u8],
        _: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let mut answer = Answer::default();
        let args = decode::<ActInput>(input).args;
        if args == b"fake" {
            return Err(Refusal::new(
                core_line::words::OVER_CAP,
                "a body, not the issuer",
            ));
        }
        if args == b"fault" {
            answer.batch = answer.batch.expect(
                RowKey::by_id(Name::new("charge.absent"), id("never")),
                Expected::Present,
            );
        }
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

struct Fixture {
    root: tempfile::TempDir,
    key: Arc<core_secret::FileKey>,
    job: bool,
}
impl Fixture {
    fn new(job: bool) -> Self {
        let root = tempfile::tempdir().unwrap();
        let mut keys = Keystore::open(&root.path().join("keys")).unwrap();
        let (_, key) = keys
            .file_key_for_folder(&root.path().join("vault"))
            .unwrap();
        Self {
            root,
            key: Arc::new(key),
            job,
        }
    }
    fn disk(&self) -> core_store::Snapshot {
        let reader = Relaxed {
            second_reader: true,
            ..Default::default()
        };
        let files = FolderFiles::new(&self.root.path().join("vault"));
        Store::open_on_relaxed(Arc::new(files), self.key.clone(), FORMAT_STAMP, reader)
            .unwrap()
            .0
            .snapshot()
    }
    fn open(&self, ms: u64) -> Gate {
        self.open_with(ms, Ports::default())
    }
    fn open_with(&self, ms: u64, ports: Ports) -> Gate {
        self.args(ms, ports).open().unwrap()
    }
    fn args(&self, ms: u64, ports: Ports) -> OpenArgs {
        OpenArgs {
            store: StoreAt::Folder(self.root.path().join("vault")),
            keystore: Keystore::open(&self.root.path().join("keys")).unwrap(),
            compiled: vec![Body(self.job).declaration()],
            bodies: vec![Arc::new(Body(self.job))],
            ports,
            start: Start::OwnersKey,
            first_person: "Anne".into(),
            times: at(ms),
        }
    }
    fn installed(&self) -> Gate {
        self.install(self.open(1000))
    }
    fn install(&self, mut g: Gate) -> Gate {
        host(
            &mut g,
            "install",
            "pack.install",
            Body(self.job).declaration().encode(),
            1100,
        );
        if !self.job {
            tick(&mut g, 1110)
        }
        g
    }
    fn count(&self, l: LineId) -> (u64, u64) {
        let c = core_line::read_line_count(&self.disk(), &l).unwrap();
        (c.held, c.spent)
    }
    fn hits(&self) -> usize {
        self.disk().scan(&Name::new("gate.budget"), b"h").len()
    }
}
impl Body {
    fn declaration(&self) -> Declaration {
        if self.0 { with_job() } else { declaration() }
    }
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
    let quote = price(g, l, client, action, amount, call);
    (req, quote)
}
fn price(g: &Gate, l: LineId, client: &str, action: &str, amount: u64, call: CallId) -> Quote {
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
    Quote {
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
    }
}

fn open_line(g: &mut Gate, job: bool) -> LineId {
    let payer = if job {
        core_decls::grant::pack_holder(&PACK).id
    } else {
        g.first_person().unwrap().0
    };
    let place = if job {
        core_vault::log::log_place()
    } else {
        home()
    };
    let spec = LineSpec {
        payer,
        unit: Unit::new(UnitClass::Cash, UNIT),
        place,
        issuer: Some(MachineId(g.machine())),
    };
    decode(&host(g, "line", "line.open", encode(&spec), 1700))
}
fn cap(g: &mut Gate, l: Option<LineId>, n: i64, ms: u64) {
    let slot = core_decls::setting::SlotValue {
        key: core_line::KEY_CAP,
        place: l
            .as_ref()
            .map(core_line::cap_place)
            .unwrap_or(core_setting::SettingPlace::Vault),
        value: core_setting::Value::Int(n),
    };
    host(g, &format!("cap{ms}"), "setting.set", encode(&slot), ms);
}
fn asks(g: &mut Gate, t: u64) -> Vec<checkin::OpenAskSeen> {
    decode(&host(
        g,
        &format!("asks{t}"),
        "checkin.open_asks",
        vec![],
        t,
    ))
}
fn refused(answer: CallAnswer, word: Name) -> Receipt {
    let CallAnswer::Refused {
        refusal,
        receipt: Some(r),
    } = answer
    else {
        panic!("{answer:?}")
    };
    assert_eq!(refusal.word, word, "{refusal}");
    assert_eq!(r.end, ReceiptEnd::Refused);
    r
}
fn setup() -> (Fixture, Gate, LineId) {
    let f = Fixture::new(false);
    let mut g = f.installed();
    let l = open_line(&mut g, false);
    (f, g, l)
}
#[test]
fn strict_cap_and_exact_fill() {
    let (f, mut g, l) = setup();
    cap(&mut g, Some(l), 10, 1800);
    let (bad, mut q) = order(&g, l, "a", "wrong", 11, 1900);
    q.request.generation += 1;
    assert!(g.reserve_metered(&bad, &q, at(1900)).is_err());
    assert_eq!(f.hits(), 0);
    let (wrong, mut q) = order(&g, l, "B", "unit", 11, 1950);
    q.request.hold.unit.name = Name::new("charge.other");
    assert!(g.reserve_metered(&wrong, &q, at(1950)).is_err());
    assert_eq!(f.hits(), 0);
    let (r, q) = order(&g, l, "a", "malformed", 11, 1970);
    assert!(g.reserve_metered(&r, &q, at(1970)).is_err());
    refused(g.call(r, at(1970)), core_gate::words::INPUT_UNREADABLE);
    assert_eq!(f.hits(), 0);
    let (r, _) = order(&g, l, "a", "fault", 2, 2000);
    refused(g.call(r, at(2000)), core_gate::words::STALE);
    assert_eq!((f.count(l), f.hits()), ((0, 0), 0));
    let (r, _) = order(&g, l, "a", "fake", 1, 2050);
    refused(g.call(r, at(2050)), core_line::words::OVER_CAP);
    assert_eq!((f.count(l), f.hits()), ((0, 0), 0));
    let (r, _) = order(&g, l, "a", "exact", 10, 2100);
    done(g.call(r, at(2100)));
    let disk = f.disk();
    assert_eq!(f.count(l), (0, 10));
    assert_eq!(f.hits(), 1);
    let hit = disk.scan(&Name::new("gate.budget"), b"h").pop().unwrap().1;
    let receipt =
        core_gate::commit::read_receipt(&disk, &core_gate::ReceiptId(hit.stamp.basis)).unwrap();
    for table in [
        core_line::TABLE_HOLD,
        core_checkin::TABLE_ASK,
        Name::new("gate.budget_local"),
    ] {
        assert!(receipt.changed.iter().any(|k| k.table == table));
    }
    assert_eq!(asks(&mut g, 2200).len(), 1);
    let (r, _) = order(&g, l, "b", "more", 1, 2300);
    refused(g.call(r, at(2300)), core_line::words::OVER_CAP);
    assert_eq!((f.hits(), f.count(l)), (1, (0, 10)));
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
    (bob.person, keys, key)
}
fn reply(g: &Gate, ask: &checkin::OpenAskSeen, reply: core_checkin::Reply, t: u64) -> CallReq {
    let args = checkin::AnswerArgs {
        ask: ask.ask,
        effect: ask.effect,
        reply,
        proof: core_checkin::ProofKind::ConfirmByHand,
    };
    let call = CallId::of(&[b"answer", &t.to_be_bytes()]);
    CallReq {
        call,
        verb: checkin::ANSWER,
        presented: g.present_signing_key(call, at(t)).unwrap(),
        input: ActInput {
            args: encode(&args),
            ..Default::default()
        }
        .encode(),
        place: core_vault::log::log_place(),
        for_whom: None,
    }
}
#[test]
fn receipt_and_owner_survive_reopen() {
    let f = Fixture::new(false);
    let mut g = f.installed();
    let (bob, keys, key) = invite(&mut g);
    let l = open_line(&mut g, false);
    cap(&mut g, Some(l), 9, 1800);
    let (r, _) = order(&g, l, "one", "fits", 6, 1900);
    done(g.call(r, at(1900)));
    let (r, _) = order(&g, l, "two", "short", 4, 2000);
    let receipt = refused(g.call(r, at(2000)), core_line::words::OVER_CAP);
    assert!(receipt.acts.is_empty());
    assert_eq!(f.count(l), (0, 6));
    let ask = asks(&mut g, 2100).pop().unwrap();
    assert_eq!(ask.class, core_checkin::classes::BILLING);
    assert_eq!(ask.named.len(), 1);
    assert!(receipt.changed.contains(&ask.named[0].key));
    drop(g);
    let mut g = f.open(2200);
    tick(&mut g, 2250);
    assert_eq!(asks(&mut g, 2300), [ask.clone()]);
    assert!(core_checkin::open_asks(&f.disk(), bob).is_empty());
    let mut other = reply(&g, &ask, core_checkin::Reply::ApproveOnce, 2350);
    let challenge = g.challenge_for(other.call, at(2350));
    other.presented = core_people::Presented::Key {
        key: keys.public(&key).unwrap(),
        signature: keys
            .sign(
                &key,
                core_people::proof::PURPOSE_CALLER_PROOF,
                &challenge.message(),
            )
            .unwrap(),
    };
    assert!(matches!(
        g.call(other, at(2350)),
        CallAnswer::Refused { .. }
    ));
    let stop = reply(&g, &ask, core_checkin::Reply::StopAsking, 2400);
    refused(g.call(stop, at(2400)), Name::new("gate.budget_review_only"));
    let yes = reply(&g, &ask, core_checkin::Reply::ApproveOnce, 2500);
    done(g.call(yes, at(2500)));
    tick(&mut g, 2600);
    assert!(asks(&mut g, 2700).is_empty());
    assert_eq!(f.count(l), (0, 6));
    let (again, _) = order(&g, l, "two", "again", 4, 2800);
    refused(g.call(again, at(2800)), core_line::words::OVER_CAP);
    assert!(asks(&mut g, 2900).is_empty());
    assert_eq!(f.hits(), 1);
}
fn set_window(
    f: &Fixture,
    g: &mut Gate,
    key: Name,
    l: LineId,
    from: i64,
    until: i64,
    cap: i64,
    provider: &str,
    ms: u64,
) -> Restriction {
    use core_decls::setting::{SettingPlace, SlotValue, Value};
    let mut map = std::collections::BTreeMap::new();
    map.insert("from".into(), Value::Int(from));
    map.insert("until".into(), Value::Int(until));
    map.insert("cap".into(), Value::Int(cap));
    map.insert("provider".into(), Value::Text(provider.into()));
    let place = SettingPlace::Item(l.0);
    let slot = SlotValue {
        key: key.clone(),
        place,
        value: Value::Map(map),
    };
    host(g, &format!("win{ms}"), "setting.set", encode(&slot), ms);
    let row = core_setting::value_row_key(&key, &place);
    let version = f.disk().get(&row).unwrap().version();
    Restriction {
        scope: Scope::Provider,
        row,
        version,
        cap: cap.max(0) as u64,
    }
}

#[test]
fn period_and_fresh_admission() {
    let (f, mut g, l) = setup();
    let first = set_window(&f, &mut g, WINDOW, l, 1800, 3000, 5, "recording", 1800);
    let (req, mut q) = order(&g, l, "A", "only", 5, 1900);
    assert!(g.reserve_metered(&req, &q, at(1900)).is_err());
    assert_eq!(f.hits(), 0);
    q.restrictions.push(first.clone());
    let a = g.reserve_metered(&req, &q, at(1900)).unwrap();
    assert_eq!(f.hits(), 1);
    let edit = set_window(&f, &mut g, WINDOW, l, 1800, 3000, 6, "recording", 2000);
    let (r, mut b) = order(&g, l, "B", "blocked", 4, 2100);
    b.restrictions.push(edit.clone());
    assert_eq!(
        g.reserve_metered(&r, &b, at(2100))
            .unwrap_err()
            .word
            .as_str(),
        "gate.meter_no_room"
    );
    assert!(g.read_metered(b.effect, at(2100)).unwrap().is_none());
    assert_eq!(f.count(l), (5, 0));
    assert_eq!(f.hits(), 1);
    drop(g);
    let mut g = f.open(3000);
    let next = set_window(&f, &mut g, WINDOW, l, 3000, 4000, 4, "recording", 3000);
    let (fresh, mut q) = order(&g, l, "B", "new", 4, 3100);
    q.restrictions.push(next);
    let mut replay = r.clone();
    replay.presented = g.present_signing_key(replay.call, at(3100)).unwrap();
    b.restrictions = q.restrictions.clone();
    assert!(g.reserve_metered(&replay, &b, at(3100)).is_err());
    let lease = g.reserve_metered(&fresh, &q, at(3100)).unwrap();
    assert_ne!(lease.lease, a.lease);
    assert_eq!((f.count(l), f.hits()), ((9, 0), 2));
    let end = End::NotSent {
        evidence: id("old never sent"),
    };
    g.finish_metered(&a.lease, &end, at(3200)).unwrap();
    assert_eq!(f.count(l), (4, 0));
    assert_eq!(asks(&mut g, 3300).len(), 2);
}
#[test]
fn competing_draws_and_vault_tightening() {
    let (f, mut g, l) = setup();
    cap(&mut g, Some(l), 10, 1800);
    let a = order(&g, l, "A", "compete", 7, 2000);
    let b = order(&g, l, "B", "compete", 5, 2000);
    let winner = g.reserve_metered(&a.0, &a.1, at(2000)).unwrap();
    let r = g.reserve_metered(&b.0, &b.1, at(2000)).unwrap_err();
    assert_eq!(r.word.as_str(), "gate.meter_no_room");
    assert_eq!(
        g.read_metered(a.1.effect, at(2100))
            .unwrap()
            .unwrap()
            .admission,
        winner
    );
    assert_eq!((f.count(l), f.hits()), ((7, 0), 1));
    let receipts = core_gate::commit::every_receipt(&f.disk());
    let refused: Vec<_> = receipts.iter().filter(|r| r.call == b.0.call).collect();
    assert_eq!(refused.len(), 1);
    assert_eq!(refused[0].end, ReceiptEnd::Refused);
    assert!(
        refused[0]
            .changed
            .iter()
            .any(|k| k.table == core_checkin::TABLE_ASK)
    );
    assert!(g.read_metered(b.1.effect, at(2100)).unwrap().is_none());
    // A higher ceiling authorises a fresh take, never the refused request.
    cap(&mut g, Some(l), 12, 2200);
    let mut replay = b.0.clone();
    replay.presented = g.present_signing_key(replay.call, at(2300)).unwrap();
    assert!(g.reserve_metered(&replay, &b.1, at(2300)).is_err());
    let (fresh, quote) = order(&g, l, "B", "continue", 5, 2400);
    let funded = g.reserve_metered(&fresh, &quote, at(2400)).unwrap();
    assert_ne!(funded.lease, winner.lease);
    assert_eq!((f.count(l), f.hits()), ((12, 0), 1));
    let (f, mut g, l) = setup();
    let (r, _) = order(&g, l, "A", "funded", 6, 1900);
    done(g.call(r, at(1900)));
    assert_eq!(f.hits(), 0);
    cap(&mut g, None, 5, 2000);
    assert_eq!((f.hits(), f.count(l)), (1, (0, 6)));
}

// Seed the separate copies while closed. Transfers preserve the original row stamps;
// no local meter, delivery, or call journal is handed to a successor.
impl Fixture {
    fn apply(&self, change: core_store::Change) {
        let files = FolderFiles::new(&self.root.path().join("vault"));
        let (_store, mut writer) = Store::open_on_relaxed(
            Arc::new(files),
            self.key.clone(),
            FORMAT_STAMP,
            Relaxed::default(),
        )
        .unwrap();
        writer.apply(change).unwrap();
    }
    fn seed(&self, batch: core_store::Batch, machine: MachineId) {
        let stamp = core_store::Stamp {
            machine: machine.0,
            who: machine.0,
            when: Moment(1850),
            basis: id("fixture"),
        };
        self.apply(core_store::Change::from_batch(batch, &stamp));
    }
}

// Same person on distinct machines; the executor test also starts a worker in
// the boot it is about to open, so restart recovery does not end the try.
struct Peer;
impl core_gate::open::FreshSource for Peer {
    fn draw(&self, usage: &[u8]) -> [u8; 32] {
        match usage {
            b"first person" => [1; 32],
            b"boot" => [2; 32],
            _ => core_gate::open::SecretFresh.draw(usage),
        }
    }
}
fn peer(f: &Fixture, ms: u64) -> Gate {
    f.args(ms, Ports::default())
        .fresh(Arc::new(Peer))
        .open()
        .unwrap()
}
