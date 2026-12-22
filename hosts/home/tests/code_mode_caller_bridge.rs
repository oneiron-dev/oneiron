//! The real Gate and both host interpreters. Only the target pack is a fixture.
use core_gate::core_body::{
    part_a::{memory, setting},
    part_b::grant,
};
use core_gate::types::LocalRunner;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::{classes, effects};
use core_pack_api::decls::grant::{Holder, Reach, pack_holder, powers};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{RecordBody, RecordId, record_key};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::View;
use core_pack_api::runner::{self, GuestStep, ImportAnswer, InProgramFence, InProgramGuest};
use core_pack_api::{
    ActContext, Answer, BodyForm, CompiledBody, ContentHash, CoreCalls, Declaration, HookOutcome,
    HookPoint, Pin, RunnerInstance, RunnerStart, RunnerStep, Undo, VerbDecl, Version,
};
use host_home as _;
use host_node::forms::Forms;
use host_node::program::fenced_runner_with_forms;
use pack_code_mode::call_journal::{CallAnswer, JournalEntry};
use pack_code_mode::forms::{Execute, RunAnswer, RunNamed, RunState, RunStatus};
use pack_code_mode::typed_prepare::{MAX_PREPARED_BYTES, ProgramLanguage};
use pack_code_mode::{call_key, keys, kinds, verbs, words};
use proofs_host::{Build, LetIn, Vault, done, refused};
use serde_json::json;
use std::sync::Arc;

const READ: Name = Name::new("probe.read");
const REMOVE: Name = Name::new("probe.remove");
const DIRECT: Name = Name::new("pack.switch_off");

fn probe() -> Declaration {
    let mut d = Declaration::new(Name::new("probe"), Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.verbs.push(VerbDecl::read(READ, READ, READ));
    // Only the effect makes this direct-only outside a caller program.
    d.verbs.push(VerbDecl::write(
        REMOVE,
        READ,
        READ,
        classes::ERASE,
        Undo::OneWay,
        &[effects::ERASE],
    ));
    d
}

struct Probe;

impl CompiledBody for Probe {
    fn pin(&self) -> Pin {
        probe().pin()
    }

    fn call(
        &self,
        verb: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &[u8],
        _: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        assert_eq!(verb, &READ, "remove must be held before the body");
        Ok(Answer {
            output: b"ok".to_vec(),
            ..Default::default()
        })
    }

    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        unreachable!()
    }
}

// Build takes individual fences. Adapt the host's registered runner to that interface;
// the outer runner still checks each program's own import list.
struct Fence(Name);
struct Guest {
    runner: Box<dyn LocalRunner>,
    step: RunnerStep,
}

impl InProgramFence for Fence {
    fn load(
        &self,
        code: &[u8],
        input: &[u8],
        _: &mut u64,
    ) -> Result<Box<dyn InProgramGuest>, Name> {
        let forms = Forms::of(&core_gate::tables::core_decl().unwrap(), &[], &[]);
        let mut runner = fenced_runner_with_forms(Arc::new(forms)).unwrap();
        let start = RunnerStart::new(
            ContentHash::of(code),
            input.to_vec(),
            self.0.clone(),
            vec![memory::READ_BY_KIND, READ, REMOVE, DIRECT],
        );
        let step = runner.start([1; 32], RunnerInstance::new([2; 32]), &start, code);
        Ok(Box::new(Guest { runner, step }))
    }
}

impl InProgramGuest for Guest {
    fn step(&mut self, answer: Option<ImportAnswer>, _: &mut u64) -> GuestStep {
        if let Some(answer) = answer {
            self.step = self
                .runner
                .resume([1; 32], &self.step.resume_with(answer).unwrap());
        }
        match self.step.clone() {
            RunnerStep::Done { output } => GuestStep::Done { output },
            RunnerStep::Import { import, args, .. } => GuestStep::Import { import, args },
            RunnerStep::Trapped { word } => GuestStep::Trapped { word },
            RunnerStep::OutOfBudget { .. } => GuestStep::OutOfFuel,
        }
    }
}

fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("codemode.caller_bridge"), &[b"home"]))
}

fn setup() -> Vault {
    let mut build = Build::default()
        .with_pack(pack_code_mode::declaration(), pack_code_mode::body())
        .with_pack(probe(), Probe);
    for fence in [runner::FENCE_IN_PROGRAM, runner::FENCE_JS_IN_PROGRAM] {
        build = build.with_in_program_runner(fence.clone(), Arc::new(Fence(fence)));
    }
    let mut v = Vault::open(build);
    v.install(&pack_code_mode::declaration());
    v.install(&probe());
    v.never_ask_for_reversible_work();
    done(
        v.set(None, keys::OUTSIDE_CODE_REVIEW, Value::Bool(false)),
        &setting::SET,
    );
    v
}

fn starter(v: &mut Vault) -> LetIn {
    let caller = v.let_in("caller-bridge-0001", None);
    v.give(
        Holder::person(caller.person),
        None,
        &[verbs::EXECUTE, verbs::RESUME, powers::READ],
        Reach::At(home()),
    );
    caller
}

fn program(language: Option<&str>, code: &str, imports: &[Name]) -> Execute {
    let mut args = json!({
        "source": "Vault", "code": code, "input": b"41", "imports": imports, "framed": []
    });
    if let Some(language) = language {
        args["language"] = json!(language);
    }
    serde_json::from_value(args).unwrap()
}

fn check_language(v: &mut Vault, answer: &RunAnswer, expected: Option<&str>) {
    let run = answer.run;
    let (_, row) = v
        .stored_rows()
        .into_iter()
        .find(|(key, _)| *key == record_key(RecordId(run)))
        .unwrap();
    let record = row.read::<RecordBody>().unwrap();
    assert_eq!(record.fields.get("language").map(String::as_str), expected);
    v.reopen();
    let status: RunStatus = v.owner(verbs::STATUS, &RunNamed { run }, home());
    assert_eq!(status.state, answer.state);
}

fn first_call(v: &mut Vault, answer: &RunAnswer) -> CallAnswer {
    let (_, row) = v
        .stored_rows()
        .into_iter()
        .find(|(key, _)| *key == call_key(answer.run, 0))
        .unwrap();
    v.reopen();
    row.read_in_form::<JournalEntry>().unwrap().answer
}

#[test]
fn omitted_language_runs_typescript_and_javascript_can_shadow_outer_bindings() {
    let mut v = setup();
    let caller = starter(&mut v);
    let code = "const n: number = Number(input); finish(String(n + 1));";
    let typed = program(None, code, &[]);
    assert_eq!(typed.language, ProgramLanguage::TypeScript);
    let answer: RunAnswer = v.done_by(Some(caller.key), verbs::EXECUTE, &typed, home());
    assert_eq!(answer.state, RunState::Finished);
    assert_eq!(answer.output, b"42");
    check_language(&mut v, &answer, Some("typescript"));

    let code = r#"const pack = 'shadow';
        const input = 'local';
        var rows = await memory.read_by_kind({kind: 'codemode.run', limit: 1});
        finish(pack + ':' + input + ':' + rows.length); // last line"#;
    let js = program(Some("javascript"), code, &[memory::READ_BY_KIND]);
    let answer: RunAnswer = v.done_by(Some(caller.key), verbs::EXECUTE, &js, home());
    assert_eq!(answer.state, RunState::Finished);
    assert_eq!(answer.calls, 1);
    assert_eq!(answer.output, b"shadow:local:1");
    check_language(&mut v, &answer, Some("javascript"));
}

#[test]
fn a_bad_program_leaves_no_run_even_when_review_would_park_it() {
    let mut v = setup();
    done(
        v.set(None, keys::OUTSIDE_CODE_REVIEW, Value::Bool(true)),
        &setting::SET,
    );
    let mut bad_input = program(None, "finish(input)", &[]);
    bad_input.input = vec![0xff];
    let too_big = " ".repeat(MAX_PREPARED_BYTES + 1);
    for (args, word) in [
        (program(None, "const n: = 1;", &[]), words::SCRIPT_REFUSED),
        (
            program(Some("javascript"), "const n: number = 1;", &[]),
            words::SCRIPT_REFUSED,
        ),
        (program(None, &too_big, &[]), words::SCRIPT_REFUSED),
        (bad_input, words::INPUT_UNREADABLE),
    ] {
        let refusal = refused(v.owner_answer(verbs::EXECUTE, &args, home()));
        assert_eq!(refusal.word, word);
    }
    assert!(
        !v.stored_rows()
            .iter()
            .any(|(_, row)| row.kind == kinds::RUN)
    );
}

#[test]
fn revocation_removes_the_name_and_the_power_even_if_the_pack_can_read() {
    let mut v = setup();
    let caller = starter(&mut v);
    let holder = Holder::person(caller.person);
    let reach = Reach::At(home());
    v.give(holder, None, &[READ], reach);
    let read = program(
        Some("javascript"),
        "finish(await probe.read(null))",
        &[READ],
    );
    let answer: RunAnswer = v.done_by(Some(caller.key), verbs::EXECUTE, &read, home());
    assert_eq!(answer.output, b"ok");

    // Stop before the first import. After reopen, resume must rebuild the surface
    // and judge even a call made by the retained verb name with the new Grant.
    let code = r#"if (typeof probe !== 'undefined') throw Error('still granted');
        try {
            await globalThis.__callVerb('probe.read', null);
        } catch (e) {
            finish(e.word);
        }"#;
    let args = program(Some("javascript"), code, &[READ]);
    let stopped: RunAnswer = v.done_by(Some(caller.key), verbs::EXECUTE, &args, home());
    assert!(matches!(stopped.state, RunState::Failed { .. }));
    assert_eq!(stopped.calls, 0);
    check_language(&mut v, &stopped, Some("javascript"));
    let named = RunNamed { run: stopped.run };
    let other = v.owner_answer(verbs::RESUME, &named, home());
    assert_eq!(refused(other).word, words::NOT_YOUR_RUN);

    let shown: grant::Shown = v.owner(grant::SHOW, &(), home());
    let (given, _) = shown
        .grants
        .iter()
        .find(|(g, _)| g.holder == holder && g.powers.contains(&READ))
        .unwrap();
    let taken = v.owner_answer(grant::TAKE_BACK, &given.id, home());
    v.done_or_confirmed(taken, &grant::TAKE_BACK);
    v.give(pack_holder(&pack_code_mode::PACK), None, &[READ], reach);
    let denied: RunAnswer = v.done_by(Some(caller.key), verbs::RESUME, &named, home());
    assert_eq!(denied.state, RunState::Finished);
    assert_eq!(denied.output, b"grant.missing_power");
    assert_eq!(
        first_call(&mut v, &denied),
        CallAnswer::GateRefused {
            word: "grant.missing_power".into(),
        }
    );
}

#[test]
fn python_retains_its_record_format_and_only_the_guarded_effect_reaches_check_in() {
    let mut v = setup();
    let direct = program(Some("python"), "pack.switch_off('')", &[DIRECT]);
    let denied: RunAnswer = v.owner(verbs::EXECUTE, &direct, home());
    assert_eq!(
        first_call(&mut v, &denied),
        CallAnswer::GateRefused {
            word: "gate.direct_only".into(),
        }
    );
    let guarded = program(Some("python"), "probe.remove('')", &[REMOVE]);
    let answer: RunAnswer = v.owner(verbs::EXECUTE, &guarded, home());
    assert!(matches!(
        answer.state,
        RunState::EndedOnHeld { held: Some(_) }
    ));
    assert_eq!(answer.calls, 1);
    assert_eq!(first_call(&mut v, &answer), CallAnswer::Held);
    check_language(&mut v, &answer, None);
}
