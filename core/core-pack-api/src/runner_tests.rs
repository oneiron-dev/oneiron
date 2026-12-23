//! Need G23, the contract's side: the runner's forms are stored forms with names, read only by the strict reader.

use crate::declaration::{ContentHash, Reach};
use crate::runner::{
    self, ImportAnswer, RunnerDrop, RunnerInstance, RunnerResume, RunnerStart, RunnerStep,
};
use crate::{AnswerNotAtHand, HeldAct, InnerCall};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_rows::form;
use serde::{Deserialize, Serialize};

fn n(text: &'static str) -> Name {
    Name::new(text)
}

fn instance() -> RunnerInstance {
    RunnerInstance::new([7; 32])
}

fn contains(bytes: &[u8], part: &[u8]) -> bool {
    bytes.windows(part.len()).any(|w| w == part)
}

/// The door: every form reads back as itself, its bytes name its fields (a form that may grow), and the bytes of one
/// runner form read as no other (the strict reader's own doors are core-rows' tests).
#[test]
fn each_runner_form_is_a_stored_form_with_names() {
    let start = RunnerStart::new(
        ContentHash::of(b"guest code"),
        b"in".to_vec(),
        n("sandbox.fence.in_program"),
        vec![n("code.tool.search")],
    );
    let resume = RunnerResume {
        instance: instance(),
        step: 1,
        import_answer: ImportAnswer::Answered {
            output: b"found".to_vec(),
        },
    };
    let refused = RunnerResume {
        instance: instance(),
        step: 1,
        import_answer: ImportAnswer::Refused {
            word: n("grant.missing_power"),
        },
    };
    let not_at_hand = RunnerResume {
        instance: instance(),
        step: 2,
        import_answer: ImportAnswer::DoneNotAtHand {
            word: runner::ANSWER_NOT_KEPT,
        },
    };
    let drop = RunnerDrop {
        instance: instance(),
    };
    let steps = [
        RunnerStep::Done {
            output: b"out".to_vec(),
        },
        RunnerStep::Import {
            instance: instance(),
            step: 1,
            import: n("code.tool.search"),
            args: b"q".to_vec(),
        },
        RunnerStep::Trapped {
            word: n("sandbox.no_fence_here"),
        },
        RunnerStep::OutOfBudget {
            setting: n("sandbox.step.fuel"),
        },
    ];
    let start_bytes = start.encode();
    assert_eq!(RunnerStart::read(&start_bytes), Some(start.clone()));
    for field in [&b"guest"[..], b"input", b"fence", b"imports"] {
        assert!(
            contains(&start_bytes, field),
            "the start's bytes name its field {}",
            String::from_utf8_lossy(field)
        );
    }
    for r in [&resume, &refused, &not_at_hand] {
        let bytes = r.encode();
        assert_eq!(RunnerResume::read(&bytes).as_ref(), Some(r));
        assert!(
            contains(&bytes, b"instance")
                && contains(&bytes, b"step")
                && contains(&bytes, b"import_answer"),
            "a resume names its fields"
        );
    }
    assert_eq!(RunnerDrop::read(&drop.encode()), Some(drop.clone()));
    for step in &steps {
        assert_eq!(RunnerStep::read(&step.encode()).as_ref(), Some(step));
    }
    assert_eq!(
        RunnerStep::read(&start_bytes),
        None,
        "a start is not a step"
    );
    assert_eq!(
        RunnerResume::read(&drop.encode()),
        None,
        "a drop is not a resume"
    );
}

/// The same forms with one more variant each: a step or an answer a later runner or caller might write.
#[derive(Serialize, Deserialize)]
enum LaterStep {
    Done {
        #[serde(with = "core_rows::form::bytes")]
        output: Vec<u8>,
    },
    Paused {
        word: Name,
    },
}

#[derive(Serialize, Deserialize)]
enum LaterAnswer {
    Answered {
        #[serde(with = "core_rows::form::bytes")]
        output: Vec<u8>,
    },
    Deferred {
        until: u64,
    },
}

#[derive(Serialize, Deserialize)]
struct LaterResume {
    instance: RunnerInstance,
    step: u32,
    import_answer: LaterAnswer,
}

/// The door: a step or an import's answer of a variant this contract does not name is refused, not read as the
/// nearest one; the variants it names still read from the same writer.
#[test]
fn an_unknown_variant_of_a_runner_form_is_refused() {
    let known = form::encode(&LaterStep::Done {
        output: b"out".to_vec(),
    })
    .expect("plain data");
    assert_eq!(
        RunnerStep::read(&known),
        Some(RunnerStep::Done {
            output: b"out".to_vec()
        })
    );
    let unknown = form::encode(&LaterStep::Paused {
        word: n("sandbox.paused"),
    })
    .expect("plain data");
    assert_eq!(RunnerStep::read(&unknown), None);

    let known = form::encode(&LaterResume {
        instance: instance(),
        step: 1,
        import_answer: LaterAnswer::Answered {
            output: b"a".to_vec(),
        },
    })
    .expect("plain data");
    assert_eq!(
        RunnerResume::read(&known),
        Some(RunnerResume {
            instance: instance(),
            step: 1,
            import_answer: ImportAnswer::Answered {
                output: b"a".to_vec()
            }
        })
    );
    let unknown = form::encode(&LaterResume {
        instance: instance(),
        step: 1,
        import_answer: LaterAnswer::Deferred { until: 9 },
    })
    .expect("plain data");
    assert_eq!(RunnerResume::read(&unknown), None);
}

/// The promise (the same in every order) and its door: a start writes its imports sorted and once, so two callers
/// that list the same imports send the same bytes, built with `new` or by hand; bytes that list them otherwise are
/// not a start.
#[test]
fn a_start_names_its_imports_the_same_in_every_order() {
    let guest = ContentHash::of(b"guest code");
    let fence = n("sandbox.fence.in_program");
    let listed = vec![
        n("code.tool.write"),
        n("code.tool.read"),
        n("code.tool.write"),
    ];
    let one = RunnerStart::new(guest, Vec::new(), fence.clone(), listed.clone());
    let other = RunnerStart::new(
        guest,
        Vec::new(),
        fence.clone(),
        vec![n("code.tool.read"), n("code.tool.write")],
    );
    assert_eq!(one.imports, vec![n("code.tool.read"), n("code.tool.write")]);
    assert_eq!(one.encode(), other.encode());
    let by_hand = RunnerStart {
        guest,
        input: Vec::new(),
        fence,
        imports: listed,
    };
    assert_eq!(
        by_hand.encode(),
        other.encode(),
        "a start built by hand writes the same bytes"
    );
    assert_eq!(RunnerStart::read(&by_hand.encode()), Some(other));
    assert_eq!(
        RunnerStart::read(&form::encode(&by_hand).expect("plain data")),
        None,
        "imports out of order or twice"
    );
}

/// The promise: the core's declaration of the runner port keeps the port's name, and its three operations answer inside
/// the vault's machines (none leaves the vault, none is an effect sent after the commit).
#[test]
fn the_runner_port_declares_start_resume_and_drop_inside() {
    let port = runner::port_decl();
    assert_eq!(port.name, n("gate.sandbox_runner"));
    let names: Vec<Name> = port.operations.iter().map(|o| o.name.clone()).collect();
    assert_eq!(names, vec![runner::START, runner::RESUME, runner::DROP]);
    for operation in &port.operations {
        assert_eq!(operation.reach, Reach::Inside, "{}", operation.name);
        assert!(!operation.leaves_vault());
    }
    let start = port.operation(&runner::START).expect("start");
    assert_eq!(
        (start.request.clone(), start.answer.clone()),
        (runner::START_FORM, runner::STEP_FORM)
    );
    let resume = port.operation(&runner::RESUME).expect("resume");
    assert_eq!(
        (resume.request.clone(), resume.answer.clone()),
        (runner::RESUME_FORM, runner::STEP_FORM)
    );
    let drop = port.operation(&runner::DROP).expect("drop");
    assert_eq!(
        (drop.request.clone(), drop.answer.clone()),
        (runner::DROP_FORM, runner::DROPPED_FORM)
    );
}

fn import_at(step: u32) -> RunnerStep {
    RunnerStep::Import {
        instance: instance(),
        step,
        import: n("code.tool.search"),
        args: b"q".to_vec(),
    }
}

/// The door (MED 1 of the second reading): a RESUME answers only the import its guest waits on now, by instance and
/// step. A replayed answer to an earlier import (a re-run that sends RESUME #1 again while the guest waits at #2),
/// an answer for another instance and an answer to a guest that waits on nothing are not answers, and the step
/// travels in the bytes, so two answers to two steps never read as one.
#[test]
fn a_resume_answers_only_the_step_its_guest_waits_on() {
    let first = import_at(1)
        .resume_with(ImportAnswer::Answered {
            output: b"one".to_vec(),
        })
        .expect("an import waits");
    let second = import_at(2)
        .resume_with(ImportAnswer::Answered {
            output: b"one".to_vec(),
        })
        .expect("an import waits");
    assert_eq!(
        (first.instance, first.step, second.step),
        (instance(), 1, 2)
    );
    assert!(first.answers(&import_at(1)) && second.answers(&import_at(2)));
    assert!(
        !first.answers(&import_at(2)),
        "an answer to step 1 replayed while the guest waits at step 2 is refused"
    );
    let elsewhere = RunnerStep::Import {
        instance: RunnerInstance::new([8; 32]),
        step: 1,
        import: n("code.tool.search"),
        args: Vec::new(),
    };
    assert!(
        !first.answers(&elsewhere),
        "an answer for another instance at the same step is refused"
    );
    for ended in [
        RunnerStep::Done { output: Vec::new() },
        RunnerStep::Trapped {
            word: n("sandbox.fault"),
        },
    ] {
        assert_eq!(
            ended.resume_with(ImportAnswer::Answered { output: Vec::new() }),
            None,
            "a step that waits on nothing has no resume"
        );
        assert!(
            !first.answers(&ended),
            "a guest that waits on nothing takes no answer"
        );
    }
    assert_ne!(first.encode(), second.encode());
    assert_eq!(
        RunnerResume::read(&second.encode()).map(|r| r.step),
        Some(2)
    );
}

/// The promise (MED 3): ONE mapping of an inner call to an import's answer. A held inner act is a wait (the caller
/// waits on that same act and resumes nothing), never a refusal; an act done with its answer not at hand is told as
/// done and not at hand with a word for each reason, never as refused or as an empty output.
#[test]
fn a_held_import_is_a_wait_and_never_a_refusal() {
    let held = HeldAct(Id::of(Purpose::new("test.pack_api"), &[b"a held import"]));
    assert_eq!(
        ImportAnswer::from_inner_call(InnerCall::Held(held)),
        Err(held)
    );
    assert_eq!(
        ImportAnswer::from_inner_call(InnerCall::Done(b"out".to_vec())),
        Ok(ImportAnswer::Answered {
            output: b"out".to_vec()
        })
    );
    assert_eq!(
        ImportAnswer::from_inner_call(InnerCall::DoneNotAtHand(AnswerNotAtHand::NotKept)),
        Ok(ImportAnswer::DoneNotAtHand {
            word: runner::ANSWER_NOT_KEPT
        })
    );
    assert_eq!(
        ImportAnswer::from_inner_call(InnerCall::DoneNotAtHand(AnswerNotAtHand::Withheld)),
        Ok(ImportAnswer::DoneNotAtHand {
            word: runner::ANSWER_WITHHELD
        })
    );
    let refusal = Refusal::new(n("grant.missing_power"), "the caller holds no such power");
    assert_eq!(
        ImportAnswer::from_inner_call(InnerCall::Refused(refusal)),
        Ok(ImportAnswer::Refused {
            word: n("grant.missing_power")
        })
    );
}
