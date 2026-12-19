//! Installed, under the actual preset pin. Only the recorder wraps its real body.
use core_pack_api::base::{
    Id, Purpose,
    register::{Name, Refusal},
};
use core_pack_api::rows::{
    scope::Place,
    store::{Row, RowKey, View},
};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    HookOutcome, HookPoint, MoneyOut, PayerLine, Phase, Pin, Undo, VerbDecl, Version,
};
use pack_budget_presets::{
    self as preset,
    forms::{BudgetHit, TellRow, told_key},
    ladder::{Level, Tells, levels_value},
};
use proofs_host::{Build, LineId, Unit, UnitClass, Vault, done};
use std::sync::{Arc, Mutex};
const BUY: Name = Name::new("charge.buy");
const PACK: Name = Name::new("charge");
const FORM: Name = Name::new("charge.payload");
const UNIT: Name = Name::new("charge.cents");
const EFFECT: Name = Name::new("charge.consume");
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
    pack
}

struct Buyer;
impl CompiledBody for Buyer {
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
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &[u8],
        _: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        Ok(Answer::default())
    }
}
type Points = Arc<Mutex<Vec<(Place, HookPoint)>>>;
struct Recorder(Points);
impl CompiledBody for Recorder {
    fn pin(&self) -> Pin {
        preset::body().pin()
    }
    fn hook(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        self.0.lock().unwrap().push((cx.place, point.clone()));
        preset::body().hook(name, cx, view, point)
    }
    fn budget_progress(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        preset::body().budget_progress(name, cx, view, point)
    }
    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        preset::body().call(name, cx, view, input, core)
    }
}
fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("test.budget"), &[b"project"]))
}
fn setup() -> (Vault, Points, LineId) {
    let d = preset::declaration();
    let decoded = Declaration::decode_pinned(&d.encode(), &d.pin().hash).unwrap();
    assert_eq!(decoded.encode(), d.encode());
    assert_eq!(decoded.pin(), d.pin());
    let points = Points::default();
    let build = Build::default()
        .with_pack(d.clone(), Recorder(points.clone()))
        .with_pack(declaration(), Buyer);
    let mut v = Vault::open(build);
    v.install(&d);
    v.install(&declaration());
    let ann = v.owner_person();
    let l = v.open_line_with_cap(ann, Unit::new(UnitClass::Cash, UNIT), home(), 100);
    (v, points, l)
}
fn buy(v: &mut Vault, line: LineId, n: u64) {
    let frame = ActInput {
        payer: Some(line.0),
        amount: Some(n),
        ..Default::default()
    };
    done(v.owner_frame(BUY, frame, home()), &BUY);
}
fn notes(rows: &[(RowKey, Row)], text: &str) -> usize {
    rows.iter()
        .filter(|(key, row)| {
            key.table.as_str() == "gate.measurement"
                && row.place == home()
                && row.body.windows(text.len()).any(|s| s == text.as_bytes())
        })
        .count()
}
fn mark(rows: &[(RowKey, Row)], l: LineId, share: u8) -> TellRow {
    let k = told_key(&l.0.to_stored(), 0, 100, share);
    let (_, r) = rows.iter().find(|(key, _)| *key == k).unwrap();
    assert_eq!(r.place, home());
    r.read_in_form().unwrap()
}
#[test]
fn installed_ladder_and_cap() {
    let (mut v, points, l) = setup();
    buy(&mut v, l, 80);
    buy(&mut v, l, 1); // repeat before any tell has landed
    buy(&mut v, l, 14);
    v.reopen();
    let mut receipts = v.ticks(8);
    assert!(v.open_asks().is_empty());
    assert!(points.lock().unwrap().is_empty());
    let below_cap = v.stored_rows();
    assert_eq!(notes(&below_cap, preset::texts::PLAN), 1);
    assert_eq!(notes(&below_cap, preset::texts::LAND), 1);
    assert!(mark(&below_cap, l, 80).agent_told);
    assert!(mark(&below_cap, l, 95).payer_owed);
    v.reopen();
    buy(&mut v, l, 5);
    assert_eq!(v.open_asks().len(), 1);
    assert!(points.lock().unwrap().is_empty());
    v.close();
    v.reopen();
    receipts.extend(v.ticks(12));
    assert!(
        receipts.iter().any(|r| r
            .changed
            .iter()
            .any(|k| k.table.as_str() == "run.pack_work")),
        "{:?}",
        receipts.iter().map(|r| &r.verb).collect::<Vec<_>>()
    );
    assert_eq!(
        receipts
            .iter()
            .filter(|r| r.verb == preset::verbs::TELL)
            .count(),
        2
    );
    let points = points.lock().unwrap();
    assert_eq!(points.len(), 1);
    let (place, p) = &points[0];
    assert_eq!(*place, home());
    assert_eq!(p.verb.as_str(), "host.budget.hit");
    assert_eq!(p.phase, Phase::After);
    assert!(p.result.is_none());
    let hit: BudgetHit = postcard::from_bytes(&p.args).unwrap();
    assert_eq!(
        hit,
        BudgetHit {
            line: l.0.to_stored().to_vec(),
            period: 0,
            cap: 100,
            spent: 95,
            held: 5
        }
    );
    assert_eq!(v.open_asks().len(), 1);
    let rows = v.stored_rows();
    assert_eq!(notes(&rows, preset::texts::PLAN), 1);
    assert_eq!(notes(&rows, preset::texts::LAND), 1);
    assert!(!mark(&rows, l, 50).agent_told);
    assert!(mark(&rows, l, 80).agent_told);
    assert!(mark(&rows, l, 95).payer_owed);
}
#[test]
fn uses_original_ladder_and_checks_current_switch() {
    let (mut v, points, l) = setup();
    let custom = levels_value(&[Level::new(25, "plan", Tells::Agent)]);
    done(
        v.set(None, preset::keys::LEVELS, custom),
        &Name::new("setting.set"),
    );
    buy(&mut v, l, 25);
    let default = levels_value(&preset::ladder::default_levels());
    done(
        v.set(None, preset::keys::LEVELS, default),
        &Name::new("setting.set"),
    );
    v.ticks(4);
    assert!(mark(&v.stored_rows(), l, 25).agent_told);
    v.reopen();
    let off = core_pack::verbs::SWITCH_OFF;
    done(v.owner_answer(off.clone(), &preset::PACK, home()), &off);
    v.ticks(3);
    buy(&mut v, l, 75);
    v.ticks(5);
    assert_eq!(v.open_asks().len(), 1);
    assert!(points.lock().unwrap().is_empty());
    assert_eq!(
        v.stored_rows()
            .iter()
            .filter(|(k, _)| k.table == preset::kinds::TABLE_TOLD)
            .count(),
        1
    );
}

#[test]
fn a_refusal_does_not_spend_or_suppress_later_progress() {
    let (mut v, points, l) = setup();
    let frame = ActInput {
        payer: Some(l.0),
        amount: Some(101),
        ..Default::default()
    };
    let refusal = proofs_host::refused(v.owner_frame(BUY, frame, home()));
    assert_eq!(refusal.word.as_str(), "line.over_cap");
    v.ticks(3);
    let args = points.lock().unwrap()[0].1.args.clone();
    let hit: BudgetHit = postcard::from_bytes(&args).unwrap();
    assert_eq!((hit.held, hit.spent, hit.cap), (0, 0, 100));
    assert!(
        !v.stored_rows()
            .iter()
            .any(|(k, _)| k.table == preset::kinds::TABLE_TOLD)
    );
    v.reopen();
    buy(&mut v, l, 80);
    buy(&mut v, l, 20);
    v.ticks(8);
    assert_eq!(v.open_asks().len(), 1);
    let rows = v.stored_rows();
    assert_eq!(notes(&rows, preset::texts::PLAN), 1);
    assert_eq!(notes(&rows, preset::texts::LAND), 1);
    assert!(mark(&rows, l, 95).payer_owed);
    assert_eq!(points.lock().unwrap().len(), 1);
}

fn observer_decl(
    pack: &str,
    hook: &str,
    priority: i32,
    actors: Vec<core_pack_api::ActorClass>,
    billing: bool,
) -> Declaration {
    let mut d = Declaration::new(Name::parse(pack).unwrap(), Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.hooks = vec![core_pack_api::HookDecl {
        name: Name::parse(hook).unwrap(),
        at: core_pack_api::HookAt::Host {
            moment: core_pack_api::HostMoment::BudgetHit,
            phase: Phase::After,
        },
        actors,
        priority,
        outcomes: vec![core_pack_api::OutcomeKind::AddNote],
    }];
    if billing {
        d.grant_asked
            .powers
            .insert(core_pack_api::decls::grant::powers::BILLING);
    }
    d
}

struct ObserverBody {
    decl: Declaration,
    log: Arc<Mutex<Vec<String>>>,
    fail: bool,
}
impl CompiledBody for ObserverBody {
    fn pin(&self) -> Pin {
        self.decl.pin()
    }
    fn hook(
        &self,
        name: &Name,
        cx: &ActContext,
        _: &dyn View,
        point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        let hit: BudgetHit = postcard::from_bytes(&point.args).unwrap();
        self.log.lock().unwrap().push(format!(
            "{}:{}:{}/{}",
            name,
            cx.place == home(),
            hit.held + hit.spent,
            hit.cap
        ));
        if self.fail {
            return Err(Refusal::new(
                Name::new("observer.boom"),
                "observer failure cannot alter cap enforcement",
            ));
        }
        Ok(vec![HookOutcome::AddNote(format!("observed:{name}"))])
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

#[test]
fn foreign_failing_ordered_observers_and_cap_raise() {
    let preset_d = preset::declaration();
    let spy_d = observer_decl("spy", "spy.budget", 30, vec![], false);
    let fail_d = observer_decl("failobs", "failobs.budget", 20, vec![], true);
    let auth_d = observer_decl("authobs", "authobs.budget", 10, vec![], true);
    let agent_d = observer_decl(
        "agentobs",
        "agentobs.budget",
        15,
        vec![core_pack_api::ActorClass::Agent],
        true,
    );
    let log = Arc::new(Mutex::new(Vec::new()));
    let points = Points::default();
    let build = Build::default()
        .with_pack(preset_d.clone(), Recorder(points.clone()))
        .with_pack(declaration(), Buyer)
        .with_pack(
            spy_d.clone(),
            ObserverBody {
                decl: spy_d.clone(),
                log: log.clone(),
                fail: false,
            },
        )
        .with_pack(
            fail_d.clone(),
            ObserverBody {
                decl: fail_d.clone(),
                log: log.clone(),
                fail: true,
            },
        )
        .with_pack(
            auth_d.clone(),
            ObserverBody {
                decl: auth_d.clone(),
                log: log.clone(),
                fail: false,
            },
        )
        .with_pack(
            agent_d.clone(),
            ObserverBody {
                decl: agent_d.clone(),
                log: log.clone(),
                fail: false,
            },
        );
    let mut v = Vault::open(build);
    for d in [
        &preset_d,
        &declaration(),
        &spy_d,
        &fail_d,
        &auth_d,
        &agent_d,
    ] {
        v.install(d);
    }
    let ann = v.owner_person();
    let l = v.open_line_with_cap(ann, Unit::new(UnitClass::Cash, UNIT), home(), 100);
    let elsewhere = Place::whole_world(Id::of(Purpose::new("test.budget"), &[b"other"]));
    // Draw from a different place sharing the Line: cap hit still runs at home().
    done(
        v.owner_frame(
            BUY,
            ActInput {
                payer: Some(l.0),
                amount: Some(90),
                ..Default::default()
            },
            elsewhere.clone(),
        ),
        &BUY,
    );
    v.ticks(4);
    assert!(log.lock().unwrap().is_empty());
    assert!(points.lock().unwrap().is_empty());
    assert!(mark(&v.stored_rows(), l, 80).agent_told);
    v.reopen();
    // Exact fill triggers real BudgetHit in priority order:
    // failobs (20) -> authobs (10) -> budget (0).
    // spy (no billing authority) and agentobs (ActorClass::Agent only) never receive line data.
    done(
        v.owner_frame(
            BUY,
            ActInput {
                payer: Some(l.0),
                amount: Some(10),
                ..Default::default()
            },
            elsewhere,
        ),
        &BUY,
    );
    v.ticks(6);
    assert_eq!(v.open_asks().len(), 1);
    assert_eq!(points.lock().unwrap().len(), 1);
    assert_eq!(points.lock().unwrap()[0].0, home());
    assert_eq!(
        log.lock().unwrap().as_slice(),
        &["failobs.budget:true:100/100", "authobs.budget:true:100/100"]
    );
    assert!(mark(&v.stored_rows(), l, 95).payer_owed);
    v.reopen();
    // Raise cap 100 -> 200 and spend 70 (total 170 = 85%): PLAN fires anew under cap 200
    // without dispatching a second BudgetHit or second Owner ask.
    let raise = core_pack_api::decls::setting::SlotValue {
        key: Name::new("line.cap"),
        place: core_pack_api::decls::setting::SettingPlace::Item(l.0),
        value: core_pack_api::decls::setting::Value::Int(200),
    };
    let set_verb = Name::new("setting.set");
    let ans = v.owner_answer(set_verb.clone(), &raise, home());
    v.done_or_confirmed(ans, &set_verb);
    buy(&mut v, l, 70);
    v.ticks(6);
    assert_eq!(v.open_asks().len(), 1);
    assert_eq!(points.lock().unwrap().len(), 1);
    assert_eq!(log.lock().unwrap().len(), 2);
    let rows = v.stored_rows();
    let k200 = told_key(&l.0.to_stored(), 0, 200, 80);
    let (_, r200) = rows.iter().find(|(k, _)| *k == k200).unwrap();
    let row200: TellRow = r200.read_in_form().unwrap();
    assert!(row200.agent_told);
}

const LATER: Name = Name::new("slow.later");
fn slow_observer() -> Declaration {
    use core_pack_api::{Callers, OutcomeKind, WorkDecl};
    let mut d = observer_decl("slow", "slow.observe", 10, vec![], false);
    d.hooks[0].outcomes = vec![OutcomeKind::Enqueue, OutcomeKind::Continue];
    let effect = Name::new("slow.wait");
    d.effects.push(EffectDecl {
        name: effect.clone(),
        guarded: false,
    });
    let form = Name::new("slow.task");
    let mut entry = VerbDecl::write(
        LATER,
        form.clone(),
        form,
        core_pack_api::decls::checkin::classes::STANDING_GRANT_WORK,
        Undo::Unstated,
        &[effect],
    );
    entry.callers = Callers::CoreOnly;
    d.verbs.push(entry);
    d.work.push(WorkDecl::new(LATER).may_be_taken_again(&[]));
    d.grant_asked.powers.extend([Name::new("line.read"), LATER]);
    d
}

struct Slow(Arc<Mutex<Vec<Name>>>);
impl CompiledBody for Slow {
    fn pin(&self) -> Pin {
        slow_observer().pin()
    }
    fn budget_progress(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(vec![HookOutcome::Enqueue {
            verb: LATER,
            input: vec![],
        }])
    }
    fn hook(
        &self,
        name: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        self.0.lock().unwrap().push(name.clone());
        Ok(vec![HookOutcome::Continue])
    }
    fn call(
        &self,
        name: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &[u8],
        _: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        self.0.lock().unwrap().push(name.clone());
        Ok(
            Answer::default().then(core_pack_api::NextMove::TryAgainAfter {
                after_ms: 86_400_000,
                left: vec![1],
            }),
        )
    }
}

#[test]
fn unrelated_observer_work_cannot_stall_the_cap_chain() {
    let points = Points::default();
    let calls = Arc::new(Mutex::new(Vec::new()));
    let build = Build::default()
        .with_pack(preset::declaration(), Recorder(points.clone()))
        .with_pack(declaration(), Buyer)
        .with_pack(slow_observer(), Slow(calls.clone()));
    let mut v = Vault::open(build);
    for d in [preset::declaration(), declaration(), slow_observer()] {
        v.install(&d);
    }
    let owner = v.owner_person();
    let l = v.open_line_with_cap(owner, Unit::new(UnitClass::Cash, UNIT), home(), 100);
    buy(&mut v, l, 10);
    v.ticks(4);
    assert_eq!(*calls.lock().unwrap(), vec![LATER]);
    let pending = v
        .stored_rows()
        .into_iter()
        .find(|(k, _)| k.table.as_str() == "run.pack_work")
        .unwrap();
    v.reopen();
    buy(&mut v, l, 90);
    assert_eq!(v.open_asks().len(), 1);
    v.reopen();
    v.ticks(6);
    let rows = v.stored_rows();
    assert!(rows.contains(&pending));
    assert_eq!(
        *calls.lock().unwrap(),
        vec![LATER, Name::new("slow.observe")]
    );
    assert_eq!(points.lock().unwrap().len(), 1);
    assert!(mark(&rows, l, 95).payer_owed);
}
