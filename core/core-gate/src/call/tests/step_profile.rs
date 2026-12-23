//! The step profile of the core verbs that a step of the Gate's answers in the place of their body (row
//! step-profile-covers-every-verb-fix-hold). The bench is that of `bench`, on the journal in a folder: a write of a
//! vault in memory has no append and no sync to mark, so its profile is never whole.

use super::*;
use crate::core_body::part_a::memory::{OPEN_HELD, OpenHeldArgs};
use crate::core_body::part_b::checkin::OPEN_ASKS;
use crate::core_body::part_b::replica_versions::{
    SETTLE_VERSIONS, SettleVersionsArgs, VERSIONS_BESIDE, VersionsBesideArgs,
};
use crate::host::LocalRunner;
use core_pack_api::runner::{
    self, RunnerDrop, RunnerInstance, RunnerResume, RunnerStart, RunnerStep,
};
use core_pack_api::{ContentHash, PortCall};
use core_replica::versions_beside::VersionId;
use core_rows::time::{GuestPhase, StepHandle, StepObserver};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

/// The Owner's call of each, one that a route of `hands` leads to among them, has a whole profile, and what its step
/// read of the vault is in the body's span.
#[test]
fn a_core_verb_answered_by_a_step_of_the_gates_has_a_whole_profile() {
    let dir = tempfile::tempdir().expect("a folder");
    let key = core_secret::FileKey::generate();
    let opened = Store::open(dir.path(), key, "step profile bench");
    let (store, mut writer) = opened.expect("the journal opens");
    // Only a row whose kind lets the versions of two machines both stand is settled. No verb of the bench writes one.
    let thing = RowKey::new(OTHER_THING, b"a thing".to_vec());
    let draft = Draft::of(thing.clone(), OTHER_THING, world(), &"its words");
    apply(&mut writer, Batch::new().put(draft));
    let mut gate = bench_on((store, writer), None);
    let stands = gate.store.snapshot().get(&thing);
    let stands = stands.expect("the thing stands");
    let origin = b"its origin";
    let put = put_record_frame("a record", origin);
    done(gate.call(req("put", core_memory_put(), put, None), at(30)));

    let settle = SettleVersionsArgs {
        row: thing,
        keep: Some(VersionId::of_row(&stands)),
        let_go: Vec::new(),
    };
    let open = OpenHeldArgs {
        key: record_key(origin),
        open_kind: None,
        clear_writer_only_field: None,
        only_if_source: None,
        only_if_field_in: None,
    };
    let open = ActInput {
        place: Some(world()),
        args: encode(&open),
        ..ActInput::default()
    };
    let calls = [
        (OPEN_HELD, open.encode()),
        (VERSIONS_BESIDE, args_frame(&VersionsBesideArgs::default())),
        (SETTLE_VERSIONS, args_frame(&settle)),
        (OPEN_ASKS, args_frame(&())),
    ];
    let readings = AtomicU64::new(0);
    let clock = move || readings.fetch_add(1, Ordering::Relaxed);
    let observer = Arc::new(StepObserver::new(Arc::new(clock)));
    gate.ports.steps = Some(observer.clone());
    for (ms, (verb, input)) in (40..).zip(calls) {
        let line = observer.line_read();
        line.begin(Step::Parse);
        observer.arm(line.clone());
        done(gate.call(req(verb.as_str(), verb.clone(), input, None), at(ms)));
        line.end();
        let times = line.profile_times();
        let reads = times.map(|times| times.reads);
        assert!(reads.is_some_and(|reads| reads > 0), "{verb}: {times:?}");
    }
}

const VIEWER: Name = Name::new("viewer");
const VIEWER_OUTER: Name = Name::new("viewer.outer");
const VIEWER_INNER: Name = Name::new("viewer.inner");
const VIEWER_FORM: Name = Name::new("viewer.form");
const VIEWER_FENCE: Name = Name::new("viewer.fence");

fn viewer_pack() -> Declaration {
    let mut d = Declaration::new(VIEWER, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.verbs = vec![
        VerbDecl::read(VIEWER_OUTER, VIEWER_FORM, VIEWER_FORM).calling(runner::PORT, runner::START),
        VerbDecl::read(VIEWER_INNER, VIEWER_FORM, VIEWER_FORM),
    ];
    d.runs_caller_program = vec![VIEWER_OUTER];
    d
}

struct ViewerBody {
    nested_calls: Arc<AtomicUsize>,
}

impl CompiledBody for ViewerBody {
    fn pin(&self) -> Pin {
        viewer_pack().pin()
    }

    fn call(
        &self,
        name: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        match name.as_str() {
            "viewer.outer" => {
                let _prepare = core.guest_span(GuestPhase::Prepare);
                let nested = core.read_as_viewer(&VIEWER_INNER, &ActInput::default().encode())?;
                let blob = core.stage_blob(b"viewer-guest")?;
                let start =
                    RunnerStart::new(ContentHash(blob.0), nested.output, VIEWER_FENCE, Vec::new());
                let step = {
                    let _runner = core.guest_span(GuestPhase::Runner);
                    let bytes = core
                        .call_port(
                            &PortCall::new(runner::PORT, runner::START),
                            &start.encode(),
                            None,
                        )
                        .answered()?;
                    RunnerStep::read(&bytes).ok_or_else(|| {
                        Refusal::new(Name::new("viewer.bad_step"), "unreadable runner step")
                    })?
                };
                let RunnerStep::Done { output } = step else {
                    return Err(Refusal::new(
                        Name::new("viewer.bad_step"),
                        "runner did not finish",
                    ));
                };
                Ok(Answer {
                    output,
                    ..Answer::default()
                })
            }
            "viewer.inner" => {
                self.nested_calls.fetch_add(1, Ordering::Relaxed);
                Ok(Answer {
                    output: b"nested-viewer-answer".to_vec(),
                    ..Answer::default()
                })
            }
            _ => Err(Refusal::new(
                Name::new("viewer.no_such_verb"),
                "unknown viewer verb",
            )),
        }
    }

    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

struct ViewerRunner {
    steps: Option<StepHandle>,
    starts: Arc<AtomicUsize>,
}

impl LocalRunner for ViewerRunner {
    fn observe_steps(&mut self, steps: Option<StepHandle>) {
        self.steps = steps;
    }

    fn start(
        &mut self,
        _act: [u8; 32],
        _instance: RunnerInstance,
        start: &RunnerStart,
        _code: &[u8],
    ) -> RunnerStep {
        self.starts.fetch_add(1, Ordering::Relaxed);
        if let Some(steps) = &self.steps {
            steps.note_guest_run();
            let _wasm = steps.guest_span(GuestPhase::WasmRun);
        }
        RunnerStep::Done {
            output: start.input.clone(),
        }
    }

    fn resume(&mut self, _act: [u8; 32], _resume: &RunnerResume) -> RunnerStep {
        RunnerStep::Done { output: Vec::new() }
    }

    fn drop_guest(&mut self, _act: [u8; 32], _drop: &RunnerDrop) {}
}

/// A real nested viewer read (`CoreCalls::read_as_viewer`, `Origin::Nested`) inside a compiled
/// pack's read verb leaves no stored receipt or commit, reads zero clocks in `CoreCalls::guest_span`
/// while step profiling is off, and records non-zero guest phase spans when step profiling is on.
#[test]
fn a_viewer_read_leaves_no_stored_receipt_and_profile_off_reads_no_clock() {
    let dir = tempfile::tempdir().expect("a folder");
    let key = core_secret::FileKey::generate();
    let (store, writer) = Store::open(dir.path(), key, "viewer plain read").expect("store opens");
    let nested_calls = Arc::new(AtomicUsize::new(0));
    let runner_starts = Arc::new(AtomicUsize::new(0));
    let body = Arc::new(ViewerBody {
        nested_calls: Arc::clone(&nested_calls),
    });
    let mut gate = bench_on((store, writer), Some((viewer_pack(), body)));
    gate.ports.runner = Some(Box::new(ViewerRunner {
        steps: None,
        starts: Arc::clone(&runner_starts),
    }));

    let readings = Arc::new(AtomicU64::new(0));
    let count = Arc::clone(&readings);
    let observer = Arc::new(StepObserver::new(Arc::new(move || {
        count.fetch_add(1, Ordering::Relaxed)
    })));
    observer.switch(false, None);
    gate.ports.steps = Some(observer.clone());

    let seq_before = gate.seq();
    let receipts_before = receipts(&gate).len();

    // Profiling OFF: outer read + nested viewer read + guest_span execute cleanly, leave no stored
    // receipt/commit, and read zero clocks.
    assert!(observer.line_read_when_on().is_none());
    let answer_off = done(gate.call(
        req(
            "viewer off",
            VIEWER_OUTER,
            ActInput::default().encode(),
            None,
        ),
        at(40),
    ));
    assert_eq!(answer_off.0, b"nested-viewer-answer");
    assert_eq!(nested_calls.load(Ordering::Relaxed), 1);
    assert_eq!(runner_starts.load(Ordering::Relaxed), 1);
    assert_eq!(
        gate.seq(),
        seq_before,
        "nested viewer read writes no commit"
    );
    assert_eq!(
        receipts(&gate).len(),
        receipts_before,
        "nested viewer read writes no stored receipt"
    );
    assert_eq!(
        readings.load(Ordering::Relaxed),
        0,
        "step profile off reads zero clocks in guest_span"
    );

    // Profiling ON: same call still writes no commit/receipt and records guest_span phases.
    observer.switch(true, None);
    let line = observer.line_read_when_on().expect("step profile is on");
    line.begin(Step::Parse);
    observer.arm(line.clone());
    let answer_on = done(gate.call(
        req(
            "viewer on",
            VIEWER_OUTER,
            ActInput::default().encode(),
            None,
        ),
        at(41),
    ));
    line.end();
    assert_eq!(answer_on.0, b"nested-viewer-answer");
    assert_eq!(nested_calls.load(Ordering::Relaxed), 2);
    assert_eq!(runner_starts.load(Ordering::Relaxed), 2);
    assert_eq!(
        gate.seq(),
        seq_before,
        "profiled nested viewer read writes no commit"
    );
    assert_eq!(
        receipts(&gate).len(),
        receipts_before,
        "profiled nested viewer read writes no stored receipt"
    );
    assert!(
        readings.load(Ordering::Relaxed) > 0,
        "step profile on reads the clock"
    );
    let guest = line
        .guest_times()
        .expect("armed line recorded guest phase times");
    assert_eq!(guest.runs, 1);
    assert!(
        guest.of(GuestPhase::Prepare) > 0,
        "core.guest_span(Prepare) recorded: {guest:?}"
    );
    assert!(
        guest.of(GuestPhase::Runner) > 0,
        "core.guest_span(Runner) recorded: {guest:?}"
    );
    assert!(
        guest.of(GuestPhase::WasmRun) > 0,
        "runner guest_span(WasmRun) recorded: {guest:?}"
    );
}
