//! QuickJS imports across the real in-program fence, using the door's core forms.

use core_base::register::Name;
use core_gate::types::LocalRunner;
use core_gate_bodies::core_body::part_a::setting::{Change, READ, SET, SlotValue, ValueInForce};
use core_grant::words::MISSING_POWER;
use core_pack_api::runner::{ANSWER_WITHHELD, FENCE_JS_IN_PROGRAM, STEP_NOT_WAITING};
use core_pack_api::{
    ContentHash, ImportAnswer, RunnerDrop, RunnerInstance, RunnerStart, RunnerStep,
};
use core_setting::{Direction, RowRelation, SetBy, SettingPlace, SlotStanding, Source, Value};
use host_node::fenced_code::GUEST_TRAPPED;
use host_node::forms::Forms;
use host_node::program::fenced_runner_with_forms;
use serde_json::json;
use std::sync::Arc;
use std::time::{Duration, Instant};

const CALLER: [u8; 32] = [1; 32];
const KEY: Name = Name::new("setting.value");
const PLAIN: Name = Name::new("notes.note.find");

fn runner() -> Box<dyn LocalRunner> {
    let core = core_gate::tables::core_decl().unwrap();
    let forms = Forms::of(&core, &[], &[]);
    fenced_runner_with_forms(Arc::new(forms)).unwrap()
}

fn instance() -> RunnerInstance {
    RunnerInstance::new([2; 32])
}

fn start(runner: &mut dyn LocalRunner, source: &str) -> RunnerStep {
    let code = source.as_bytes();
    let start = RunnerStart::new(
        ContentHash::of(code),
        vec![],
        FENCE_JS_IN_PROGRAM,
        vec![READ, SET, PLAIN],
    );
    runner.start(CALLER, instance(), &start, code)
}

fn resume(
    runner: &mut dyn LocalRunner,
    waiting: RunnerStep,
    step: u32,
    import: Name,
    args: Vec<u8>,
    answer: ImportAnswer,
) -> RunnerStep {
    assert_eq!(
        waiting,
        RunnerStep::Import {
            instance: instance(),
            step,
            import,
            args
        }
    );
    runner.resume(CALLER, &waiting.resume_with(answer).unwrap())
}

fn finished(step: RunnerStep) -> serde_json::Value {
    let RunnerStep::Done { output } = step else {
        panic!("guest did not finish: {step:?}");
    };
    serde_json::from_slice(&output).unwrap()
}

#[test]
fn read_write_and_caught_denial_in_one_guest() {
    let mut runner = runner();
    let source = r#"
        const setting = {
            read: async (input) => globalThis.__callVerb("setting.read", input),
            set: async (input) => globalThis.__callVerb("setting.set", input),
        };
        const read = await setting.read("setting.value");
        const write = await setting.set({
            key: read.key, place: "Vault", value: {Int: read.value.Int + 1}
        });
        try {
            await setting.read(read.key);
        } catch (err) {
            finish([read, write, err instanceof Denied, err instanceof Error,
                    err.name, err.word, err.message]);
        }
    "#;
    let read = ValueInForce {
        key: KEY,
        value: Value::Int(41),
        source: Source::Default,
        standing: SlotStanding::Empty,
        mark: Some(SetBy::Normal),
    };
    let write = SlotValue {
        key: KEY,
        place: SettingPlace::Vault,
        value: Value::Int(42),
    };
    let change = Change {
        direction: Direction::Changed,
        relation: RowRelation::Own,
        signed: true,
    };
    let key = postcard::to_allocvec(&KEY).unwrap();
    let first = start(&mut *runner, source);
    let second = resume(
        &mut *runner,
        first,
        1,
        READ,
        key.clone(),
        ImportAnswer::Answered {
            output: postcard::to_allocvec(&read).unwrap(),
        },
    );
    let third = resume(
        &mut *runner,
        second,
        2,
        SET,
        postcard::to_allocvec(&write).unwrap(),
        ImportAnswer::Answered {
            output: postcard::to_allocvec(&change).unwrap(),
        },
    );
    let done = resume(
        &mut *runner,
        third,
        3,
        READ,
        key,
        ImportAnswer::Refused {
            word: MISSING_POWER,
        },
    );
    assert_eq!(
        finished(done),
        json!([
            read,
            change,
            true,
            true,
            "Denied",
            "grant.missing_power",
            "grant.missing_power"
        ])
    );
}

#[test]
fn invalid_form_and_invalid_name_never_yield() {
    let mut runner = runner();
    let source = r#"
        const caught = [];
        for (const verb of ["setting.set", "not a name"]) {
            try {
                await globalThis.__callVerb(verb, {key: "setting.value"});
            } catch (err) {
                caught.push([err instanceof Denied, err.name, err.word]);
            }
        }
        finish(caught);
    "#;
    let denied = json!([true, "Denied", "host.door_frame"]);
    assert_eq!(
        finished(start(&mut *runner, source)),
        json!([denied, denied])
    );
}

#[test]
fn untyped_imports_and_answer_not_at_hand() {
    let mut runner = runner();
    let source = r#"
        const find = input => globalThis.__callVerb("notes.note.find", input);
        const a = await find("café");
        const b = await find();
        try {
            await find(null);
        } catch (e) {
            finish([a, b, e instanceof Denied, e.word, e.message]);
        }
    "#;
    let first = start(&mut *runner, source);
    let second = resume(
        &mut *runner,
        first,
        1,
        PLAIN,
        "café".as_bytes().to_vec(),
        ImportAnswer::Answered {
            output: br#"{"n":3}"#.to_vec(),
        },
    );
    let third = resume(
        &mut *runner,
        second,
        2,
        PLAIN,
        vec![],
        ImportAnswer::Answered {
            output: b"plain text".to_vec(),
        },
    );
    let done = resume(
        &mut *runner,
        third,
        3,
        PLAIN,
        vec![],
        ImportAnswer::DoneNotAtHand {
            word: ANSWER_WITHHELD,
        },
    );
    assert_eq!(
        finished(done),
        json!([{"n":3}, "plain text", true, ANSWER_WITHHELD, ANSWER_WITHHELD])
    );
}

const CALL: &str = "await globalThis.__callVerb('setting.read', 'setting.value');";

#[test]
fn uncaught_denial_traps_and_guest_errors_are_distinct() {
    let mut runner = runner();
    let first = start(&mut *runner, CALL);
    let refused = resume(
        &mut *runner,
        first,
        1,
        READ,
        postcard::to_allocvec(&KEY).unwrap(),
        ImportAnswer::Refused {
            word: MISSING_POWER,
        },
    );
    assert_eq!(
        refused,
        RunnerStep::Trapped {
            word: GUEST_TRAPPED
        }
    );
    let source = r#"
        const caught = [];
        try {
            missingGlobal();
        } catch (e) {
            caught.push([e instanceof ReferenceError, e instanceof Denied]);
        }
        try {
            throw new Error("denied");
        } catch (e) {
            caught.push([e instanceof Error, e instanceof Denied]);
        }
        finish(caught);
    "#;
    assert_eq!(
        finished(start(&mut *runner, source)),
        json!([[true, false], [true, false]])
    );
}

#[test]
fn drop_waiting_guest_and_reuse_runner() {
    let mut runner = runner();
    let first = start(&mut *runner, CALL);
    let resume = first
        .resume_with(ImportAnswer::Refused {
            word: MISSING_POWER,
        })
        .unwrap();
    let dropping = Instant::now();
    runner.drop_guest(
        CALLER,
        &RunnerDrop {
            instance: instance(),
        },
    );
    assert!(dropping.elapsed() < Duration::from_secs(5));
    assert_eq!(
        runner.resume(CALLER, &resume),
        RunnerStep::Trapped {
            word: STEP_NOT_WAITING
        }
    );
    assert_eq!(finished(start(&mut *runner, "finish([1])")), json!([1]));
}

#[test]
fn loop_after_resume_is_bounded_and_runner_recovers() {
    let mut runner = runner();
    let first = start(&mut *runner, &format!("{CALL} while (true) {{}}"));
    let started = Instant::now();
    let end = resume(
        &mut *runner,
        first,
        1,
        READ,
        postcard::to_allocvec(&KEY).unwrap(),
        ImportAnswer::Answered {
            output: b"null".to_vec(),
        },
    );
    assert!(
        matches!(
            end,
            RunnerStep::OutOfBudget { .. } | RunnerStep::Trapped { .. }
        ),
        "{end:?}"
    );
    assert!(started.elapsed() < Duration::from_secs(5));
    assert_eq!(finished(start(&mut *runner, "finish([2])")), json!([2]));
}
