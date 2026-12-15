//! Exercise the public runner, including both dispatch names, in the same process.

use core_base::register::Name;
use core_gate::types::LocalRunner;
use core_pack_api::runner::{FENCE_IN_PROGRAM, FENCE_JS_IN_PROGRAM};
use core_pack_api::{ContentHash, RunnerInstance, RunnerStart, RunnerStep};
use host_node::child::FENCE_NOT_PROVED;
use host_node::fenced_code::GUEST_TRAPPED;
use host_node::fenced_js::QuickJs;
use host_node::program::fenced_runner;
use std::time::{Duration, Instant};

fn start(runner: &mut dyn LocalRunner, fence: Name, code: &str, input: &[u8]) -> RunnerStep {
    let bytes = code.as_bytes();
    let request = RunnerStart::new(ContentHash::of(bytes), input.to_vec(), fence, vec![]);
    runner.start([1; 32], RunnerInstance::new([2; 32]), &request, bytes)
}

fn js(runner: &mut dyn LocalRunner, code: &str, input: &[u8]) -> String {
    let result = start(runner, FENCE_JS_IN_PROGRAM, code, input);
    let RunnerStep::Done { output } = result else {
        panic!("JS did not finish: {result:?}");
    };
    String::from_utf8(output).unwrap()
}

const PLAIN_JS: &str = r#"
    const add = a => b => a + b;
    let value = JSON.parse(input);
    console.log('not the answer');
    finish('first');
    value.n = String(await Promise.resolve(add(1n)(BigInt(value.n))));
    finish(JSON.stringify(value));
"#;

fn dispatch(runner: &mut dyn LocalRunner) {
    assert_eq!(
        start(runner, FENCE_IN_PROGRAM, "print('python')", b""),
        RunnerStep::Done {
            output: b"python\n".to_vec()
        },
    );
    let trapped = RunnerStep::Trapped {
        word: GUEST_TRAPPED,
    };
    assert_eq!(start(runner, FENCE_IN_PROGRAM, PLAIN_JS, b""), trapped);
    assert_eq!(
        start(
            runner,
            Name::new("sandbox.fence.unknown"),
            "finish('no')",
            b""
        ),
        RunnerStep::Trapped {
            word: FENCE_NOT_PROVED
        },
    );
}

fn plain_javascript(runner: &mut dyn LocalRunner) {
    assert_eq!(
        start(runner, FENCE_JS_IN_PROGRAM, "def f(x):\n    return x", b""),
        RunnerStep::Trapped {
            word: GUEST_TRAPPED
        }
    );
    assert_eq!(
        js(runner, PLAIN_JS, br#"{"n":"9007199254740993"}"#),
        r#"{"n":"9007199254740994"}"#,
    );
    let text = "\"; throw Error(); // ' `${foo}` \\ \0\t\n\r\u{2028}\u{2029} ☃ 🐈";
    assert_eq!(js(runner, "finish(input)", text.as_bytes()), text);
    assert_eq!(
        js(runner, "console.log(input, 3); console.log('end')", b"new"),
        "new 3\nend"
    );
    assert_eq!(js(runner, "console.log('ignored'); finish('')", b""), "");
    assert_eq!(
        start(
            runner,
            FENCE_JS_IN_PROGRAM,
            "input = 'changed'",
            b"original"
        ),
        RunnerStep::Trapped {
            word: GUEST_TRAPPED
        },
    );
}

fn isolated(runner: &mut dyn LocalRunner) {
    let code = r#"
        for (const name of ['process','require','fetch','std','os','previous']) {
            if (name in globalThis) throw Error(name);
        }
        globalThis.previous = true;
        const errors = [];
        for (const op of [
            () => sandbox.fs.read_file('/etc/passwd'),
            () => sandbox.credential.call({operation:'read', credentialHandle:'missing', args:{}}),
            () => oneiron.random.bytes(1048577),
        ]) {
            try {
                await op();
            } catch (e) {
                errors.push(String(e));
            }
        }
        finish([errors, Date.now(), Date.now(), Math.random(), Math.random()]);
    "#;
    let first = js(runner, code, b"");
    let result: serde_json::Value = serde_json::from_str(&first).unwrap();
    let errors = result[0].as_array().unwrap();
    assert_eq!(errors.len(), 3, "{first}");
    for error in errors {
        assert!(error.as_str().unwrap().contains("denied"), "{first}");
    }
    assert_eq!(result[1], 1_700_000_000_000_u64);
    assert_eq!(result[1], result[2]);
    assert_ne!(result[3], result[4]);
    assert_eq!(js(runner, code, b""), first);
}

fn limit_and_recovery(runner: &mut dyn LocalRunner, name: &str, source: &str, input: &[u8]) {
    let start_time = Instant::now();
    let result = start(runner, FENCE_JS_IN_PROGRAM, source, input);
    let elapsed = start_time.elapsed();
    assert!(
        matches!(
            result,
            RunnerStep::Trapped { .. } | RunnerStep::OutOfBudget { .. }
        ),
        "{name}: {result:?}"
    );
    assert!(elapsed < Duration::from_secs(5), "{name}: {elapsed:?}");
    let next = Instant::now();
    assert_eq!(
        js(runner, "finish('ok:' + input)", name.as_bytes()),
        format!("ok:{name}")
    );
    let recovery = next.elapsed();
    eprintln!("{name}: {elapsed:?} ({result:?}), recovery: {recovery:?}");
    assert!(recovery < Duration::from_secs(5));
}

fn limits(runner: &mut dyn LocalRunner) {
    limit_and_recovery(runner, "loop", "while (true) {}", b"");
    let allocation = r#"
        const kept = [];
        while (kept.length < 40) kept.push(new Uint8Array(1024 * 1024));
        finish(kept.length);
    "#;
    limit_and_recovery(runner, "allocation", allocation, b"");
    // The inclusive limit accepts a full message, even over several finish frames.
    let full = "x".repeat(1 << 20);
    assert_eq!(js(runner, "finish(input)", full.as_bytes()), full);
    let oversized = " ".repeat((1 << 20) + 1);
    limit_and_recovery(runner, "source", &oversized, b"");
    limit_and_recovery(runner, "input", "finish('no')", oversized.as_bytes());
}

// Check both live children and Linux's cumulative page faults of reaped children
// (proc_pid_stat fields 11 and 13), so even a process gone before return counts.
#[cfg(target_os = "linux")]
fn child_faults() -> (u64, u64) {
    assert!(
        std::fs::read("/proc/thread-self/children")
            .unwrap()
            .is_empty()
    );
    let stat = std::fs::read_to_string("/proc/self/stat").unwrap();
    let fields: Vec<_> = stat
        .rsplit_once(") ")
        .unwrap()
        .1
        .split_whitespace()
        .collect();
    (
        fields[11 - 3].parse().unwrap(),
        fields[13 - 3].parse().unwrap(),
    )
}

#[test]
fn both_fences_and_javascript_steps_without_children() {
    let mut runner = fenced_runner().expect("registered code runner");
    dispatch(&mut *runner);
    // Python admission and execution use a child. Measure only JavaScript steps.
    #[cfg(target_os = "linux")]
    let before = child_faults();
    plain_javascript(&mut *runner);
    isolated(&mut *runner);
    limits(&mut *runner);
    #[cfg(target_os = "linux")]
    assert_eq!(child_faults(), before);
}

#[test]
fn corrupt_component_is_rejected_by_the_host_pin() {
    let mut bytes =
        include_bytes!("../../../components/code-run-quickjs/artifacts/quickjs-first-party.wasm")
            .to_vec();
    bytes[0] ^= 1;
    let err = QuickJs::from_component(&bytes)
        .err()
        .expect("corrupt component accepted");
    assert!(err.to_string().contains("pin"));
}
