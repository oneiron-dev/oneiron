//! The local port boundary, and code mode feedback through a real Gate and runner.

use core_gate::types::{LocalPort, Receipt};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::base::{Id, Purpose};
use core_pack_api::decls::setting::{SettingPlace, SlotValue, Value};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::View;
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, HookOutcome,
    HookPoint, Pin, PortAnswer, PortCall, PortDecl, PortOperation, Reach, VerbDecl, Version,
    runner,
};
use host_home as _;
use host_node::Host;
use host_node::typecheck::{CodeModeChecker, DEFAULT_TSRS_REL_PATH, default_tsrs_path};
use pack_code_mode::forms::{
    self, CheckerRequest, CodeSource, Execute, MAX_TYPE_DIAGNOSTICS, RunAnswer, RunNamed, RunState,
    TypeDiagnostic, TypeDiagnostics, TypecheckStatus,
};
use pack_code_mode::typed_prepare::ProgramLanguage;
use pack_code_mode::{checker, keys, kinds, verbs, words};
use proofs_host::{Build, Vault, done, open, owner_answer_on_host, owner_call, refused};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

fn with_ports(v: &mut Vault, ports: impl FnOnce(&mut core_gate::Ports)) -> Host {
    v.close();
    let mut opening = v.machine.opening();
    opening.compiled = v.build.compiled.clone();
    opening.bodies = v.build.bodies.clone();
    ports(&mut opening.ports);
    open(opening)
}

const PORT: Name = Name::new("shelf.port");
const LOCAL: Name = Name::new("shelf.port.local");
const PLAIN: Name = Name::new("shelf.port.plain");
const FORM: Name = Name::new("shelf.bytes");
const ASK: Name = Name::new("probe.ask");

fn shelf() -> Declaration {
    let mut d = Declaration::new(Name::new("shelf"), Version::new(1, 0, 0));
    d.ports_offered.push(
        PortDecl::new(PORT, FORM, FORM)
            .with(PortOperation::new(LOCAL, Reach::Inside, FORM, FORM).host_filled())
            .with(PortOperation::new(PLAIN, Reach::Inside, FORM, FORM)),
    );
    d
}

#[test]
fn install_rejects_a_pack_filling_a_host_operation() {
    let mut d = shelf();
    d.body = BodyForm::Compiled;
    d.ports_filled.push(PORT);
    d.verbs
        .push(VerbDecl::read(Name::new("shelf.fill"), FORM, FORM).filling(PORT, LOCAL));
    let mut v = Vault::open(Build::default());
    let frame = ActInput {
        args: d.encode(),
        ..ActInput::default()
    };
    let place = Place::whole_world(Id::of(Purpose::new("vault.log_place"), &[]));
    let why = refused(v.owner_frame(Name::new("pack.install"), frame, place));
    assert_eq!(why.word.as_str(), "pack.filler_entry");
    assert!(why.why.contains("which the host fills"));
}

struct Echo;

impl LocalPort for Echo {
    fn call(&self, operation: &Name, request: &[u8]) -> Result<Vec<u8>, Refusal> {
        assert_eq!(operation, &LOCAL);
        Ok(request.to_vec())
    }
}

fn probe() -> Declaration {
    let mut d = Declaration::new(Name::new("probe"), Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.verbs.push(
        VerbDecl::read(ASK, FORM, FORM)
            .calling(PORT, PLAIN)
            .calling(PORT, LOCAL),
    );
    d
}

struct Probe;

impl CompiledBody for Probe {
    fn pin(&self) -> Pin {
        probe().pin()
    }

    fn call(
        &self,
        _: &Name,
        cx: &ActContext,
        _: &dyn View,
        _: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let call = |line| match core.call_port(&line, b"echo", None) {
            PortAnswer::Answered(bytes) => bytes,
            PortAnswer::Refused(r) => r.word.as_str().as_bytes().to_vec(),
            other => panic!("unexpected local answer: {other:?}"),
        };
        let local = PortCall::new(PORT, LOCAL);
        assert_eq!(
            call(PortCall::new(PORT, PLAIN)),
            b"gate.port_names_no_filler"
        );
        assert_eq!(
            call(local.clone().filled_by(Name::new("probe"))),
            b"gate.not_available_here"
        );
        assert_eq!(call(local.clone().at(cx.place)), b"gate.not_available_here");
        // A missing tool refuses this call, not the act that reports it.
        Ok(Answer {
            output: call(local),
            ..Answer::default()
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

#[test]
fn only_marked_operations_on_an_open_route_reach_the_tool() {
    let build = Build::default()
        .with_declaration(shelf())
        .with_pack(probe(), Probe);
    let mut v = Vault::open(build);
    v.install(&shelf());
    v.install(&probe());
    let ask = |host: &mut Host, id| owner_call(host, id, "probe.ask", &()).0;
    assert_eq!(ask(v.host(), "no tool"), b"gate.not_available_here");
    let mut host = with_ports(&mut v, |ports| {
        ports.local.insert(PORT, Arc::new(Echo));
    });
    assert_eq!(ask(&mut host, "with tool"), b"echo");
    owner_call(&mut host, "close route", "pack.switch_off", &shelf().name);
    assert_eq!(ask(&mut host, "closed"), b"pack.route_halted");
}

#[test]
fn only_execute_declares_the_host_check() {
    let d = pack_code_mode::declaration();
    let op = d.ports_offered[0].operation(&checker::CHECK).unwrap();
    assert!(op.is_host_filled());
    assert!(!op.leaves_vault());
    let line = PortCall::new(checker::PORT, checker::CHECK);
    let callers: Vec<_> = d
        .verbs
        .iter()
        .filter(|v| v.ports.contains(&line))
        .map(|v| v.name.clone())
        .collect();
    assert_eq!(callers, [verbs::EXECUTE]);
}

fn code_mode(tool: Option<Arc<dyn LocalPort>>) -> (Vault, Host) {
    let d = pack_code_mode::declaration();
    let mut v = Vault::open(Build::default().with_pack(d.clone(), pack_code_mode::body()));
    v.install(&d);
    v.never_ask_for_reversible_work();
    done(
        v.set(None, keys::OUTSIDE_CODE_REVIEW, Value::Bool(false)),
        &Name::new("setting.set"),
    );
    let host = with_ports(&mut v, |ports| {
        ports.runner = host_node::program::fenced_runner();
        if let Some(tool) = tool {
            ports.local.insert(checker::PORT, tool);
        }
    });
    (v, host)
}

fn program(language: ProgramLanguage, code: &str) -> Execute {
    Execute {
        code: code.into(),
        language,
        input: vec![],
        source: CodeSource::Vault,
        imports: vec![],
        framed: vec![],
    }
}

const TS: &str = "const n: number = 'ran'; finish(n);";

fn execute(host: &mut Host, id: &str, args: &Execute) -> (RunAnswer, Receipt) {
    let (output, receipt) = owner_call(host, id, "codemode.execute", args);
    (forms::read(&output).unwrap(), receipt)
}

fn finished(host: &mut Host, id: &str) -> (RunAnswer, Receipt) {
    let result = execute(host, id, &program(ProgramLanguage::TypeScript, TS));
    assert_eq!(result.0.state, RunState::Finished);
    assert_eq!(result.0.output, b"ran");
    assert_eq!(result.0.calls, 0);
    result
}

#[test]
fn omitted_tool_and_missing_binary_are_both_unavailable() {
    let missing = CodeModeChecker::with_binary("/nonexistent/tsrs");
    let tools: [Option<Arc<dyn LocalPort>>; 2] = [None, Some(Arc::new(missing))];
    for tool in tools {
        let (_v, mut host) = code_mode(tool);
        let (answer, _) = finished(&mut host, "optional");
        assert_eq!(answer.type_diagnostics, TypeDiagnostics::unavailable());
    }
}

struct Checks(AtomicUsize);

impl LocalPort for Checks {
    fn call(&self, operation: &Name, bytes: &[u8]) -> Result<Vec<u8>, Refusal> {
        assert!(runner::run_deadline().is_none());
        assert_eq!(operation, &checker::CHECK);
        let request = forms::read::<CheckerRequest>(bytes).unwrap();
        assert_eq!(request.program_ts, TS);
        assert!(request.declarations_dts.contains("namespace memory"));
        let mut reply = TypeDiagnostics::default();
        reply.status = match self.0.fetch_add(1, Ordering::SeqCst) {
            0 => {
                let diagnostic = TypeDiagnostic {
                    line: 1,
                    column: 7,
                    code: "TS2322".into(),
                    message: "feedback only, never stored".into(),
                };
                reply.diagnostics = vec![diagnostic; MAX_TYPE_DIAGNOSTICS + 3];
                reply.truncated = 2;
                TypecheckStatus::Checked
            }
            1 => TypecheckStatus::TimedOut,
            2 => TypecheckStatus::Oversize,
            3 => TypecheckStatus::Failed,
            4 => return Ok(vec![255]),
            5 => return Err(Refusal::new(core_gate::words::NOT_AVAILABLE_HERE, "absent")),
            _ => panic!("unexpected checker call"),
        };
        Ok(forms::encode(&reply))
    }
}

fn set(host: &mut Host, key: Name, value: Value) {
    let slot = SlotValue {
        key: key.clone(),
        place: SettingPlace::Vault,
        value,
    };
    owner_call(
        host,
        &format!("{key}:{:?}", slot.value),
        "setting.set",
        &slot,
    );
}

#[test]
fn bounded_feedback_after_the_deadline_adds_no_call_or_stored_answer() {
    let tool = Arc::new(Checks(AtomicUsize::new(0)));
    let (v, mut host) = code_mode(Some(tool.clone()));
    let (checked, first) = finished(&mut host, "feedback");
    let answer = checked.type_diagnostics;
    assert_eq!(answer.status, TypecheckStatus::Checked);
    assert_eq!(answer.diagnostics.len(), 64);
    assert_eq!(answer.truncated, 5);
    set(&mut host, keys::TYPECHECK, Value::Name(Name::new("off")));
    let (off, second) = finished(&mut host, "off");
    assert_eq!(off.type_diagnostics, TypeDiagnostics::off());
    assert_eq!(tool.0.load(Ordering::SeqCst), 1);
    host.close();
    let rows = v.machine.stored_rows();
    let receipts: Vec<Receipt> = rows
        .iter()
        .filter(|(_, row)| row.kind == core_gate::kinds::KIND_RECEIPT)
        .map(|(_, row)| row.read_in_form().unwrap())
        .collect();
    for outer in [first, second] {
        let inner: Vec<_> = receipts
            .iter()
            .filter(|r| r.outer == Some(outer.call))
            .map(|r| r.verb.as_str())
            .collect();
        assert_eq!(inner, ["pack.list_verbs"]);
    }
    assert!(
        !v.machine
            .a_stored_body_holds(b"feedback only, never stored")
    );
}

#[test]
fn checker_failures_and_unreadable_answers_do_not_fail_a_run() {
    let tool = Arc::new(Checks(AtomicUsize::new(1)));
    let (_v, mut host) = code_mode(Some(tool));
    for (id, status) in [
        ("slow", TypecheckStatus::TimedOut),
        ("large", TypecheckStatus::Oversize),
        ("failed", TypecheckStatus::Failed),
        ("bad bytes", TypecheckStatus::Failed),
        ("refusal", TypecheckStatus::Unavailable),
    ] {
        let (answer, _) = finished(&mut host, id);
        assert_eq!(answer.type_diagnostics.status, status);
    }
}

#[test]
fn no_check_for_other_languages_or_a_resume_with_an_empty_journal() {
    let tool = Arc::new(Checks(AtomicUsize::new(0)));
    let (_v, mut host) = code_mode(Some(tool.clone()));
    let js = program(ProgramLanguage::JavaScript, "finish('js');");
    let py = program(ProgramLanguage::Python, "answer = 40 + 2\n");
    for (id, args) in [("js", js), ("py", py)] {
        let (answer, _) = execute(&mut host, id, &args);
        assert_eq!(answer.state, RunState::Finished);
        assert_eq!(answer.type_diagnostics, TypeDiagnostics::not_checked());
    }
    set(&mut host, keys::TYPECHECK, Value::Name(Name::new("off")));
    let trap = program(ProgramLanguage::TypeScript, "throw new Error('trap');");
    let (failed, _) = execute(&mut host, "trap", &trap);
    assert!(matches!(failed.state, RunState::Failed { .. }));
    assert_eq!(failed.type_diagnostics, TypeDiagnostics::off());
    set(
        &mut host,
        keys::TYPECHECK,
        Value::Name(Name::new("feedback")),
    );
    let named = RunNamed { run: failed.run };
    let (output, _) = owner_call(&mut host, "resume", "codemode.resume", &named);
    let resumed = forms::read::<RunAnswer>(&output).unwrap();
    assert_eq!(
        resumed.type_diagnostics,
        TypeDiagnostics::not_checked_on_resume()
    );
    assert_eq!(tool.0.load(Ordering::SeqCst), 0);
}

#[test]
fn syntax_refuses_before_storage_and_parking_skips_the_check() {
    let tool = Arc::new(Checks(AtomicUsize::new(0)));
    let (v, mut host) = code_mode(Some(tool.clone()));
    let bad = program(ProgramLanguage::TypeScript, "const n: = 1;");
    let why = refused(owner_answer_on_host(
        &mut host,
        "syntax",
        "codemode.execute",
        &bad,
    ));
    assert_eq!(why.word, words::SCRIPT_REFUSED);
    set(&mut host, keys::OUTSIDE_CODE_REVIEW, Value::Bool(true));
    let (parked, _) = execute(
        &mut host,
        "review",
        &program(ProgramLanguage::TypeScript, TS),
    );
    assert_eq!(parked.state, RunState::AwaitingReview);
    assert_eq!(parked.type_diagnostics, TypeDiagnostics::not_checked());
    assert_eq!(tool.0.load(Ordering::SeqCst), 0);
    host.close();
    let runs = v
        .machine
        .stored_rows()
        .into_iter()
        .filter(|(_, r)| r.kind == kinds::RUN)
        .count();
    assert_eq!(runs, 1, "only the parked run is stored");
}

fn live_check(checker: &CodeModeChecker, code: &str) -> TypeDiagnostics {
    let request = CheckerRequest {
        declarations_dts: "declare const input: string;".into(),
        program_ts: code.into(),
    };
    let bytes = forms::encode(&request);
    let start = Instant::now();
    let output = checker.call(&checker::CHECK, &bytes).unwrap();
    eprintln!("fenced tsrs: {:?}", start.elapsed());
    let result = forms::read::<TypeDiagnostics>(&output).unwrap();
    assert_eq!(result.status, TypecheckStatus::Checked);
    result
}

#[test]
fn live_checker_preserves_program_coordinates_and_bounds_its_own_reply() {
    let checker = if default_tsrs_path().is_file() {
        CodeModeChecker::native()
    } else {
        // The sealed box has a scratch HOME, with the read-only tools beside Cargo's home.
        let cargo = std::path::PathBuf::from(std::env::var_os("CARGO_HOME").unwrap());
        CodeModeChecker::with_binary(cargo.parent().unwrap().join(DEFAULT_TSRS_REL_PATH))
    };
    let bad = live_check(&checker, "\nconst answer: number = input;");
    assert_eq!(bad.diagnostics.len(), 1);
    let d = &bad.diagnostics[0];
    assert_eq!((d.line, d.column, d.code.as_str()), (2, 7, "TS2322"));
    assert_eq!(bad.truncated, 0);
    let good = live_check(&checker, "const answer: string = input;");
    assert!(good.diagnostics.is_empty());
    let many: String = (0..67)
        .map(|n| format!("const v{n}: number = input;\n"))
        .collect();
    let bounded = live_check(&checker, &many);
    assert_eq!(bounded.diagnostics.len(), 64);
    assert_eq!(bounded.truncated, 3);
}
