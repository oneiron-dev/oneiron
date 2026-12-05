//! Need G34 (ruling G34-DECIDED-B), the first build run of the carried call: a person starts a run of a BRIDGE that
//! holds no power of its target; a step of the run forwards; the act lands as the person's own, its receipt naming
//! the carriage. After the run the session is ended; a direct-only verb is refused at the forward and below it.

use crate::g1::{at, call, done};
use crate::open::{OpenArgs, Start, StoreAt};
use crate::tick::TickBudget;
use crate::types::{Ports, Receipt};
use crate::Gate;
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_decls::grant::Holder;
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, Callers, CarryDecl, CarryLive, CompiledBody, CoreCalls, Declaration, EffectDecl, EnqueueWork, HookOutcome, HookPoint, InnerCall, Narrowing, NextMove, Pin, Undo, VerbDecl, VerbPattern, Version, WorkDecl, WorkTry};
use core_rows::scope::Place;
use core_rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_secret::Keystore;
use std::sync::Arc;

fn of(pack: &str, item: &str) -> Name {
    Name::parse(&format!("{pack}.{item}")).expect("a name of a test pack")
}

fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("test.gate.carried_call"), &[b"home world"]))
}

/// The target: a write that keeps a row, and whose body, asked to, calls `grant.give` itself (a nested call).
fn target() -> Declaration {
    let mut d = Declaration::new(Name::new("target"), Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(of("target", "file"), of("target", "file"), Shape::Table)];
    d.effects = vec![EffectDecl { name: of("target", "keep"), guarded: false }];
    d.grant_asked.powers.insert(core_decls::grant::powers::READ);
    d.grant_asked.powers.insert(core_decls::grant::powers::WORK);
    let form = of("target", "form");
    d.verbs = vec![VerbDecl::write(of("target", "write"), form.clone(), form, core_checkin::classes::REVERSIBLE_WORK, Undo::ByVerb { verb: of("target", "write") }, &[of("target", "keep")])];
    d
}

/// The bridge: `relay.start` (a person calls it; it enqueues one run of `relay.step`), the step (the work's entry,
/// which forwards), and a kind where the step notes a refusal's word. It asks for NO power of the target's.
fn relay() -> Declaration {
    let mut d = Declaration::new(Name::new("relay"), Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(of("relay", "seen"), of("relay", "seen"), Shape::Table)];
    d.effects = vec![EffectDecl { name: of("relay", "keep"), guarded: false }];
    d.grant_asked.powers.insert(core_decls::grant::powers::READ);
    d.grant_asked.powers.insert(core_decls::grant::powers::WORK);
    // Its own step, and no power of the target's.
    d.grant_asked.powers.insert(of("relay", "step"));
    let form = of("relay", "form");
    let start = VerbDecl::write(of("relay", "start"), form.clone(), form.clone(), core_checkin::classes::REVERSIBLE_WORK, Undo::OneWay, &[of("relay", "keep")]);
    let step = VerbDecl::write(of("relay", "step"), form.clone(), form, core_checkin::classes::STANDING_GRANT_WORK, Undo::Unstated, &[of("relay", "keep")]);
    d.verbs = vec![start, VerbDecl { callers: Callers::CoreOnly, ..step }];
    d.work = vec![WorkDecl::new(of("relay", "step"))];
    d.carries = vec![CarryDecl { entry: of("relay", "start"), targets: vec![VerbPattern::Under(Name::new("target"))], reads_only: false, live: CarryLive::Run }];
    d
}

struct Target;

impl CompiledBody for Target {
    fn pin(&self) -> Pin {
        target().pin()
    }
    fn call(&self, _: &Name, cx: &ActContext, _: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let frame: ActInput = postcard::from_bytes(input).map_err(|_| Refusal::new(Name::new("target.bad_input"), "no frame"))?;
        // Asked to, the target's body reaches a Grant change by a nested call: refused below a forward.
        if frame.args == b"give" {
            return match core.call_verb(&Name::new("grant.give"), &ActInput::default().encode()) {
                InnerCall::Refused(refusal) => Err(refusal),
                other => panic!("a nested grant.give under a forward was not refused: {other:?}"),
            };
        }
        let key = RowKey::new(of("target", "file"), frame.args.clone());
        Ok(Answer { output: b"written".to_vec(), batch: Batch::new().put(Draft::of(key, of("target", "file"), cx.place, &"written")), ..Answer::default() })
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
        match name.as_str() {
            // The person's call: one run of the step, under the key and with the forward the person asked for.
            "relay.start" => {
                let frame: ActInput = postcard::from_bytes(input).map_err(|_| Refusal::new(Name::new("relay.bad_input"), "no frame"))?;
                let (key, verb, args): (Vec<u8>, String, Vec<u8>) = postcard::from_bytes(&frame.args).map_err(|_| Refusal::new(Name::new("relay.bad_input"), "no forward"))?;
                let bytes = postcard::to_allocvec(&(verb, args)).expect("a test value encodes");
                Ok(Answer { work: vec![EnqueueWork { kind: of("relay", "step"), key, bytes }], ..Answer::default() })
            }
            // The step forwards; a refusal's word is noted in a row of its own, an answer is kept nowhere.
            _ => {
                let tr = WorkTry::read(input)?;
                let (verb, args): (String, Vec<u8>) = postcard::from_bytes(&tr.bytes).map_err(|_| Refusal::new(Name::new("relay.bad_input"), "no forward"))?;
                let inner = ActInput { args, ..ActInput::default() };
                let session = core.carry_session();
                let answered = core.forward(&Name::parse(&verb).expect("a verb name"), &inner.encode(), &Narrowing::default());
                match answered {
                    InnerCall::Refused(refusal) => {
                        let noted = format!("{}|{}", refusal.word, session.is_some());
                        Ok(Answer { batch: Batch::new().put(Draft::of(RowKey::new(of("relay", "seen"), tr.key.clone()), of("relay", "seen"), cx.place, &noted)), next: NextMove::Done, ..Answer::default() })
                    }
                    _ => Ok(Answer { next: NextMove::Done, ..Answer::default() }),
                }
            }
        }
    }
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

fn installed(dir: &tempfile::TempDir) -> Gate {
    let decls = [target(), relay()];
    let args = OpenArgs {
        store: StoreAt::Folder(dir.path().join("vault")),
        keystore: Keystore::open(&dir.path().join("keys")).expect("the keystore opens"),
        compiled: decls.to_vec(),
        bodies: vec![Arc::new(Target), Arc::new(Relay)],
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

/// The Owner starts a run of the relay asking it to forward `verb` with `args`; the tick runs its one step.
fn run_once(gate: &mut Gate, key: &[u8], verb: &str, args: &[u8], ms: u64) {
    done(call(gate, &format!("start {}", String::from_utf8_lossy(key)), "relay.start", &(key.to_vec(), verb.to_string(), args.to_vec()), home(), at(ms)));
    let _ = gate.tick(at(ms + 10), TickBudget::default());
}

fn noted(gate: &Gate, key: &[u8]) -> Option<String> {
    gate.store.snapshot().get(&RowKey::new(of("relay", "seen"), key.to_vec())).map(|row| String::from_utf8_lossy(&row.body).to_string())
}

fn receipts_of(gate: &Gate, verb: &Name) -> Vec<Receipt> {
    gate.store.snapshot().scan(&crate::kinds::TABLE_RECEIPT, b"").into_iter().filter_map(|(_, row)| row.read_in_form::<Receipt>().ok()).filter(|r| &r.verb == verb).collect()
}

/// THE PROOF THAT FAILS FIRST (design part g): the relay holds no power of the target's, yet the step's forward
/// lands as the Owner's own act, its receipt naming the relay, its pin and the session; once the run ended the
/// session is ended; a forward to `grant.give` is refused `gate.direct_only`.
#[test]
fn a_forward_over_a_session_lands_as_the_callers_act_and_ends_with_its_run() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    let owner = Holder::person(gate.folded.people.first_person().expect("the first person"));
    run_once(&mut gate, b"one", "target.write", b"note", 2_000);
    assert_eq!(noted(&gate, b"one"), None, "the step's forward was not refused");
    let written = receipts_of(&gate, &of("target", "write"));
    let [receipt] = written.as_slice() else { panic!("one write landed: {written:?}") };
    assert_eq!(receipt.actor, owner, "the forward is the Owner's own act");
    let carried = receipt.carried.as_ref().expect("the receipt names the carriage");
    assert_eq!((carried.bridge.clone(), carried.pin.clone()), (Name::new("relay"), relay().pin()), "the receipt names the relay and its pin");
    let work = core_run::pack_work_id(&Name::new("relay"), &of("relay", "step"), b"one");
    let snapshot = gate.store.snapshot();
    let row: core_gate_read::carry::CarrySession = snapshot.get(&core_gate_read::carry::session_key(work)).expect("the session row stands").read_in_form().expect("it reads");
    assert_eq!((carried.session, carried.work, row.caller), (row.id, work.0, owner), "the receipt names the session of the run, which binds the Owner");
    let ended = core_gate_read::carry::live_session_in(&snapshot, &gate.tables.pins, work).expect_err("the run ended, and its session with it");
    assert_eq!(ended.word, core_gate_read::carry::words::CARRY_SESSION_ENDED, "{ended:?}");
    run_once(&mut gate, b"two", "grant.give", b"", 3_000);
    assert!(noted(&gate, b"two").is_some_and(|n| n.contains("gate.direct_only|true")), "a forward to grant.give is refused direct-only, inside a live session: {:?}", noted(&gate, b"two"));
}

/// Correction 1 (direct-only all the way down): the target's body calls `grant.give` by a nested call inside the
/// forward; the mark travels in `Origin::Nested` and that call is refused `gate.direct_only`, and so the forward.
#[test]
fn a_grant_change_nested_inside_a_forward_is_refused_direct_only() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    run_once(&mut gate, b"deep", "target.write", b"give", 2_000);
    assert!(noted(&gate, b"deep").is_some_and(|n| n.contains("gate.direct_only|true")), "the nested grant.give was refused direct-only: {:?}", noted(&gate, b"deep"));
    assert!(receipts_of(&gate, &of("target", "write")).iter().all(|r| r.end != crate::types::ReceiptEnd::Applied), "the forward that reached it landed nothing");
}

/// Correction 3: a session is opened only by a PERSON's call of the declared entry: no session row stands for work
/// no such call started, and a step of it forwards nothing.
#[test]
fn a_run_no_persons_call_of_the_entry_started_has_no_session() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let gate = installed(&dir);
    let work = core_run::pack_work_id(&Name::new("relay"), &of("relay", "step"), b"never");
    let refused = core_gate_read::carry::live_session_in(&gate.store.snapshot(), &gate.tables.pins, work).expect_err("no session");
    assert_eq!(refused.word, core_gate_read::carry::words::NOT_A_CARRY_ENTRY);
}
