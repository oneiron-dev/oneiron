//! A real nested wait, with no network. The job releases exactly the events
//! the test puts behind each cut. No transport or reader can finish it twice.
#[path = "../../../packs/pack-budget-presets/src/policy.rs"]
mod policy;
use core_base::{
    Id, Purpose,
    register::{Name, Refusal},
};
use core_decls::{
    secret::{RequestClass, RequestShape},
    setting::{SettingPlace, SlotValue},
};
use core_gate::{
    CallAnswer, CallId, CallReq, Gate, Ports, ReadState, Times, call,
    effect::{
        IntentKey, IntentOutcome, IntentState, LookUp, OutsidePort, SendOutcome, rows::read_intent,
    },
    host::named::{End, Event, Facts, Issued, Issuer, IssuerFacts, Job, Verified},
    live, meter,
    open::{OpenArgs, Start, StoreAt},
    tick::TickBudget,
};
use core_line::{HeldFor, HoldRequest, IssuerRequest, LineId, LineSpec, Unit, UnitClass};
use core_machine::MachineId;
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, BoundEnvelope, CompiledBody, CoreCalls, Declaration,
    EffectDecl, HookOutcome, HookPoint, Pin, PortAnswer, PortCall, PortDecl, PortOperation, Reach,
    RequestFrame, SigningAct, Undo, VerbDecl, Version,
    outside::named::{Endpoint, Finished, Frame, Outcome, Piece, Quote, Reader, Reported, Usage},
};
use core_rows::{
    scope::{Moment, Place},
    store::{Batch, Draft, Expected, KindDecl, RowKey, Shape, View},
};
use core_setting::{CompareRule, KeyDecl, PlaceKind, Value};
use serde::Serialize;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicUsize, Ordering::SeqCst},
};

const MODEL: Name = Name::new("model");
const GENERATE: Name = Name::new("model.generate");
const SLOT: Name = Name::new("model.slot");
const RUN: Name = Name::new("model.slot.run");
const WIRE: Name = Name::new("wire");
const FILL: Name = Name::new("wire.fill");
const SEND: Name = Name::new("wire.send");
const POST: Name = Name::new("wire.send.post");
const SERVERS: Name = Name::new("wire.servers");
const FORM: Name = Name::new("wire.frame");
const UNIT: Name = Name::new("wire.credits");
const BUDGET: Name = Name::new("budget");
const LIMITS: Name = Name::new("budget.limits");
const READ: Name = Name::new("budget.limits.read");
const CHANGE: Name = Name::new("budget.limits.change");
const SOURCE: Name = Name::new("model.source");
const WRITE: Name = Name::new("model.write");
const ENTRY: &str = "sample";
fn encode<T: Serialize>(v: &T) -> Vec<u8> {
    postcard::to_allocvec(v).unwrap()
}
fn place() -> Place {
    core_vault::log::log_place()
}
fn at(ms: u64) -> Times {
    Times {
        authority: Moment(ms),
        recording: Moment(ms),
    }
}
fn unit() -> Unit {
    Unit::new(UnitClass::Credit, UNIT)
}
fn id(s: &str) -> Id {
    Id::of(Purpose::new("test.send"), &[s.as_bytes()])
}
fn source() -> RowKey {
    RowKey::new(SOURCE, b"sample".to_vec())
}
fn entry(replaced: bool) -> Value {
    let mut map = std::collections::BTreeMap::from([
        (
            "url".into(),
            Value::Text("https://sample.invalid/api".into()),
        ),
        ("transport".into(), Value::Text("sse".into())),
    ]);
    if replaced {
        map.insert("login".into(), Value::Text(id("login").to_hex()));
        map.insert("account".into(), Value::Text(id("payer").to_hex()));
    }
    Value::Map(map)
}
fn frame() -> Frame {
    let ep = Endpoint::parse(&entry(false)).unwrap();
    Frame {
        key: SERVERS,
        name: ENTRY.into(),
        digest: ep.digest,
        transport: ep.transport,
        request: RequestFrame {
            path: ep.path("/produce").unwrap(),
            host: ep.host,
            method: "POST".into(),
            body: b"request".to_vec(),
            ..Default::default()
        },
        quote: Quote {
            model: "test".into(),
            context_tokens: 4,
            max_output_tokens: 3,
        },
    }
}
fn declaration(pack: Name) -> Declaration {
    let mut d = Declaration::new(pack.clone(), Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    let effect = Name::parse(&format!("{pack}.work")).unwrap();
    d.effects = vec![EffectDecl {
        name: effect.clone(),
        guarded: false,
    }];
    let write = |name| {
        VerbDecl::write(
            name,
            FORM,
            FORM,
            core_checkin::classes::REVERSIBLE_WORK,
            Undo::OneWay,
            &[effect.clone()],
        )
    };
    if pack == MODEL {
        d.ports_offered = vec![PortDecl::new(SLOT, FORM, FORM).with(PortOperation::new(
            RUN,
            Reach::Inside,
            FORM,
            FORM,
        ))];
        d.kinds = vec![KindDecl::new(SOURCE, SOURCE, Shape::Table)];
        d.verbs = vec![write(GENERATE).calling(SLOT, RUN), write(WRITE)];
    } else if pack == WIRE {
        d.ports_filled = vec![SLOT];
        d.ports_offered = vec![
            PortDecl::new(SEND, FORM, FORM)
                .with(PortOperation::new(POST, Reach::EffectOutside, FORM, FORM).awaited()),
        ];
        let mut fill = write(FILL).filling(SLOT, RUN).calling(SEND, POST);
        fill.answer_not_kept = true;
        d.verbs = vec![fill];
        d.keys = vec![
            KeyDecl::new(
                SERVERS,
                Value::Map(Default::default()),
                Value::Map(Default::default()),
                CompareRule::NotComparable,
            )
            .at(&[PlaceKind::Vault])
            .risky(),
        ];
        d.requests
            .shapes
            .push(RequestShape::at_the_host_a_setting_names(
                &SERVERS,
                "POST",
                "/produce",
                RequestClass::Send,
            ));
    } else {
        d.kinds = vec![KindDecl::new(LIMITS, LIMITS, Shape::Table)];
        d.verbs = vec![write(CHANGE), VerbDecl::read(READ, FORM, FORM)];
    }
    for v in &d.verbs {
        d.grant_asked.powers.insert(v.name.clone());
    }
    d
}

#[derive(Default)]
struct Probe {
    line: Mutex<Option<LineId>>,
    key: Mutex<Option<IntentKey>>,
    events: Mutex<Vec<Event>>,
    launches: AtomicUsize,
    ordinary: AtomicUsize,
    ends: AtomicUsize,
    reads: AtomicUsize,
    handed: Mutex<Vec<Outcome>>,
    fallback: AtomicUsize,
    fallback_conflicts: AtomicUsize,
    observed_refusals: Mutex<Vec<Name>>,
}
struct Controlled(Arc<Probe>);
impl Job for Controlled {
    fn drain(&mut self) -> Vec<Event> {
        std::mem::take(&mut *self.0.events.lock().unwrap())
    }
}
impl OutsidePort for Controlled {
    fn meters_operation(&self, op: Option<&Name>) -> bool {
        op == Some(&POST)
    }
    fn meter_quote(
        &self,
        read: &ReadState,
        call: CallId,
        person: Id,
        _: Place,
        _: Option<&Name>,
        request: &[u8],
        _: Moment,
    ) -> Result<meter::Quote, Refusal> {
        assert_eq!(Frame::read(request)?, frame());
        let key = IntentKey { call, number: 0 };
        let line = self.0.line.lock().unwrap().unwrap();
        let row = core_line::read_line(&read.snapshot, &line).unwrap();
        Ok(meter::Quote {
            request: IssuerRequest {
                issuer: row.issuer,
                generation: row.generation,
                hold: HoldRequest {
                    line,
                    amount: 7,
                    unit: unit(),
                    held_for: HeldFor::Act(call.0),
                },
            },
            effect: key.sent_under(),
            person,
            provider: ENTRY.into(),
            account: "test".into(),
            parents: vec![],
            mode: meter::Mode::Measured,
            quantum_ms: 1,
            units: 1,
            restrictions: vec![],
            client: row.issuer,
        })
    }
    fn start_named(&self, ep: &Endpoint, effect: Id, _: &[u8]) -> Result<Box<dyn Job>, Refusal> {
        assert_eq!(ep, &Endpoint::parse(&entry(false)).unwrap());
        assert_eq!(effect, self.0.key.lock().unwrap().unwrap().sent_under());
        self.0.launches.fetch_add(1, SeqCst);
        Ok(Box::new(Controlled(self.0.clone())))
    }
    fn send(&self, _: Id, _: &[u8]) -> SendOutcome {
        self.0.ordinary.fetch_add(1, SeqCst);
        SendOutcome::Sent {
            answer: core_pack_api::FarAnswer {
                status: 200,
                body: b"ordinary".to_vec(),
                ..Default::default()
            }
            .encode(),
        }
    }
    fn look_up(&self, _: Id, _: &[u8]) -> LookUp {
        panic!("no lookup")
    }
}
struct Collect(Arc<Probe>, Vec<u8>);
fn piece(text: &str) -> Piece {
    Piece {
        event: text.as_bytes().to_vec(),
        content: text.into(),
    }
}
fn reported() -> Reported {
    Reported {
        usage: Some(Usage {
            input_tokens: 4,
            output_tokens: 3,
            ..Default::default()
        }),
        price: None,
    }
}
impl Reader for Collect {
    fn head(&mut self, status: u16, _: &[(String, String)]) -> Result<Vec<Piece>, Refusal> {
        assert_eq!(status, 200);
        Ok(vec![])
    }
    fn body(&mut self, bytes: &[u8]) -> Result<Vec<Piece>, Refusal> {
        self.1.extend_from_slice(bytes);
        Ok(bytes
            .iter()
            .map(|b| piece(&(*b as char).to_string()))
            .collect())
    }
    fn end(self: Box<Self>) -> Result<(Vec<Piece>, Finished), Refusal> {
        self.0.ends.fetch_add(1, SeqCst);
        Ok((
            vec![piece("!")],
            Finished {
                answer: self.1,
                reported: reported(),
            },
        ))
    }
}

fn denied() -> Refusal {
    Refusal::new(core_line::words::OVER_CAP, "sample inference ceiling")
}
struct Signed(SigningAct, Vec<u8>, Vec<Id>);
impl policy::Acts for Signed {
    fn authenticate(&self, act: Id, payload: &[u8]) -> Option<SigningAct> {
        (act == self.0.act && payload == self.1).then_some(self.0)
    }
    fn owners_at(&self, act: Id) -> Vec<Id> {
        assert_eq!(act, self.0.act);
        self.2.clone()
    }
}
fn snapshot(view: &dyn View) -> Result<policy::Snapshot, Refusal> {
    let history = view
        .scan(&LIMITS, &[])
        .into_iter()
        .map(|(_, row)| row.read_in_form().map_err(|_| denied()))
        .collect::<Result<_, _>>()?;
    Ok(policy::Snapshot { history })
}
fn scope(person: Id) -> policy::Scope {
    policy::Scope {
        line: policy::LineKey {
            provider: ENTRY.into(),
            payer: person,
            class: policy::Class::Credit,
            unit: UNIT,
        },
        place: place(),
        account: None,
        person: None,
        tree: None,
        project: None,
        purpose: None,
    }
}
struct Decision;
impl Issuer for Decision {
    fn reads(&self) -> Name {
        READ
    }
    fn issue(
        &self,
        read: &Verified,
        facts: &Facts,
        issuer: &IssuerFacts,
    ) -> Result<Issued, Refusal> {
        assert_eq!(read.read, READ);
        let history: policy::Snapshot = postcard::from_bytes(&read.bytes).map_err(|_| denied())?;
        assert_eq!(issuer.line.provider, ENTRY);
        assert_eq!(issuer.line.unit, UNIT);
        assert_eq!(issuer.person, Some(issuer.line.payer));
        assert_eq!(facts.digest, frame().digest);
        assert_eq!(facts.quote, frame().quote);
        let scope = scope(issuer.line.payer);
        let usage: Vec<_> = issuer
            .active_uses
            .iter()
            .map(|u| policy::Use {
                key: u.key,
                scope: scope.clone(),
                ancestors: u.ancestors.clone(),
                at: u.at,
                held: u.held,
                spent: u.spent,
                occupied: u.occupies_slot,
            })
            .collect();
        let ctx = policy::QueryContext {
            scope: &scope,
            ancestors: &[],
            at: issuer.at,
            line_cap: issuer.line.cap,
            usage: &usage,
        };
        let shown = policy::show_amount(&history, &ctx, issuer.amount).map_err(|_| denied())?;
        if !shown.allowed {
            return Err(denied());
        }
        Ok(Issued {
            scope: issuer.place,
            unit: unit(),
            amount: if shown.effective.is_empty() {
                0
            } else {
                shown.quote
            },
            evidence: encode(&shown),
        })
    }
}
struct Body(Name, Arc<Probe>);
impl CompiledBody for Body {
    fn pin(&self) -> Pin {
        declaration(self.0.clone()).pin()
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
    fn named_reader(&self, f: &Frame) -> Option<Box<dyn Reader>> {
        assert_eq!(self.0, WIRE);
        assert_eq!(f, &frame());
        Some(Box::new(Collect(self.1.clone(), Vec::new())))
    }
    fn call(
        &self,
        verb: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let args = postcard::from_bytes::<ActInput>(input).unwrap().args;
        let mut answer = Answer::default();
        if verb == &WRITE {
            answer.batch = if args.is_empty() {
                Batch::new().delete(source())
            } else {
                Batch::new().put(Draft::of(source(), SOURCE, cx.place, &args))
            };
        } else if verb == &CHANGE {
            assert!(!core.called_by_a_body());
            let mut history = snapshot(view)?;
            let k = RowKey::new(
                LIMITS,
                (history.history.len() as u64).to_be_bytes().to_vec(),
            );
            let draft = if args.is_empty() {
                Draft::of(k.clone(), LIMITS, cx.place, &0u8)
            } else {
                let signed = Signed(
                    SigningAct {
                        act: cx.act,
                        at: cx.at,
                        who: cx.actor,
                    },
                    args.clone(),
                    core.owners()?,
                );
                let entry = policy::import(&mut history, &signed, cx.act, &args).unwrap();
                Draft::in_form(k.clone(), LIMITS, cx.place, &entry).unwrap()
            };
            answer.batch = Batch::new().expect(k, Expected::Absent).put(draft);
        } else if verb == &READ {
            self.1.reads.fetch_add(1, SeqCst);
            assert!(args.is_empty());
            answer.output = encode(&snapshot(view)?);
        } else if verb == &GENERATE {
            assert_eq!(core.named_outcome(), None);
            let bound = view
                .get(&source())
                .map(|r| BoundEnvelope::of_row(source(), r.version(), id("payer")));
            let slot = PortCall::new(SLOT, RUN).filled_by(WIRE);
            if args == b"check_fill_outcome_unknown" || args == b"check_fill_outcome_denied" {
                if let Some(prior) = core.fill_outcome(&slot) {
                    match prior {
                        PortAnswer::Answered(bytes) if bytes == b"unknown" => {
                            let conflict = core.call_port(&slot, b"ordinary", None);
                            assert!(
                                matches!(
                                    conflict,
                                    PortAnswer::Refused(ref r)
                                        if r.word == Name::new("gate.meter_conflict")
                                ),
                                "fill_outcome unknown must stop fallback: {conflict:?}"
                            );
                            self.1.fallback_conflicts.fetch_add(1, SeqCst);
                            answer.output = bytes;
                            return Ok(answer);
                        }
                        PortAnswer::Refused(r) => {
                            self.1.fallback.fetch_add(1, SeqCst);
                            self.1
                                .observed_refusals
                                .lock()
                                .unwrap()
                                .push(r.word.clone());
                            let conflict = core.call_port(&slot, b"ordinary", None);
                            assert!(
                                matches!(
                                    conflict,
                                    PortAnswer::Refused(ref fr)
                                        if fr.word == Name::new("gate.meter_conflict")
                                ),
                                "fill_outcome denied policy hold must stop fallback: {conflict:?}"
                            );
                            self.1.fallback_conflicts.fetch_add(1, SeqCst);
                            return Err(match conflict {
                                PortAnswer::Refused(fr) => fr,
                                _ => r,
                            });
                        }
                        _ => {}
                    }
                }
            }
            match core.call_port(&slot, &args, bound.as_ref()) {
                PortAnswer::Held(_) if args == b"abort" => return Err(denied()),
                PortAnswer::Held(h) => return Ok(Answer::waiting_on(h)),
                PortAnswer::Answered(bytes) => {
                    if bytes == b"unknown" {
                        let conflict = core.call_port(&slot, b"ordinary", None);
                        assert!(
                            matches!(
                                conflict,
                                PortAnswer::Refused(ref r)
                                    if r.word == Name::new("gate.meter_conflict")
                            ),
                            "after-byte unknown must refuse fallback with gate.meter_conflict: {conflict:?}"
                        );
                        self.1.fallback_conflicts.fetch_add(1, SeqCst);
                    }
                    answer.output = bytes;
                }
                PortAnswer::Refused(r) => {
                    self.1.fallback.fetch_add(1, SeqCst);
                    self.1
                        .observed_refusals
                        .lock()
                        .unwrap()
                        .push(r.word.clone());
                    if args == b"ordinary_budget_err"
                        || args == b"err_on_fail"
                        || args == b"err_on_unknown"
                        || args == b"fallback_on_refused"
                    {
                        match core.call_port(&slot, b"ordinary", None) {
                            PortAnswer::Held(h) => return Ok(Answer::waiting_on(h)),
                            PortAnswer::Answered(bytes) => {
                                answer.output = bytes;
                            }
                            PortAnswer::Refused(fr) => {
                                if fr.word == Name::new("gate.meter_conflict") {
                                    self.1.fallback_conflicts.fetch_add(1, SeqCst);
                                }
                                return Err(
                                    if args == b"err_on_unknown" || args == b"fallback_on_refused" {
                                        fr
                                    } else {
                                        r
                                    },
                                );
                            }
                            other => panic!("unexpected fallback answer: {other:?}"),
                        }
                    } else {
                        let _ = core.call_port(&slot, b"fallback", None);
                        return Err(r);
                    }
                }
                _ => panic!("the filler did not hand over its answer"),
            }
        } else {
            assert_eq!(verb, &FILL);
            if args == b"ordinary_budget_err" {
                return Err(Refusal::new(
                    Name::new("gate.budget_unavailable"),
                    "non-named inner budget unavailable",
                ));
            }
            if args != b"fallback" {
                *self.1.key.lock().unwrap() = Some(IntentKey {
                    call: CallId(cx.act),
                    number: 0,
                });
            }
            if let Some(outcome) = core.named_outcome() {
                assert_eq!(core.named_outcome(), None);
                self.1.handed.lock().unwrap().push(outcome.clone());
                if args == b"err_on_fail" && matches!(outcome, Outcome::Failed { .. }) {
                    return Err(Refusal::new(
                        Name::new("test.before_bytes"),
                        "before bytes failure",
                    ));
                }
                if args == b"err_on_unknown" && matches!(outcome, Outcome::Unknown) {
                    return Err(Refusal::new(
                        Name::new("test.after_bytes_unknown"),
                        "after bytes unknown",
                    ));
                }
                answer.output = match &outcome {
                    Outcome::Finished(done) => done.answer.clone(),
                    Outcome::Failed { .. } => b"failed".to_vec(),
                    Outcome::Unknown => b"unknown".to_vec(),
                };
            } else {
                let request = if args == b"ordinary" {
                    args
                } else {
                    frame().encode()
                };
                match core.call_port(&PortCall::new(SEND, POST), &request, None) {
                    PortAnswer::Held(h) => return Ok(Answer::waiting_on(h)),
                    PortAnswer::Answered(bytes) => {
                        answer.output = core_pack_api::FarAnswer::read(&bytes).unwrap().body
                    }
                    PortAnswer::Refused(r) => return Err(r),
                    _ => panic!("an awaited send"),
                }
            }
        }
        Ok(answer)
    }
}
struct Fixture {
    dir: tempfile::TempDir,
    probe: Arc<Probe>,
}
fn request(g: &Gate, verb: Name, args: Vec<u8>, ms: u64) -> CallReq {
    let call = CallId::of(&[verb.as_str().as_bytes(), &ms.to_be_bytes()]);
    CallReq {
        call,
        verb,
        input: ActInput {
            args,
            ..Default::default()
        }
        .encode(),
        place: place(),
        presented: g.present_signing_key(call, at(ms)).unwrap(),
        for_whom: None,
    }
}
fn apply(g: &mut Gate, name: Name, args: Vec<u8>, ms: u64) -> Vec<u8> {
    let req = request(g, name.clone(), args, ms);
    match g.call(req, at(ms)) {
        CallAnswer::Done { output, .. } => output,
        other => panic!("{name}: {other:?}"),
    }
}
fn set(g: &mut Gate, server: Option<Value>, ms: u64) {
    let map = server.into_iter().map(|v| (ENTRY.to_string(), v)).collect();
    apply(
        g,
        Name::new("setting.set"),
        encode(&SlotValue {
            key: SERVERS,
            place: SettingPlace::Vault,
            value: Value::Map(map),
        }),
        ms,
    );
}
fn cap(g: &mut Gate, limit: u64, ms: u64) {
    write_cap(g, limit, ms, None)
}
fn write_cap(g: &mut Gate, limit: u64, ms: u64, previous: Option<policy::Entry>) {
    let owner = g.first_person().unwrap().0;
    write_cap_for(g, owner, limit, ms, previous);
}
fn write_cap_for(g: &mut Gate, payer: Id, limit: u64, ms: u64, previous: Option<policy::Entry>) {
    let owner = g.first_person().unwrap().0;
    let change = policy::Change {
        source: previous
            .as_ref()
            .map_or_else(|| format!("test{ms}"), |e| e.change.source.clone()),
        place: place(),
        revision: previous.as_ref().map_or(1, |e| e.change.revision + 1),
        replaces: previous.map(|e| e.signed.act),
        words: "signed ceiling".into(),
        spoken_at: Moment(ms),
        limits: vec![policy::Limit {
            scope: scope(payer),
            aliases: vec![],
            owner,
            kind: policy::Kind::Ceiling,
            from: Moment(1),
            until: Moment(100000),
            zone: "UTC".into(),
            windows: vec![],
            cap: limit,
            max_price: None,
            slots: None,
            permission: id("permission"),
        }],
    };
    apply(g, CHANGE, encode(&change), ms);
}
impl Fixture {
    fn open(&self, ms: u64) -> Gate {
        self.open_with_issuer(ms, true)
    }
    fn open_with_issuer(&self, ms: u64, with_issuer: bool) -> Gate {
        let mut ports = Ports::default();
        ports
            .outside
            .insert(SEND, Arc::new(Controlled(self.probe.clone())));
        if with_issuer {
            ports.named_issuer = Some(Arc::new(Decision));
        }
        let packs = [MODEL, WIRE, BUDGET];
        Gate::open(OpenArgs {
            store: StoreAt::Folder(self.dir.path().join("data")),
            keystore: core_secret::Keystore::open(&self.dir.path().join("keys")).unwrap(),
            compiled: packs.iter().cloned().map(declaration).collect(),
            bodies: packs
                .into_iter()
                .map(|p| {
                    Arc::new(Body(p, self.probe.clone())) as Arc<dyn CompiledBody + Send + Sync>
                })
                .collect(),
            ports,
            start: Start::OwnersKey,
            first_person: "Test".into(),
            times: at(ms),
        })
        .unwrap()
    }
    fn setup(install: bool) -> (Self, Gate) {
        let f = Self {
            dir: tempfile::tempdir().unwrap(),
            probe: Default::default(),
        };
        let mut g = f.open(1000);
        for (i, p) in [MODEL, WIRE, BUDGET].into_iter().enumerate() {
            if !install && p == BUDGET {
                continue;
            }
            let ms = 1100 + 100 * i as u64;
            apply(
                &mut g,
                Name::new("pack.install"),
                declaration(p).encode(),
                ms,
            );
            tick(&mut g, ms + 1);
        }
        let spec = LineSpec {
            payer: g.first_person().unwrap().0,
            unit: unit(),
            place: place(),
            issuer: Some(MachineId(g.machine())),
        };
        *f.probe.line.lock().unwrap() = Some(
            postcard::from_bytes(&apply(&mut g, Name::new("line.open"), encode(&spec), 1500))
                .unwrap(),
        );
        set(&mut g, Some(entry(false)), 1600);
        apply(&mut g, WRITE, b"source".to_vec(), 1700);
        (f, g)
    }
    fn key(&self) -> IntentKey {
        self.probe.key.lock().unwrap().unwrap()
    }
    fn meter(&self, g: &Gate) -> meter::Reading {
        g.read_metered(self.key().sent_under(), at(4000))
            .unwrap()
            .unwrap()
    }
    fn launches(&self) -> usize {
        self.probe.launches.load(SeqCst)
    }
    fn push(&self, events: Vec<Event>) {
        self.probe.events.lock().unwrap().extend(events);
    }
}
fn tick(g: &mut Gate, ms: u64) {
    g.tick(at(ms), TickBudget::default());
}
fn begin(g: &mut Gate, ms: u64) -> (CallReq, Option<live::Receiver>) {
    let req = request(g, GENERATE, encode(&policy::Snapshot::default()), ms);
    let (answer, rx) = live::call_observing(g, req.clone(), at(ms), at(ms));
    assert!(matches!(answer, CallAnswer::Held { .. }), "{answer:?}");
    (req, rx)
}
fn head() -> Event {
    Event::Head {
        status: 200,
        headers: vec![],
    }
}
fn end() -> Vec<Event> {
    vec![Event::Chunk(b"bc".to_vec()), Event::End(End::Answered)]
}
fn retell(g: &mut Gate, req: &CallReq, ms: u64) -> CallAnswer {
    let mut req = req.clone();
    req.presented = g.present_signing_key(req.call, at(ms)).unwrap();
    g.call(req, at(ms))
}
fn complete(g: &mut Gate, req: &CallReq, ms: u64, expected: &[u8]) {
    for t in ms..ms + 12 {
        tick(g, t);
        match retell(g, req, t) {
            CallAnswer::Held { .. } => continue,
            CallAnswer::Done { output, receipt } => {
                assert_eq!(output, expected);
                tick(g, t + 1);
                let CallAnswer::Done { receipt: again, .. } = retell(g, req, t + 1) else {
                    panic!("terminal lost")
                };
                assert_eq!(receipt.id, again.id);
                return;
            }
            other => panic!("{other:?}"),
        }
    }
    panic!("still waiting")
}

#[test]
fn covered_nested_wait_drains_in_order_and_returns_one_answer() {
    let (f, mut g) = Fixture::setup(true);
    cap(&mut g, 7, 1800);
    let (req, rx) = begin(&mut g, 2000);
    let key = f.key();
    let snapshot = g.store_snapshot();
    let intent = read_intent(&snapshot, &key).unwrap().unwrap();
    assert_eq!(intent.outer, Some(req.call));
    assert!(call::read_waiting(&snapshot, &key.awaited()).is_some());
    let m = f.meter(&g);
    assert_eq!(m.stage, meter::Stage::Intended);
    assert_eq!(intent.hold, Some(m.admission.lease.hold));
    assert_eq!(m.count.held, 7);
    assert_eq!(m.receipts[0].id, m.admission.receipt);
    for k in [key.row_key(), core_line::hold_key(&m.hold.hold)] {
        assert!(m.receipts[0].changed.contains(&k));
    }
    let rx = rx.unwrap();
    assert_eq!(f.launches(), 0);
    f.push(vec![head(), Event::Chunk(b"a".to_vec())]);
    for t in 2001..2005 {
        tick(&mut g, t);
        assert!(matches!(retell(&mut g, &req, t), CallAnswer::Held { .. }));
    }
    assert_eq!(rx.drain(), vec![b"a".to_vec()]);
    assert_eq!(f.launches(), 1);
    assert_eq!(f.meter(&g).stage, meter::Stage::Unknown);
    assert_eq!(f.probe.ends.load(SeqCst), 0);
    f.push(end());
    complete(&mut g, &req, 2010, b"abc");
    assert_eq!(
        rx.drain(),
        vec![b"b".to_vec(), b"c".to_vec(), b"!".to_vec()]
    );
    assert_eq!(f.probe.ends.load(SeqCst), 1);
    assert_eq!(f.launches(), 1);
    assert_eq!(f.probe.ordinary.load(SeqCst), 0);
    assert_eq!(
        *f.probe.handed.lock().unwrap(),
        vec![Outcome::Finished(Finished {
            answer: b"abc".to_vec(),
            reported: reported()
        })]
    );
    let m = f.meter(&g);
    assert_eq!(m.stage, meter::Stage::Settled);
    assert_eq!((m.count.held, m.count.spent), (0, 7));
    let snapshot = g.store_snapshot();
    assert!(call::read_waiting(&snapshot, &key.awaited()).is_none());
    let row = read_intent(&snapshot, &key).unwrap().unwrap();
    assert_eq!(row.state, IntentState::Closed);
    assert!(matches!(row.outcome,Some(IntentOutcome::Sent{answer}) if answer.is_empty()));
    let (_, rx) = begin(&mut g, 2200);
    assert!(rx.is_none());
    let (held, _) = call::read_held(
        &g.store_snapshot(),
        &core_gate::judge::held_of(f.key().call),
    )
    .unwrap();
    assert!(
        g.store_snapshot()
            .get(&RowKey::by_id(core_checkin::TABLE_ASK, held.ask.0))
            .is_some()
    );
    tick(&mut g, 2201);
    assert_eq!(f.launches(), 1);
    let approve = core_gate::core_body::part_b::checkin::AnswerArgs {
        ask: held.ask,
        effect: held.effect,
        reply: core_checkin::Reply::ApproveOnce,
        proof: core_checkin::ProofKind::ConfirmByHand,
    };
    let denied_key = f.key();
    apply(&mut g, Name::new("checkin.answer"), encode(&approve), 2210);
    for t in 2211..2216 {
        tick(&mut g, t);
    }
    assert!(
        read_intent(&g.store_snapshot(), &denied_key)
            .unwrap()
            .is_none()
    );
    assert_eq!(f.launches(), 1);
    assert_eq!(f.key(), denied_key);
    assert_eq!(f.probe.fallback.load(SeqCst), 0);
}
#[test]
fn uncovered_usage_no_take_and_no_receiver_needed() {
    let (f, mut g) = Fixture::setup(true);
    let (req, rx) = begin(&mut g, 2000);
    drop(rx.unwrap());
    assert!(
        read_intent(&g.store_snapshot(), &f.key())
            .unwrap()
            .unwrap()
            .hold
            .is_none()
    );
    f.push([vec![head()], end()].concat());
    complete(&mut g, &req, 2001, b"bc");
    assert_eq!(f.launches(), 1);
    assert_eq!(f.probe.ends.load(SeqCst), 1);
    assert!(
        g.read_metered(f.key().sent_under(), at(2100))
            .unwrap()
            .is_none()
    );
    assert_eq!(
        *f.probe.handed.lock().unwrap(),
        vec![Outcome::Finished(Finished {
            answer: b"bc".to_vec(),
            reported: reported()
        })]
    );
    assert!(f.probe.reads.load(SeqCst) >= 2);
}
#[test]
fn missing_or_broken_history_holds_despite_an_empty_snapshot_in_input() {
    for installed in [false, true] {
        let (f, mut g) = Fixture::setup(installed);
        if installed {
            apply(&mut g, CHANGE, vec![], 1800);
        }
        let (req, rx) = begin(&mut g, 2000);
        assert!(rx.is_none());
        let (held, _) = call::read_held(
            &g.store_snapshot(),
            &core_gate::judge::held_of(f.key().call),
        )
        .unwrap();
        assert!(
            g.store_snapshot()
                .get(&RowKey::by_id(core_checkin::TABLE_ASK, held.ask.0))
                .is_some()
        );
        tick(&mut g, 2001);
        assert!(matches!(
            retell(&mut g, &req, 2002),
            CallAnswer::Held { .. }
        ));
        assert_eq!(f.launches(), 0);
        assert_eq!(f.probe.fallback.load(SeqCst), 0);
        assert!(
            read_intent(&g.store_snapshot(), &f.key())
                .unwrap()
                .is_none()
        );
    }
}
#[test]
fn changes_before_launch_return_the_take_once() {
    for change in 0..4 {
        let (f, mut g) = Fixture::setup(true);
        cap(&mut g, 7, 1800);
        let _ = begin(&mut g, 2000);
        assert_eq!(f.meter(&g).count.held, 7);
        match change {
            0 => set(&mut g, None, 2001),
            1 => set(&mut g, Some(entry(true)), 2001),
            2 => cap(&mut g, 6, 2001),
            _ => {
                apply(&mut g, WRITE, vec![], 2001);
            }
        }
        tick(&mut g, 2002);
        let m = f.meter(&g);
        assert_eq!(m.stage, meter::Stage::Returned);
        assert_eq!((m.count.held, m.count.spent), (0, 0));
        for t in 2003..2008 {
            tick(&mut g, t);
        }
        assert_eq!(f.launches(), 0);
        assert_eq!(f.meter(&g).hold, m.hold, "change {change}");
        assert_eq!(f.meter(&g).receipts.len(), m.receipts.len());
    }
}
#[test]
fn a_tighter_revision_before_launch_returns_the_take_without_offering_a_fallback() {
    let (f, mut g) = Fixture::setup(true);
    cap(&mut g, 12, 1800);
    let (req, _rx) = begin(&mut g, 2000);
    let key = f.key();
    let before = f.meter(&g);
    assert_eq!(before.count.held, 7);
    let old = snapshot(&g.store_snapshot())
        .unwrap()
        .history
        .pop()
        .unwrap();
    write_cap(&mut g, 5, 2001, Some(old));
    for t in 2002..2008 {
        tick(&mut g, t);
    }
    let after = f.meter(&g);
    assert_eq!(after.admission, before.admission);
    assert_eq!(after.stage, meter::Stage::Returned);
    assert_eq!((after.count.held, after.count.spent), (0, 0));
    assert_eq!(f.launches(), 0);
    assert_eq!(f.probe.ordinary.load(SeqCst), 0);
    assert!(
        f.probe.handed.lock().unwrap().is_empty(),
        "a policy hold is not a failed offer"
    );
    assert_eq!(f.probe.fallback.load(SeqCst), 0);
    assert!(matches!(
        retell(&mut g, &req, 2010),
        CallAnswer::Held { .. }
    ));
    let held = call::read_held(&g.store_snapshot(), &core_gate::judge::held_of(key.call))
        .unwrap()
        .0;
    assert!(
        g.store_snapshot()
            .get(&RowKey::by_id(core_checkin::TABLE_ASK, held.ask.0))
            .is_some()
    );
    let approve = core_gate::core_body::part_b::checkin::AnswerArgs {
        ask: held.ask,
        effect: held.effect,
        reply: core_checkin::Reply::ApproveOnce,
        proof: core_checkin::ProofKind::ConfirmByHand,
    };
    apply(&mut g, Name::new("checkin.answer"), encode(&approve), 2020);
    for t in 2021..2028 {
        tick(&mut g, t);
    }
    assert_eq!(f.key(), key);
    assert_eq!(f.launches(), 0);
    assert_eq!(f.probe.fallback.load(SeqCst), 0);
    assert_eq!(f.meter(&g), after);
}
#[test]
fn lost_after_a_piece_is_never_resent_or_returned() {
    let (f, mut g) = Fixture::setup(true);
    cap(&mut g, 7, 1800);
    let (req, rx) = begin(&mut g, 2000);
    f.push(vec![head(), Event::Chunk(b"a".to_vec())]);
    tick(&mut g, 2001);
    assert_eq!(rx.unwrap().drain(), vec![b"a".to_vec()]);
    let before = f.meter(&g);
    drop(g);
    let mut g = f.open(2010);
    complete(&mut g, &req, 2020, b"unknown");
    assert_eq!(f.launches(), 1);
    assert_eq!(f.meter(&g).stage, meter::Stage::Unknown);
    assert_eq!(f.meter(&g).hold, before.hold);
    assert_eq!(f.probe.ends.load(SeqCst), 0);
    assert_eq!(f.probe.fallback.load(SeqCst), 0);
    assert_eq!(f.probe.fallback_conflicts.load(SeqCst), 1);
    assert!(
        g.finish_metered(
            &before.admission.lease,
            &meter::End::NotSent {
                evidence: id("contradiction")
            },
            at(2100)
        )
        .is_err()
    );
    assert_eq!(f.meter(&g).count.held, 7);
}
#[test]
fn only_a_sure_non_send_returns_the_exposure() {
    for before in [true, false] {
        let (f, mut g) = Fixture::setup(true);
        cap(&mut g, 7, 1800);
        let (req, _) = begin(&mut g, 2000);
        if before {
            f.push(vec![Event::End(End::BeforeBytes {
                why: "closed".into(),
            })]);
        } else {
            f.push(vec![
                head(),
                Event::Chunk(b"a".to_vec()),
                Event::End(End::Unknown),
            ]);
        }
        complete(
            &mut g,
            &req,
            2001,
            if before { b"failed" } else { b"unknown" },
        );
        assert_eq!(
            f.meter(&g).stage,
            if before {
                meter::Stage::Returned
            } else {
                meter::Stage::Unknown
            }
        );
        assert_eq!(f.launches(), 1);
        assert_eq!(f.probe.fallback.load(SeqCst), 0);
        assert_eq!(
            f.probe.fallback_conflicts.load(SeqCst),
            if before { 0 } else { 1 }
        );
    }
}
#[test]
fn an_outer_abort_does_not_launch_an_orphan() {
    let (f, mut g) = Fixture::setup(true);
    cap(&mut g, 7, 1800);
    let req = request(&g, GENERATE, b"abort".to_vec(), 2000);
    assert!(matches!(g.call(req, at(2000)), CallAnswer::Refused { .. }));
    for t in 2001..2005 {
        tick(&mut g, t);
    }
    assert_eq!(f.launches(), 0);
    assert_eq!(f.meter(&g).stage, meter::Stage::Returned);
    assert!(call::read_waiting(&g.store_snapshot(), &f.key().awaited()).is_none());
}
#[test]
fn ordinary_awaited_send_uses_ordinary_port() {
    let (f, mut g) = Fixture::setup(false);
    let req = request(&g, GENERATE, b"ordinary".to_vec(), 2000);
    assert!(matches!(
        g.call(req.clone(), at(2000)),
        CallAnswer::Held { .. }
    ));
    complete(&mut g, &req, 2001, b"ordinary");
    assert_eq!(f.launches(), 0);
    assert_eq!(f.probe.ordinary.load(SeqCst), 1);
}

struct TestPerson {
    id: core_people::PersonId,
    device: core_secret::Keystore,
    key: core_secret::KeyHandle,
}

fn invite_person(g: &mut Gate, label: &str, powers: &[Name], ms: u64) -> TestPerson {
    use core_decls::grant::{Holder, powers as grant_powers};
    use core_gate::call::HandedValue;
    use core_gate::core_body::part_b::people;
    use core_grant::{GrantKind, Reach, fold::Give};
    use core_people::{PersonKind, Presented};

    let args = people::InviteArgs {
        kind: PersonKind::Human,
        label: label.into(),
        lasts: 86_400_000,
        by_link: true,
        asks_account: false,
    };
    let link_bytes = apply(g, Name::new("people.invite"), encode(&args), ms);
    let link: HandedValue = postcard::from_bytes(&link_bytes).unwrap();
    let invited: people::Invited = postcard::from_bytes(&link.answer).unwrap();
    let secret = link.value.try_into().unwrap();

    let mut device = core_secret::Keystore::in_memory();
    let key = device.generate();
    let call = CallId::of(&[b"join", label.as_bytes(), &ms.to_be_bytes()]);
    let joined = at(ms + 100);
    let message =
        core_people::invitee::invitee_message(&g.challenge_for(call, joined), &invited.invitation);
    let presented = Presented::Key {
        key: device.public(&key).unwrap(),
        signature: device
            .sign(&key, core_people::invitee::PURPOSE_INVITEE_PROOF, &message)
            .unwrap(),
    };
    let accept = |signed| {
        let with = people::AcceptWith::Key {
            class: core_people::acts::KeyClass::Device,
            signed,
        };
        let accept_args = people::AcceptArgs {
            invitation: invited.invitation,
            secret,
            with,
        };
        CallReq {
            call,
            verb: people::ACCEPT_INVITE,
            input: ActInput {
                args: encode(&accept_args),
                ..Default::default()
            }
            .encode(),
            place: place(),
            presented: presented.clone(),
            for_whom: None,
        }
    };
    let body = g.prepare_invitee_accept(&accept(None), joined).unwrap();
    let signed = core_vault::SignedAct::sign(body, &device, &key).unwrap();
    match g.call(accept(Some(signed)), joined) {
        CallAnswer::Done { .. } => {}
        other => panic!("accept_invite failed: {other:?}"),
    }

    let mut power_set: std::collections::BTreeSet<Name> = powers.iter().cloned().collect();
    power_set.insert(grant_powers::READ);
    let give = Give {
        holder: Holder::person(invited.person),
        role: None,
        powers: power_set,
        reach: Reach::Vault,
        kind: GrantKind::Ordinary,
        line_maxima: Default::default(),
        widens: None,
    };
    apply(g, Name::new("grant.give"), encode(&give), ms + 200);
    TestPerson {
        id: invited.person,
        device,
        key,
    }
}

fn call_as(g: &mut Gate, who: &TestPerson, mut req: CallReq, ms: u64) -> CallAnswer {
    let message = g.challenge_for(req.call, at(ms)).message();
    let signature = who
        .device
        .sign(&who.key, core_people::proof::PURPOSE_CALLER_PROOF, &message)
        .unwrap();
    req.presented = core_people::Presented::Key {
        key: who.device.public(&who.key).unwrap(),
        signature,
    };
    g.call(req, at(ms))
}

#[test]
fn uncovered_dispatch_recheck_failure_enters_policy_hold() {
    // 0: covering signed limit installed before launch (fresh.amount 7 != attempt.amount 0)
    // 1: budget.limits.read disabled (budget pack switched off) before launch
    // 2: budget.limits corrupted before launch
    // 3: ports.named_issuer absent on reopen before launch
    for mode in 0..4 {
        let (f, mut g) = Fixture::setup(true);
        let owner = g.first_person().unwrap();
        let (req, _rx) = begin(&mut g, 2000);
        let key = f.key();
        let snap = g.store_snapshot();
        let intent = read_intent(&snap, &key).unwrap().unwrap();
        assert!(
            intent.hold.is_none(),
            "mode {mode}: expected uncovered intent"
        );
        assert!(
            g.read_metered(key.sent_under(), at(2000))
                .unwrap()
                .is_none(),
            "mode {mode}: uncovered intent has no meter row"
        );

        match mode {
            0 => cap(&mut g, 7, 2001),
            1 => {
                apply(&mut g, Name::new("pack.switch_off"), encode(&BUDGET), 2001);
            }
            2 => {
                apply(&mut g, CHANGE, vec![], 2001);
            }
            _ => {
                drop(g);
                g = f.open_with_issuer(2001, false);
            }
        }

        for t in 2002..2008 {
            tick(&mut g, t);
        }

        assert_eq!(f.launches(), 0, "mode {mode}: must not launch");
        assert_eq!(f.probe.fallback.load(SeqCst), 0, "mode {mode}: no fallback");
        assert!(
            f.probe.handed.lock().unwrap().is_empty(),
            "mode {mode}: policy hold is not a failed offer"
        );
        assert!(
            matches!(retell(&mut g, &req, 2010), CallAnswer::Held { .. }),
            "mode {mode}: outer call must remain Held until policy hold resolves"
        );
        let snap = g.store_snapshot();
        let filler_held_id = core_gate::judge::held_of(key.call);
        assert!(
            call::read_waiting(&snap, &filler_held_id).is_some(),
            "mode {mode}: outer WaitingAct must remain intact"
        );
        let (held, _) = call::read_held(&snap, &filler_held_id)
            .unwrap_or_else(|| panic!("mode {mode}: expected policy HeldAct"));
        let (ask, _) = core_checkin::read_ask(&snap, held.ask).unwrap();
        assert!(ask.state.is_waiting(), "mode {mode}: ask must be waiting");
        assert_eq!(ask.act.held_act, held.id.0);
        assert_eq!(ask.act.effect, held.effect);
        assert!(
            core_checkin::open_asks(&snap, owner)
                .iter()
                .any(|open| open.id == held.ask),
            "mode {mode}: policy ask must be visible to Owner"
        );
        let ask_count_before = snap.scan(&core_checkin::TABLE_ASK, &[]).len();

        // Approving the policy hold while policy is still unsatisfied must re-refuse cleanly
        // with gate.budget_unavailable and without opening a second ask.
        let approve = core_gate::core_body::part_b::checkin::AnswerArgs {
            ask: held.ask,
            effect: held.effect,
            reply: core_checkin::Reply::ApproveOnce,
            proof: core_checkin::ProofKind::ConfirmByHand,
        };
        apply(&mut g, Name::new("checkin.answer"), encode(&approve), 2020);
        for t in 2021..2028 {
            tick(&mut g, t);
        }
        let snap = g.store_snapshot();
        assert_eq!(
            snap.scan(&core_checkin::TABLE_ASK, &[]).len(),
            ask_count_before,
            "mode {mode}: re-refusal must not grow ask count"
        );
        assert!(call::read_held(&snap, &filler_held_id).is_none());
        match retell(&mut g, &req, 2030) {
            CallAnswer::Refused { refusal, .. } => {
                assert_eq!(refusal.word, Name::new("gate.budget_unavailable"));
            }
            other => panic!("mode {mode}: expected gate.budget_unavailable refusal, got {other:?}"),
        }
        assert_eq!(f.launches(), 0);
        assert_eq!(f.probe.fallback.load(SeqCst), 0);
    }
}

#[test]
fn unrelated_waiting_act_observes_budget_unavailable_refusal() {
    let (f, mut g) = Fixture::setup(true);
    let bob = invite_person(&mut g, "member-one", &[GENERATE, FILL], 1800);

    // Bob calls GENERATE with "ordinary_budget_err". First GENERATE triggers an ordinary Check-in
    // ask; once approved, GENERATE calls FILL which triggers its own ordinary Check-in ask;
    // once approved, FILL (with NO named send) returns Err(gate.budget_unavailable).
    // call::run_again MUST run GENERATE's body again so GENERATE observes the refusal and runs
    // its ordinary fallback cleanly instead of being dropped.
    let call_id = CallId::of(&[b"unrelated-budget-refusal"]);
    let req = CallReq {
        call: call_id,
        verb: GENERATE,
        input: ActInput {
            args: b"ordinary_budget_err".to_vec(),
            ..Default::default()
        }
        .encode(),
        place: place(),
        presented: core_people::Presented::OneMachine,
        for_whom: None,
    };
    let ans = call_as(&mut g, &bob, req.clone(), 2200);
    let CallAnswer::Held {
        held: outer_held_id,
        ..
    } = ans
    else {
        panic!("expected outer Held: {ans:?}");
    };
    let (outer_held, _) = call::read_held(&g.store_snapshot(), &outer_held_id).unwrap();
    let approve_outer = core_gate::core_body::part_b::checkin::AnswerArgs {
        ask: outer_held.ask,
        effect: outer_held.effect,
        reply: core_checkin::Reply::ApproveOnce,
        proof: core_checkin::ProofKind::ConfirmByHand,
    };
    apply(
        &mut g,
        Name::new("checkin.answer"),
        encode(&approve_outer),
        2210,
    );
    tick(&mut g, 2211);

    // Now GENERATE resumed, called FILL, and FILL is held on its own ordinary Check-in ask.
    let owner = g.first_person().unwrap();
    let open = core_checkin::open_asks(&g.store_snapshot(), owner);
    assert_eq!(open.len(), 1, "expected inner FILL ordinary ask");
    let inner_ask_id = open[0].id;
    let (inner_ask, _) = core_checkin::read_ask(&g.store_snapshot(), inner_ask_id).unwrap();
    let approve_inner = core_gate::core_body::part_b::checkin::AnswerArgs {
        ask: inner_ask.id,
        effect: inner_ask.act.effect,
        reply: core_checkin::Reply::ApproveOnce,
        proof: core_checkin::ProofKind::ConfirmByHand,
    };
    apply(
        &mut g,
        Name::new("checkin.answer"),
        encode(&approve_inner),
        2220,
    );

    // Tick so FILL runs -> returns Err(gate.budget_unavailable) -> GENERATE runs again -> observes
    // gate.budget_unavailable -> calls ordinary fallback (which waits for ordinary Check-in ask
    // too since Bob has role: None, then runs ordinary send!).
    for t in 2221..2226 {
        tick(&mut g, t);
    }
    assert_eq!(
        *f.probe.observed_refusals.lock().unwrap(),
        vec![Name::new("gate.budget_unavailable")],
        "outer waiting act must rerun and observe gate.budget_unavailable"
    );
    assert_eq!(f.probe.fallback.load(SeqCst), 1);
    assert_eq!(f.probe.fallback_conflicts.load(SeqCst), 0);

    // Approve the fallback FILL's ordinary ask and verify the outer act completes cleanly.
    let open = core_checkin::open_asks(&g.store_snapshot(), owner);
    assert_eq!(open.len(), 1, "expected fallback FILL ordinary ask");
    let (fb_ask, _) = core_checkin::read_ask(&g.store_snapshot(), open[0].id).unwrap();
    let approve_fb = core_gate::core_body::part_b::checkin::AnswerArgs {
        ask: fb_ask.id,
        effect: fb_ask.act.effect,
        reply: core_checkin::Reply::ApproveOnce,
        proof: core_checkin::ProofKind::ConfirmByHand,
    };
    apply(
        &mut g,
        Name::new("checkin.answer"),
        encode(&approve_fb),
        2240,
    );
    for t in 2241..2252 {
        tick(&mut g, t);
        match call_as(&mut g, &bob, req.clone(), t) {
            CallAnswer::Held { .. } => continue,
            CallAnswer::Done { output, .. } => {
                assert_eq!(output, b"ordinary");
                assert_eq!(f.probe.ordinary.load(SeqCst), 1);
                return;
            }
            other => panic!("unexpected answer: {other:?}"),
        }
    }
    panic!("unrelated waiting act did not finish after fallback");
}

#[test]
fn ordinary_checkin_resume_opens_policy_hold_and_rerefusal_stops() {
    let (f, mut g) = Fixture::setup(true);
    let owner = g.first_person().unwrap();
    let bob = invite_person(&mut g, "member-two", &[GENERATE, FILL], 1800);

    // Open a Credit line for Bob and install an exhausted signed ceiling (5 < quote 7) so
    // prepare_named triggers a policy hold on Bob's first body execution after his ordinary
    // Check-in ask is approved.
    let bob_spec = LineSpec {
        payer: bob.id.0,
        unit: unit(),
        place: place(),
        issuer: Some(MachineId(g.machine())),
    };
    let bob_line: LineId = postcard::from_bytes(&apply(
        &mut g,
        Name::new("line.open"),
        encode(&bob_spec),
        2100,
    ))
    .unwrap();
    *f.probe.line.lock().unwrap() = Some(bob_line);
    write_cap_for(&mut g, bob.id.0, 5, 2150, None);

    let call_id = CallId::of(&[b"ordinary-then-policy-hold"]);
    let req = CallReq {
        call: call_id,
        verb: GENERATE,
        input: ActInput {
            args: encode(&policy::Snapshot::default()),
            ..Default::default()
        }
        .encode(),
        place: place(),
        presented: core_people::Presented::OneMachine,
        for_whom: None,
    };
    let first = call_as(&mut g, &bob, req.clone(), 2200);
    let CallAnswer::Held {
        held: outer_held_id,
        ..
    } = first
    else {
        panic!("expected outer ordinary Held: {first:?}");
    };
    let (outer_held, _) = call::read_held(&g.store_snapshot(), &outer_held_id).unwrap();
    let approve_outer = core_gate::core_body::part_b::checkin::AnswerArgs {
        ask: outer_held.ask,
        effect: outer_held.effect,
        reply: core_checkin::Reply::ApproveOnce,
        proof: core_checkin::ProofKind::ConfirmByHand,
    };
    apply(
        &mut g,
        Name::new("checkin.answer"),
        encode(&approve_outer),
        2205,
    );
    tick(&mut g, 2206);

    // GENERATE resumed and called FILL, which now stands on its OWN ordinary Check-in ask.
    let snap = g.store_snapshot();
    let open = core_checkin::open_asks(&snap, owner);
    assert_eq!(open.len(), 1, "expected FILL ordinary ask");
    let ordinary_ask_id = open[0].id;
    let (ordinary_ask, _) = core_checkin::read_ask(&snap, ordinary_ask_id).unwrap();
    assert!(ordinary_ask.state.is_waiting());
    let held_id = core_gate::HeldId(ordinary_ask.act.held_act);
    let (ordinary_held, _) = call::read_held(&snap, &held_id).unwrap();
    assert_eq!(ordinary_held.ask, ordinary_ask_id);
    assert!(call::read_waiting(&snap, &held_id).is_some());
    let asks_before_policy = snap.scan(&core_checkin::TABLE_ASK, &[]).len();

    // Owner approves FILL's ordinary Check-in ask.
    let approve_ordinary = core_gate::core_body::part_b::checkin::AnswerArgs {
        ask: ordinary_ask_id,
        effect: ordinary_held.effect,
        reply: core_checkin::Reply::ApproveOnce,
        proof: core_checkin::ProofKind::ConfirmByHand,
    };
    apply(
        &mut g,
        Name::new("checkin.answer"),
        encode(&approve_ordinary),
        2210,
    );
    for t in 2211..2215 {
        tick(&mut g, t);
    }

    // FILL's ordinary ask must now be Spent, and a NEW live policy-hold ask must exist on held_id
    // while GENERATE remains waiting on held_id.
    let snap = g.store_snapshot();
    let (ordinary_after, _) = core_checkin::read_ask(&snap, ordinary_ask_id).unwrap();
    assert_eq!(ordinary_after.state, core_checkin::AskState::Spent);
    assert_eq!(
        snap.scan(&core_checkin::TABLE_ASK, &[]).len(),
        asks_before_policy + 1
    );
    let (policy_held, _) = call::read_held(&snap, &held_id)
        .expect("resumed ordinary ask hitting prepare_named failure must open a policy hold");
    assert_ne!(policy_held.ask, ordinary_ask_id);
    assert!(
        call::read_waiting(&snap, &held_id).is_some(),
        "outer caller must remain waiting while policy hold is open"
    );
    let (policy_ask, _) = core_checkin::read_ask(&snap, policy_held.ask).unwrap();
    assert!(policy_ask.state.is_waiting());
    assert_eq!(policy_ask.act.held_act, policy_held.id.0);
    assert_eq!(policy_ask.act.effect, policy_held.effect);
    assert!(
        core_checkin::open_asks(&snap, owner)
            .iter()
            .any(|open| open.id == policy_held.ask)
    );
    assert!(matches!(
        call_as(&mut g, &bob, req.clone(), 2216),
        CallAnswer::Held { .. }
    ));
    assert_eq!(f.launches(), 0);

    // Approving the policy hold while policy is still unsatisfied must refuse with
    // gate.budget_unavailable without opening another policy ask.
    let approve_policy = core_gate::core_body::part_b::checkin::AnswerArgs {
        ask: policy_held.ask,
        effect: policy_held.effect,
        reply: core_checkin::Reply::ApproveOnce,
        proof: core_checkin::ProofKind::ConfirmByHand,
    };
    apply(
        &mut g,
        Name::new("checkin.answer"),
        encode(&approve_policy),
        2220,
    );
    for t in 2221..2228 {
        tick(&mut g, t);
    }
    let snap = g.store_snapshot();
    assert_eq!(
        snap.scan(&core_checkin::TABLE_ASK, &[]).len(),
        asks_before_policy + 1,
        "re-refusal must not open a second policy hold"
    );
    assert!(call::read_held(&snap, &held_id).is_none());
    match call_as(&mut g, &bob, req.clone(), 2230) {
        CallAnswer::Refused { refusal, .. } => {
            assert_eq!(refusal.word, Name::new("gate.budget_unavailable"));
        }
        other => panic!("expected gate.budget_unavailable after policy re-refusal: {other:?}"),
    }
    assert_eq!(f.launches(), 0);
}

#[test]
fn before_byte_failure_allows_fallback_while_unknown_and_denied_prepare_policy_hold_stop_walk() {
    // Part 1: Before-byte non-policy failure (End::BeforeBytes, filler returns Err) allows a real
    // outer fallback call_port to run and succeed.
    {
        let (f, mut g) = Fixture::setup(true);
        cap(&mut g, 14, 1800);
        let req = request(&g, GENERATE, b"err_on_fail".to_vec(), 2000);
        assert!(matches!(
            g.call(req.clone(), at(2000)),
            CallAnswer::Held { .. }
        ));
        let first_key = f.key();
        f.push(vec![Event::End(End::BeforeBytes {
            why: "closed".into(),
        })]);
        complete(&mut g, &req, 2001, b"ordinary");
        assert_eq!(f.launches(), 1);
        assert!(f.probe.fallback.load(SeqCst) >= 1);
        assert_eq!(f.probe.fallback_conflicts.load(SeqCst), 0);
        assert_eq!(f.probe.ordinary.load(SeqCst), 1);
        let m = g
            .read_metered(first_key.sent_under(), at(2100))
            .unwrap()
            .unwrap();
        assert_eq!(m.stage, meter::Stage::Returned);
        assert_eq!((m.count.held, m.count.spent), (0, 0));
    }

    // Part 2: Before-byte non-policy failure via server entry removed before launch also allows
    // a real outer fallback call_port.
    {
        let (f, mut g) = Fixture::setup(true);
        cap(&mut g, 14, 1800);
        let req = request(&g, GENERATE, b"err_on_fail".to_vec(), 2000);
        assert!(matches!(
            g.call(req.clone(), at(2000)),
            CallAnswer::Held { .. }
        ));
        let first_key = f.key();
        set(&mut g, None, 2001);
        complete(&mut g, &req, 2002, b"ordinary");
        assert_eq!(f.launches(), 0);
        assert!(f.probe.fallback.load(SeqCst) >= 1);
        assert_eq!(f.probe.fallback_conflicts.load(SeqCst), 0);
        assert_eq!(f.probe.ordinary.load(SeqCst), 1);
        let m = g
            .read_metered(first_key.sent_under(), at(2100))
            .unwrap()
            .unwrap();
        assert_eq!(m.stage, meter::Stage::Returned);
    }

    // Part 3: After-byte Outcome::Unknown with filler returning Err stops the walk and actively
    // refuses the outer fallback call_port with gate.meter_conflict.
    {
        let (f, mut g) = Fixture::setup(true);
        cap(&mut g, 14, 1800);
        let req = request(&g, GENERATE, b"err_on_unknown".to_vec(), 2000);
        assert!(matches!(
            g.call(req.clone(), at(2000)),
            CallAnswer::Held { .. }
        ));
        f.push(vec![
            head(),
            Event::Chunk(b"a".to_vec()),
            Event::End(End::Unknown),
        ]);
        for t in 2001..2012 {
            tick(&mut g, t);
        }
        match retell(&mut g, &req, 2020) {
            CallAnswer::Refused { refusal, .. } => {
                assert_eq!(refusal.word, Name::new("gate.meter_conflict"));
            }
            other => panic!("expected gate.meter_conflict refusal, got {other:?}"),
        }
        assert_eq!(f.launches(), 1);
        assert_eq!(f.probe.fallback.load(SeqCst), 1);
        assert_eq!(f.probe.fallback_conflicts.load(SeqCst), 1);
        assert_eq!(f.probe.ordinary.load(SeqCst), 0);
        assert_eq!(f.meter(&g).stage, meter::Stage::Unknown);
    }

    // Part 4: Denied AND withdrawn prepare_named policy holds (no IntentRow / Attempt written)
    // BOTH stop the walk and actively refuse any outer fallback call_port with gate.meter_conflict.
    for (withdraw, use_fill_outcome) in [(false, false), (true, false), (false, true)] {
        let (f, mut g) = Fixture::setup(true);
        cap(&mut g, 5, 1800);
        let arg = if use_fill_outcome {
            b"check_fill_outcome_denied".to_vec()
        } else {
            b"fallback_on_refused".to_vec()
        };
        let req = request(&g, GENERATE, arg, 2000);
        assert!(matches!(
            g.call(req.clone(), at(2000)),
            CallAnswer::Held { .. }
        ));
        let key = f.key();
        assert!(
            read_intent(&g.store_snapshot(), &key).unwrap().is_none(),
            "prepare_named failure must leave no IntentRow"
        );
        let (held, _) =
            call::read_held(&g.store_snapshot(), &core_gate::judge::held_of(key.call)).unwrap();
        if withdraw {
            let w = core_gate::core_body::part_b::checkin::WithdrawArgs {
                ask: held.ask,
                why: core_checkin::WithdrawReason::RunCancelled,
            };
            apply(
                &mut g,
                core_gate::core_body::part_b::checkin::WITHDRAW,
                encode(&w),
                2010,
            );
        } else {
            let deny = core_gate::core_body::part_b::checkin::AnswerArgs {
                ask: held.ask,
                effect: held.effect,
                reply: core_checkin::Reply::Deny,
                proof: core_checkin::ProofKind::ConfirmByHand,
            };
            apply(&mut g, Name::new("checkin.answer"), encode(&deny), 2010);
        }
        for t in 2011..2020 {
            tick(&mut g, t);
        }
        match retell(&mut g, &req, 2025) {
            CallAnswer::Refused { refusal, .. } => {
                assert_eq!(refusal.word, Name::new("gate.meter_conflict"));
            }
            other => panic!(
                "expected gate.meter_conflict after denied/withdrawn prepare_named hold, got {other:?}"
            ),
        }
        assert_eq!(f.launches(), 0);
        assert_eq!(f.probe.fallback.load(SeqCst), 1);
        assert_eq!(f.probe.fallback_conflicts.load(SeqCst), 1);
        assert_eq!(f.probe.ordinary.load(SeqCst), 0);
    }

    // Part 5: fill_outcome observing Outcome::Unknown also stops fallback call_port with
    // gate.meter_conflict.
    {
        let (f, mut g) = Fixture::setup(true);
        cap(&mut g, 14, 1800);
        let req = request(&g, GENERATE, b"check_fill_outcome_unknown".to_vec(), 2000);
        assert!(matches!(
            g.call(req.clone(), at(2000)),
            CallAnswer::Held { .. }
        ));
        f.push(vec![
            head(),
            Event::Chunk(b"a".to_vec()),
            Event::End(End::Unknown),
        ]);
        complete(&mut g, &req, 2001, b"unknown");
        assert_eq!(f.launches(), 1);
        assert_eq!(f.probe.fallback_conflicts.load(SeqCst), 1);
        assert_eq!(f.probe.ordinary.load(SeqCst), 0);
    }
}
