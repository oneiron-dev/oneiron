//! The code runner of the program: each fence by its name, and JavaScript in the process itself.

use core_base::register::Name;
use core_gate::types::LocalRunner;
use core_pack_api::runner::{self, FENCE_IN_PROGRAM, FENCE_JS_IN_PROGRAM};
use core_pack_api::{ContentHash, RunnerInstance, RunnerStart, RunnerStep};
use host_node::child::FENCE_NOT_PROVED;
use host_node::fenced_code::GUEST_TRAPPED;
use host_node::program::fenced_runner;
use std::time::{Duration, Instant};

fn start(runner: &mut dyn LocalRunner, fence: Name, code: &str, input: &[u8]) -> RunnerStep {
    let code = code.as_bytes();
    let start = RunnerStart::new(ContentHash::of(code), input.to_vec(), fence, vec![]);
    runner.start([1; 32], RunnerInstance::new([2; 32]), &start, code)
}

fn js(runner: &mut dyn LocalRunner, code: &str, input: &[u8]) -> String {
    match start(runner, FENCE_JS_IN_PROGRAM, code, input) {
        RunnerStep::Done { output } => String::from_utf8(output).unwrap(),
        other => panic!("{other:?}"),
    }
}

/// The page faults of this process's children that have ended, and no child that lives: a child started counts.
#[cfg(target_os = "linux")]
fn childrens_faults() -> [String; 2] {
    assert!(
        std::fs::read("/proc/thread-self/children")
            .unwrap()
            .is_empty()
    );
    let stat = std::fs::read_to_string("/proc/self/stat").unwrap();
    let fields = stat.rsplit_once(") ").unwrap().1;
    let mut fields = fields.split_whitespace().map(str::to_owned);
    [fields.nth(8).unwrap(), fields.nth(1).unwrap()]
}

#[test]
fn both_fences_and_javascript_steps_without_children() {
    let mut runner = fenced_runner().unwrap();
    let runner = &mut *runner;
    let (python, text) =
        runner::with_trap_text(|| start(runner, FENCE_IN_PROGRAM, "print('python')", b""));
    assert!(
        text.is_none(),
        "the valid Python program cannot raise a guest exception"
    );
    match python {
        RunnerStep::Done { output } => assert_eq!(output, b"python\n"),
        // macOS can terminate the sealed copy of /usr/bin/python3 before it starts.
        #[cfg(target_os = "macos")]
        RunnerStep::Trapped { word } => assert_eq!(word, GUEST_TRAPPED),
        other => panic!("unexpected Python result: {other:?}"),
    }
    for (fence, code, word) in [
        (FENCE_IN_PROGRAM, "const a = 1;", GUEST_TRAPPED),
        (Name::new("sandbox.fence.unknown"), "", FENCE_NOT_PROVED),
    ] {
        assert_eq!(
            start(runner, fence, code, b""),
            RunnerStep::Trapped { word }
        );
    }

    // Python runs in a child; JavaScript starts none.
    #[cfg(target_os = "linux")]
    let before = childrens_faults();
    let sum = "console.log('no'); finish('first'); finish(String(await Promise.resolve(BigInt(input) + 1n)))";
    assert_eq!(js(runner, sum, b"9007199254740993"), "9007199254740994");
    assert_eq!(
        js(runner, "console.log(input, 3); console.log('end')", b"new"),
        "new 3\nend"
    );
    let text = "\"; throw Error(); // ' `${foo}` \\ \0\t\n\r\u{2028}\u{2029} \u{2603}";
    assert_eq!(js(runner, "finish(input)", text.as_bytes()), text);
    let isolated = r#"
        for (const name of ['process','require','fetch','std','os','previous']) if (name in globalThis) throw Error(name);
        globalThis.previous = true;
        const errors = [];
        for (const op of [
            () => sandbox.fs.read_file('/etc/passwd'),
            () => sandbox.credential.call({operation:'read', credentialHandle:'missing', args:{}}),
            () => oneiron.random.bytes(1048577),
        ]) try { await op(); } catch (e) { errors.push(String(e).includes('denied')); }
        finish([errors, Date.now(), Math.random()]);
    "#;
    let first = js(runner, isolated, b"");
    assert!(
        first.starts_with("[[true,true,true],1700000000000,"),
        "{first}"
    );
    assert_eq!(js(runner, isolated, b""), first);
    for code in ["def f(x):\n    return x", "input = 'changed'"] {
        assert_eq!(
            start(runner, FENCE_JS_IN_PROGRAM, code, b""),
            RunnerStep::Trapped {
                word: GUEST_TRAPPED
            }
        );
    }

    let full = "x".repeat(1 << 20);
    assert_eq!(js(runner, "finish(input)", full.as_bytes()), full);
    let over = " ".repeat((1 << 20) + 1);
    let long = " ".repeat((4 << 20) + 1);
    let takes = "const kept = []; while (kept.length < 40) kept.push(new Uint8Array(1024 * 1024)); finish(1)";
    for (code, input) in [
        ("while (true) {}", ""),
        (takes, ""),
        (&long, ""),
        ("finish('no')", &over),
    ] {
        let began = Instant::now();
        let end = start(runner, FENCE_JS_IN_PROGRAM, code, input.as_bytes());
        assert!(
            matches!(
                end,
                RunnerStep::Trapped { .. } | RunnerStep::OutOfBudget { .. }
            ),
            "{end:?}"
        );
        assert_eq!(js(runner, "finish('ok')", b""), "ok");
        assert!(began.elapsed() < Duration::from_secs(5));
    }
    #[cfg(target_os = "linux")]
    assert_eq!(childrens_faults(), before);
}

#[test]
fn a_nested_budget_cannot_extend_the_parent_or_change_a_later_host_call() {
    let mut host = fenced_runner().unwrap();
    let ordinary = Duration::from_secs(600);
    runner::with_run_deadline(500, || {
        let end = runner::run_deadline();
        runner::with_run_deadline(60_000, || assert_eq!(runner::run_deadline(), end));
        runner::with_run_deadline(0, || {
            assert!(runner::run_expired());
            assert_eq!(runner::limit_wait(ordinary), Duration::ZERO);
            let step = start(&mut *host, FENCE_JS_IN_PROGRAM, "finish('late')", b"");
            assert!(matches!(step, RunnerStep::OutOfBudget { .. }), "{step:?}");
        });
        assert_eq!(runner::run_deadline(), end);
    });
    assert_eq!(js(&mut *host, "finish('ok')", b""), "ok");
    assert_eq!(
        (runner::run_deadline(), runner::limit_wait(ordinary)),
        (None, ordinary)
    );
}
