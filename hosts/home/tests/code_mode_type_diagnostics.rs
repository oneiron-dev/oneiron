//! The local port boundary, and code mode feedback through a real Gate and runner.

use core_gate::types::{LocalPort, Receipt};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::{SettingPlace, SlotValue, Value};
use core_pack_api::rows::store::View;
use core_pack_api::{
    ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint,
    Pin, PortAnswer, PortCall, PortDecl, PortOperation, Reach, VerbDecl, Version,
};
use host_home as _;
use host_node::Host;
use host_node::typecheck::{CodeModeChecker, DEFAULT_TSRS_REL_PATH, default_tsrs_path};
use pack_code_mode::forms::{
    self, CheckerRequest, CodeSource, Execute, RunAnswer, RunState, TypeDiagnostics,
    TypecheckStatus,
};
use pack_code_mode::typed_prepare::ProgramLanguage;
use pack_code_mode::{checker, keys};
use proofs_host::{Build, Vault, done, open, owner_call};
use std::sync::Arc;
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
