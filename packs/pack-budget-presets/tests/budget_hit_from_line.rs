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
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome,
    HookPoint, MoneyOut, PayerLine, Phase, Pin, Undo, VerbDecl, Version,
};
use pack_budget_presets::{
    self as preset,
    forms::{BudgetHit, TellRow, told_key},
};
use proofs_host::{Build, LineId, Unit, UnitClass, Vault, decode, done, refused};
use std::sync::{Arc, Mutex};

const BUY: Name = Name::new("charge.buy");
const PACK: Name = Name::new("charge");
const FORM: Name = Name::new("charge.payload");
const UNIT: Name = Name::new("charge.cents");
const EFFECT: Name = Name::new("charge.consume");

fn declaration() -> Declaration {
    let mut pack = Declaration::new(PACK, Version::new(1, 0, 0));
    pack.body = BodyForm::Compiled;
    pack.effects = vec![EffectDecl { name: EFFECT, guarded: false }];
    let mut buy = VerbDecl::write(
        BUY,
        FORM,
        FORM,
        core_pack_api::decls::checkin::classes::REVERSIBLE_WORK,
        Undo::ByVerb { verb: BUY },
        &[EFFECT],
    );
    buy.losses = vec![core_pack_api::decls::setting::Loss::MoneyLeaving];
    buy.money = Some(MoneyOut { quote: core_pack_api::Quote::Input { unit: UNIT }, payer: PayerLine::Input });
    pack.verbs = vec![buy];
    pack
}

type Points = Arc<Mutex<Vec<(Place, HookPoint)>>>;
type Log = Arc<Mutex<Vec<(Name, Place, u64, u64)>>>;

enum Pack {
    Buyer,
    Presets(Points),
    Observer { pin: Pin, log: Log, fail: bool },
}

impl CompiledBody for Pack {
    fn pin(&self) -> Pin {
        match self {
            Self::Buyer => declaration().pin(),
            Self::Presets(_) => preset::body().pin(),
            Self::Observer { pin, .. } => pin.clone(),
        }
    }

    fn hook(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        match self {
            Self::Buyer => Ok(vec![]),
            Self::Presets(points) => {
                points.lock().unwrap().push((cx.place, point.clone()));
                preset::body().hook(name, cx, view, point)
            }
            Self::Observer { log, fail, .. } => {
                let hit: BudgetHit = decode(&point.args);
                log.lock().unwrap().push((name.clone(), cx.place, hit.spent + hit.held, hit.cap));
                if *fail {
                    return Err(Refusal::new(Name::new("observer.boom"), "observer failure"));
                }
                Ok(vec![HookOutcome::AddNote(format!("observed:{name}"))])
            }
        }
    }

    fn budget_progress(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        match self {
            Self::Presets(_) => preset::body().budget_progress(name, cx, view, point),
            _ => Ok(vec![]),
        }
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        match self {
            Self::Presets(_) => preset::body().call(name, cx, view, input, core),
            _ => Ok(Answer::default()),
        }
    }
}

fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("test.budget"), &[b"project"]))
}

fn setup(extend: impl FnOnce(Build) -> Build) -> (Vault, Points, LineId) {
    let d = preset::declaration();
    let decoded = Declaration::decode_pinned(&d.encode(), &d.pin().hash).unwrap();
    assert_eq!(decoded.encode(), d.encode());
    assert_eq!(decoded.pin(), d.pin());
    let points = Points::default();
    let build = Build::default().with_pack(d, Pack::Presets(points.clone())).with_pack(declaration(), Pack::Buyer);
    let build = extend(build);
    let packs = build.compiled.clone();
    let mut v = Vault::open(build);
    for pack in packs {
        v.install(&pack);
    }
    let owner = v.owner_person();
    let line = v.open_line_with_cap(owner, Unit::new(UnitClass::Cash, UNIT), home(), 100);
    (v, points, line)
}

fn purchase(line: LineId, n: u64) -> ActInput {
    ActInput { payer: Some(line.0), amount: Some(n), ..Default::default() }
}

fn buy(v: &mut Vault, place: Place, line: LineId, n: u64) {
    done(v.owner_frame(BUY, purchase(line, n), place), &BUY);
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

fn mark(rows: &[(RowKey, Row)], line: LineId, cap: u64, share: u8) -> TellRow {
    let key = told_key(&line.0.to_stored(), 0, cap, share);
    let (_, row) = rows.iter().find(|(k, _)| *k == key).unwrap();
    assert_eq!(row.place, home());
    row.read_in_form().unwrap()
}

fn ladder(rows: &[(RowKey, Row)], line: LineId) {
    for text in [preset::texts::PLAN, preset::texts::LAND] {
        assert_eq!(notes(rows, text), 1);
    }
    assert!(mark(rows, line, 100, 80).agent_told);
    assert!(mark(rows, line, 100, 95).payer_owed);
}

#[test]
fn installed_ladder_and_cap() {
    let (mut v, points, line) = setup(std::convert::identity);
    // Several charges arrive before the first tell can land.
    for n in [80, 1, 14] {
        buy(&mut v, home(), line, n);
    }
    v.reopen();
    let mut receipts = v.ticks(8);
    assert!(v.open_asks().is_empty());
    assert!(points.lock().unwrap().is_empty());
    ladder(&v.rows_and_reopen(), line);
    buy(&mut v, home(), line, 5);
    assert_eq!(v.open_asks().len(), 1);
    assert!(points.lock().unwrap().is_empty());
    v.reopen();
    receipts.extend(v.ticks(12));
    assert!(receipts.iter().flat_map(|r| &r.changed).any(|k| k.table.as_str() == "run.pack_work"));
    assert_eq!(receipts.iter().filter(|r| r.verb == preset::verbs::TELL).count(), 2);
    let seen = points.lock().unwrap();
    let [(place, p)] = seen.as_slice() else { panic!("expected one BudgetHit") };
    assert_eq!(*place, home());
    assert_eq!(p.verb.as_str(), "host.budget.hit");
    assert_eq!(p.phase, Phase::After);
    assert!(p.result.is_none());
    let hit: BudgetHit = decode(&p.args);
    assert_eq!(hit, BudgetHit { line: line.0.to_stored().to_vec(), period: 0, cap: 100, spent: 95, held: 5 });
    assert_eq!(v.open_asks().len(), 1);
    let rows = v.stored_rows();
    ladder(&rows, line);
    assert!(!mark(&rows, line, 100, 50).agent_told);
}

#[test]
fn a_refusal_does_not_spend_or_suppress_later_progress() {
    let (mut v, points, line) = setup(std::convert::identity);
    let refusal = refused(v.owner_frame(BUY, purchase(line, 101), home()));
    assert_eq!(refusal.word.as_str(), "line.over_cap");
    v.ticks(3);
    let hit: BudgetHit = decode(&points.lock().unwrap()[0].1.args);
    assert_eq!((hit.held, hit.spent, hit.cap), (0, 0, 100));
    assert!(!v.rows_and_reopen().iter().any(|(k, _)| k.table == preset::kinds::TABLE_TOLD));
    buy(&mut v, home(), line, 80);
    buy(&mut v, home(), line, 20);
    v.ticks(8);
    assert_eq!(v.open_asks().len(), 1);
    let rows = v.stored_rows();
    ladder(&rows, line);
    assert_eq!(points.lock().unwrap().len(), 1);
}

fn observer_decl(pack: &str, priority: i32, actors: Vec<core_pack_api::ActorClass>, billing: bool) -> Declaration {
    let mut d = Declaration::new(Name::parse(pack).unwrap(), Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.hooks = vec![core_pack_api::HookDecl {
        name: Name::parse(&format!("{pack}.budget")).unwrap(),
        at: core_pack_api::HookAt::Host { moment: core_pack_api::HostMoment::BudgetHit, phase: Phase::After },
        actors,
        priority,
        outcomes: vec![core_pack_api::OutcomeKind::AddNote],
    }];
    if billing {
        d.grant_asked.powers.insert(core_pack_api::decls::grant::powers::BILLING);
    }
    d
}

#[test]
fn foreign_failing_ordered_observers_and_cap_raise() {
    let log = Log::default();
    let (mut v, points, line) = setup(|mut build| {
        let agents = vec![core_pack_api::ActorClass::Agent];
        for (decl, fail) in [
            (observer_decl("spy", 30, vec![], false), false),
            (observer_decl("failobs", 20, vec![], true), true),
            (observer_decl("authobs", 10, vec![], true), false),
            (observer_decl("agentobs", 15, agents, true), false),
        ] {
            let observer = Pack::Observer { pin: decl.pin(), log: log.clone(), fail };
            build = build.with_pack(decl, observer);
        }
        build
    });
    let elsewhere = Place::whole_world(Id::of(Purpose::new("test.budget"), &[b"other"]));
    buy(&mut v, elsewhere, line, 90);
    v.ticks(4);
    assert!(log.lock().unwrap().is_empty());
    assert!(points.lock().unwrap().is_empty());
    assert!(mark(&v.rows_and_reopen(), line, 100, 80).agent_told);

    buy(&mut v, elsewhere, line, 10);
    v.ticks(6);
    assert_eq!(v.open_asks().len(), 1);
    assert_eq!(points.lock().unwrap().len(), 1);
    assert_eq!(points.lock().unwrap()[0].0, home());
    let expected = [Name::new("failobs.budget"), Name::new("authobs.budget")].map(|name| (name, home(), 100, 100));
    assert_eq!(log.lock().unwrap().as_slice(), expected);
    assert!(mark(&v.rows_and_reopen(), line, 100, 95).payer_owed);

    use core_pack_api::decls::setting::{SettingPlace, SlotValue, Value};
    let raise =
        SlotValue { key: Name::new("line.cap"), place: SettingPlace::Item(line.0), value: Value::Int(200) };
    let set = Name::new("setting.set");
    let answer = v.owner_answer(set.clone(), &raise, home());
    v.done_or_confirmed(answer, &set);
    buy(&mut v, home(), line, 70);
    v.ticks(6);
    assert_eq!(v.open_asks().len(), 1);
    assert_eq!(points.lock().unwrap().len(), 1);
    assert_eq!(log.lock().unwrap().as_slice(), expected);
    assert!(mark(&v.stored_rows(), line, 200, 80).agent_told);
}
