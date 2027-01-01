//! A relay starts a run without a grant on the target. Its step forwards as the caller.

use crate::g1::{at, call, done, with_packs};
use crate::laboratory::{Pack, declared, decode, encode, hook_decl, on_verb, pack_of, pack_with_hooks, table, world, writes};
use crate::tick::TickBudget;
use crate::{Gate, Receipt};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_decls::grant::{Holder, powers};
use core_pack_api::{Access, ActInput, Answer, Callers, CarryDecl, CarryLive, EnqueueWork, HookAt, HookOutcome, InnerCall, Narrowing, NextMove, OutcomeKind, PlaceFrom, Undo, VerbDecl, VerbPattern, WorkDecl, WorkTry};
use core_rows::scope::Place;
use core_rows::store::{Batch, Draft, RowKey, View};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

pub(crate) fn of(pack: &str, item: &str) -> Name {
    Name::parse(&format!("{pack}.{item}")).expect("a name of a test pack")
}

pub(crate) fn home() -> Place {
    world("relay home")
}

#[derive(Default, Serialize, Deserialize)]
pub(crate) struct Ask {
    pub verb: String,
    pub args: Vec<u8>,
    pub place: Option<Place>,
    pub payer: Option<Id>,
    pub amount: Option<u64>,
    pub then: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Seen {
    pub actor: Holder,
    pub by_a_body: bool,
    pub place: Place,
}

fn target() -> Pack {
    let name = Name::new("target");
    let mut d = declared(name.clone(), &[of("target", "read")]);
    let file = of("target", "file");
    d.kinds.push(table(&file));
    d.grant_asked.powers.extend([powers::READ, powers::WORK, of("target", "send"), of("target", "write")]);
    let write = |verb| writes(&name, &of("target", verb));
    let send = Access::Write { class: core_checkin::classes::OUTBOUND_SEND, undo: Undo::OneWay };
    let money = core_pack_api::MoneyOut { quote: core_pack_api::Quote::Input { unit: of("target", "credit") }, payer: core_pack_api::PayerLine::Input };
    d.verbs.extend([
        write("write"),
        VerbDecl { place: PlaceFrom::Input, ..write("write_at") },
        VerbDecl { access: send, ..write("send") },
        VerbDecl { money: Some(money), losses: vec![core_decls::setting::Loss::MoneyLeaving], ..write("buy") },
    ]);
    pack_of(d, move |run| {
        let frame: ActInput = decode(run.input);
        let key = RowKey::new(file.clone(), frame.args.clone());
        if run.verb.as_str() == "target.read" {
            let row = run.view.get(&key).ok_or_else(|| Refusal::new(Name::new("target.no_row"), "no such file"))?;
            return Ok(Answer { output: row.body.clone(), ..Answer::default() });
        }
        if frame.args == b"send" {
            return match run.core.call_verb(&of("target", "send"), &ActInput::default().encode()) {
                InnerCall::Refused(refusal) => Err(refusal),
                other => panic!("the nested send should be refused: {other:?}"),
            };
        }
        let seen = Seen { actor: run.cx.actor, by_a_body: run.core.called_by_a_body(), place: run.cx.place };
        let batch = Batch::new().put(Draft::of(key, file.clone(), run.cx.place, &seen));
        Ok(Answer { output: b"written".to_vec(), batch, ..Answer::default() })
    })
}

fn work(pack: &Name, verb: Name) -> VerbDecl {
    let access = Access::Write { class: core_checkin::classes::STANDING_GRANT_WORK, undo: Undo::Unstated };
    VerbDecl { callers: Callers::CoreOnly, access, ..writes(pack, &verb) }
}

fn relay(handed: Arc<Mutex<BTreeMap<Vec<u8>, Refusal>>>) -> Pack {
    let name = Name::new("relay");
    let mut d = declared(name.clone(), &[]);
    let seen = of("relay", "seen");
    let step = of("relay", "step");
    let start = of("relay", "start");
    d.kinds.push(table(&seen));
    d.grant_asked.powers.extend([powers::READ, powers::WORK, step.clone()]);
    let access = Access::Write { class: core_checkin::classes::REVERSIBLE_WORK, undo: Undo::OneWay };
    d.verbs = vec![VerbDecl { access, ..writes(&name, &start) }, work(&name, step.clone())];
    d.work.push(WorkDecl::new(step.clone()));
    d.carries.push(CarryDecl { entry: start, targets: vec![VerbPattern::Under(Name::new("target"))], reads_only: false, live: CarryLive::Run });
    pack_of(d, move |run| {
        if run.verb != &step {
            let (key, ask): (Vec<u8>, Ask) = run.args();
            let work = EnqueueWork { kind: step.clone(), key, bytes: encode(&ask) };
            return Ok(Answer { work: vec![work], ..Answer::default() });
        }
        let tr = WorkTry::read(run.input)?;
        let ask: Ask = decode(&tr.bytes);
        let forward = |key: &[u8], verb: &str, frame: ActInput| {
            let answer = run.core.forward(&Name::parse(verb).unwrap(), &frame.encode(), &Narrowing::default());
            if let InnerCall::Refused(refusal) = &answer {
                handed.lock().unwrap().insert(key.to_vec(), refusal.clone());
            }
            answer
        };
        let session = run.core.carry_session().is_some();
        let inner = ActInput { args: ask.args, place: ask.place, payer: ask.payer, amount: ask.amount, ..ActInput::default() };
        let first = forward(&tr.key, &ask.verb, inner);
        let mut answer = Answer { next: NextMove::Done, ..Answer::default() };
        if let Some(then) = ask.then {
            // A target's refusal word is itself a carried answer.
            let args = match first {
                InnerCall::Done(bytes) => bytes,
                InnerCall::Refused(r) => r.word.as_str().as_bytes().to_vec(),
                other => panic!("no answer to forward: {other:?}"),
            };
            let next = ActInput { args, ..ActInput::default() };
            if let InnerCall::Refused(r) = forward(&[tr.key.as_slice(), b"+then"].concat(), &then, next) {
                return Err(r);
            }
        } else if let InnerCall::Refused(r) = first {
            let key = RowKey::new(seen.clone(), tr.key);
            let note = format!("{}|{session}", r.word);
            answer.batch = Batch::new().put(Draft::of(key, seen.clone(), run.cx.place, &note));
        } else {
            assert!(matches!(first, InnerCall::Done(_)), "{first:?}");
        }
        Ok(answer)
    })
}

fn listener() -> Pack {
    let name = Name::new("listener");
    let mut d = declared(name.clone(), &[]);
    let heard = of("listener", "heard");
    d.grant_asked.powers.extend([powers::READ, powers::WORK, heard.clone(), of("target", "write"), of("target", "write_at")]);
    d.verbs.push(work(&name, heard.clone()));
    d.work.push(WorkDecl::new(heard.clone()));
    d.hooks = vec![
        hook_decl("listener.after_write", HookAt::After(on_verb(of("target", "write"))), &[OutcomeKind::Enqueue]),
        hook_decl("listener.before_write_at", HookAt::Before(on_verb(of("target", "write_at"))), &[OutcomeKind::Rewrite]),
    ];
    pack_with_hooks(d, |_| Ok(Answer { next: NextMove::Done, ..Answer::default() }), move |hook, _, _, point| {
        if hook.as_str() == "listener.before_write_at" {
            let frame: ActInput = decode(&point.args);
            assert_eq!(frame.args, b"move");
            let moved = ActInput { place: Some(world("far")), ..frame };
            return Ok(vec![HookOutcome::Rewrite(moved.encode())]);
        }
        let input = point.result.clone().unwrap_or_else(|| b"no result".to_vec());
        Ok(vec![HookOutcome::Enqueue { verb: heard.clone(), input }])
    })
}

// Observe the step's refusal even when its own batch may not persist it.
pub(crate) fn installed(dir: &tempfile::TempDir) -> (Gate, impl Fn(&[u8]) -> Option<Refusal>) {
    let handed = Arc::new(Mutex::new(BTreeMap::new()));
    let gate = with_packs(dir, &[target(), relay(handed.clone()), listener()]);
    (gate, move |key| handed.lock().unwrap().get(key).cloned())
}

pub(crate) fn owner_runs(gate: &mut Gate, key: &[u8], ask: Ask, ms: u64) {
    let label = format!("start {}", String::from_utf8_lossy(key));
    done(call(gate, &label, "relay.start", &(key.to_vec(), ask), home(), at(ms)));
    gate.tick(at(ms + 10), TickBudget::default());
}

pub(crate) fn ask(verb: &str, args: &[u8]) -> Ask {
    Ask { verb: verb.into(), args: args.to_vec(), ..Ask::default() }
}

/// What the step noted under `key`: a refusal's word and whether it had a live session, or what it kept.
pub(crate) fn noted(gate: &Gate, key: &[u8]) -> Option<String> {
    gate.store.snapshot().get(&RowKey::new(of("relay", "seen"), key.to_vec())).map(|row| decode(&row.body))
}

pub(crate) fn written(gate: &Gate, args: &[u8]) -> Option<Seen> {
    gate.store.snapshot().get(&RowKey::new(of("target", "file"), args.to_vec())).map(|row| decode(&row.body))
}

pub(crate) fn receipts_of(gate: &Gate, verb: &Name) -> Vec<Receipt> {
    crate::commit::every_receipt(&gate.store.snapshot()).into_iter().filter(|r| &r.verb == verb).collect()
}

pub(crate) fn owner(gate: &Gate) -> Holder {
    Holder::person(gate.folded.people.first_person().expect("the first person"))
}

fn step_ends(gate: &Gate) -> Vec<(crate::types::ReceiptEnd, Option<Name>)> {
    receipts_of(gate, &of("relay", "step")).into_iter().map(|r| (r.end, r.word)).collect()
}

#[test]
fn a_step_handed_a_carried_answer_forwards_nothing_more() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (mut gate, _) = installed(&dir);
    done(call(&mut gate, "owner writes a private file", "target.write", &"private".to_string(), home(), at(1_900)));
    let args = encode(&"private");
    let private = gate.store.snapshot().get(&RowKey::new(of("target", "file"), args.clone())).map(|row| row.body.clone());
    owner_runs(&mut gate, b"copy", Ask { then: Some("target.write".into()), ..ask("target.read", &args) }, 2_000);
    let answer = private.expect("the private file stands");
    assert_eq!(written(&gate, &answer), None, "no row was written from the carried answer");
    assert_eq!(receipts_of(&gate, &of("target", "write")).iter().filter(|r| r.carried.is_some()).count(), 0, "no carried write landed");
    assert_eq!(step_ends(&gate), vec![(crate::types::ReceiptEnd::Refused, Some(core_gate_read::carry::words::CARRY_ANSWER_NOT_KEPT))], "the second forward is refused by the word");
    owner_runs(&mut gate, b"write-only", ask("target.write", b"write-only"), 3_000);
    let write = written(&gate, b"write-only").expect("a write-only step still lands");
    assert_eq!((write.actor, write.place), (owner(&gate), home()));
}

#[test]
fn the_owners_forwarded_send_asks_as_a_members_and_is_refused_would_hold() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (mut gate, handed) = installed(&dir);
    owner_runs(&mut gate, b"send", ask("target.send", b"s"), 2_000);
    assert_eq!(noted(&gate, b"send").as_deref(), Some("gate.carry_would_hold|true"));
    owner_runs(&mut gate, b"deep", ask("target.write", b"send"), 3_000);
    // The target's body ends with the nested refusal: the step is handed the Gate's word for a target's refusal, and
    // the word stands on the Owner's receipt of the forward.
    assert_eq!(handed(b"deep").map(|r| r.word), Some(core_gate_read::carry::words::CARRY_TARGET_REFUSED), "an ask under the mark at depth is refused");
    assert_eq!(noted(&gate, b"deep"), None, "the step keeps nothing of the target's refusal");
    assert_eq!(carried_words(&gate, "target.write"), vec![Some(core_gate_read::carry::words::CARRY_WOULD_HOLD)]);
    let sends: Vec<_> = receipts_of(&gate, &of("target", "send")).into_iter().map(|r| (r.end, r.word)).collect();
    assert!(sends.iter().all(|(end, word)| *end == crate::types::ReceiptEnd::Refused && *word == Some(core_gate_read::carry::words::CARRY_WOULD_HOLD)), "no send landed or was held: {sends:?}");
}

#[test]
fn a_before_hooks_rewrite_of_a_forwards_place_is_refused() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (mut gate, _) = installed(&dir);
    owner_runs(&mut gate, b"move", Ask { place: Some(home()), ..ask("target.write_at", b"move") }, 2_000);
    assert_eq!(noted(&gate, b"move").as_deref(), Some("gate.carry_outside_place|true"));
    assert_eq!(written(&gate, b"move"), None);
}

/// The words on the receipts of the forwards of `verb`, in the order they landed.
pub(crate) fn carried_words(gate: &Gate, verb: &str) -> Vec<Option<Name>> {
    let mut receipts: Vec<Receipt> = receipts_of(gate, &Name::parse(verb).expect("a verb")).into_iter().filter(|r| r.carried.is_some()).collect();
    receipts.sort_by_key(|r| r.at);
    receipts.into_iter().map(|r| r.word).collect()
}

#[test]
fn a_forward_the_target_refuses_hands_the_step_the_gates_word_alone() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (mut gate, handed) = installed(&dir);
    let owner = owner(&gate);
    let absent = postcard::to_allocvec(&"absent".to_string()).expect("encodes");
    owner_runs(&mut gate, b"probe", ask("target.read", &absent), 2_000);
    let got = handed(b"probe").expect("the step was handed a refusal");
    assert_eq!((got.word, got.why.as_str()), (core_gate_read::carry::words::CARRY_TARGET_REFUSED, core_gate_read::carry::TARGET_REFUSED_WHY), "the step is handed the Gate's word alone");
    assert_eq!(noted(&gate, b"probe"), None, "the step keeps nothing of the refusal");
    assert_eq!(step_ends(&gate), vec![(crate::types::ReceiptEnd::Refused, Some(core_gate_read::carry::words::CARRY_ANSWER_NOT_KEPT))], "its note is refused");
    let reads: Vec<_> = receipts_of(&gate, &of("target", "read")).into_iter().filter(|r| r.carried.is_some()).map(|r| (r.actor, r.word)).collect();
    assert_eq!(reads, vec![(owner, Some(Name::new("target.no_row")))], "the target's own word stands on the Owner's receipt");
    owner_runs(&mut gate, b"probe-on", Ask { then: Some("target.write".into()), ..ask("target.read", &absent) }, 3_000);
    assert_eq!(handed(b"probe-on+then").map(|r| r.word), Some(core_gate_read::carry::words::CARRY_ANSWER_NOT_KEPT), "the step forwards nothing more");
    assert_eq!(receipts_of(&gate, &of("target", "write")).len(), 0, "no write was forwarded with the refusal's word");
}
