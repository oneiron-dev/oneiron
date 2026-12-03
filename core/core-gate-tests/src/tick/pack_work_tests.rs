//! Need G4, the doors of "work of a pack's own, with its try": each through a rooted vault in a temporary folder,
//! by `open`, `call` and `tick` only. The pack is installed by `pack.install` and brought into force by the
//! tick's own test run; its Grant comes with the install. Nothing here writes a row or makes a try by hand; a
//! test reads Run's rows to check what was recorded.
//!
//! The pack `mill` declares two kinds of work. `mill.grind` may be taken again, also after its entry refuses
//! with `mill.jammed`; `mill.press` is not taken again without a person (the design's default). Each entry writes
//! one line of `mill.flour` for a try that lands: the work's key, the try's number, what the try before left,
//! and whether the act is the pack's own. `barn` is a second pack that tries to enqueue the mill's kind.

use crate::g1::{at, call, call_framed, done, refused};
use crate::open::{OpenArgs, Start, StoreAt, vault_place};
use crate::tick::TickBudget;
use crate::types::{CallAnswer, Ports, Times};
use crate::{Gate, judge};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_decls::grant::powers;
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, Callers, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, NextMove, Pin, Undo, VerbDecl, Version, WorkDecl, WorkTry};
use core_rows::scope::Place;
use core_rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_run::{ClosedAs, EndHow};
use core_secret::Keystore;
use std::sync::Arc;

const MILL: Name = Name::new("mill");
const FLOUR: Name = Name::new("mill.flour");
const ORDER: Name = Name::new("mill.order");
const PEEK: Name = Name::new("mill.peek");
pub(crate) const GRIND: Name = Name::new("mill.grind");
const PRESS: Name = Name::new("mill.press");
const JAMMED: Name = Name::new("mill.jammed");
const SPOILED: Name = Name::new("mill.spoiled");
const FORM: Name = Name::new("mill.form");
const BARN: Name = Name::new("barn");
const BARN_ORDER: Name = Name::new("barn.order");

fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("test.gate.pack_work"), &[b"home world"]))
}

fn pack(name: Name, kinds: &[Name], verbs: &[Name]) -> Declaration {
    let mut d = Declaration::new(name.clone(), Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds = kinds.iter().map(|kind| KindDecl::new(kind.clone(), kind.clone(), Shape::Table)).collect();
    let keep = Name::parse(&format!("{name}.keep")).expect("a name");
    d.effects = vec![EffectDecl { name: keep.clone(), guarded: false }];
    d.verbs = verbs.iter().map(|verb| VerbDecl::write(verb.clone(), FORM, FORM, core_checkin::classes::REVERSIBLE_WORK, Undo::ByVerb { verb: verb.clone() }, &[keep.clone()])).collect();
    d.grant_asked.powers.insert(powers::WORK);
    d
}

pub(crate) fn mill() -> Declaration {
    let mut d = pack(MILL, &[FLOUR], &[ORDER]);
    d.verbs.push(VerbDecl::read(PEEK, FORM, FORM));
    // The entry of each kind: the verb of the kind's name, which only the core calls, under a power the pack asks for itself.
    for kind in [GRIND, PRESS] {
        let entry = VerbDecl::write(kind.clone(), FORM, FORM, core_checkin::classes::STANDING_GRANT_WORK, Undo::Unstated, &[Name::new("mill.keep")]);
        d.grant_asked.powers.insert(entry.power.clone());
        d.verbs.push(VerbDecl { callers: Callers::CoreOnly, ..entry });
    }
    d.work = vec![WorkDecl::new(GRIND).may_be_taken_again(&[JAMMED]), WorkDecl::new(PRESS)];
    d
}

fn barn() -> Declaration {
    pack(BARN, &[], &[BARN_ORDER])
}

/// What the tests order: the kind, the work's key and its bytes.
type Order = (String, String, String);

fn ordered(input: &[u8]) -> Result<Order, Refusal> {
    let bad = || Refusal::new(Name::new("mill.bad_input"), "no order");
    let frame: ActInput = postcard::from_bytes(input).map_err(|_| bad())?;
    postcard::from_bytes(&frame.args).map_err(|_| bad())
}

pub(crate) struct MillBody;

impl CompiledBody for MillBody {
    fn pin(&self) -> Pin {
        mill().pin()
    }
    fn call(&self, name: &Name, cx: &ActContext, _view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        if name == &ORDER || name == &PEEK {
            let (kind, key, bytes) = ordered(input)?;
            return Ok(Answer::default().enqueuing(Name::parse(&kind).map_err(|_| Refusal::new(Name::new("mill.bad_input"), "no kind"))?, key.as_bytes(), bytes.into_bytes()));
        }
        // The entry of a kind of work: one try.
        let handed = WorkTry::read(input)?;
        let (key, what) = (String::from_utf8_lossy(&handed.key).to_string(), String::from_utf8_lossy(&handed.bytes).to_string());
        let left = handed.left.as_deref().map(|left| String::from_utf8_lossy(left).to_string());
        let line = format!("{key} try {} left={left:?} own={}", handed.number, cx.is_own_act_of(&MILL));
        let landed = Answer { batch: Batch::new().put(Draft::of(RowKey::new(FLOUR, format!("{key}-{}", handed.number).into_bytes()), FLOUR, cx.place, &line)), ..Answer::default() };
        match (what.as_str(), handed.number) {
            // The first try asks for another and leaves a word for it; the second refuses; the third is done.
            ("twice", 1) => Ok(landed.then(NextMove::TryAgainAfter { after_ms: 1_000, left: b"half ground".to_vec() })),
            ("twice", 2) => Err(Refusal::new(JAMMED, "the stone jammed")),
            // A first try that leaves its next a string with the shape of a key (need SKILL-N4).
            ("leave a key", 1) => Ok(landed.then(NextMove::TryAgainAfter { after_ms: 1_000, left: format!("AKIA{}", "Q".repeat(16)).into_bytes() })),
            ("give up", _) => Ok(landed.then(NextMove::GiveUp { word: SPOILED })),
            _ => Ok(landed),
        }
    }
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

struct BarnBody;

impl CompiledBody for BarnBody {
    fn pin(&self) -> Pin {
        barn().pin()
    }
    /// Enqueues a kind of work that ANOTHER pack declared.
    fn call(&self, _: &Name, _: &ActContext, _: &dyn View, _: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        Ok(Answer::default().enqueuing(GRIND, b"stolen", b"plain".to_vec()))
    }
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

fn open(dir: &tempfile::TempDir, t: Times) -> Gate {
    let args = OpenArgs {
        store: StoreAt::Folder(dir.path().join("vault")),
        keystore: Keystore::open(&dir.path().join("keys")).expect("the keystore opens"),
        compiled: vec![mill(), barn()],
        bodies: vec![Arc::new(MillBody), Arc::new(BarnBody)],
        ports: Ports::default(),
        start: Start::OwnersKey,
        first_person: "Ann".to_string(),
        times: t,
    };
    let gate = Gate::open(args).unwrap_or_else(|r| panic!("the vault opens: {r}"));
    assert!(gate.folded.rooted, "the vault is rooted");
    gate
}

pub(crate) fn installed(dir: &tempfile::TempDir) -> Gate {
    let mut gate = open(dir, at(1_000));
    for (n, decl) in [mill(), barn()].into_iter().enumerate() {
        let frame = ActInput { args: decl.encode(), ..ActInput::default() };
        done(call_framed(&mut gate, &format!("install {}", decl.name), &Name::new("pack.install"), frame, vault_place(), at(1_100 + n as u64)));
    }
    quiet_tick(&mut gate, 1_150);
    gate
}

fn quiet_tick(gate: &mut Gate, ms: u64) {
    let report = gate.tick(at(ms), TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
}

pub(crate) fn order(gate: &mut Gate, id: &str, kind: &Name, key: &str, bytes: &str, ms: u64) -> CallAnswer {
    call(gate, id, ORDER.as_str(), &(kind.to_string(), key.to_string(), bytes.to_string()), home(), at(ms))
}

/// The lines the entries wrote, one for each try that landed, in key order.
pub(crate) fn flour(gate: &Gate) -> Vec<String> {
    gate.store.snapshot().scan(&FLOUR, b"").into_iter().filter_map(|(_, row)| row.read::<String>()).collect()
}

pub(crate) fn queued(gate: &Gate) -> usize {
    core_run::pack_work_queued(&gate.store.snapshot()).len()
}

/// The ends of the tries Run recorded for the work of `kind` under `key`, by the try's number.
pub(crate) fn tries(gate: &Gate, kind: &Name, key: &str) -> Vec<(u32, Option<ClosedAs>)> {
    let view = gate.store.snapshot();
    let work = core_run::pack_work_id(&MILL, kind, key.as_bytes());
    let try_of = |(key, _): (Vec<u8>, core_rows::store::Row)| core_run::read_try(&view, core_run::TryId(Id::from_stored(&key)?));
    let mut all: Vec<(u32, Option<ClosedAs>)> = view.scan(&core_run::TABLE_TRY, b"").into_iter().filter_map(try_of).filter(|tr| tr.work() == work).map(|tr| (tr.number(), tr.closed_as().cloned())).collect();
    all.sort_by_key(|(number, _)| *number);
    all
}

fn failed(cause: Name) -> Option<ClosedAs> {
    Some(ClosedAs::Ended(EndHow::Failed { cause }))
}

/// Enqueued once under one key: the same kind and key ordered again, queued or done, is the same piece of work.
/// It is run once, as the pack's own act, done, and never again.
#[test]
fn g4_work_enqueued_twice_under_one_key_is_one_piece_run_once_and_never_again() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    done(order(&mut gate, "first order", &GRIND, "sack", "plain", 2_000));
    done(order(&mut gate, "the same again", &GRIND, "sack", "other bytes", 2_100));
    assert_eq!(queued(&gate), 1, "one kind and key, one piece of work");
    quiet_tick(&mut gate, 2_200);
    assert_eq!(flour(&gate), ["sack try 1 left=None own=true"]);
    assert_eq!((queued(&gate), tries(&gate, &GRIND, "sack")), (0, vec![(1, Some(ClosedAs::Ended(EndHow::Done)))]), "the try's end landed with the entry's batch");
    done(order(&mut gate, "after it was done", &GRIND, "sack", "plain", 2_300));
    for ms in [2_400, 90_000, 900_000] {
        quiet_tick(&mut gate, ms);
    }
    assert_eq!((flour(&gate).len(), queued(&gate)), (1, 0), "done, never again");
}

/// Fails twice, then succeeds: three tries recorded with their ends. The first try asks for another and leaves a
/// word for it, which the second is handed, not before the moment the first named; the second refuses with a
/// word the kind declared, so the core tries again after its back-off; the third is done.
#[test]
fn g4_work_that_fails_twice_then_succeeds_has_three_tries_recorded_with_their_ends() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    done(order(&mut gate, "order", &GRIND, "sack", "twice", 2_000));
    quiet_tick(&mut gate, 2_100);
    quiet_tick(&mut gate, 2_200);
    assert_eq!(tries(&gate, &GRIND, "sack"), [(1, failed(core_run::CAUSE_TRY_AGAIN))], "no next try before the moment the first one named");
    let report = gate.tick(at(3_100), TickBudget::default());
    assert!(report.refused.iter().any(|r| r.word == JAMMED), "{:?}", report.refused);
    quiet_tick(&mut gate, 3_200);
    assert_eq!(tries(&gate, &GRIND, "sack").len(), 2, "the back-off after a refusal is not over");
    quiet_tick(&mut gate, 3_100 + 2 * core_schedule::RETRY_FIRST_MS);
    assert_eq!(tries(&gate, &GRIND, "sack"), [(1, failed(core_run::CAUSE_TRY_AGAIN)), (2, failed(JAMMED)), (3, Some(ClosedAs::Ended(EndHow::Done)))]);
    // What landed: the first try's line and the third's; the second refused and wrote nothing, and left nothing.
    assert_eq!(flour(&gate), ["sack try 1 left=None own=true", "sack try 3 left=None own=true"]);
    assert_eq!(queued(&gate), 0);
}

/// The entry gives up with a word: the try's end records the word, and no try follows.
#[test]
fn g4_an_entry_that_gives_up_ends_the_work_with_its_word() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    done(order(&mut gate, "order", &GRIND, "sack", "give up", 2_000));
    for ms in [2_100, 90_000, 900_000] {
        quiet_tick(&mut gate, ms);
    }
    assert_eq!((tries(&gate, &GRIND, "sack"), queued(&gate)), (vec![(1, failed(SPOILED))], 0));
}

/// One piece of work of `kind` whose first try is started and then cut short: the process dies after the try
/// was started and before its entry ran, and the vault is opened again much later and ticked.
fn cut_short_and_reopened(dir: &tempfile::TempDir, kind: &Name, key: &str) -> Gate {
    let mut gate = installed(dir);
    done(order(&mut gate, "order", kind, key, "plain", 2_000));
    crate::tick::tick_until(&mut gate, at(2_100), crate::tick::due::CORE_JOBS, b"work started");
    assert!(flour(&gate).is_empty(), "no entry ran");
    assert_eq!(tries(&gate, kind, key), [(1, None)], "the first try is open");
    drop(gate);
    let mut gate = open(dir, at(900_000));
    for ms in [900_100, 900_200, 1_900_000] {
        gate.tick(at(ms), TickBudget::default());
    }
    gate
}

/// Close in the middle of a try, reopen: the try is seen, and of a kind that may be taken again the work goes
/// on: the try that was cut short is closed as lapsed, a later try runs the entry, once, and the work is done.
#[test]
fn g4_a_try_cut_short_by_a_close_is_seen_after_the_reopen_and_the_work_goes_on() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let gate = cut_short_and_reopened(&dir, &GRIND, "sack");
    let recorded = tries(&gate, &GRIND, "sack");
    assert_eq!(recorded.first(), Some(&(1, Some(ClosedAs::Lapsed))), "{recorded:?}");
    assert_eq!(recorded.last().map(|(_, end)| end.clone()), Some(Some(ClosedAs::Ended(EndHow::Done))), "{recorded:?}");
    let lines = flour(&gate);
    assert!(lines.len() == 1 && lines[0].starts_with("sack try ") && lines[0].ends_with("own=true"), "the entry ran once: {lines:?}");
    assert_eq!(queued(&gate), 0);
}

/// The design's default, work that is not safe to repeat: a try that started and was cut short is unconfirmed
/// after the reopen and blocks the next one. The entry does not run; the work stays queued until a person
/// settles the try.
#[test]
fn g4_an_unconfirmed_try_blocks_the_next_one_for_work_that_may_not_be_taken_again() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let gate = cut_short_and_reopened(&dir, &PRESS, "cask");
    let view = gate.store.snapshot();
    let work = core_run::read_work(&view, core_run::pack_work_id(&MILL, &PRESS, b"cask")).expect("Run keeps the work's row");
    let open = work.open_try().and_then(|id| core_run::read_try(&view, id)).expect("its try is still open");
    assert_eq!((open.number(), open.state()), (1, core_run::TryState::Unconfirmed));
    assert!(flour(&gate).is_empty() && queued(&gate) == 1, "nothing ran, and the work waits");
}

/// The pack switched off: its work waits, and no entry runs. Switched on again much later, it runs: of both
/// kinds, for a first try that never started ran nothing and is taken again without a person.
#[test]
fn g4_the_work_of_a_pack_that_is_switched_off_waits() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    done(order(&mut gate, "order", &GRIND, "sack", "plain", 2_000));
    done(order(&mut gate, "order of the other kind", &PRESS, "cask", "plain", 2_010));
    done(call(&mut gate, "mill off", "pack.switch_off", &MILL, vault_place(), at(2_100)));
    for ms in [2_200, 90_000] {
        quiet_tick(&mut gate, ms);
    }
    assert_eq!((flour(&gate).len(), queued(&gate), tries(&gate, &GRIND, "sack"), tries(&gate, &PRESS, "cask")), (0, 2, vec![(1, None)], vec![(1, None)]), "both wait, their first tries not started");
    done(call(&mut gate, "mill on", "pack.switch_on", &MILL, vault_place(), at(90_100)));
    quiet_tick(&mut gate, 90_200);
    quiet_tick(&mut gate, 90_300);
    assert_eq!((flour(&gate).len(), queued(&gate)), (2, 0), "each ran once: {:?}", flour(&gate));
}

/// The entry called by anyone but the core is refused, with the word of a verb that is not there. A body
/// enqueues only a kind its own pack declared, and nothing from a read.
#[test]
fn g4_the_entry_is_reached_by_the_core_alone_and_only_the_kinds_own_pack_enqueues_it() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    let made_up = WorkTry { key: b"forged".to_vec(), bytes: b"plain".to_vec(), number: 1, left: None };
    let by_hand = refused(call(&mut gate, "the Owner calls the entry", GRIND.as_str(), &made_up, home(), at(2_000)));
    assert_eq!(by_hand.word, crate::words::NO_SUCH_VERB, "{by_hand}");
    let another = refused(call(&mut gate, "another pack enqueues", BARN_ORDER.as_str(), &(), home(), at(2_100)));
    assert_eq!(another.word, crate::call::words::ENQUEUE_REFUSED, "{another}");
    let from_a_read = refused(call(&mut gate, "a read enqueues", PEEK.as_str(), &(GRIND.to_string(), "sack".to_string(), "plain".to_string()), home(), at(2_200)));
    assert_eq!(from_a_read.word, crate::call::words::ENQUEUE_REFUSED, "{from_a_read}");
    let undeclared = refused(order(&mut gate, "a kind nobody declared", &Name::new("mill.sift"), "sack", "plain", 2_300));
    assert_eq!(undeclared.word, crate::call::words::ENQUEUE_REFUSED, "{undeclared}");
    quiet_tick(&mut gate, 2_400);
    assert!(flour(&gate).is_empty() && queued(&gate) == 0, "nothing was enqueued and no entry ran");
}

/// The owner's ruling "a Grant taken back ends reserved and running work": the pack's own Grant is taken back
/// while its work is queued; the entry is refused for the power, the work is ended, and nothing runs later.
#[test]
fn g4_a_grant_taken_back_ends_the_queued_work() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    done(order(&mut gate, "order", &GRIND, "sack", "plain", 2_000));
    let shown: crate::core_body::part_b::grant::Shown = postcard::from_bytes(&done(call(&mut gate, "show", "grant.show", &(), vault_place(), at(2_100))).0).expect("Grant's own list");
    let own = judge::pack_holder(&MILL);
    for (grant, _) in shown.grants.into_iter().filter(|(g, state)| g.holder == own && *state == core_grant::GrantState::Standing) {
        done(call(&mut gate, &format!("take back {:?}", grant.id), "grant.take_back", &core_grant::fold::TakeBack { grant: grant.id }, vault_place(), at(2_200)));
    }
    let report = gate.tick(at(2_300), TickBudget::default());
    assert!(report.refused.iter().any(|r| r.word == core_grant::words::MISSING_POWER), "{:?}", report.refused);
    for ms in [2_400, 900_000] {
        gate.tick(at(ms), TickBudget::default());
    }
    assert!(flour(&gate).is_empty() && queued(&gate) == 0, "the entry never ran, and the work left the queue");
    let work = core_run::read_work(&gate.store.snapshot(), core_run::pack_work_id(&MILL, &GRIND, b"sack")).expect("Run keeps the work's row");
    assert_eq!(work.outcome(), Some(&core_run::WorkOutcome::Cancelled), "the work is cancelled: no try follows");
}
