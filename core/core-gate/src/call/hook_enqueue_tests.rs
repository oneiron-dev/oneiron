//! The door of a hook's enqueued call (`HookOutcome::Enqueue`; needs G177 and BUDGET-N2): through a rooted vault in
//! a temporary folder, by `open`, `call` and `tick` only, with the diary of `hook_reach_tests`.
//!
//! The pack `tally` declares one kind of work, `tally.count`, and a hook after the diary's write that enqueues it
//! with the arguments of the write. Its own Grant gives the power of the diary's write (so its hook is run) and
//! the power of its entry. The entry writes one mark for the try it is handed.

use super::hook_reach_tests::{READ, WRITE, holds, home, hook, installed_with, on, write};
use crate::g1::at;
use crate::tick::TickBudget;
use crate::types::CallId;
use crate::Gate;
use core_base::register::{Name, Refusal};
use core_pack_api::{ActContext, Answer, BodyForm, Callers, CompiledBody, CoreCalls, Declaration, EffectDecl, HookAt, HookOutcome, HookPoint, OutcomeKind, Pin, Undo, VerbDecl, VerbPattern, Version, WorkDecl, WorkTry};
use core_rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use std::sync::Arc;

const TALLY: Name = Name::new("tally");
const MARK: Name = Name::new("tally.mark");
const COUNT: Name = Name::new("tally.count");
const FORM: Name = Name::new("tally.form");
const KEEP: Name = Name::new("tally.keep");

fn tally() -> Declaration {
    let mut d = Declaration::new(TALLY, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(MARK, MARK, Shape::Table)];
    d.effects = vec![EffectDecl { name: KEEP, guarded: false }];
    // The entry of the kind of work: the verb of the kind's name, which only the core calls.
    let entry = VerbDecl::write(COUNT, FORM, FORM, core_checkin::classes::STANDING_GRANT_WORK, Undo::Unstated, &[KEEP]);
    d.grant_asked.powers = [WRITE, entry.power.clone()].into_iter().collect();
    d.verbs = vec![VerbDecl { callers: Callers::CoreOnly, ..entry }];
    d.work = vec![WorkDecl::new(COUNT)];
    d.hooks = vec![hook("tally.after_write", HookAt::After(on(&[VerbPattern::Exact(WRITE)])), &[OutcomeKind::Enqueue])];
    d
}

struct TallyBody;

impl CompiledBody for TallyBody {
    fn pin(&self) -> Pin {
        tally().pin()
    }
    /// The entry: one mark for the try, with whether the act is the pack's own and the bytes the hook gave.
    fn call(&self, _: &Name, cx: &ActContext, _: &dyn View, input: &[u8], _: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let handed = WorkTry::read(input)?;
        let key: String = handed.key.iter().map(|byte| format!("{byte:02x}")).collect();
        Ok(Answer { batch: Batch::new().put(Draft::of(RowKey::new(MARK, key.into_bytes()), MARK, cx.place, &(cx.is_own_act_of(&TALLY), handed.bytes))), ..Answer::default() })
    }
    /// Two calls: the pack's own kind of work, and a verb of another pack, which is no kind of work of this one.
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(vec![HookOutcome::Enqueue { verb: COUNT, input: point.args.clone() }, HookOutcome::Enqueue { verb: WRITE, input: point.args.clone() }])
    }
}

/// The marks the entry wrote: whether the act was the pack's own, and the bytes it was handed.
fn marks(gate: &Gate) -> Vec<(bool, Vec<u8>)> {
    gate.store.snapshot().scan(&MARK, b"").into_iter().filter_map(|(_, row)| row.read()).collect()
}

fn ticks(gate: &mut Gate, from: u64) {
    for ms in [from, from + 100, from + 200] {
        let report = gate.tick(at(ms), TickBudget::default());
        assert!(report.refused.is_empty(), "{:?}", report.refused);
    }
}

/// A hook after a verb enqueues a call of a kind of work of its own pack. The work is in the commit of the act
/// that fired the hook (it is queued when the call answers, before any tick); the core runs its entry ONCE, as
/// the pack's own act, with the bytes the hook gave; a repeat of the act makes no second piece. A call that names
/// a verb which is no kind of work of the hook's own pack is not taken: a note on the act, which goes on.
#[test]
fn a_hooks_enqueued_call_is_committed_with_its_act_and_runs_once_as_the_packs_own_act() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed_with(&dir, tally(), Arc::new(TallyBody));
    crate::g1::done(write(&mut gate, "first", "the first entry", 2_000));
    let queued = core_run::pack_work_queued(&gate.store.snapshot());
    assert_eq!(queued.iter().map(|(_, _, row)| (row.pack.clone(), row.kind.clone())).collect::<Vec<_>>(), vec![(TALLY, COUNT)], "one piece of the pack's own kind, in the act's own commit");
    assert!(holds(queued[0].2.bytes(), b"the first entry"), "its bytes are the arguments the hook gave");
    assert!(marks(&gate).is_empty(), "the entry runs at the tick, not inside the act");
    let notes = super::measurement::read_measurement(&gate.store.snapshot(), &CallId::of(&[b"first".as_slice()])).map(|m| m.hooks).unwrap_or_default();
    assert!(notes.iter().any(|n| n.hook == Name::new("tally.after_write") && n.note.contains("not taken")), "the call of another pack's verb is a note: {notes:?}");

    ticks(&mut gate, 2_100);
    let ran = marks(&gate);
    assert_eq!(ran.len(), 1, "the entry ran once: {ran:?}");
    assert!(ran[0].0 && holds(&ran[0].1, b"the first entry"), "as the pack's own act, with the bytes the hook gave");
    assert!(core_run::pack_work_queued(&gate.store.snapshot()).is_empty(), "the work is done");

    // The same call again is the kept answer of the first: no second piece of work, no second run.
    crate::g1::done(write(&mut gate, "first", "the first entry", 3_000));
    ticks(&mut gate, 3_100);
    assert_eq!(marks(&gate).len(), 1, "still once");
}

/// `tally` with its hook after the diary's READ instead of its write, and the power of that read.
fn tally_after_read() -> Declaration {
    let mut d = tally();
    d.grant_asked.powers = [READ, COUNT].into_iter().collect();
    d.hooks = vec![hook("tally.after_read", HookAt::After(on(&[VerbPattern::Exact(READ)])), &[OutcomeKind::Enqueue])];
    d
}

/// [`TallyBody`] compiled with [`tally_after_read`].
struct TallyAfterReadBody;

impl CompiledBody for TallyAfterReadBody {
    fn pin(&self) -> Pin {
        tally_after_read().pin()
    }
    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        TallyBody.call(name, cx, view, input, core)
    }
    fn hook(&self, hook: &Name, cx: &ActContext, view: &dyn View, point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        TallyBody.hook(hook, cx, view, point)
    }
}

/// The packs' needs RANK-N1 and CE1-N1: a hook after a READ enqueues a call of its own pack's kind of work the same
/// way. The read stays a read: its answer is the body's, and the work is a later act of the pack's own, run ONCE at
/// a tick; the same read again under the same call makes no second piece.
#[test]
fn a_hook_after_a_read_enqueues_its_own_packs_work_which_runs_once_as_its_own_act() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed_with(&dir, tally_after_read(), Arc::new(TallyAfterReadBody));
    crate::g1::done(write(&mut gate, "first", "the first entry", 2_000));
    assert!(core_run::pack_work_queued(&gate.store.snapshot()).is_empty(), "no hook of the pack runs after the write");
    let (read, _) = crate::g1::done(crate::g1::call(&mut gate, "read", READ.as_str(), &(), home(), at(2_050)));
    assert!(holds(&read, b"the first entry"), "the read answers what the body read");
    let queued = core_run::pack_work_queued(&gate.store.snapshot());
    let notes = super::measurement::read_measurement(&gate.store.snapshot(), &CallId::of(&[b"read".as_slice()])).map(|m| m.hooks).unwrap_or_default();
    assert_eq!(queued.iter().map(|(_, _, row)| (row.pack.clone(), row.kind.clone())).collect::<Vec<_>>(), vec![(TALLY, COUNT)], "one piece of the pack's own kind, in the read's commit: {notes:?}");
    ticks(&mut gate, 2_100);
    let ran = marks(&gate);
    assert_eq!(ran.len(), 1, "the entry ran once: {ran:?}");
    assert!(ran[0].0, "as the pack's own act");
    crate::g1::done(crate::g1::call(&mut gate, "read", READ.as_str(), &(), home(), at(3_000)));
    ticks(&mut gate, 3_100);
    assert_eq!(marks(&gate).len(), 1, "the same read again makes no second piece");
}

/// [`TallyAfterReadBody`] whose hook puts what it was handed of the read's answer in the work's bytes.
struct TallyCopiesTheReadBody;

impl CompiledBody for TallyCopiesTheReadBody {
    fn pin(&self) -> Pin {
        tally_after_read().pin()
    }
    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        TallyBody.call(name, cx, view, input, core)
    }
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(vec![HookOutcome::Enqueue { verb: COUNT, input: point.result.clone().unwrap_or_default() }])
    }
}

/// [`TallyAfterReadBody`] whose hook puts in the work's bytes how many Memory records its view shows it.
struct TallyCountsRecordsBody;

impl CompiledBody for TallyCountsRecordsBody {
    fn pin(&self) -> Pin {
        tally_after_read().pin()
    }
    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        TallyBody.call(name, cx, view, input, core)
    }
    fn hook(&self, _: &Name, _: &ActContext, view: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        let shown = view.scan(&core_memory::shapes::KIND_RECORD, b"").len();
        Ok(vec![HookOutcome::Enqueue { verb: COUNT, input: shown.to_string().into_bytes() }])
    }
}

/// A hook after a READ that may enqueue is shown no reader's row by its view: the Owner keeps a Memory record his
/// read could be served, and the hook, reading by its own view, finds none to put in the pack's work.
#[test]
fn a_hook_after_a_read_that_may_enqueue_is_shown_no_memory_row_by_its_view() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed_with(&dir, tally_after_read(), Arc::new(TallyCountsRecordsBody));
    let record = crate::core_body::part_a::memory::PutRecordInput { kind: core_memory::shapes::KIND_RECORD, text: "the Owner's own".into(), fields: Default::default(), source: core_rows::memory::Source::UserStated, level: core_rows::scope::level::PRIVATE, written_from: Vec::new(), origin: b"record 1".to_vec() };
    crate::g1::done(crate::g1::call(&mut gate, "a record", "memory.put_record", &record, home(), at(1_500)));
    crate::g1::done(write(&mut gate, "first", "the first entry", 2_000));
    crate::g1::done(crate::g1::call(&mut gate, "read", READ.as_str(), &(), home(), at(2_050)));
    let queued = core_run::pack_work_queued(&gate.store.snapshot());
    assert_eq!(queued.iter().map(|(_, _, row)| row.bytes().to_vec()).collect::<Vec<_>>(), vec![b"0".to_vec()], "the work is made, and holds no count of a record the hook was shown");
}

/// MED 15 of the reading of c-gate-16: a hook after a READ that may enqueue is handed no result, so the read's
/// answer, made under the READER's sights, never reaches the pack's work, where an erase of a row the read served
/// would not follow it. The work is still made: the hook has the read's input and its own pack's view.
#[test]
fn a_hook_after_a_read_that_may_enqueue_is_handed_no_result() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed_with(&dir, tally_after_read(), Arc::new(TallyCopiesTheReadBody));
    crate::g1::done(write(&mut gate, "first", "the first entry", 2_000));
    let (read, _) = crate::g1::done(crate::g1::call(&mut gate, "read", READ.as_str(), &(), home(), at(2_050)));
    assert!(holds(&read, b"the first entry"), "the caller is answered what the body read");
    let queued = core_run::pack_work_queued(&gate.store.snapshot());
    assert_eq!(queued.len(), 1, "the work is made");
    assert!(!holds(queued[0].2.bytes(), b"the first entry"), "no byte of the read's answer is in the work");
}
