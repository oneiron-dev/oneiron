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
}

/// What a target's write was judged for, as its body saw it: kept in the row it writes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Seen {
    pub actor: Holder,
    pub by_a_body: bool,
    pub place: Place,
}

/// The target: a write, a write placed by its input's frame, and a send that asks; asked to, the body calls
/// `grant.give` itself (a nested call).
fn target() -> Declaration {
    let mut d = Declaration::new(Name::new("target"), Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(of("target", "file"), of("target", "file"), Shape::Table)];
    d.effects = vec![EffectDecl { name: of("target", "keep"), guarded: false }];
    d.grant_asked.powers.insert(core_decls::grant::powers::READ);
    d.grant_asked.powers.insert(core_decls::grant::powers::WORK);
    let form = of("target", "form");
    let write = |verb: &str| VerbDecl::write(of("target", verb), form.clone(), form.clone(), core_checkin::classes::REVERSIBLE_WORK, Undo::ByVerb { verb: of("target", verb) }, &[of("target", "keep")]);
    let send = VerbDecl::write(of("target", "send"), form.clone(), form.clone(), core_checkin::classes::OUTBOUND_SEND, Undo::OneWay, &[of("target", "keep")]);
    // A buy whose frame names its payer line and its amount.
    let money = core_pack_api::MoneyOut { quote: core_pack_api::Quote::Input { unit: of("target", "credit") }, payer: core_pack_api::PayerLine::Input };
    d.verbs = vec![write("write"), VerbDecl { place: PlaceFrom::Input, ..write("write_at") }, send, VerbDecl { money: Some(money), losses: vec![core_decls::setting::Loss::MoneyLeaving], ..write("buy") }];
    d
}

/// The bridge: `relay.start` (its carry entry: a person calls it, and it enqueues one run of `relay.step`),
/// `relay.again` (enqueues the same kind, and is no carry entry), the step (the work's entry, which forwards), and a
/// kind where the step notes what it was told. It asks for NO power of the target's.
fn relay() -> Declaration {
    let mut d = Declaration::new(Name::new("relay"), Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(of("relay", "seen"), of("relay", "seen"), Shape::Table)];
    d.effects = vec![EffectDecl { name: of("relay", "keep"), guarded: false }];
    d.grant_asked.powers.insert(core_decls::grant::powers::READ);
    d.grant_asked.powers.insert(core_decls::grant::powers::WORK);
    d.grant_asked.powers.insert(of("relay", "step"));
    let form = of("relay", "form");
    let starts = |verb: &str| VerbDecl::write(of("relay", verb), form.clone(), form.clone(), core_checkin::classes::REVERSIBLE_WORK, Undo::OneWay, &[of("relay", "keep")]);
    let step = VerbDecl::write(of("relay", "step"), form.clone(), form.clone(), core_checkin::classes::STANDING_GRANT_WORK, Undo::Unstated, &[of("relay", "keep")]);
    d.verbs = vec![starts("start"), starts("again"), VerbDecl { callers: Callers::CoreOnly, ..step }];
    d.work = vec![WorkDecl::new(of("relay", "step"))];
    d.carries = vec![CarryDecl { entry: of("relay", "start"), targets: vec![VerbPattern::Under(Name::new("target"))], reads_only: false, live: CarryLive::Run }];
    d
}

/// A pack that hears every write of the target after the verb and enqueues work of its own from what it is handed.
fn listener() -> Declaration {
    let mut d = Declaration::new(Name::new("listener"), Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl { name: of("listener", "keep"), guarded: false }];
    for power in [core_decls::grant::powers::READ, core_decls::grant::powers::WORK, of("listener", "heard"), of("target", "write")] {
        d.grant_asked.powers.insert(power);
    }
    let form = of("listener", "form");
    let heard = VerbDecl::write(of("listener", "heard"), form.clone(), form, core_checkin::classes::STANDING_GRANT_WORK, Undo::Unstated, &[of("listener", "keep")]);
    d.verbs = vec![VerbDecl { callers: Callers::CoreOnly, ..heard }];
    d.work = vec![WorkDecl::new(of("listener", "heard"))];
    d.hooks = vec![HookDecl { name: of("listener", "after_write"), at: HookAt::After(VerbSelector { verbs: vec![VerbPattern::Exact(of("target", "write"))], keys: Vec::new() }), actors: Vec::new(), priority: 0, outcomes: vec![OutcomeKind::Enqueue] }];
    d
}

struct Target;

impl CompiledBody for Target {
    fn pin(&self) -> Pin {
        target().pin()
    }
    fn call(&self, _: &Name, cx: &ActContext, _: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let frame: ActInput = postcard::from_bytes(input).map_err(|_| Refusal::new(Name::new("target.bad_input"), "no frame"))?;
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

struct Relay;

impl CompiledBody for Relay {
    fn pin(&self) -> Pin {
        relay().pin()
    }
    fn call(&self, name: &Name, cx: &ActContext, _: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let bad = || Refusal::new(Name::new("relay.bad_input"), "no forward");
        if name.as_str() != "relay.step" {
            // A person's call: one run of the step, under the key, with the forward asked for.
            let frame: ActInput = postcard::from_bytes(input).map_err(|_| bad())?;
            let (key, ask): (Vec<u8>, Ask) = postcard::from_bytes(&frame.args).map_err(|_| bad())?;
            return Ok(Answer { work: vec![EnqueueWork { kind: of("relay", "step"), key, bytes: postcard::to_allocvec(&ask).expect("a test value encodes") }], ..Answer::default() });
        }
        let tr = WorkTry::read(input)?;
        let ask: Ask = postcard::from_bytes(&tr.bytes).map_err(|_| bad())?;
        if ask.fail {
            return Err(Refusal::new(Name::new("relay.failed"), "asked to fail"));
        }
        let inner = ActInput { args: ask.args, place: ask.place, payer: ask.payer, amount: ask.amount, ..ActInput::default() };
        let session = core.carry_session().is_some();
        let note = |text: String| Batch::new().put(Draft::of(RowKey::new(of("relay", "seen"), tr.key.clone()), of("relay", "seen"), cx.place, &text));
        match core.forward(&Name::parse(&ask.verb).map_err(|_| bad())?, &inner.encode(), &Narrowing::default()) {
            InnerCall::Refused(refusal) => Ok(Answer { batch: note(format!("{}|{session}", refusal.word)), next: NextMove::Done, ..Answer::default() }),
            InnerCall::Held(_) => Ok(Answer { batch: note(format!("held|{session}")), next: NextMove::Done, ..Answer::default() }),
            InnerCall::Done(answer) if ask.keep => Ok(Answer { batch: note(String::from_utf8_lossy(&answer).to_string()), next: NextMove::Done, ..Answer::default() }),
            InnerCall::Done(answer) if ask.leave => Ok(Answer { next: NextMove::TryAgainAfter { after_ms: 1, left: answer }, ..Answer::default() }),
            _ => Ok(Answer { next: NextMove::Done, ..Answer::default() }),
        }
    }
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

struct Listener;

impl CompiledBody for Listener {
    fn pin(&self) -> Pin {
        listener().pin()
    }
    fn call(&self, _: &Name, _: &ActContext, _: &dyn View, _: &[u8], _: &dyn CoreCalls) -> Result<Answer, Refusal> {
        Ok(Answer { next: NextMove::Done, ..Answer::default() })
    }
    // It enqueues the result it is handed, or a mark that it was handed none.
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(vec![HookOutcome::Enqueue { verb: of("listener", "heard"), input: point.result.clone().unwrap_or_else(|| b"no result".to_vec()) }])
    }
}

/// The rooted vault with the target, the relay and the listener installed by the Owner and in force.
pub(crate) fn installed(dir: &tempfile::TempDir) -> Gate {
    let decls = [target(), relay(), listener()];
    let args = OpenArgs {
        store: StoreAt::Folder(dir.path().join("vault")),
        keystore: Keystore::open(&dir.path().join("keys")).expect("the keystore opens"),
        compiled: decls.to_vec(),
        bodies: vec![Arc::new(Target), Arc::new(Relay), Arc::new(Listener)],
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
