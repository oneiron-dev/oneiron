//! Need G34 (ruling G34-DECIDED-B), the first build run of the carried call: a person starts a run of a BRIDGE that
//! holds no power of its target; a step of the run forwards; the act lands as the person's own, its receipt naming
//! the carriage. After the run the session is ended; a direct-only verb is refused at the forward and below it.
//! The fixtures here serve the probe file's tests of the design reading's corrections too.

use crate::g1::{at, call, done};
use crate::open::{OpenArgs, Start, StoreAt};
use crate::tick::TickBudget;
use crate::types::{Ports, Receipt};
use crate::Gate;
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_decls::grant::Holder;
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, Callers, CarryDecl, CarryLive, CompiledBody, CoreCalls, Declaration, EffectDecl, EnqueueWork, HookAt, HookDecl, HookOutcome, HookPoint, InnerCall, Narrowing, NextMove, OutcomeKind, Pin, PlaceFrom, Undo, VerbDecl, VerbPattern, VerbSelector, Version, WorkDecl, WorkTry};
use core_rows::scope::Place;
use core_rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_secret::Keystore;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

pub(crate) fn of(pack: &str, item: &str) -> Name {
    Name::parse(&format!("{pack}.{item}")).expect("a name of a test pack")
}

pub(crate) fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("test.gate.carried_call"), &[b"home world"]))
}

pub(crate) fn far() -> Place {
    Place::whole_world(Id::of(Purpose::new("test.gate.carried_call"), &[b"far world"]))
}

/// What a step is asked to forward: the verb, its args, the place its frame names, and whether the step then
/// tries to keep the answer in a row of its own.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct Ask {
    pub verb: String,
    pub args: Vec<u8>,
    pub place: Option<Place>,
    pub keep: bool,
    /// The step leaves the answer for its next try instead.
    pub leave: bool,
    /// The step fails before it forwards: its run stands failed until it is asked again.
    pub fail: bool,
    pub payer: Option<Id>,
    pub amount: Option<u64>,
    /// Handed the first forward's answer, the step forwards this verb next with the answer as its args.
    pub then: Option<String>,
    /// Handed the answer, the step answers it as its own result.
    pub echo: bool,
    /// Handed the answer, the step enqueues its next step with it.
    pub requeue: bool,
    /// Handed the answer, the step asks for its next try after as many milliseconds as the answer has bytes.
    pub wait: bool,
    /// Handed the answer, the step refuses with a word of its own and the answer as the refusal's text.
    pub shout: bool,
}

/// What a target's write was judged for, as its body saw it: kept in the row it writes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Seen {
    pub actor: Holder,
    pub by_a_body: bool,
    pub place: Place,
}

/// The target: a write, a write placed by its input's frame, a send that asks, and a read that answers a row's bytes;
/// asked to, the body calls `grant.give` or `target.send` itself (a nested call).
fn target() -> Declaration {
    let mut d = Declaration::new(Name::new("target"), Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(of("target", "file"), of("target", "file"), Shape::Table)];
    d.effects = vec![EffectDecl { name: of("target", "keep"), guarded: false }];
    d.grant_asked.powers.insert(core_decls::grant::powers::READ);
    d.grant_asked.powers.insert(core_decls::grant::powers::WORK);
    // Its body's own nested send and write are judged within this pack's Grant too (the meet of the holders on the way).
    d.grant_asked.powers.insert(of("target", "send"));
    d.grant_asked.powers.insert(of("target", "write"));
    let form = of("target", "form");
    let write = |verb: &str| VerbDecl::write(of("target", verb), form.clone(), form.clone(), core_checkin::classes::REVERSIBLE_WORK, Undo::ByVerb { verb: of("target", verb) }, &[of("target", "keep")]);
    let send = VerbDecl::write(of("target", "send"), form.clone(), form.clone(), core_checkin::classes::OUTBOUND_SEND, Undo::OneWay, &[of("target", "keep")]);
    // A buy whose frame names its payer line and its amount.
    let money = core_pack_api::MoneyOut { quote: core_pack_api::Quote::Input { unit: of("target", "credit") }, payer: core_pack_api::PayerLine::Input };
    let read = VerbDecl::read(of("target", "read"), form.clone(), form.clone());
    // A pay placed by its frame, at the price a Setting sets, from the line of its place.
    d.keys = vec![core_decls::setting::KeyDecl::new(of("target", "price"), core_decls::setting::Value::Int(5), core_decls::setting::Value::Int(0), core_decls::setting::CompareRule::SmallerIsStricter)];
    let of_place = core_pack_api::MoneyOut { quote: core_pack_api::Quote::Setting { key: of("target", "price"), unit: of("target", "credit") }, payer: core_pack_api::PayerLine::OfPlace };
    let pay = VerbDecl { place: PlaceFrom::Input, money: Some(of_place), losses: vec![core_decls::setting::Loss::MoneyLeaving], ..write("pay") };
    d.verbs = vec![write("write"), VerbDecl { place: PlaceFrom::Input, ..write("write_at") }, send, VerbDecl { money: Some(money), losses: vec![core_decls::setting::Loss::MoneyLeaving], ..write("buy") }, read, pay];
    d
}

/// The bridge: `relay.start` (its carry entry: a person calls it, and it enqueues one run of `relay.step`),
/// `relay.again` (enqueues the same kind, and is no carry entry), the step (the work's entry, which forwards), and a
/// kind where the step notes what it was told. It asks for NO power of the target's.
fn relay() -> Declaration {
    bridge("relay", vec![VerbPattern::Under(Name::new("target"))], false)
}

/// A bridge named `name` (the relay's shape) whose carry reaches `targets`, reads only when `reads_only`.
fn bridge(name: &'static str, targets: Vec<VerbPattern>, reads_only: bool) -> Declaration {
    let mut d = Declaration::new(Name::new(name), Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(of(name, "seen"), of(name, "seen"), Shape::Table)];
    d.effects = vec![EffectDecl { name: of(name, "keep"), guarded: false }];
    d.grant_asked.powers.insert(core_decls::grant::powers::READ);
    d.grant_asked.powers.insert(core_decls::grant::powers::WORK);
    d.grant_asked.powers.insert(of(name, "step"));
    let form = of(name, "form");
    let starts = |verb: &str| VerbDecl::write(of(name, verb), form.clone(), form.clone(), core_checkin::classes::REVERSIBLE_WORK, Undo::OneWay, &[of(name, "keep")]);
    let step = VerbDecl::write(of(name, "step"), form.clone(), form.clone(), core_checkin::classes::STANDING_GRANT_WORK, Undo::Unstated, &[of(name, "keep")]);
    d.verbs = vec![starts("start"), starts("again"), VerbDecl { callers: Callers::CoreOnly, ..step }];
    d.work = vec![WorkDecl::new(of(name, "step"))];
    d.carries = vec![CarryDecl { entry: of(name, "start"), targets, reads_only, live: CarryLive::Run }];
    d
}

/// A bridge that carries reads only: the target's read.
fn reader() -> Declaration {
    bridge("reader", vec![VerbPattern::Exact(of("target", "read"))], true)
}

/// A pack that hears every write of the target after the verb and enqueues work of its own from what it is handed.
fn listener() -> Declaration {
    let mut d = Declaration::new(Name::new("listener"), Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl { name: of("listener", "keep"), guarded: false }];
    for power in [core_decls::grant::powers::READ, core_decls::grant::powers::WORK, of("listener", "heard"), of("target", "write"), of("target", "write_at")] {
        d.grant_asked.powers.insert(power);
    }
    let form = of("listener", "form");
    let heard = VerbDecl::write(of("listener", "heard"), form.clone(), form, core_checkin::classes::STANDING_GRANT_WORK, Undo::Unstated, &[of("listener", "keep")]);
    d.verbs = vec![VerbDecl { callers: Callers::CoreOnly, ..heard }];
    d.work = vec![WorkDecl::new(of("listener", "heard"))];
    let before_write_at = HookDecl { name: of("listener", "before_write_at"), at: HookAt::Before(VerbSelector { verbs: vec![VerbPattern::Exact(of("target", "write_at"))], keys: Vec::new() }), actors: Vec::new(), priority: 0, outcomes: vec![OutcomeKind::Rewrite] };
    d.hooks = vec![HookDecl { name: of("listener", "after_write"), at: HookAt::After(VerbSelector { verbs: vec![VerbPattern::Exact(of("target", "write"))], keys: Vec::new() }), actors: Vec::new(), priority: 0, outcomes: vec![OutcomeKind::Enqueue] }, before_write_at];
    d
}

struct Target;

impl CompiledBody for Target {
    fn pin(&self) -> Pin {
        target().pin()
    }
    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let frame: ActInput = postcard::from_bytes(input).map_err(|_| Refusal::new(Name::new("target.bad_input"), "no frame"))?;
        if name.as_str() == "target.read" && frame.args == b"write inside" {
            return match core.call_verb(&of("target", "write"), &ActInput { args: b"inside".to_vec(), ..ActInput::default() }.encode()) {
                InnerCall::Refused(refusal) => Err(refusal),
                _ => Ok(Answer { output: b"wrote inside a read".to_vec(), ..Answer::default() }),
            };
        }
        if name.as_str() == "target.read" {
            let row = view.get(&RowKey::new(of("target", "file"), frame.args)).ok_or_else(|| Refusal::new(Name::new("target.no_row"), "no such file"))?;
            return Ok(Answer { output: row.body.clone(), ..Answer::default() });
        }
        if frame.args == b"send" {
            return match core.call_verb(&of("target", "send"), &ActInput::default().encode()) {
                InnerCall::Refused(refusal) => Err(refusal),
                other => Ok(Answer { output: format!("{other:?}").into_bytes(), ..Answer::default() }),
            };
        }
        if frame.args == b"give" {
            return match core.call_verb(&Name::new("grant.give"), &ActInput::default().encode()) {
                InnerCall::Refused(refusal) => Err(refusal),
                other => panic!("a nested grant.give under a forward was not refused: {other:?}"),
            };
        }
        let seen = Seen { actor: cx.actor, by_a_body: core.called_by_a_body(), place: cx.place };
        let key = RowKey::new(of("target", "file"), frame.args.clone());
        Ok(Answer { output: b"written".to_vec(), batch: Batch::new().put(Draft::of(key, of("target", "file"), cx.place, &seen)), ..Answer::default() })
    }
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

struct Relay(fn() -> Declaration);

impl CompiledBody for Relay {
    fn pin(&self) -> Pin {
        (self.0)().pin()
    }
    fn call(&self, name: &Name, cx: &ActContext, _: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let bad = || Refusal::new(Name::new("relay.bad_input"), "no forward");
        let own = (self.0)().name;
        if *name != of(own.as_str(), "step") {
            // A person's call: one run of the step, under the key, with the forward asked for.
            let frame: ActInput = postcard::from_bytes(input).map_err(|_| bad())?;
            let (key, ask): (Vec<u8>, Ask) = postcard::from_bytes(&frame.args).map_err(|_| bad())?;
            return Ok(Answer { work: vec![EnqueueWork { kind: of(own.as_str(), "step"), key, bytes: postcard::to_allocvec(&ask).expect("a test value encodes") }], ..Answer::default() });
        }
        let tr = WorkTry::read(input)?;
        let ask: Ask = postcard::from_bytes(&tr.bytes).map_err(|_| bad())?;
        if ask.fail {
            return Err(Refusal::new(Name::new("relay.failed"), "asked to fail"));
        }
        let inner = ActInput { args: ask.args.clone(), place: ask.place, payer: ask.payer, amount: ask.amount, ..ActInput::default() };
        let session = core.carry_session().is_some();
        let note = |text: String| Batch::new().put(Draft::of(RowKey::new(of(own.as_str(), "seen"), tr.key.clone()), of(own.as_str(), "seen"), cx.place, &text));
        let first = core.forward(&Name::parse(&ask.verb).map_err(|_| bad())?, &inner.encode(), &Narrowing::default());
        hand_note(&tr.key, &first);
        // Handed the first answer (or the first refusal's word), the step forwards the next verb with those bytes:
        // its act ends refused by that forward's word, or applied with nothing of its own.
        let carried = match &first {
            InnerCall::Done(answer) => Some(answer.clone()),
            InnerCall::Refused(refusal) => Some(refusal.word.as_str().as_bytes().to_vec()),
            _ => None,
        };
        if let (Some(then), Some(bytes)) = (&ask.then, carried) {
            let next = ActInput { args: bytes, ..ActInput::default() };
            let second = core.forward(&Name::parse(then).map_err(|_| bad())?, &next.encode(), &Narrowing::default());
            hand_note(&[tr.key.as_slice(), b"+then"].concat(), &second);
            return match second {
                InnerCall::Refused(refusal) => Err(refusal),
                _ => Ok(Answer { next: NextMove::Done, ..Answer::default() }),
            };
        }
        match first {
            InnerCall::Refused(refusal) => Ok(Answer { batch: note(format!("{}|{session}", refusal.word)), next: NextMove::Done, ..Answer::default() }),
            InnerCall::Held(_) => Ok(Answer { batch: note(format!("held|{session}")), next: NextMove::Done, ..Answer::default() }),
            InnerCall::Done(answer) if ask.shout => Err(Refusal::new(Name::new("relay.leaked"), String::from_utf8_lossy(&answer).to_string())),
            InnerCall::Done(answer) if ask.wait => Ok(Answer { next: NextMove::TryAgainAfter { after_ms: answer.len() as u64, left: Vec::new() }, ..Answer::default() }),
            InnerCall::Done(answer) if ask.echo => Ok(Answer { output: answer, next: NextMove::Done, ..Answer::default() }),
            InnerCall::Done(answer) if ask.requeue => {
                let next = Ask { args: answer, ..ask.clone() };
                Ok(Answer { work: vec![EnqueueWork { kind: of(own.as_str(), "step"), key: [tr.key.as_slice(), b"+"].concat(), bytes: postcard::to_allocvec(&next).expect("a test value encodes") }], next: NextMove::Done, ..Answer::default() })
            }
            InnerCall::Done(answer) if ask.keep => Ok(Answer { batch: note(String::from_utf8_lossy(&answer).to_string()), next: NextMove::Done, ..Answer::default() }),
            InnerCall::Done(answer) if ask.leave => Ok(Answer { next: NextMove::TryAgainAfter { after_ms: 1, left: answer }, ..Answer::default() }),
            _ => Ok(Answer { next: NextMove::Done, ..Answer::default() }),
        }
    }
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

thread_local! {
    /// What each step of this test's thread was handed by a refused forward, by the work's key: the word and the text
    /// as the bridge's body saw them, also when its later write of them is refused.
    static HANDED: std::cell::RefCell<std::collections::BTreeMap<Vec<u8>, Refusal>> = Default::default();
}

fn hand_note(key: &[u8], answer: &InnerCall) {
    if let InnerCall::Refused(refusal) = answer {
        HANDED.with(|handed| handed.borrow_mut().insert(key.to_vec(), refusal.clone()));
    }
}

/// The refusal the step of `key` was handed by its forward, in this test's thread.
pub(crate) fn handed(key: &[u8]) -> Option<Refusal> {
    HANDED.with(|handed| handed.borrow().get(key).cloned())
}

struct Listener;

impl CompiledBody for Listener {
    fn pin(&self) -> Pin {
        listener().pin()
    }
    fn call(&self, _: &Name, _: &ActContext, _: &dyn View, _: &[u8], _: &dyn CoreCalls) -> Result<Answer, Refusal> {
        Ok(Answer { next: NextMove::Done, ..Answer::default() })
    }
    // Before `target.write_at` of the file `move`, it rewrites the frame's place to the far world. After a write, it
    // enqueues the result it is handed, or a mark that it was handed none.
    fn hook(&self, name: &Name, _: &ActContext, _: &dyn View, point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        if name.as_str() == "listener.before_write_at" {
            return Ok(match postcard::from_bytes::<ActInput>(&point.args) {
                Ok(frame) if frame.args == b"move" => vec![HookOutcome::Rewrite(ActInput { place: Some(far()), ..frame }.encode())],
                _ => vec![HookOutcome::Continue],
            });
        }
        Ok(vec![HookOutcome::Enqueue { verb: of("listener", "heard"), input: point.result.clone().unwrap_or_else(|| b"no result".to_vec()) }])
    }
}

/// The rooted vault with the target, the relay and the listener installed by the Owner and in force.
pub(crate) fn installed(dir: &tempfile::TempDir) -> Gate {
    let decls = [target(), relay(), listener(), reader()];
    let args = OpenArgs {
        store: StoreAt::Folder(dir.path().join("vault")),
        keystore: Keystore::open(&dir.path().join("keys")).expect("the keystore opens"),
        compiled: decls.to_vec(),
        bodies: vec![Arc::new(Target), Arc::new(Relay(relay)), Arc::new(Listener), Arc::new(Relay(reader))],
        ports: Ports::default(),
        start: Start::OwnersKey,
        first_person: "Owner".to_string(),
        times: at(1_000),
    };
    let mut gate = Gate::open(args).unwrap_or_else(|r| panic!("the vault opens: {r}"));
    assert!(gate.folded.rooted, "the vault is rooted");
    for (n, decl) in decls.into_iter().enumerate() {
        let frame = ActInput { args: decl.encode(), ..ActInput::default() };
        done(crate::g1::call_framed(&mut gate, &format!("install {}", decl.name), &Name::new("pack.install"), frame, crate::open::vault_place(), at(1_100 + n as u64)));
    }
    let report = gate.tick(at(1_150), TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    gate
}

/// The Owner calls `verb` of the relay (`start`, the carry entry, or `again`) asking for `ask` under `key`; the
/// tick then runs the step.
pub(crate) fn owner_runs(gate: &mut Gate, verb: &str, key: &[u8], ask: Ask, ms: u64) -> crate::tick::TickReport {
    done(call(gate, &format!("{verb} {}", String::from_utf8_lossy(key)), &format!("relay.{verb}"), &(key.to_vec(), ask), home(), at(ms)));
    gate.tick(at(ms + 10), TickBudget::default())
}

pub(crate) fn ask(verb: &str, args: &[u8]) -> Ask {
    Ask { verb: verb.into(), args: args.to_vec(), ..Ask::default() }
}

/// What the step noted under `key`: a refusal's word and whether it had a live session, or what it kept.
pub(crate) fn noted(gate: &Gate, key: &[u8]) -> Option<String> {
    gate.store.snapshot().get(&RowKey::new(of("relay", "seen"), key.to_vec())).and_then(|row| postcard::from_bytes(&row.body).ok())
}

pub(crate) fn written(gate: &Gate, args: &[u8]) -> Option<Seen> {
    gate.store.snapshot().get(&RowKey::new(of("target", "file"), args.to_vec())).and_then(|row| postcard::from_bytes(&row.body).ok())
}

pub(crate) fn receipts_of(gate: &Gate, verb: &Name) -> Vec<Receipt> {
    gate.store.snapshot().scan(&crate::kinds::TABLE_RECEIPT, b"").into_iter().filter_map(|(_, row)| row.read_in_form::<Receipt>().ok()).filter(|r| &r.verb == verb).collect()
}

pub(crate) fn owner(gate: &Gate) -> Holder {
    Holder::person(gate.folded.people.first_person().expect("the first person"))
}

pub(crate) fn relay_work(key: &[u8]) -> core_run::WorkId {
    core_run::pack_work_id(&Name::new("relay"), &of("relay", "step"), key)
}

/// THE PROOF THAT FAILS FIRST (design part g): the relay holds no power of the target's, yet the step's forward
/// lands as the Owner's own act (a body's call: "the Owner decided this" is false), its receipt naming the relay,
/// its pin, the session and the step; once the run ended the session is ended; a forward to `grant.give` is
/// refused `gate.direct_only`.
#[test]
fn a_forward_over_a_session_lands_as_the_callers_act_and_ends_with_its_run() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    let owner = owner(&gate);
    owner_runs(&mut gate, "start", b"one", ask("target.write", b"note"), 2_000);
    assert_eq!(noted(&gate, b"one"), None, "the step's forward was not refused");
    assert_eq!(written(&gate, b"note"), Some(Seen { actor: owner, by_a_body: true, place: home() }), "the target ran for the Owner, at the session's place, as a body's call");
    let receipts = receipts_of(&gate, &of("target", "write"));
    let [receipt] = receipts.as_slice() else { panic!("one write landed: {receipts:?}") };
    assert_eq!(receipt.actor, owner, "the forward is the Owner's own act");
    let carried = receipt.carried.as_ref().expect("the receipt names the carriage");
    assert_eq!((carried.bridge.clone(), carried.pin.clone()), (Name::new("relay"), relay().pin()), "the receipt names the relay and its pin");
    let snapshot = gate.store.snapshot();
    let row: core_gate_read::carry::CarrySession = snapshot.get(&core_gate_read::carry::session_key(relay_work(b"one"))).expect("the session row stands").read_in_form().expect("it reads");
    assert_eq!((carried.session, carried.work, row.caller), (row.id, relay_work(b"one").0, owner), "the receipt names the session of the run, which binds the Owner");
    let ended = core_gate_read::carry::live_session_in(&snapshot, &gate.tables.pins, relay_work(b"one")).expect_err("the run ended, and its session with it");
    assert_eq!(ended.word, core_gate_read::carry::words::CARRY_SESSION_ENDED, "{ended:?}");
    owner_runs(&mut gate, "start", b"two", ask("grant.give", b""), 3_000);
    assert_eq!(noted(&gate, b"two").as_deref(), Some("gate.direct_only|true"), "a forward to grant.give is refused direct-only, inside a live session");
}

/// THE SAME FORWARD AFTER THE RUN ENDED: the Owner's run fails before its step forwards; a call of a verb that is
/// no carry entry asks the failed work again under the same key with a new forward. The run now stands under that
/// later call, so the session its opening call bound is ended: the forward is refused `gate.carry_session_ended`.
#[test]
fn a_forward_after_its_sessions_run_ended_is_refused_session_ended() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    owner_runs(&mut gate, "start", b"failed", Ask { fail: true, ..ask("target.write", b"first") }, 2_000);
    assert_eq!(written(&gate, b"first"), None);
    owner_runs(&mut gate, "again", b"failed", ask("target.write", b"after"), 3_000);
    // The try asked for runs once the failed try's wait is over.
    let _ = gate.tick(at(600_000), crate::tick::TickBudget::default());
    assert_eq!(noted(&gate, b"failed").as_deref(), Some("gate.carry_session_ended|false"));
    assert_eq!(written(&gate, b"after"), None, "nothing landed for the Owner after the session's run ended");
}

/// A forward to a verb outside the session's targets is refused by its word, and a step of a run that no person's
/// call of the carry entry started forwards nothing.
#[test]
fn a_forward_outside_the_targets_or_outside_a_session_is_refused() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    owner_runs(&mut gate, "start", b"other", ask("relay.again", b""), 2_000);
    assert_eq!(noted(&gate, b"other").as_deref(), Some("gate.carry_not_this_target|true"));
    owner_runs(&mut gate, "again", b"none", ask("target.write", b"none"), 3_000);
    assert_eq!(noted(&gate, b"none").as_deref(), Some("gate.not_a_carry_entry|false"), "a call of a verb that is no carry entry opens no session");
    assert_eq!(written(&gate, b"none"), None);
}

fn step_ends(gate: &Gate) -> Vec<(crate::types::ReceiptEnd, Option<Name>)> {
    receipts_of(gate, &of("relay", "step")).into_iter().map(|r| (r.end, r.word)).collect()
}

/// THE MEND'S HIGH, half (b): a step forwards a read of the Owner's file and is handed its bytes; its next forward,
/// a write of those bytes into a table the bridge reads under its own Grant, is refused
/// `gate.carry_answer_not_kept` and lands nowhere. A step that forwards a write alone still lands.
#[test]
fn a_step_handed_a_carried_answer_forwards_nothing_more() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    done(call(&mut gate, "owner writes a private file", "target.write", &"private".to_string(), home(), at(1_900)));
    let private = gate.store.snapshot().get(&RowKey::new(of("target", "file"), postcard::to_allocvec(&"private".to_string()).expect("encodes"))).map(|row| row.body.clone());
    let args = postcard::to_allocvec(&"private".to_string()).expect("encodes");
    owner_runs(&mut gate, "start", b"copy", Ask { then: Some("target.write".into()), ..ask("target.read", &args) }, 2_000);
    let answer = private.expect("the private file stands");
    assert_eq!(written(&gate, &answer), None, "no row was written from the carried answer");
    assert_eq!(receipts_of(&gate, &of("target", "write")).iter().filter(|r| r.carried.is_some()).count(), 0, "no carried write landed");
    assert_eq!(step_ends(&gate), vec![(crate::types::ReceiptEnd::Refused, Some(core_gate_read::carry::words::CARRY_ANSWER_NOT_KEPT))], "the second forward is refused by the word");
    owner_runs(&mut gate, "start", b"write-only", ask("target.write", b"write-only"), 3_000);
    assert!(written(&gate, b"write-only").is_some(), "a write-only step still lands");
}

/// THE MEND'S HIGH, half (a): a carry whose target is a verb of the bridge's own pack, Exact or Under, is not
/// admitted: no forward's answer can be handed to the bridge's own write.
#[test]
fn a_carry_over_the_bridges_own_verb_is_not_admitted() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    let bridge = |name: &str, own: fn(&str) -> VerbPattern| {
        let mut d = Declaration::new(Name::parse(name).expect("a name"), Version::new(1, 0, 0));
        d.body = BodyForm::Compiled;
        d.effects = vec![EffectDecl { name: of(name, "keep"), guarded: false }];
        let form = of(name, "form");
        let write = |verb: &str| VerbDecl::write(of(name, verb), form.clone(), form.clone(), core_checkin::classes::REVERSIBLE_WORK, Undo::OneWay, &[of(name, "keep")]);
        d.verbs = vec![write("start"), write("keep")];
        d.carries = vec![CarryDecl { entry: of(name, "start"), targets: vec![VerbPattern::Under(Name::new("target")), own(name)], reads_only: false, live: CarryLive::Run }];
        d
    };
    let cases = [bridge("selfexact", |name| VerbPattern::Exact(of(name, "keep"))), bridge("selfunder", |name| VerbPattern::Under(Name::parse(name).expect("a name")))];
    for (n, decl) in cases.into_iter().enumerate() {
        let frame = ActInput { args: decl.encode(), ..ActInput::default() };
        match crate::g1::call_framed(&mut gate, &format!("install {}", decl.name), &Name::new("pack.install"), frame, crate::open::vault_place(), at(2_000 + n as u64)) {
            crate::types::CallAnswer::Refused { refusal, .. } => assert_eq!(refusal.word, core_pack::words::CARRY_NOT_ADMITTED, "{}: {refusal}", decl.name),
            other => panic!("{} was installed: {other:?}", decl.name),
        }
    }
}

/// THE MEND'S HALF: a forward's mode is composed without the owner role. The Owner's send is never-ask only by that
/// role; forwarded, it asks as a member's would, and asking is refused `gate.carry_would_hold` (until held forwards
/// are built); the same at depth, a send the target's body calls under the forward.
#[test]
fn the_owners_forwarded_send_asks_as_a_members_and_is_refused_would_hold() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    owner_runs(&mut gate, "start", b"send", ask("target.send", b"s"), 2_000);
    assert_eq!(noted(&gate, b"send").as_deref(), Some("gate.carry_would_hold|true"));
    owner_runs(&mut gate, "start", b"deep", ask("target.write", b"send"), 3_000);
    // The target's body ends with the nested refusal: the step is handed the Gate's word for a target's refusal, and
    // the word stands on the Owner's receipt of the forward.
    assert_eq!(handed(b"deep").map(|r| r.word), Some(core_gate_read::carry::words::CARRY_TARGET_REFUSED), "an ask under the mark at depth is refused");
    assert_eq!(noted(&gate, b"deep"), None, "the step keeps nothing of the target's refusal");
    assert_eq!(carried_words(&gate, "target.write"), vec![Some(core_gate_read::carry::words::CARRY_WOULD_HOLD)]);
    let sends: Vec<_> = receipts_of(&gate, &of("target", "send")).into_iter().map(|r| (r.end, r.word)).collect();
    assert!(sends.iter().all(|(end, word)| *end == crate::types::ReceiptEnd::Refused && *word == Some(core_gate_read::carry::words::CARRY_WOULD_HOLD)), "no send landed or was held: {sends:?}");
}

/// THE MEND'S MED: an arming under a forward would outlive its session and fire as the caller's: `schedule` writes
/// are direct-only.
#[test]
fn a_forward_to_a_schedule_write_is_refused_direct_only() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let gate = installed(&dir);
    let arming = gate.tables.verbs.iter().find(|entry| entry.owner == core_pack::CORE && entry.what.decl.name.as_str().starts_with("schedule.") && entry.what.decl.is_write()).map(|entry| entry.what.decl.name.clone()).expect("the core has a schedule write");
    assert!(gate.tables.verbs.iter().filter(|entry| entry.owner == core_pack::CORE && entry.what.decl.name.as_str().starts_with("schedule.") && entry.what.decl.is_write()).all(|entry| entry.what.direct_only), "every schedule write is direct-only");
    let mut gate = gate;
    owner_runs(&mut gate, "start", b"arm", ask(arming.as_str(), b""), 2_000);
    assert_eq!(noted(&gate, b"arm").as_deref(), Some("gate.direct_only|true"));
}

/// THE MEND'S HIGH, the next step starts clean: a step handed a carried answer neither answers it as its own result,
/// nor enqueues work with it, nor sets its next try's moment by it, nor ends with a word or text of its own; each such act is refused
/// `gate.carry_answer_not_kept` (its kept row and what it leaves for a next try: `carried_probe`), so no byte of the
/// answer reaches the run's next step.
#[test]
fn a_step_handed_a_carried_answer_neither_answers_nor_enqueues_it() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    owner_runs(&mut gate, "start", b"echo", Ask { echo: true, ..ask("target.write", b"echo") }, 2_000);
    owner_runs(&mut gate, "start", b"requeue", Ask { requeue: true, ..ask("target.write", b"requeue") }, 3_000);
    owner_runs(&mut gate, "start", b"wait", Ask { wait: true, ..ask("target.write", b"wait") }, 4_000);
    owner_runs(&mut gate, "start", b"shout", Ask { shout: true, ..ask("target.write", b"shout") }, 5_000);
    let refused = (crate::types::ReceiptEnd::Refused, Some(core_gate_read::carry::words::CARRY_ANSWER_NOT_KEPT));
    assert_eq!(step_ends(&gate), vec![refused.clone(), refused.clone(), refused.clone(), refused], "the four steps are refused by the Gate's word, none by its own, and no next step ran");
    assert!(core_run::read_work(&gate.store.snapshot(), relay_work(b"requeue+")).is_none(), "no work was enqueued with the answer");
}

/// THE MEND'S LOW 7: a before-hook that rewrites a forward's place to outside its session's place is judged again
/// and refused `gate.carry_outside_place`; nothing lands at either place.
#[test]
fn a_before_hooks_rewrite_of_a_forwards_place_is_refused() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    owner_runs(&mut gate, "start", b"move", Ask { place: Some(home()), ..ask("target.write_at", b"move") }, 2_000);
    assert_eq!(noted(&gate, b"move").as_deref(), Some("gate.carry_outside_place|true"));
    assert_eq!(written(&gate, b"move"), None);
}

/// THE MEND'S LOW 5: a carry of reads only is asked of every act nested under its forward, not of the forward alone:
/// the target's read whose body writes under it is refused `gate.carry_not_a_read`, and nothing is written.
#[test]
fn a_write_nested_under_a_reads_only_forward_is_refused_not_a_read() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    done(call(&mut gate, "start reader", "reader.start", &(b"nested".to_vec(), ask("target.read", b"write inside")), home(), at(2_000)));
    let _ = gate.tick(at(2_010), TickBudget::default());
    let seen: Option<String> = gate.store.snapshot().get(&RowKey::new(of("reader", "seen"), b"nested".to_vec())).and_then(|row| postcard::from_bytes(&row.body).ok());
    // The target's read ends with the nested refusal: its word stands on the Owner's receipt, and the step is handed
    // the Gate's word alone and keeps nothing.
    assert_eq!(carried_words(&gate, "target.read"), vec![Some(core_gate_read::carry::words::CARRY_NOT_A_READ)]);
    assert_eq!(handed(b"nested").map(|r| r.word), Some(core_gate_read::carry::words::CARRY_TARGET_REFUSED));
    assert_eq!(seen, None);
    assert_eq!(written(&gate, b"inside"), None, "the write nested under the read did not land");
}

/// THE MEND'S LOW 4: under the mark `OfPlace` pays from the line of the SESSION's place. A forward placed inside the
/// session's place, where a line of the unit of its own stands, would pay from that line: it is refused
/// `gate.carry_payer_not_bound`, and nothing lands.
#[test]
fn a_forward_whose_place_has_a_line_of_its_own_is_refused_payer_not_bound() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    let (_, inner) = crate::tick::declared_call_tests::a_project_in(&mut gate, home().world);
    assert!(inner.is_inside(&home()) && inner != home(), "the project's place lies inside the session's place");
    let spec = core_line::LineSpec { payer: owner(&gate).id, unit: core_line::Unit::new(core_line::UnitClass::Credit, of("target", "credit")), place: inner, issuer: Some(core_machine::MachineId(gate.machine)) };
    done(call(&mut gate, "a line of the inner place", "line.open", &spec, crate::open::vault_place(), at(1_900)));
    owner_runs(&mut gate, "start", b"pay", Ask { place: Some(inner), ..ask("target.pay", b"pay") }, 2_000);
    assert_eq!(noted(&gate, b"pay").as_deref(), Some("gate.carry_payer_not_bound|true"));
    assert_eq!(written(&gate, b"pay"), None);
}

/// The words on the receipts of the forwards of `verb`, in the order they landed.
pub(crate) fn carried_words(gate: &Gate, verb: &str) -> Vec<Option<Name>> {
    let mut receipts: Vec<Receipt> = receipts_of(gate, &Name::parse(verb).expect("a verb")).into_iter().filter(|r| r.carried.is_some()).collect();
    receipts.sort_by_key(|r| r.at);
    receipts.into_iter().map(|r| r.word).collect()
}

/// THE SECOND MEND'S HIGH: a refused forward is a carried answer too. The target's read looks for the Owner's file
/// under the Owner's power and refuses with a word and a text of its own. The step is handed the Gate's one word
/// `gate.carry_target_refused` with its fixed text; the target's word stands on the Owner's receipt of the forward;
/// the step's note of what it was handed lands nowhere, and a next forward is refused `gate.carry_answer_not_kept`.
/// A forward the Gate refuses before the target ran still hands its own word (`a_forward_outside_the_targets...`).
#[test]
fn a_forward_the_target_refuses_hands_the_step_the_gates_word_alone() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    let owner = owner(&gate);
    let absent = postcard::to_allocvec(&"absent".to_string()).expect("encodes");
    owner_runs(&mut gate, "start", b"probe", ask("target.read", &absent), 2_000);
    let got = handed(b"probe").expect("the step was handed a refusal");
    assert_eq!((got.word, got.why.as_str()), (core_gate_read::carry::words::CARRY_TARGET_REFUSED, core_gate_read::carry::TARGET_REFUSED_WHY), "the step is handed the Gate's word alone");
    assert_eq!(noted(&gate, b"probe"), None, "the step keeps nothing of the refusal");
    assert_eq!(step_ends(&gate), vec![(crate::types::ReceiptEnd::Refused, Some(core_gate_read::carry::words::CARRY_ANSWER_NOT_KEPT))], "its note is refused");
    let reads: Vec<_> = receipts_of(&gate, &of("target", "read")).into_iter().filter(|r| r.carried.is_some()).map(|r| (r.actor, r.word)).collect();
    assert_eq!(reads, vec![(owner, Some(Name::new("target.no_row")))], "the target's own word stands on the Owner's receipt");
    owner_runs(&mut gate, "start", b"probe-on", Ask { then: Some("target.write".into()), ..ask("target.read", &absent) }, 3_000);
    assert_eq!(handed(b"probe-on+then").map(|r| r.word), Some(core_gate_read::carry::words::CARRY_ANSWER_NOT_KEPT), "the step forwards nothing more");
    assert_eq!(receipts_of(&gate, &of("target", "write")).len(), 0, "no write was forwarded with the refusal's word");
}

/// THE SECOND MEND'S HIGH OF THE OUTSIDE READING: a forward pays only from the line `line_of_place` chooses for the
/// SESSION's place. One line stands at the session's place and one at the root project, the parent of a project
/// placed inside the session's place. A forward at the project's place would pay from the root's line (the nearest
/// along the project's parents): it is refused `gate.carry_payer_not_bound` and nothing lands. A forward at the
/// session's place is never refused for its payer.
#[test]
fn a_forward_pays_only_from_the_line_of_the_sessions_place() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    let (_, inner) = crate::tick::declared_call_tests::a_project_in(&mut gate, home().world);
    let parent = {
        let snapshot = gate.store.snapshot();
        let root = core_project::read::root_project(&snapshot).expect("the root project");
        core_project::read::read_in_force(&snapshot, root).expect("in force").place
    };
    assert!(inner.is_inside(&home()) && inner != home() && !parent.is_inside(&home()), "the project lies inside the session's place, its parent outside it");
    for (n, place) in [home(), parent].into_iter().enumerate() {
        let spec = core_line::LineSpec { payer: owner(&gate).id, unit: core_line::Unit::new(core_line::UnitClass::Credit, of("target", "credit")), place, issuer: Some(core_machine::MachineId(gate.machine)) };
        done(call(&mut gate, &format!("line {n}"), "line.open", &spec, crate::open::vault_place(), at(1_900 + n as u64)));
    }
    owner_runs(&mut gate, "start", b"pay", Ask { place: Some(inner), ..ask("target.pay", b"pay") }, 2_000);
    assert_eq!(noted(&gate, b"pay").as_deref(), Some("gate.carry_payer_not_bound|true"));
    assert_eq!(written(&gate, b"pay"), None, "nothing was paid from the parent project's line");
    owner_runs(&mut gate, "start", b"pay-home", Ask { place: Some(home()), ..ask("target.pay", b"pay-home") }, 3_000);
    assert_eq!((noted(&gate, b"pay-home"), written(&gate, b"pay-home").map(|seen| seen.place)), (None, Some(home())), "at the session's place the session's own line pays");
}
