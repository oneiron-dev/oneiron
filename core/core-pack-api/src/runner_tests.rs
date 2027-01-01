use crate::runner::*;
use crate::{AnswerNotAtHand, ContentHash, HeldAct, InnerCall, Reach};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_rows::form;
use serde::Serialize;

const READ: Name = Name::new("code.tool.read");
const WRITE: Name = Name::new("code.tool.write");

fn start(imports: Vec<Name>) -> RunnerStart {
    RunnerStart::new(ContentHash::of(b"guest"), b"in".to_vec(), FENCE_IN_PROGRAM, imports)
}

fn named_fields(bytes: &[u8], fields: &[&str]) {
    for field in fields {
        assert!(bytes.windows(field.len()).any(|w| w == field.as_bytes()), "{field}");
    }
}

#[test]
fn a_start_names_its_imports_the_same_in_every_order() {
    let canonical = start(vec![READ, WRITE]);
    let bytes = canonical.encode();
    named_fields(&bytes, &["guest", "input", "fence", "imports"]);
    assert_eq!(RunnerStart::read(&bytes).unwrap(), canonical);
    assert_eq!(RunnerStep::read(&bytes), None);
    for imports in [vec![WRITE, READ], vec![READ, WRITE, WRITE], vec![WRITE, READ, WRITE]] {
        assert_eq!(start(imports.clone()), canonical);
        let by_hand = RunnerStart { imports, ..canonical.clone() };
        assert_eq!(by_hand.encode(), bytes);
        assert_eq!(RunnerStart::read(&form::encode(&by_hand).unwrap()), None);
    }
}

#[test]
fn the_runner_port_declares_start_resume_and_drop_inside() {
    let port = port_decl();
    assert_eq!(port.name, Name::new("gate.sandbox_runner"));
    let forms = [(START, START_FORM, STEP_FORM), (RESUME, RESUME_FORM, STEP_FORM), (DROP, DROP_FORM, DROPPED_FORM)];
    assert_eq!(port.operations.len(), forms.len());
    for (op, (name, request, answer)) in port.operations.iter().zip(forms) {
        assert_eq!(op.name, name);
        assert_eq!(port.operation(&name), Some(op));
        assert_eq!((&op.request, &op.answer), (&request, &answer));
        assert_eq!(op.reach, Reach::Inside);
        assert!(!op.leaves_vault());
    }
}

#[test]
fn a_resume_answers_only_the_import_waiting_at_its_step_and_instance() {
    let instance = RunnerInstance::new([7; 32]);
    let drop = RunnerDrop { instance };
    assert_eq!(RunnerDrop::read(&drop.encode()), Some(drop.clone()));
    assert_eq!(RunnerResume::read(&drop.encode()), None);
    let waiting = |instance, step| RunnerStep::Import { instance, step, import: READ, args: vec![1] };
    let calls = [waiting(instance, 1), waiting(instance, 2), waiting(RunnerInstance::new([8; 32]), 1)];
    let ended = [
        RunnerStep::Done { output: b"out".to_vec() },
        RunnerStep::Trapped { word: Name::new("sandbox.no_fence_here") },
        RunnerStep::OutOfBudget { setting: Name::new("sandbox.step.fuel") },
    ];
    for step in calls.iter().chain(&ended) {
        assert_eq!(RunnerStep::read(&step.encode()).as_ref(), Some(step));
    }

    let held = HeldAct(Id::of(Purpose::new("test.pack_api"), &[b"a held import"]));
    assert_eq!(ImportAnswer::from_inner_call(InnerCall::Held(held)), Err(held));
    let denied = Name::new("grant.missing_power");
    use AnswerNotAtHand::{NotKept, Withheld};
    for (call, answer) in [
        (InnerCall::Done(vec![42]), ImportAnswer::Answered { output: vec![42] }),
        (InnerCall::Refused(Refusal::new(denied.clone(), "no power")), ImportAnswer::Refused { word: denied }),
        (InnerCall::DoneNotAtHand(NotKept), ImportAnswer::DoneNotAtHand { word: ANSWER_NOT_KEPT }),
        (InnerCall::DoneNotAtHand(Withheld), ImportAnswer::DoneNotAtHand { word: ANSWER_WITHHELD }),
    ] {
        assert_eq!(ImportAnswer::from_inner_call(call).unwrap(), answer);
        let mut encodings = std::collections::BTreeSet::new();
        for (i, import) in calls.iter().enumerate() {
            let resume = import.resume_with(answer.clone()).unwrap();
            assert_eq!(resume.instance, if i == 2 { RunnerInstance::new([8; 32]) } else { instance });
            assert_eq!(resume.step, [1, 2, 1][i]);
            assert_eq!(resume.import_answer, answer);
            let bytes = resume.encode();
            named_fields(&bytes, &["instance", "step", "import_answer"]);
            assert_eq!(RunnerResume::read(&bytes).unwrap(), resume);
            assert!(encodings.insert(bytes));
            for other in calls.iter().chain(&ended) {
                assert_eq!(resume.answers(other), import == other);
            }
        }
        for step in &ended {
            assert_eq!(step.resume_with(answer.clone()), None);
        }
    }
}

#[test]
fn an_unknown_variant_of_a_runner_form_is_refused() {
    #[derive(Serialize)]
    enum Later {
        Done { #[serde(with = "core_rows::form::bytes")] output: Vec<u8> },
        Paused { word: Name },
        Answered { #[serde(with = "core_rows::form::bytes")] output: Vec<u8> },
        Deferred { until: u64 },
    }
    #[derive(Serialize)]
    struct Resume {
        instance: RunnerInstance,
        step: u32,
        import_answer: Later,
    }
    let output = b"out".to_vec();
    let bytes = form::encode(&Later::Done { output: output.clone() }).unwrap();
    assert_eq!(RunnerStep::read(&bytes), Some(RunnerStep::Done { output: output.clone() }));
    let paused = Later::Paused { word: Name::new("sandbox.paused") };
    assert_eq!(RunnerStep::read(&form::encode(&paused).unwrap()), None);

    let instance = RunnerInstance::new([7; 32]);
    let read = |import_answer| {
        RunnerResume::read(&form::encode(&Resume { instance, step: 1, import_answer }).unwrap())
    };
    let known = read(Later::Answered { output: output.clone() }).unwrap();
    assert_eq!(known, RunnerResume { instance, step: 1, import_answer: ImportAnswer::Answered { output } });
    assert_eq!(read(Later::Deferred { until: 9 }), None);
}

#[test]
fn runner_scopes_restore_defaults_on_unwind_and_never_extend_a_deadline() {
    let values = RunValues { unix_ms: 123, seed: [1; 32] };
    let stopped = std::panic::catch_unwind(|| {
        with_run_values(values, || with_guest_origin(GuestOrigin::Own, || {
            with_in_program_proved(true, || {
                std::panic::panic_any((run_values(), guest_origin(), in_program_proved()));
            })
        }))
    }).unwrap_err();
    let active = (Some(values), Some(GuestOrigin::Own), true);
    assert_eq!(stopped.downcast_ref(), Some(&active));
    assert_eq!(run_values(), None);
    assert_eq!(guest_origin(), None);
    assert!(!in_program_proved());
    with_run_deadline(0, || {
        let deadline = run_deadline();
        assert!(run_expired());
        assert_eq!(with_run_deadline(1_000, run_deadline), deadline);
    });
    assert_eq!(run_deadline(), None);
}

struct ContextOnlyFence;
struct Guest;

impl InProgramGuest for Guest {
    fn step(&mut self, _: Option<ImportAnswer>, _: &mut u64) -> GuestStep {
        GuestStep::Done { output: b"ok".to_vec() }
    }
}

impl InProgramFence for ContextOnlyFence {
    fn load(&self, _: &[u8], _: &[u8], _: &mut u64) -> Result<Box<dyn InProgramGuest>, Name> {
        Err(Name::new("test.bare_refused"))
    }

    fn load_with_context(
        &self, ctx: &FenceLoadContext<'_>, _: &[u8], _: &[u8], _: &mut u64,
    ) -> Result<Box<dyn InProgramGuest>, Name> {
        if ctx.origin == GuestOrigin::Own && ctx.in_program_proved {
            Ok(Box::new(Guest))
        } else {
            Err(Name::new("test.context_refused"))
        }
    }
}

#[test]
fn load_observed_consumes_the_active_context_once_and_restores_its_parent() {
    let load = || ContextOnlyFence.load_observed(b"guest", b"in", &mut 100, None);
    let outer = OwnedFenceLoadContext {
        origin: GuestOrigin::Own, start: start(vec![]), foreign_fence: None,
        unproven_fence: None, unproven_fence_payment_keys: None, network: None, in_program_proved: true,
    };
    assert_eq!(load().err(), Some(Name::new("test.bare_refused")));
    let inner = OwnedFenceLoadContext { in_program_proved: false, ..outer.clone() };
    with_fence_load_context(outer, || {
        assert_eq!(with_fence_load_context(inner, load).err(), Some(Name::new("test.context_refused")));
        assert!(load().is_ok());
        assert_eq!(load().err(), Some(Name::new("test.bare_refused")));
    });
    assert!(current_fence_load_context().is_none());
}

#[test]
fn runner_manifest_round_trips_and_with_manifest_clears_stale_entries() {
    let manifest = RunnerManifest {
        fence: FENCE_IN_PROGRAM, proved: true, guest: ContentHash::of(b"guest"), fuel: 10_000,
        memory_bytes: 64 * 1024 * 1024, network: Name::new("none"), labels: vec![],
    };
    assert_eq!(RunnerManifest::read(&manifest.encode()).as_ref(), Some(&manifest));
    record_manifest(manifest.clone());
    assert_eq!(with_manifest(|| ()).1, None);
    let (inner, outer) = with_manifest(|| {
        record_manifest(manifest.clone());
        with_manifest(|| ()).1
    });
    assert_eq!(inner, None);
    assert_eq!(outer, Some(manifest));
}
