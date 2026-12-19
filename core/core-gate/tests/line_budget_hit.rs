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
fn paid_job_waits_before_claim() {
    let f = Fixture::new(true);
    let mut g = f.installed();
    let l = open_line(&mut g, true);
    cap(&mut g, Some(l), 0, 1800);
    assert_eq!(f.hits(), 0);
    let report = g.tick(at(2000), TickBudget::default());
    assert!(
        report
            .refused
            .iter()
            .any(|r| r.word == core_line::words::OVER_CAP),
        "{:?}",
        report.refused
    );
    let disk = f.disk();
    assert_eq!(f.hits(), 1);
    assert!(disk.scan(&core_run::TABLE_TRY, b"").is_empty());
    assert!(core_gate::commit::every_receipt(&disk).iter().any(|r| {
        r.verb == JOB
            && r.end == ReceiptEnd::Refused
            && r.changed
                .contains(&core_checkin::ask_key(asks(&mut g, 2100)[0].ask))
    }));
    assert_eq!(f.count(l), (0, 0));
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

#[test]
fn a_slot_is_not_a_budget() {
    let f = Fixture::new(false);
    let mut g = f.installed();
    let spec = LineSpec {
        payer: g.first_person().unwrap().0,
        unit: Unit::new(UnitClass::Credit, UNIT),
        place: home(),
        issuer: Some(MachineId(g.machine())),
    };
    let l: LineId = decode(&host(
        &mut g,
        "subscription",
        "line.open",
        encode(&spec),
        1700,
    ));
    cap(&mut g, Some(l), 10, 1800);
    let job = |client: &str| {
        let (r, mut q) = order(&g, l, client, "job", 3, 2000);
        q.mode = Mode::Job {
            maximum_ms: 3000,
            slots: 1,
        };
        q.request.hold.unit.class = UnitClass::Credit;
        (r, q)
    };
    let (r, q) = job("one");
    let (s, t) = job("two");
    g.reserve_metered(&r, &q, at(2000)).unwrap();
    assert_eq!(
        g.reserve_metered(&s, &t, at(2000))
            .unwrap_err()
            .word
            .as_str(),
        "gate.meter_no_room"
    );
    assert_eq!(f.hits(), 0);
    assert!(asks(&mut g, 2100).is_empty());
}

fn sign_as(g: &Gate, keys: &Keystore, key: &core_secret::KeyHandle, req: &mut CallReq, ms: u64) {
    let challenge = g.challenge_for(req.call, at(ms));
    req.presented = core_people::Presented::Key {
        key: keys.public(key).unwrap(),
        signature: keys
            .sign(
                key,
                core_people::proof::PURPOSE_CALLER_PROOF,
                &challenge.message(),
            )
            .unwrap(),
    };
}

#[test]
fn non_cap_controls_and_overflow_never_fire_hit() {
    let f = Fixture::new(false);
    let mut g = f.installed();
    let (bob, keys, key) = invite(&mut g);
    let l = open_line(&mut g, false);
    // Uncapped is not zero: draws succeed without firing a hit.
    let (r, _) = order(&g, l, "a", "uncapped", 5, 1750);
    done(g.call(r, at(1750)));
    assert_eq!((f.count(l), f.hits()), ((0, 5), 0));
    // Arithmetic overflow on a finite cap rejects without wrap and never fires a hit.
    cap(&mut g, Some(l), 10, 1800);
    let (over_req, over_q) = order(&g, l, "a", "overflow", u64::MAX, 1820);
    assert_eq!(
        g.reserve_metered(&over_req, &over_q, at(1820))
            .unwrap_err()
            .word
            .as_str(),
        "gate.meter_no_room"
    );
    refused(g.call(over_req, at(1820)), core_line::words::COUNT_OVERFLOW);
    assert_eq!((f.count(l), f.hits()), ((0, 5), 0));
    // Unrelated GrantMaximum never fires a budget hit, even when within line.cap.
    let bob_spec = LineSpec {
        payer: bob.0,
        unit: Unit::new(UnitClass::Cash, UNIT),
        place: home(),
        issuer: Some(MachineId(g.machine())),
    };
    let l_bob: LineId = decode(&host(
        &mut g,
        "bob_line",
        "line.open",
        encode(&bob_spec),
        1830,
    ));
    cap(&mut g, Some(l_bob), 10, 1840);
    let mut line_maxima = std::collections::BTreeMap::new();
    line_maxima.insert(l_bob.0, 2);
    let give = core_grant::fold::Give {
        holder: core_decls::grant::Holder::person(bob),
        role: None,
        powers: [BUY].into_iter().collect(),
        reach: core_grant::Reach::At(home()),
        kind: core_grant::GrantKind::Ordinary,
        line_maxima,
        widens: None,
    };
    host(&mut g, "give_bob", "grant.give", encode(&give), 1850);
    let author = core_checkin::Author::PolicyHolder(g.first_person().unwrap());
    let about = core_checkin::Subject::Class(core_checkin::classes::REVERSIBLE_WORK);
    let whom = core_checkin::Whom::Person(bob);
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
        &mut g,
        "bob_mode",
        "checkin.write_mode_row",
        encode(&checkin::ModeChange::Put(mode)),
        1860,
    );
    let (mut bob_req, mut bob_q) = order(&g, l_bob, "bob", "grantmax", 3, 1900);
    bob_q.person = bob.0;
    sign_as(&g, &keys, &key, &mut bob_req, 1900);
    assert_eq!(
        g.reserve_metered(&bob_req, &bob_q, at(1900))
            .unwrap_err()
            .word
            .as_str(),
        "gate.meter_no_room"
    );
    refused(
        g.call(bob_req, at(1900)),
        core_line::words::OVER_GRANT_MAXIMUM,
    );
    assert_eq!((f.count(l), f.hits()), ((0, 5), 0));
    // Wrong payer (AskPayer) on another line without payer permission never fires a hit.
    let spec2 = LineSpec {
        payer: g.first_person().unwrap().0,
        unit: Unit::new(UnitClass::Cash, UNIT),
        place: home(),
        issuer: Some(MachineId(g.machine())),
    };
    let l2: LineId = decode(&host(&mut g, "line2", "line.open", encode(&spec2), 1920));
    cap(&mut g, Some(l2), 1, 1930);
    let (mut payer_req, mut payer_q) = order(&g, l2, "bob", "nopayer", 5, 1950);
    payer_q.person = bob.0;
    sign_as(&g, &keys, &key, &mut payer_req, 1950);
    assert!(g.reserve_metered(&payer_req, &payer_q, at(1950)).is_err());
    assert_eq!(f.hits(), 0);
    // Policy lookup failure (negative line.cap) blocks admission without firing a hit.
    cap(&mut g, Some(l), -1, 2000);
    let (pol_req, pol_q) = order(&g, l, "a", "badcap", 1, 2050);
    assert_eq!(
        g.reserve_metered(&pol_req, &pol_q, at(2050))
            .unwrap_err()
            .word
            .as_str(),
        "gate.budget_unavailable"
    );
    refused(
        g.call(pol_req, at(2050)),
        Name::new("gate.budget_unavailable"),
    );
    assert_eq!((f.count(l), f.hits()), ((0, 5), 0));
}

struct RejectingNotifier(std::sync::atomic::AtomicUsize);
impl core_checkin::port::Notifier for RejectingNotifier {
    fn send(&self, _: &core_checkin::port::Notice) -> core_checkin::port::Delivery {
        self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        core_checkin::port::Delivery::NotSent
    }
}

#[test]
fn notifier_deny_replicated_review_and_job_stays_paused() {
    let f = Fixture::new(false);
    let mut g = f.installed();
    let l = open_line(&mut g, false);
    cap(&mut g, Some(l), 4, 1800);
    let (r, _) = order(&g, l, "a", "hit", 5, 1900);
    refused(g.call(r, at(1900)), core_line::words::OVER_CAP);
    // Review link travels in gate.budget (replicated), not gate.budget_local.
    let disk = f.disk();
    assert_eq!(disk.scan(&Name::new("gate.budget"), b"r").len(), 1);
    assert!(disk.scan(&Name::new("gate.budget_local"), b"r").is_empty());
    drop(g);
    // Attached notifier that fails delivery gets 0 sends: handled in-app, no blind replay.
    let notifier = Arc::new(RejectingNotifier(std::sync::atomic::AtomicUsize::new(0)));
    let mut g = f.open_with(
        2000,
        Ports {
            notifier: Some(notifier.clone()),
            ..Ports::default()
        },
    );
    tick(&mut g, 2050);
    tick(&mut g, 2100);
    assert_eq!(notifier.0.load(std::sync::atomic::Ordering::SeqCst), 0);
    let ask = asks(&mut g, 2150).pop().unwrap();
    // StopAsking on budget review is rejected and writes no standing mode row.
    let stop = reply(&g, &ask, core_checkin::Reply::StopAsking, 2200);
    refused(g.call(stop, at(2200)), Name::new("gate.budget_review_only"));
    assert!(core_checkin::read_mode_rows(&f.disk()).rows.is_empty());
    // Deny settles and acknowledges in gate.budget (replicated) without changing line.cap.
    let deny = reply(&g, &ask, core_checkin::Reply::Deny, 2250);
    done(g.call(deny, at(2250)));
    tick(&mut g, 2300);
    assert!(asks(&mut g, 2350).is_empty());
    assert_eq!(f.disk().scan(&Name::new("gate.budget"), b"a").len(), 1);
    let (again, _) = order(&g, l, "b", "still_capped", 5, 2400);
    refused(g.call(again, at(2400)), core_line::words::OVER_CAP);
    assert_eq!(f.hits(), 1);
    assert!(asks(&mut g, 2450).is_empty());
    // Paid job refused at cap 0 does NOT auto-restart when cap is raised later.
    let fj = Fixture::new(true);
    let mut gj = fj.installed();
    let lj = open_line(&mut gj, true);
    cap(&mut gj, Some(lj), 0, 1800);
    let report = gj.tick(at(2000), TickBudget::default());
    assert!(
        report
            .refused
            .iter()
            .any(|r| r.word == core_line::words::OVER_CAP)
    );
    assert_eq!(fj.hits(), 1);
    cap(&mut gj, Some(lj), 50, 2100);
    let after = gj.tick(at(2200), TickBudget::default());
    assert!(
        after
            .refused
            .iter()
            .any(|r| r.word == core_line::words::OVER_CAP)
    );
    assert_eq!(fj.count(lj), (0, 0));
    assert!(fj.disk().scan(&core_run::TABLE_TRY, b"").is_empty());
}

struct UnknownOutside;
impl core_gate::effect::OutsidePort for UnknownOutside {
    fn send(&self, _: Id, _: &[u8]) -> core_gate::effect::SendOutcome {
        core_gate::effect::SendOutcome::Unknown
    }
    fn look_up(&self, _: Id, _: &[u8]) -> core_gate::effect::LookUp {
        core_gate::effect::LookUp::CannotTell
    }
}

struct AuditBody {
    decl: Declaration,
    seen: Arc<std::sync::Mutex<Vec<(Place, HookPoint)>>>,
}
impl CompiledBody for AuditBody {
    fn pin(&self) -> Pin {
        self.decl.pin()
    }
    fn hook(
        &self,
        _: &Name,
        cx: &ActContext,
        _: &dyn View,
        point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        self.seen.lock().unwrap().push((cx.place, point.clone()));
        Ok(vec![HookOutcome::Continue])
    }
    fn call(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &[u8],
        _: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        Ok(Answer::default())
    }
}

const AUDIT_WIN: Name = Name::new("audit.opaque_slot");
const AUDIT_NORMAL: Name = Name::new("audit.normal_slot");
const AUDIT_UNIT: Name = Name::new("audit.units");
const AUDIT_PAY: Name = Name::new("audit.pay");
const AUDIT_EFF: Name = Name::new("audit.send");
const AUDIT_PORT: Name = Name::new("audit.port");
const AUDIT_OP: Name = Name::new("audit.dispatch");
const AUDIT_FORM: Name = Name::new("audit.frame");

fn audit_decl() -> Declaration {
    use core_decls::setting::{CompareRule, KeyDecl, Loss, PlaceKind, Value};
    use core_pack_api::{
        GrantAsked, HookAt, HookDecl, HostMoment, OutcomeKind, Phase, PortDecl, PortOperation,
        Reach,
    };
    let mut d = Declaration::new(Name::new("audit"), Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl {
        name: AUDIT_EFF,
        guarded: false,
    }];
    let mut port_op = PortOperation::new(AUDIT_OP, Reach::EffectOutside, AUDIT_FORM, AUDIT_FORM);
    port_op.look_up = true;
    port_op.safe_to_repeat = false;
    d.ports_offered = vec![PortDecl::new(AUDIT_PORT, AUDIT_FORM, AUDIT_FORM).with(port_op)];
    let mut verb = VerbDecl::write(
        AUDIT_PAY,
        AUDIT_FORM,
        AUDIT_FORM,
        core_checkin::classes::OUTBOUND_SEND,
        Undo::OneWay,
        &[AUDIT_EFF],
    )
    .calling(AUDIT_PORT, AUDIT_OP);
    verb.losses = vec![Loss::MoneyLeaving];
    verb.money = Some(MoneyOut {
        quote: core_pack_api::Quote::Input { unit: AUDIT_UNIT },
        payer: PayerLine::Input,
    });
    d.verbs = vec![verb];
    d.grant_asked = GrantAsked {
        powers: [AUDIT_PAY, Name::new("line.read")].into_iter().collect(),
    };
    d.keys = vec![
        KeyDecl::new(
            AUDIT_WIN,
            Value::Map(Default::default()),
            Value::Map(Default::default()),
            CompareRule::NotComparable,
        )
        .at(&[PlaceKind::Item])
        .risky(),
        KeyDecl::new(
            AUDIT_NORMAL,
            Value::Map(Default::default()),
            Value::Map(Default::default()),
            CompareRule::NotComparable,
        )
        .at(&[PlaceKind::Item]),
    ];
    d.hooks = vec![HookDecl {
        name: Name::new("audit.on_hit"),
        at: HookAt::Host {
            moment: HostMoment::BudgetHit,
            phase: Phase::After,
        },
        actors: vec![],
        priority: 0,
        outcomes: vec![OutcomeKind::Continue],
    }];
    d
}

#[test]
fn signed_window_observer_line_read_and_non_rooted_stop_asking() {
    use core_decls::setting::{SettingPlace, SlotValue, Value};
    use core_pack_api::body::BudgetHit;

    let decl = audit_decl();
    let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
    let root = tempfile::tempdir().unwrap();
    let mut ks = Keystore::open(&root.path().join("keys")).unwrap();
    let (_, fk) = ks.file_key_for_folder(&root.path().join("vault")).unwrap();
    drop(ks);
    let fk = Arc::new(fk);
    let disk = || {
        let files = FolderFiles::new(&root.path().join("vault"));
        Store::open_on_relaxed(
            Arc::new(files),
            fk.clone(),
            FORMAT_STAMP,
            Relaxed {
                second_reader: true,
                ..Default::default()
            },
        )
        .unwrap()
        .0
        .snapshot()
    };
    let open = |ms: u64| {
        let mut outside = std::collections::BTreeMap::new();
        outside.insert(
            AUDIT_PORT,
            Arc::new(UnknownOutside) as Arc<dyn core_gate::effect::OutsidePort + Send + Sync>,
        );
        Gate::open(OpenArgs {
            store: StoreAt::Folder(root.path().join("vault")),
            keystore: Keystore::open(&root.path().join("keys")).unwrap(),
            compiled: vec![decl.clone()],
            bodies: vec![Arc::new(AuditBody {
                decl: decl.clone(),
                seen: seen.clone(),
            })],
            ports: Ports {
                outside,
                ..Default::default()
            },
            start: Start::OwnersKey,
            first_person: "Anne".into(),
            times: at(ms),
        })
        .unwrap()
    };
    let mut g = open(1000);
    host(&mut g, "inst", "pack.install", decl.encode(), 1100);
    tick(&mut g, 1110);
    let owner = g.first_person().unwrap().0;
    let line_place = Place::whole_world(id("audit_line_place"));
    let other_place = Place::whole_world(id("audit_other_place"));
    let cash_spec = LineSpec {
        payer: owner,
        unit: Unit::new(UnitClass::Cash, AUDIT_UNIT),
        place: line_place,
        issuer: Some(MachineId(g.machine())),
    };
    let line: LineId = decode(&host(
        &mut g,
        "open_cash",
        "line.open",
        encode(&cash_spec),
        1200,
    ));
    let other_line: LineId = decode(&host(
        &mut g,
        "open_other",
        "line.open",
        encode(&cash_spec),
        1210,
    ));
    let credit_spec = LineSpec {
        payer: owner,
        unit: Unit::new(UnitClass::Credit, AUDIT_UNIT),
        place: line_place,
        issuer: Some(MachineId(g.machine())),
    };
    let credit_line: LineId = decode(&host(
        &mut g,
        "open_credit",
        "line.open",
        encode(&credit_spec),
        1220,
    ));

    let set_map = |g: &mut Gate,
                   key: Name,
                   target: LineId,
                   from: i64,
                   until: i64,
                   cap: i64,
                   prov: &str,
                   ms: u64| {
        let mut map = std::collections::BTreeMap::new();
        map.insert("from".into(), Value::Int(from));
        map.insert("until".into(), Value::Int(until));
        map.insert("cap".into(), Value::Int(cap));
        map.insert("provider".into(), Value::Text(prov.into()));
        let place = SettingPlace::Item(target.0);
        let slot = SlotValue {
            key: key.clone(),
            place,
            value: Value::Map(map),
        };
        host(g, &format!("set{ms}"), "setting.set", encode(&slot), ms);
        let row = core_setting::value_row_key(&key, &place);
        let ver = disk().get(&row).unwrap().version();
        Restriction {
            scope: Scope::Provider,
            row,
            version: ver,
            cap: cap.max(0) as u64,
        }
    };

    let w1 = set_map(&mut g, AUDIT_WIN, line, 2000, 3000, 5, "prov-a", 1500);
    let other_w = set_map(&mut g, AUDIT_WIN, other_line, 2000, 3000, 5, "prov-a", 1510);
    let norm_w = set_map(&mut g, AUDIT_NORMAL, line, 2000, 3000, 5, "prov-a", 1520);

    let make_req = |g: &Gate,
                    tag: &str,
                    l: LineId,
                    class: UnitClass,
                    mode: Mode,
                    amount: u64,
                    ms: u64,
                    prov: &str,
                    res: Vec<Restriction>| {
        let call = CallId::of(&[tag.as_bytes()]);
        let req = CallReq {
            call,
            verb: AUDIT_PAY,
            input: ActInput {
                payer: Some(l.0),
                amount: Some(amount),
                ..Default::default()
            }
            .encode(),
            presented: g.present_signing_key(call, at(ms)).unwrap(),
            for_whom: None,
            place: other_place,
        };
        let quote = Quote {
            request: IssuerRequest {
                issuer: MachineId(g.machine()),
                generation: 1,
                hold: HoldRequest {
                    line: l,
                    amount,
                    unit: Unit::new(class, AUDIT_UNIT),
                    held_for: HeldFor::Act(call.0),
                },
            },
            effect: id(tag),
            client: MachineId(g.machine()),
            person: owner,
            provider: prov.into(),
            account: "acct".into(),
            parents: vec![],
            mode,
            quantum_ms: 1000,
            units: 1,
            restrictions: res,
        };
        (req, quote)
    };

    // Unverified interval cases all block without firing any hit.
    for (tag, ms, prov, res) in [
        ("missing", 2100, "prov-a", vec![]),
        ("before", 1999, "prov-a", vec![w1.clone()]),
        ("at_end", 3000, "prov-a", vec![w1.clone()]),
        ("wrong_prov", 2100, "prov-b", vec![w1.clone()]),
        (
            "wrong_cap",
            2100,
            "prov-a",
            vec![Restriction {
                cap: 6,
                ..w1.clone()
            }],
        ),
        (
            "stale_ver",
            2100,
            "prov-a",
            vec![Restriction {
                version: id("stale"),
                ..w1.clone()
            }],
        ),
        ("other_line", 2100, "prov-a", vec![other_w]),
        ("normal_key", 2100, "prov-a", vec![norm_w]),
    ] {
        let (r, q) = make_req(
            &g,
            tag,
            line,
            UnitClass::Cash,
            Mode::Measured,
            5,
            ms,
            prov,
            res,
        );
        assert_eq!(
            g.reserve_metered(&r, &q, at(ms)).unwrap_err().word.as_str(),
            "gate.meter_unavailable",
            "case {tag}"
        );
    }
    assert!(disk().scan(&core_checkin::TABLE_ASK, b"").is_empty());
    assert!(seen.lock().unwrap().is_empty());

    // Under-cap draw does not fire BudgetHit.
    let (r1, q1) = make_req(
        &g,
        "d1",
        line,
        UnitClass::Cash,
        Mode::Measured,
        3,
        2000,
        "prov-a",
        vec![w1.clone()],
    );
    g.reserve_metered(&r1, &q1, at(2000)).unwrap();
    tick(&mut g, 2050);
    assert!(seen.lock().unwrap().is_empty());
    assert!(disk().scan(&core_checkin::TABLE_ASK, b"").is_empty());

    // Exact fill fires one BudgetHit + one Owner ask; observer with line.read runs at line_place.
    let (r2, q2) = make_req(
        &g,
        "d2",
        line,
        UnitClass::Cash,
        Mode::Measured,
        2,
        2100,
        "prov-a",
        vec![w1.clone()],
    );
    g.reserve_metered(&r2, &q2, at(2100)).unwrap();
    drop(g);
    let mut g = open(2150);
    tick(&mut g, 2160);
    {
        let calls = seen.lock().unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, line_place);
        assert_eq!(calls[0].1.verb.as_str(), "host.budget.hit");
        assert_eq!(calls[0].1.phase, core_pack_api::Phase::After);
        assert!(calls[0].1.result.is_none());
        let hit: BudgetHit = postcard::from_bytes(&calls[0].1.args).unwrap();
        assert_eq!(
            hit,
            BudgetHit {
                line: line.0.to_stored().to_vec(),
                period: 1,
                held: 5,
                spent: 0,
                cap: 5,
            }
        );
    }

    // Verify AskRow shape and StopAsking rejection on rooted route.
    let open_list = asks(&mut g, 2170);
    assert_eq!(open_list.len(), 1);
    assert!(!open_list[0].named.is_empty());
    let ask_row: core_checkin::AskRow = disk()
        .get(&core_checkin::ask_key(open_list[0].ask))
        .unwrap()
        .read()
        .unwrap();
    assert_eq!(ask_row.act.class, core_checkin::classes::BILLING);
    assert_eq!(ask_row.rungs.len(), 1);
    assert_eq!(ask_row.rungs[0].kind, core_checkin::RungKind::Owners);
    assert_eq!(ask_row.silence, core_checkin::Silence::Hold);
    assert!(ask_row.proof.window_ms.is_none());
    assert!(
        ask_row
            .proof
            .answer
            .as_ref()
            .unwrap()
            .contains(&core_checkin::ProofKind::ConfirmByHand)
    );
    let stop = reply(&g, &open_list[0], core_checkin::Reply::StopAsking, 2180);
    refused(g.call(stop, at(2180)), Name::new("gate.budget_review_only"));
    assert!(disk().scan(&core_checkin::TABLE_MODE_ROW, b"").is_empty());

    // Cap revision on the SAME [2000, 3000) window keeps period 1 and never fires a second hit.
    let w1_raised = set_map(&mut g, AUDIT_WIN, line, 2000, 3000, 8, "prov-a", 2200);
    let (r3, q3) = make_req(
        &g,
        "d3",
        line,
        UnitClass::Cash,
        Mode::Measured,
        4,
        2250,
        "prov-a",
        vec![w1_raised.clone()],
    );
    assert_eq!(
        g.reserve_metered(&r3, &q3, at(2250))
            .unwrap_err()
            .word
            .as_str(),
        "gate.meter_no_room"
    );
    assert!(g.read_metered(q3.effect, at(2250)).unwrap().is_none());
    let ref_rec = core_gate::commit::every_receipt(&disk())
        .into_iter()
        .find(|r| r.call == r3.call)
        .unwrap();
    assert_eq!(ref_rec.end, ReceiptEnd::Refused);
    assert_eq!(
        core_gate::commit::read_receipt(&disk(), &ref_rec.id),
        Some(ref_rec)
    );
    let (r4, q4) = make_req(
        &g,
        "d4",
        line,
        UnitClass::Cash,
        Mode::Measured,
        3,
        2300,
        "prov-a",
        vec![w1_raised],
    );
    g.reserve_metered(&r4, &q4, at(2300)).unwrap();
    tick(&mut g, 2350);
    assert_eq!(seen.lock().unwrap().len(), 1);
    assert_eq!(asks(&mut g, 2360).len(), 1);

    // New window [3000, 4000) allocates period 2 and fires a second BudgetHit + second ask.
    let w2 = set_map(&mut g, AUDIT_WIN, line, 3000, 4000, 4, "prov-a", 3000);
    let (r5, q5) = make_req(
        &g,
        "d5",
        line,
        UnitClass::Cash,
        Mode::Measured,
        4,
        3100,
        "prov-a",
        vec![w2],
    );
    g.reserve_metered(&r5, &q5, at(3100)).unwrap();
    tick(&mut g, 3150);
    {
        let calls = seen.lock().unwrap();
        assert_eq!(calls.len(), 2);
        let hit2: BudgetHit = postcard::from_bytes(&calls[1].1.args).unwrap();
        assert_eq!(hit2.period, 2);
        assert_eq!((hit2.held, hit2.spent, hit2.cap), (4, 0, 4));
    }
    assert_eq!(asks(&mut g, 3160).len(), 2);

    // Tightening a window below existing use fires once in that window.
    let wt1 = set_map(
        &mut g, AUDIT_WIN, other_line, 4000, 5000, 10, "prov-a", 4000,
    );
    let (rt, qt) = make_req(
        &g,
        "dt",
        other_line,
        UnitClass::Cash,
        Mode::Measured,
        6,
        4100,
        "prov-a",
        vec![wt1],
    );
    g.reserve_metered(&rt, &qt, at(4100)).unwrap();
    tick(&mut g, 4150);
    assert_eq!(seen.lock().unwrap().len(), 2);
    let _wt2 = set_map(&mut g, AUDIT_WIN, other_line, 4000, 5000, 5, "prov-a", 4200);
    tick(&mut g, 4250);
    assert_eq!(seen.lock().unwrap().len(), 3);
    assert_eq!(asks(&mut g, 4260).len(), 3);

    // Credit job mode: slot exhaustion alone fires no hit, while cap shortfall fires one.
    let wc = set_map(
        &mut g,
        AUDIT_WIN,
        credit_line,
        5000,
        6000,
        10,
        "prov-c",
        5000,
    );
    let job_mode = Mode::Job {
        maximum_ms: 4000,
        slots: 1,
    };
    let (rc1, qc1) = make_req(
        &g,
        "jc1",
        credit_line,
        UnitClass::Credit,
        job_mode.clone(),
        4,
        5100,
        "prov-c",
        vec![wc.clone()],
    );
    g.reserve_metered(&rc1, &qc1, at(5100)).unwrap();
    let (rc2, qc2) = make_req(
        &g,
        "jc2",
        credit_line,
        UnitClass::Credit,
        job_mode,
        4,
        5200,
        "prov-c",
        vec![wc.clone()],
    );
    assert_eq!(
        g.reserve_metered(&rc2, &qc2, at(5200))
            .unwrap_err()
            .word
            .as_str(),
        "gate.meter_no_room"
    );
    assert!(g.read_metered(qc2.effect, at(5200)).unwrap().is_none());
    tick(&mut g, 5250);
    assert_eq!(seen.lock().unwrap().len(), 3);
    let (rc3, qc3) = make_req(
        &g,
        "jc3",
        credit_line,
        UnitClass::Credit,
        Mode::Job {
            maximum_ms: 7000,
            slots: 1,
        },
        7,
        5300,
        "prov-c",
        vec![wc],
    );
    assert_eq!(
        g.reserve_metered(&rc3, &qc3, at(5300))
            .unwrap_err()
            .word
            .as_str(),
        "gate.meter_no_room"
    );
    tick(&mut g, 5350);
    assert_eq!(seen.lock().unwrap().len(), 4);
    assert_eq!(asks(&mut g, 5360).len(), 4);

    // Non-rooted vault also rejects StopAsking before writing any mode row (ordinary route).
    let nr_root = tempfile::tempdir().unwrap();
    let mut nr_ks = Keystore::open(&nr_root.path().join("keys")).unwrap();
    let (_, nr_fk) = nr_ks
        .file_key_for_folder(&nr_root.path().join("vault"))
        .unwrap();
    drop(nr_ks);
    let mut nr = Gate::open(OpenArgs {
        store: StoreAt::Folder(nr_root.path().join("vault")),
        keystore: Keystore::open(&nr_root.path().join("keys")).unwrap(),
        compiled: vec![decl.clone()],
        bodies: vec![Arc::new(AuditBody {
            decl: decl.clone(),
            seen: Arc::new(std::sync::Mutex::new(Vec::new())),
        })],
        ports: Ports::default(),
        start: Start::NoRootYet,
        first_person: "Anne".into(),
        times: at(1000),
    })
    .unwrap();
    nr_call(
        &mut nr,
        "nr_inst",
        Name::new("pack.install"),
        decl.encode(),
        1050,
    );
    tick(&mut nr, 1060);
    let nr_owner = nr.first_person().unwrap().0;
    let nr_machine = nr.machine();
    let nr_line: LineId = decode(&nr_call(
        &mut nr,
        "nr_open",
        Name::new("line.open"),
        encode(&LineSpec {
            payer: nr_owner,
            unit: Unit::new(UnitClass::Cash, AUDIT_UNIT),
            place: line_place,
            issuer: Some(MachineId(nr_machine)),
        }),
        1100,
    ));
    nr_call(
        &mut nr,
        "nr_cap",
        Name::new("setting.set"),
        encode(&SlotValue {
            key: core_line::KEY_CAP,
            place: core_line::cap_place(&nr_line),
            value: Value::Int(3),
        }),
        1200,
    );
    let over_call = CallId::of(&[b"nr_over"]);
    refused(
        nr.call(
            CallReq {
                call: over_call,
                verb: AUDIT_PAY,
                input: ActInput {
                    payer: Some(nr_line.0),
                    amount: Some(4),
                    ..Default::default()
                }
                .encode(),
                presented: core_people::Presented::OneMachine,
                for_whom: None,
                place: line_place,
            },
            at(1300),
        ),
        core_line::words::OVER_CAP,
    );
    let nr_asks: Vec<checkin::OpenAskSeen> = decode(&nr_call(
        &mut nr,
        "nr_asks",
        Name::new("checkin.open_asks"),
        vec![],
        1400,
    ));
    assert_eq!(nr_asks.len(), 1);
    let stop_call = CallId::of(&[b"nr_stop"]);
    refused(
        nr.call(
            CallReq {
                call: stop_call,
                verb: checkin::ANSWER,
                input: ActInput {
                    args: encode(&checkin::AnswerArgs {
                        ask: nr_asks[0].ask,
                        effect: nr_asks[0].effect,
                        reply: core_checkin::Reply::StopAsking,
                        proof: core_checkin::ProofKind::ConfirmByHand,
                    }),
                    ..Default::default()
                }
                .encode(),
                presented: core_people::Presented::OneMachine,
                for_whom: None,
                place: core_vault::log::log_place(),
            },
            at(1500),
        ),
        Name::new("gate.budget_review_only"),
    );
    let nr_snap = Store::open_on_relaxed(
        Arc::new(FolderFiles::new(&nr_root.path().join("vault"))),
        Arc::new(nr_fk),
        FORMAT_STAMP,
        Relaxed {
            second_reader: true,
            ..Default::default()
        },
    )
    .unwrap()
    .0
    .snapshot();
    assert!(nr_snap.scan(&core_checkin::TABLE_MODE_ROW, b"").is_empty());
}

fn window_draw(
    g: &mut Gate,
    l: LineId,
    slot: Restriction,
    provider: &str,
    n: u64,
    t: u64,
) -> Result<Admission, Refusal> {
    let (req, mut q) = order(g, l, provider, &format!("take{t}"), n, t);
    q.provider = provider.into();
    q.restrictions.push(slot);
    g.reserve_metered(&req, &q, at(t))
}

#[test]
fn tightening_books_the_new_interval_before_its_first_draw() {
    let (f, mut g, l) = setup();
    cap(&mut g, Some(l), 10, 1750);
    let a = set_window(&f, &mut g, WINDOW, l, 1800, 3000, 10, "first", 1800);
    window_draw(&mut g, l, a, "first", 6, 1900).unwrap();
    let b = set_window(&f, &mut g, WINDOW, l, 3000, 4000, 10, "first", 3000);
    assert_eq!(f.hits(), 0);
    cap(&mut g, Some(l), 6, 3100);
    let facts = Name::new("gate.budget");
    let local = Name::new("gate.budget_local");
    let snap = f.disk();
    let (key, hit) = snap.scan(&facts, b"h").pop().unwrap();
    assert!(key.ends_with(&2u64.to_be_bytes()));
    let periods = snap.scan(&facts, b"p").pop().unwrap().1;
    assert_eq!(periods.stamp.basis, hit.stamp.basis);
    assert_eq!(snap.scan(&local, b"o")[0].1.stamp.basis, hit.stamp.basis);
    assert_eq!(
        snap.scan(&core_checkin::TABLE_ASK, b"")[0].1.stamp.basis,
        hit.stamp.basis
    );
    drop(g);
    let mut g = f.open(3200);
    let err = window_draw(&mut g, l, b, "first", 1, 3300).unwrap_err();
    assert_eq!(err.word.as_str(), "gate.meter_no_room");
    assert_eq!((f.hits(), f.count(l)), (1, (6, 0)));
    assert_eq!(asks(&mut g, 3400).len(), 1);
    assert_eq!(f.disk().scan(&local, b"o").len(), 1);
}

#[test]
fn provider_replacement_shares_period_but_not_usage() {
    let (f, mut g, l) = setup();
    cap(&mut g, Some(l), 12, 1750);
    let a = set_window(&f, &mut g, WINDOW, l, 1800, 3000, 10, "first", 1800);
    window_draw(&mut g, l, a, "first", 6, 1900).unwrap();
    let b = set_window(&f, &mut g, WINDOW, l, 1800, 3000, 5, "second", 2000);
    assert_eq!(f.hits(), 0);
    drop(g);
    let mut g = f.open(2050);
    window_draw(&mut g, l, b.clone(), "second", 4, 2100).unwrap();
    assert_eq!((f.hits(), f.count(l)), (0, (10, 0)));
    window_draw(&mut g, l, b, "second", 1, 2200).unwrap();
    assert_eq!((f.hits(), f.count(l)), (1, (11, 0)));
    let a = set_window(&f, &mut g, WINDOW, l, 1800, 3000, 10, "first", 2300);
    let err = window_draw(&mut g, l, a.clone(), "first", 2, 2400).unwrap_err();
    assert_eq!(err.word.as_str(), "gate.meter_no_room");
    window_draw(&mut g, l, a, "first", 1, 2500).unwrap();
    assert_eq!((f.hits(), f.count(l)), (1, (12, 0)));
    assert_eq!(asks(&mut g, 2600).len(), 1);
}

#[test]
fn unrelated_risky_map_allows_plain_and_windowed_admission() {
    use core_decls::setting::{SettingPlace, SlotValue, Value};
    let (f, mut g, l) = setup();
    let slot = SlotValue {
        key: EXTRAS,
        place: SettingPlace::Item(l.0),
        value: Value::Map([("colour".into(), Value::Text("blue".into()))].into()),
    };
    host(&mut g, "extras", "setting.set", encode(&slot), 1800);
    let (req, _) = order(&g, l, "one", "plain", 1, 1900);
    done(g.call(req, at(1900)));
    let (req, q) = order(&g, l, "two", "unwindowed", 2, 2000);
    g.reserve_metered(&req, &q, at(2000)).unwrap();
    assert_eq!((f.hits(), f.count(l)), (0, (2, 1)));
    let window = set_window(&f, &mut g, WINDOW, l, 2100, 3000, 5, "first", 2100);
    let (req, q) = order(&g, l, "three", "missing", 1, 2200);
    assert!(g.reserve_metered(&req, &q, at(2200)).is_err());
    assert!(matches!(g.call(req, at(2200)), CallAnswer::Refused { .. }));
    window_draw(&mut g, l, window, "first", 5, 2300).unwrap();
    assert_eq!((f.hits(), f.count(l)), (1, (7, 1)));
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
    fn receive_rows(&self, from: &dyn View, table: Name, prefix: &[u8]) {
        let ops = from
            .scan(&table, prefix)
            .into_iter()
            .map(|(key, row)| core_store::Op::Put {
                key: RowKey::new(table.clone(), key),
                row,
            })
            .collect();
        self.apply(core_store::Change {
            expects: vec![],
            ops,
        });
    }
}

#[test]
fn unverified_mark_is_not_an_owner_signature_or_a_plain_line() {
    let (f, mut g, l) = setup();
    let window = set_window(&f, &mut g, WINDOW, l, 1800, 3000, 5, "first", 1800);
    let relax = core_setting::MarkMove {
        key: WINDOW,
        to: core_decls::setting::SetBy::Normal,
    };
    host(&mut g, "relax", "setting.move_mark", encode(&relax), 1900);
    let (req, q) = order(&g, l, "first", "missing", 1, 2000);
    assert!(g.reserve_metered(&req, &q, at(2000)).is_err());
    assert!(matches!(g.call(req, at(2000)), CallAnswer::Refused { .. }));
    assert!(window_draw(&mut g, l, window, "first", 5, 2100).is_err());
    assert_eq!((f.hits(), f.count(l)), (0, (0, 0)));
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

#[test]
fn refused_effect_travels_with_the_line_to_the_new_issuer() {
    let first = Fixture::new(false);
    let mut g = first.install(peer(&first, 1000));
    let l = open_line(&mut g, false);
    cap(&mut g, Some(l), 5, 1800);
    let (req, q) = order(&g, l, "client", "too big", 6, 1900);
    assert_eq!(
        g.reserve_metered(&req, &q, at(1900))
            .unwrap_err()
            .word
            .as_str(),
        "gate.meter_no_room"
    );
    let snapshot = first.disk();
    let shared = Name::new("gate.budget");
    let kind = core_gate::kinds::kinds()
        .into_iter()
        .find(|k| k.table == shared)
        .unwrap();
    assert_eq!(kind.travel, core_store::Travel::Travels);
    let refusal = core_gate::commit::every_receipt(&snapshot)
        .into_iter()
        .find(|r| r.call == req.call)
        .unwrap();
    let fences = snapshot.scan(&shared, b"x");
    assert_eq!(fences.len(), 1);
    assert_eq!(fences[0].1.stamp.basis, refusal.id.0);
    assert_eq!(fences[0].1.place, home());

    let second = Fixture::new(false);
    let next = second.install(peer(&second, 1000));
    assert_eq!(next.first_person(), g.first_person());
    let to = MachineId(next.machine());
    assert_ne!(to.0, g.machine());
    drop(next);
    for table in [core_line::TABLE_LINE, core_line::TABLE_COUNT, shared] {
        second.receive_rows(&snapshot, table, b"");
    }
    let machines = core_machine::MachinePart::one_machine(to.0);
    let here = core_line::ThisMachine {
        machine: to,
        machines: &machines,
    };
    let handoff = core_line::move_issuer(
        &second.disk(),
        &here,
        &l,
        to,
        core_line::HandOnBasis::IssuerRemoved,
    )
    .unwrap();
    second.seed(handoff, to);
    let mut next = second.open(2000);
    cap(&mut next, Some(l), 10, 2100);
    let (new_call, mut fresh) = order(&next, l, "client", "retry", 6, 2200);
    fresh.request.generation = 2;
    let mut old = fresh.clone();
    old.effect = q.effect;
    let err = next.reserve_metered(&new_call, &old, at(2200)).unwrap_err();
    assert_eq!(err.word.as_str(), "gate.meter_conflict");
    assert_eq!(second.count(l), (0, 0));
    next.reserve_metered(&new_call, &fresh, at(2200)).unwrap();
    assert_eq!(second.count(l), (6, 0));
}

#[test]
fn executor_parks_the_exact_running_try_on_a_remote_refusal() {
    for include_try in [true, false] {
        let (issuer, mut g, l) = setup();
        cap(&mut g, Some(l), 4, 1800);
        let (req, mut quote) = order(&g, l, "client", "run", 5, 2000);
        drop(g);
        let executor = Fixture::new(false);
        let runner = executor.open(1000);
        let machine = MachineId(runner.machine());
        drop(runner);
        let work = core_run::WorkId(id("remote work"));
        let new = core_run::NewWork {
            work,
            kind: core_run::WorkKind::new(Name::new("charge.task")),
            place: home(),
            paid: false,
            named: [machine].into(),
            root: None,
            started_under: core_run::StartedUnder {
                act: req.call.0,
                grant: None,
            },
            parent: None,
        };
        let snapshot = executor.disk();
        let here = core_run::Here {
            machine,
            copy: core_replica::copies::copy_state(&snapshot),
            now: Moment(1850),
        };
        let boot = Id::of(core_gate::PURPOSE_BOOT, &[&[2; 32]]);
        let holder = core_run::Holder::worker(machine, id("worker"), boot);
        let (tr, batch) =
            core_run::enqueue_and_start(&snapshot, &here, new, holder, 60_000, true, None).unwrap();
        executor.seed(batch, machine);
        let started = executor.disk();
        issuer.receive_rows(&started, core_run::TABLE_WORK, b"");
        // With a local try image Run explicitly returns NOT_THE_EXECUTOR.
        // With only travelling rows the issuer sees just Work's running status.
        if include_try {
            issuer.receive_rows(&started, core_run::TABLE_TRY, b"");
        }
        quote.request.hold.held_for = HeldFor::Try {
            work: work.0,
            try_id: tr.0,
        };
        let mut g = issuer.open(1900);
        let err = g.reserve_metered(&req, &quote, at(2000)).unwrap_err();
        assert_eq!(err.word.as_str(), "gate.meter_no_room");
        let facts = Name::new("gate.budget");
        let snap = issuer.disk();
        let requests = snap.scan(&facts, b"s");
        assert_eq!(requests.len(), 1);
        assert_eq!(
            requests[0].1.stamp.basis,
            snap.scan(&facts, b"x")[0].1.stamp.basis
        );
        assert_eq!((issuer.count(l), issuer.hits()), ((0, 0), 1));
        tick(&mut g, 2050);
        assert_eq!(issuer.disk().scan(&facts, b"s").len(), 1);
        executor.receive_rows(&snap, facts.clone(), b"s");
        let mut runner = peer(&executor, 2100);
        let running = core_run::open_try_of(&executor.disk(), work).unwrap();
        assert_eq!(running.state(), core_run::TryState::Running);
        assert!(running.lease_end().is_some());
        tick(&mut runner, 2200);
        let parked = core_run::open_try_of(&executor.disk(), work).unwrap();
        assert_eq!(parked.reference(), running.reference());
        assert_eq!(parked.state(), core_run::TryState::Parked);
        assert_eq!(parked.lease_end(), None);
        assert!(executor.disk().scan(&facts, b"s").is_empty());
    }
}

fn nr_call(g: &mut Gate, tag: &str, verb: Name, args: Vec<u8>, ms: u64) -> Vec<u8> {
    let call = CallId::of(&[tag.as_bytes()]);
    done(
        g.call(
            CallReq {
                call,
                verb,
                input: ActInput {
                    args,
                    ..Default::default()
                }
                .encode(),
                presented: core_people::Presented::OneMachine,
                for_whom: None,
                place: core_vault::log::log_place(),
            },
            at(ms),
        ),
    )
    .0
}

#[test]
fn unreadable_mark_cannot_authorize_a_window() {
    use core_decls::setting::{SlotValue, Value};
    // A rooted open repairs projections from the log. Exercise the unreadable
    // row on a one-machine store where the mark itself is authoritative.
    let f = Fixture::new(false);
    let open = |ms| {
        f.args(ms, Ports::default())
            .start(Start::NoRootYet)
            .open()
            .unwrap()
    };
    let mut g = open(1000);
    nr_call(
        &mut g,
        "install",
        Name::new("pack.install"),
        declaration().encode(),
        1100,
    );
    tick(&mut g, 1110);
    let issuer = MachineId(g.machine());
    let spec = LineSpec {
        payer: g.first_person().unwrap().0,
        unit: Unit::new(UnitClass::Cash, UNIT),
        place: home(),
        issuer: Some(issuer),
    };
    let l: LineId = decode(&nr_call(
        &mut g,
        "line",
        Name::new("line.open"),
        encode(&spec),
        1700,
    ));
    let place = core_setting::SettingPlace::Item(l.0);
    let source = SlotValue {
        key: WINDOW,
        place,
        value: Value::Map(
            [
                ("from".into(), Value::Int(1800)),
                ("until".into(), Value::Int(3000)),
                ("provider".into(), Value::Text("recording".into())),
                ("cap".into(), Value::Int(5)),
            ]
            .into(),
        ),
    };
    nr_call(
        &mut g,
        "slot",
        Name::new("setting.set"),
        encode(&source),
        1800,
    );
    drop(g);
    let key = core_setting::mark_row_key(&WINDOW);
    let invalid = core_store::Draft::new(key.clone(), core_setting::KIND_MARK, home(), vec![]);
    f.seed(core_store::Batch::new().put(invalid), issuer);
    let mut g = open(1900);
    let disk = f.disk();
    assert!(
        disk.get(&key)
            .unwrap()
            .read_in_form::<core_setting::MarkRow>()
            .is_err()
    );
    let call = CallId::of(&[b"unverified"]);
    let req = CallReq {
        call,
        verb: BUY,
        input: ActInput {
            payer: Some(l.0),
            amount: Some(5),
            ..Default::default()
        }
        .encode(),
        place: home(),
        presented: core_people::Presented::OneMachine,
        for_whom: None,
    };
    let mut q = price(&g, l, "test", "unverified", 5, call);
    assert!(g.reserve_metered(&req, &q, at(2000)).is_err());
    let row = core_setting::value_row_key(&WINDOW, &place);
    q.restrictions.push(Restriction {
        scope: Scope::Provider,
        version: disk.get(&row).unwrap().version(),
        row,
        cap: 5,
    });
    let err = g.reserve_metered(&req, &q, at(2000)).unwrap_err();
    assert_eq!(err.word.as_str(), "gate.meter_unavailable");
    assert_eq!((f.hits(), f.count(l)), (0, (0, 0)));
}
