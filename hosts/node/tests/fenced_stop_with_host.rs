//! A stopped command and its descendants must all stop writing, even after the host disappears.

#[path = "native_stop/program.rs"]
mod program;

use core_base::fingerprint::{Id, Purpose};
use core_gate::effect::{OutsidePort, SendOutcome};
use core_pack::organ::frames;
use host_node::outside::ProcessPort;
use program::{body, encode, request};
use proofs_host::program::{PATIENCE, said, wait_for, wait_within};
use serde_json::Value;
use std::fs;
use std::io::{self, Write};
use std::os::fd::AsRawFd;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};
use tempfile::tempdir;

const HOST_NODE_BIN: &str = env!("CARGO_BIN_EXE_host-node");
const HEARTBEAT_CMD: &str = "trap '' TERM; while true; do echo tick >> heart; sleep 0.05; done";
const BACKGROUND_HEARTBEAT_CMD: &str = concat!(
    "(trap '' TERM; while true; do echo tick >> heart; sleep 0.05; done) ",
    "</dev/null >/dev/null 2>&1 & sleep 60",
);
const BACKGROUND_FENCED_HEARTBEAT_CMD: &str = concat!(
    "if [ -c /dev/null ]; then ",
    "(trap '' TERM; while true; do echo tick >> heart; sleep 0.05; done) ",
    "</dev/null >/dev/null 2>&1 & ",
    "else ",
    "(trap '' TERM; while true; do echo tick >> heart; sleep 0.05; done) ",
    "<&- >bg.out 2>&1 & ",
    "fi; sleep 60",
);
const ISOLATED_NATIVE_STOP_ENV: &str = "ONEIRON_FENCED_STOP_ISOLATED_TMP";
const STOP_WITHIN: Duration = Duration::from_secs(3);

const HOST_WATCH_FD: libc::c_int = 42;
const QUIET: Duration = Duration::from_millis(450);
const BOTH: &[&str] = &["heart_setsid", "heart_job"];
const HEART: &[&str] = &["heart"];

struct ChildGroupGuard(Option<Child>);

impl Drop for ChildGroupGuard {
    fn drop(&mut self) {
        if let Some(mut child) = self.0.take() {
            let pgid = child.id() as libc::pid_t;
            #[allow(unsafe_code)]
            // SAFETY: `child` was spawned with `process_group(0)` and has not been reaped yet.
            unsafe {
                let _ = libc::kill(-pgid, libc::SIGKILL);
            }
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

struct Work {
    dir: tempfile::TempDir,
    hearts: Vec<PathBuf>,
}

impl Work {
    fn new(names: &[&str]) -> Self {
        let dir = tempdir().unwrap();
        let hearts = names.iter().map(|name| dir.path().join(name)).collect();
        Self { dir, hearts }
    }

    fn running(&self) {
        for heart in &self.hearts {
            let initial = fs::metadata(heart).map_or(0, |m| m.len());
            wait_for("fenced heartbeat to grow", || {
                let n = fs::metadata(heart).ok()?.len();
                (n > initial && n >= 10).then_some(())
            });
        }
    }

    fn stopped(&self, within: Duration) {
        if self.hearts.is_empty() {
            return;
        }
        let size = || {
            self.hearts
                .iter()
                .map(|heart| fs::metadata(heart).unwrap().len())
                .collect::<Vec<_>>()
        };
        let mut last = size();
        assert!(last.iter().all(|n| *n > 0), "missing heartbeat: {last:?}");
        let mut quiet = Instant::now();
        let deadline = quiet + within;
        loop {
            thread::sleep(Duration::from_millis(50));
            let current = size();
            if current != last {
                assert!(
                    Instant::now() < deadline,
                    "{:?} changed from {last:?} to {current:?}",
                    self.hearts
                );
                last = current;
                quiet = Instant::now();
            } else if quiet.elapsed() >= QUIET {
                break;
            }
        }
    }
}

fn attach_inherited_fd(command: &mut Command, src_fd: libc::c_int, target_fd: libc::c_int) {
    let attach = move || {
        #[allow(unsafe_code)]
        // SAFETY: replace the intended target in the child's private descriptor table.
        if unsafe { libc::dup2(src_fd, target_fd) } < 0 {
            return Err(std::io::Error::last_os_error());
        }
        #[allow(unsafe_code)]
        // SAFETY: F_SETFD takes integer flags on the descriptor just installed.
        if unsafe { libc::fcntl(target_fd, libc::F_SETFD, 0) } < 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(())
    };
    #[allow(unsafe_code)]
    // SAFETY: the callback uses only async-signal-safe dup2, fcntl and errno.
    unsafe {
        command.pre_exec(attach)
    };
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Route {
    Guest,
    Runner,
    WithScratch,
}

#[derive(Clone, Copy)]
enum End {
    Exit(i32),
    Probe(&'static str),
    StdinEof,
    HostEof,
    Term,
    Kill,
}

use End::*;
use Route::*;

fn check(route: Route, script: &str, hearts: &[&str], end: End) {
    let work = Work::new(hearts);
    let tmp = tempdir().unwrap();
    let mut cmd = Command::new(HOST_NODE_BIN);
    cmd.env("TMPDIR", tmp.path())
        .stdout(Stdio::piped())
        .process_group(0);
    let scratch = (route == WithScratch).then(|| tempdir().unwrap());
    let pipe = matches!(end, HostEof | Probe(_)).then(|| io::pipe().unwrap());

    if route == Guest {
        cmd.arg("sandbox-guest")
            .arg(work.dir.path())
            .arg("--sh")
            .stdin(Stdio::piped())
            .stderr(Stdio::null());
    } else {
        cmd.args(["sandbox-run", "--sh"])
            .stdin(Stdio::null())
            .stderr(Stdio::piped());
        if let Some(dir) = &scratch {
            cmd.arg("--admit")
                .arg(format!("tmp:{}", dir.path().display()));
        }
        if let Some((rd, _)) = &pipe {
            cmd.arg("--host-fd").arg(HOST_WATCH_FD.to_string());
            attach_inherited_fd(&mut cmd, rd.as_raw_fd(), HOST_WATCH_FD);
        }
        cmd.arg(work.dir.path()).arg(script);
    }

    let mut group = ChildGroupGuard(Some(cmd.spawn().unwrap()));
    let child = group.0.as_mut().unwrap();
    let writer = pipe.map(|(_, writer)| writer);
    if route == Guest {
        let mut payload = vec![0x42; 16];
        payload.extend_from_slice(format!("20\0{script}").as_bytes());
        let stdin = child.stdin.as_mut().unwrap();
        stdin.write_all(&frames(&payload, 1 << 16)).unwrap();
        stdin.flush().unwrap();
    }
    if !matches!(end, Exit(_) | Probe(_)) {
        work.running();
    }

    // In the host-EOF case only the death-watch pipe closes. The guest still has its stdin.
    match end {
        StdinEof => drop(child.stdin.take().unwrap()),
        HostEof => drop(writer.unwrap()),
        Term => {
            #[allow(unsafe_code)]
            // SAFETY: the test owns this live, unreaped child.
            let rc = unsafe { libc::kill(child.id() as libc::pid_t, libc::SIGTERM) };
            assert_eq!(rc, 0);
        }
        Kill => child.kill().unwrap(),
        Exit(_) | Probe(_) => {}
    }
    let limit = match end {
        Exit(_) if route == Guest => Duration::from_secs(5),
        Exit(_) | Probe(_) => PATIENCE,
        _ => STOP_WITHIN,
    };
    wait_within(limit, "sandbox exit", || child.try_wait().unwrap());
    let out = group.0.take().unwrap().wait_with_output().unwrap();
    let receipt = |code| {
        assert!(out.status.success(), "{out:?}");
        let value: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(value["exit"], code, "{value}");
        value
    };
    match end {
        Exit(_) if route == Guest => assert!(out.status.success(), "{out:?}"),
        Exit(code) => {
            receipt(code);
        }
        Probe(expected) => assert_eq!(receipt(0)["last"], expected),
        StdinEof | HostEof => assert!(!out.status.success(), "{out:?}"),
        Term => assert_eq!(out.status.code(), Some(128 + libc::SIGTERM)),
        Kill => assert_eq!(out.status.signal(), Some(libc::SIGKILL)),
    }
    work.stopped(STOP_WITHIN);
    if matches!(end, HostEof | Term) {
        for entry in tmp.path().read_dir().unwrap() {
            let name = entry.unwrap().file_name();
            assert!(
                !name.as_encoded_bytes().starts_with(b"oneiron-build-"),
                "leaked {name:?}"
            );
        }
    }
}

// Each native port needs a private TMPDIR and ONEIRON_PROGRAM without mutating process-wide state.
fn isolated(test: &str, run: impl FnOnce()) {
    if std::env::var_os(ISOLATED_NATIVE_STOP_ENV).is_some() {
        assert_eq!(std::env::var("ONEIRON_PROGRAM").unwrap(), HOST_NODE_BIN);
        return run();
    }
    let dir = tempdir().unwrap();
    let test = module_path!()
        .split_once("::")
        .map_or(test.to_owned(), |(_, path)| format!("{path}::{test}"));
    let child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", &test, "--nocapture"])
        .env("ONEIRON_PROGRAM", HOST_NODE_BIN)
        .env("TMPDIR", dir.path())
        .env(ISOLATED_NATIVE_STOP_ENV, "1")
        .output()
        .unwrap();
    assert!(said(child).contains("1 passed"), "child did not run {test}");
}

fn revoke(purpose: &'static str, script: &str, hearts: &[&str]) {
    let work = Work::new(hearts);
    let act = Id::of(Purpose::new(purpose), &[b"act"]);
    let bytes = encode(&request(act, work.dir.path(), script, false));
    let revoked = Arc::new(AtomicBool::new(false));
    let read = Arc::clone(&revoked);
    let far = Instant::now() + Duration::from_secs(30);
    let port = ProcessPort::default().with_native_stop(act, &bytes, far, move || {
        (!read.load(Ordering::SeqCst)).then_some(far)
    });
    thread::scope(|scope| {
        let run = scope.spawn(|| port.send(act, &bytes));
        work.running();
        let at = Instant::now();
        revoked.store(true, Ordering::SeqCst);
        let outcome = run.join().unwrap();
        assert!(at.elapsed() < Duration::from_secs(5), "{outcome:?}");
        if matches!(outcome, SendOutcome::Sent { .. }) {
            assert_ne!(body(outcome)["exit"], 0);
        }
    });
    work.stopped(Duration::ZERO);
}

fn setsid_spawn_snippet(heart_name: &str, ready_name: &str) -> String {
    let body = format!(
        "trap '' TERM; echo ok > {ready_name}; i=0; while [ \\$i -lt 400 ]; do echo tick >> {heart_name}; sleep 0.05; i=\\$((i + 1)); done"
    );
    format!(
        concat!(
            "if command -v setsid >/dev/null 2>&1; then ",
            "setsid /bin/sh -c \"{body}\" </dev/null >/dev/null 2>&1 & ",
            "else ",
            "perl -MPOSIX=setsid -e 'setsid(); exec @ARGV' /bin/sh -c \"{body}\" </dev/null >/dev/null 2>&1 & ",
            "fi",
        ),
        body = body,
    )
}

fn double_fork_cleared_env_daemon_snippet(heart_name: &str, ready_name: &str) -> String {
    let body = format!(
        "trap '' TERM; echo ok > {ready_name}; i=0; while [ \\$i -lt 400 ]; do echo tick >> {heart_name}; sleep 0.05; i=\\$((i + 1)); done"
    );
    format!(
        concat!(
            "if command -v setsid >/dev/null 2>&1; then ",
            "( setsid env -i PATH=/usr/local/bin:/usr/bin:/bin /bin/sh -c \"{body}\" </dev/null >{ready_name}.log 2>&1 & exit 0 ); ",
            "else ",
            "perl -MPOSIX=setsid -e '",
            "my $p = fork(); exit 0 if $p; die unless defined $p; ",
            "setsid(); ",
            "my $g = fork(); exit 0 if $g; die unless defined $g; ",
            "open STDIN, \"<\", \"/dev/null\" or close STDIN; ",
            "open STDOUT, \">\", $ARGV[0]; open STDERR, \">&STDOUT\"; ",
            "exec \"/usr/bin/env\", \"-i\", \"PATH=/usr/local/bin:/usr/bin:/bin\", \"/bin/sh\", \"-c\", $ARGV[1];",
            "' {ready_name}.log \"{body}\"; ",
            "fi",
        ),
        body = body,
        ready_name = ready_name,
    )
}

fn job_control_spawn_snippet(heart_name: &str) -> String {
    format!(
        "set -m; (trap '' TERM; i=0; while [ $i -lt 400 ]; do echo tick >> {heart_name}; sleep 0.05; i=$((i + 1)); done) </dev/null >/dev/null 2>&1 &"
    )
}

fn descendants(parent: &str) -> String {
    format!(
        "{}; {} {parent}",
        setsid_spawn_snippet("heart_setsid", "ready_setsid"),
        job_control_spawn_snippet("heart_job")
    )
}

#[test]
fn sandbox_guest_ends_trapped_command_when_stdin_closes() {
    check(Guest, HEARTBEAT_CMD, HEART, StdinEof);
}

#[test]
fn sandbox_guest_ends_trapped_background_grandchild_when_stdin_closes() {
    check(Guest, BACKGROUND_HEARTBEAT_CMD, HEART, StdinEof);
}

#[test]
fn sandbox_run_sigterm_stops_trapped_fenced_command() {
    check(Runner, HEARTBEAT_CMD, HEART, Term);
}

#[test]
fn sandbox_run_sigkill_stops_trapped_fenced_command() {
    check(Runner, HEARTBEAT_CMD, HEART, Kill);
}

#[test]
fn sandbox_run_sigkill_stops_trapped_background_grandchild() {
    check(Runner, BACKGROUND_FENCED_HEARTBEAT_CMD, HEART, Kill);
}

#[test]
fn native_stop_revoke_stops_trapped_fenced_command() {
    isolated("native_stop_revoke_stops_trapped_fenced_command", || {
        revoke("test.fenced_stop_with_host", HEARTBEAT_CMD, HEART);
    });
}

#[test]
fn sandbox_guest_and_sandbox_run_normal_exit_kill_setsid_daemon() {
    let script = format!(
        "{}; while [ ! -f ready ]; do sleep 0.02; done; sleep 0.1; exit 0",
        setsid_spawn_snippet("heart", "ready")
    );
    for route in [Guest, WithScratch] {
        check(route, &script, HEART, Exit(0));
    }
}

#[test]
fn sandbox_guest_stdin_close_kills_setsid_and_job_control_descendants() {
    check(Guest, &descendants("sleep 60"), BOTH, StdinEof);
}

#[test]
fn sandbox_run_sigterm_and_native_stop_kill_setsid_and_job_control_descendants() {
    isolated(
        "sandbox_run_sigterm_and_native_stop_kill_setsid_and_job_control_descendants",
        || {
            let script = descendants("sleep 60");
            check(WithScratch, &script, BOTH, Term);
            revoke(
                "test.fenced_stop_with_host.setsid_native_stop",
                &script,
                BOTH,
            );
        },
    );
}

#[test]
fn sandbox_run_host_fd_eof_kills_guest_and_descendants_without_closing_guest_stdin() {
    let probe = format!("( : <&{HOST_WATCH_FD} ) 2>/dev/null && echo LEAKED || echo CLEAN");
    check(
        WithScratch,
        &format!("bash -c '{probe}'"),
        &[],
        Probe("CLEAN"),
    );
    let control = format!("bash -c 'exec {HOST_WATCH_FD}</dev/null; {probe}'");
    check(WithScratch, &control, &[], Probe("LEAKED"));

    let script = descendants(
        "trap '' TERM; i=0; while [ $i -lt 400 ]; do echo tick >> heart_fg; sleep 0.05; i=$((i + 1)); done",
    );
    check(
        WithScratch,
        &script,
        &["heart_fg", "heart_setsid", "heart_job"],
        HostEof,
    );
}

#[test]
fn fenced_double_fork_cleared_env_daemon_is_killed_on_normal_exit_host_kill_and_revoke() {
    isolated(
        "fenced_double_fork_cleared_env_daemon_is_killed_on_normal_exit_host_kill_and_revoke",
        || {
            let daemon = double_fork_cleared_env_daemon_snippet("heart", "ready");
            for code in [0, 7] {
                let cmd = format!(
                    "{daemon}; while [ ! -f ready ] || [ ! -s heart ]; do sleep 0.02; done; exit {code}"
                );
                check(WithScratch, &cmd, HEART, Exit(code));
            }
            let cmd = format!("{daemon}; while [ ! -f ready ]; do sleep 0.02; done; sleep 60");
            for end in [Kill, HostEof] {
                check(WithScratch, &cmd, HEART, end);
            }
            revoke(
                "test.fenced_stop_with_host.double_fork_native_stop",
                &cmd,
                HEART,
            );
        },
    );
}
