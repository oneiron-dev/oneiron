//! A test that runs itself again in a process of its own (`native::in_a_house`) waits for that process until a deadline,
//! and not for ever.

use proofs_host::native::in_a_house_within;
use proofs_host::program::PATIENCE;
use std::panic::catch_unwind;
use std::path::Path;
use std::time::Duration;

/// The process is gone, and the failure names the deadline and says what the process had printed.
#[test]
fn a_test_run_again_that_never_ends_is_killed_at_its_deadline() {
    const NEVER_ENDS: &str = "PROOFS_NEVER_ENDS";
    if std::env::var_os(NEVER_ENDS).is_some() {
        println!("pid {}", std::process::id());
        // Far past the deadline, yet not for ever: this test ends even where the deadline does not hold.
        std::thread::sleep(PATIENCE);
        return;
    }
    let test = "a_test_run_again_that_never_ends_is_killed_at_its_deadline";
    let deadline = Duration::from_secs(5);
    let env = [(NEVER_ENDS, "1")];
    let failed = catch_unwind(|| in_a_house_within(module_path!(), test, &env, deadline).is_none());
    let why = failed.expect_err("a process that does not end fails the test");
    let why = why.downcast_ref::<String>().expect("its words");
    assert!(why.contains(&format!("{deadline:?}")), "{why}");
    let (_, pid) = why.split_once("pid ").expect("what the process printed");
    let pid = pid.lines().next().expect("its number");
    assert!(!Path::new("/proc").join(pid).exists(), "{pid} runs on");
}
