//! End-to-end proofs for row `macos-fenced-command-ends-with-its-host`:
//! verifies from outside that a fenced command trapping `SIGTERM` stops writing to its workspace
//! when `sandbox-guest`'s `stdin` closes, when `sandbox-run` receives `SIGTERM` or `SIGKILL`, or
//! when a `ProcessPort::with_native_stop` lease is revoked (and leaves no `oneiron-build-*` temp
//! directory behind on `SIGTERM`).

use core_base::fingerprint::{Id, Purpose};
use core_gate::effect::{OutsidePort, SendOutcome, WireRequest};
use core_pack::organ::frames;
use core_pack_api::FarAnswer;
use host_node::outside::ProcessPort;
use proofs_host::program::wait_for;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::fs;
use std::io::Write;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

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

struct ChildGroupGuard(Option<Child>);

impl ChildGroupGuard {
    fn new(child: Child) -> Self {
        Self(Some(child))
    }

    fn id(&self) -> u32 {
        self.0.as_ref().expect("child still owned").id()
    }

    fn take_stdin(&mut self) -> Option<std::process::ChildStdin> {
        self.0.as_mut().and_then(|c| c.stdin.take())
    }

    fn wait_within(&mut self, limit: Duration) -> Option<ExitStatus> {
        let child = self.0.as_mut()?;
        let deadline = Instant::now() + limit;
        loop {
            match child.try_wait() {
                Ok(Some(status)) => {
                    self.0 = None;
                    return Some(status);
                }
                Ok(None) => {
                    if Instant::now() >= deadline {
                        return None;
                    }
                    thread::sleep(Duration::from_millis(20));
                }
                Err(_) => return None,
            }
        }
    }
}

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

fn heart_len(heart: &Path) -> u64 {
    fs::metadata(heart).map(|m| m.len()).unwrap_or(0)
}

fn wait_heart_grows(heart: &Path) {
    let initial = heart_len(heart);
    wait_for("fenced heartbeat file to grow", || {
        let now = heart_len(heart);
        (now > initial && now >= 10).then_some(())
    });
}

fn assert_heart_stops_growing(heart: &Path, within: Duration) {
    let deadline = Instant::now() + within;
    let quiet_window = Duration::from_millis(450);
    let mut last_len = heart_len(heart);
    let mut quiet_since = Instant::now();
    loop {
        thread::sleep(Duration::from_millis(50));
        let now_len = heart_len(heart);
        if now_len != last_len {
            assert!(
                Instant::now() < deadline,
                "heart kept growing past {within:?} ({last_len} -> {now_len} bytes)"
            );
            last_len = now_len;
            quiet_since = Instant::now();
        } else if quiet_since.elapsed() >= quiet_window {
            return;
        }
    }
}

fn build_copy_dirs(dir: &Path) -> BTreeSet<String> {
    fs::read_dir(dir)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|name| name.starts_with("oneiron-build-"))
        .collect()
}

fn signal_pid(pid: u32, sig: libc::c_int) {
    #[allow(unsafe_code)]
    // SAFETY: `pid` is a live unreaped child process owned by this test.
    let rc = unsafe { libc::kill(pid as libc::pid_t, sig) };
    assert_eq!(rc, 0, "kill({pid}, {sig}) failed");
}

#[test]
fn sandbox_guest_ends_trapped_command_when_stdin_closes() {
    let dir = tempfile::tempdir().expect("workspace tempdir");
    let run_tmp = tempfile::tempdir().expect("isolated temp dir for sandbox-guest");
    let heart = dir.path().join("heart");

    let child = Command::new(HOST_NODE_BIN)
        .arg("sandbox-guest")
        .arg(dir.path())
        .arg("--sh")
        .env("TMPDIR", run_tmp.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .expect("spawn sandbox-guest");
    let mut guard = ChildGroupGuard::new(child);

    let mut payload = vec![0x42u8; 16];
    payload.extend_from_slice(format!("20\0{HEARTBEAT_CMD}").as_bytes());
    let framed = frames(&payload, 1 << 16);

    let mut stdin = guard.take_stdin().expect("sandbox-guest stdin");
    stdin.write_all(&framed).expect("write framed request");
    stdin.flush().expect("flush framed request");

    wait_heart_grows(&heart);

    // Closing stdin simulates parent death without relying on Linux PR_SET_PDEATHSIG.
    drop(stdin);

    let status = guard
        .wait_within(STOP_WITHIN)
        .expect("sandbox-guest must exit promptly when stdin closes");
    assert!(
        !status.success(),
        "sandbox-guest must not report success after parent stdin EOF: {status:?}"
    );
    assert_heart_stops_growing(&heart, STOP_WITHIN);
}

#[test]
fn sandbox_guest_ends_trapped_background_grandchild_when_stdin_closes() {
    let dir = tempfile::tempdir().expect("workspace tempdir");
    let run_tmp = tempfile::tempdir().expect("isolated temp dir for sandbox-guest");
    let heart = dir.path().join("heart");

    let child = Command::new(HOST_NODE_BIN)
        .arg("sandbox-guest")
        .arg(dir.path())
        .arg("--sh")
        .env("TMPDIR", run_tmp.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .expect("spawn sandbox-guest");
    let mut guard = ChildGroupGuard::new(child);

    let mut payload = vec![0x42u8; 16];
    payload.extend_from_slice(format!("20\0{BACKGROUND_HEARTBEAT_CMD}").as_bytes());
    let framed = frames(&payload, 1 << 16);

    let mut stdin = guard.take_stdin().expect("sandbox-guest stdin");
    stdin.write_all(&framed).expect("write framed request");
    stdin.flush().expect("flush framed request");

    wait_heart_grows(&heart);

    // Outer `sh` dies on SIGTERM while the redirected background grandchild traps SIGTERM;
    // `sandbox-guest` must still tear down `-getpgrp()` with SIGKILL rather than exiting early.
    drop(stdin);

    let status = guard
        .wait_within(STOP_WITHIN)
        .expect("sandbox-guest must exit promptly when stdin closes");
    assert!(
        !status.success(),
        "sandbox-guest must not report success after parent stdin EOF: {status:?}"
    );
    assert_heart_stops_growing(&heart, STOP_WITHIN);
}

#[test]
fn sandbox_run_sigterm_stops_trapped_fenced_command() {
    let dir = tempfile::tempdir().expect("workspace tempdir");
    let run_tmp = tempfile::tempdir().expect("isolated temp dir for sandbox-run");
    let heart = dir.path().join("heart");

    let child = Command::new(HOST_NODE_BIN)
        .args(["sandbox-run", "--sh"])
        .arg(dir.path())
        .arg(HEARTBEAT_CMD)
        .env("TMPDIR", run_tmp.path())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .spawn()
        .expect("spawn sandbox-run");
    let mut guard = ChildGroupGuard::new(child);

    wait_heart_grows(&heart);
    signal_pid(guard.id(), libc::SIGTERM);

    let status = guard
        .wait_within(STOP_WITHIN)
        .expect("sandbox-run must exit within 3 s after SIGTERM");
    assert_eq!(
        status.code(),
        Some(128 + libc::SIGTERM),
        "sandbox-run must catch SIGTERM, revoke its guest, and exit with 128 + SIGTERM: {status:?}"
    );
    assert_heart_stops_growing(&heart, STOP_WITHIN);

    let leaked_isolated = build_copy_dirs(run_tmp.path());
    assert!(
        leaked_isolated.is_empty(),
        "oneiron-build-* dirs leaked in TMPDIR after SIGTERM: {leaked_isolated:?}"
    );
}

#[test]
fn sandbox_run_sigkill_stops_trapped_fenced_command() {
    let dir = tempfile::tempdir().expect("workspace tempdir");
    let run_tmp = tempfile::tempdir().expect("isolated temp dir for sandbox-run");
    let heart = dir.path().join("heart");

    let child = Command::new(HOST_NODE_BIN)
        .args(["sandbox-run", "--sh"])
        .arg(dir.path())
        .arg(HEARTBEAT_CMD)
        .env("TMPDIR", run_tmp.path())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .spawn()
        .expect("spawn sandbox-run");
    let mut guard = ChildGroupGuard::new(child);

    wait_heart_grows(&heart);
    signal_pid(guard.id(), libc::SIGKILL);

    let status = guard
        .wait_within(STOP_WITHIN)
        .expect("sandbox-run must reap after SIGKILL");
    assert!(!status.success(), "SIGKILLed sandbox-run must not succeed");
    assert_heart_stops_growing(&heart, STOP_WITHIN);
}

#[test]
fn sandbox_run_sigkill_stops_trapped_background_grandchild() {
    let dir = tempfile::tempdir().expect("workspace tempdir");
    let run_tmp = tempfile::tempdir().expect("isolated temp dir for sandbox-run");
    let heart = dir.path().join("heart");

    let child = Command::new(HOST_NODE_BIN)
        .args(["sandbox-run", "--sh"])
        .arg(dir.path())
        .arg(BACKGROUND_FENCED_HEARTBEAT_CMD)
        .env("TMPDIR", run_tmp.path())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .spawn()
        .expect("spawn sandbox-run");
    let mut guard = ChildGroupGuard::new(child);

    wait_heart_grows(&heart);
    signal_pid(guard.id(), libc::SIGKILL);

    let status = guard
        .wait_within(STOP_WITHIN)
        .expect("sandbox-run must reap after SIGKILL");
    assert!(!status.success(), "SIGKILLed sandbox-run must not succeed");
    assert_heart_stops_growing(&heart, STOP_WITHIN);
}

#[test]
fn native_stop_revoke_stops_trapped_fenced_command() {
    if std::env::var_os("ONEIRON_PROGRAM").as_deref() != Some(OsStr::new(HOST_NODE_BIN))
        || std::env::var_os(ISOLATED_NATIVE_STOP_ENV).is_none()
    {
        let run_tmp = tempfile::tempdir().expect("isolated temp dir for native_stop");
        let module = module_path!()
            .split_once("::")
            .map_or(String::new(), |(_, path)| format!("{path}::"));
        let out = Command::new(std::env::current_exe().expect("current test exe"))
            .args([
                "--exact",
                &format!("{module}native_stop_revoke_stops_trapped_fenced_command"),
                "--nocapture",
            ])
            .env("ONEIRON_PROGRAM", HOST_NODE_BIN)
            .env("TMPDIR", run_tmp.path())
            .env(ISOLATED_NATIVE_STOP_ENV, "1")
            .stdin(Stdio::null())
            .output()
            .expect("re-exec test with ONEIRON_PROGRAM");
        assert!(
            out.status.success(),
            "native_stop revoke test failed:\nstdout:\n{}\nstderr:\n{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr),
        );
        return;
    }

    let dir = tempfile::tempdir().expect("workspace tempdir");
    let heart = dir.path().join("heart");
    let act = Id::of(Purpose::new("test.fenced_stop_with_host"), &[b"act"]);
    let payload = json!({
        "worktree": dir.path(),
        "command": HEARTBEAT_CMD,
        "env": [],
        "keep": 20,
        "tree": false,
        "owners": false,
        "fenced": true,
    });
    let wire = WireRequest {
        act,
        number: 0,
        destination: "@this-machine".into(),
        method: "POST".into(),
        path: "/program/run".into(),
        query: vec![],
        headers: vec![],
        header: None,
        payload: payload.to_string().into_bytes(),
        is_look_up: false,
        within_ms: None,
    };
    let bytes = postcard::to_allocvec(&wire).expect("encode wire request");

    let revoked = Arc::new(AtomicBool::new(false));
    let revoked_read = Arc::clone(&revoked);
    let far = Instant::now() + Duration::from_secs(30);
    let port = ProcessPort::default().with_native_stop(act, &bytes, far, move || {
        (!revoked_read.load(Ordering::SeqCst)).then_some(far)
    });

    thread::scope(|scope| {
        let run = scope.spawn(|| port.send(act, &bytes));
        wait_heart_grows(&heart);
        let revoked_at = Instant::now();
        revoked.store(true, Ordering::SeqCst);
        let outcome = run.join().expect("native_stop send thread");
        let took = revoked_at.elapsed();
        assert!(
            took < Duration::from_secs(5),
            "native_stop revoke took too long: {took:?} ({outcome:?})"
        );
        if let SendOutcome::Sent { answer } = &outcome {
            let far_answer = FarAnswer::read(answer).expect("decode FarAnswer");
            let body: Value = serde_json::from_slice(&far_answer.body).expect("JSON body");
            assert_ne!(
                body["exit"],
                json!(0),
                "revoked fenced run must not succeed: {body}"
            );
        }
    });

    let settled = heart_len(&heart);
    thread::sleep(Duration::from_millis(450));
    assert_eq!(
        heart_len(&heart),
        settled,
        "heart kept growing after native_stop revoke returned"
    );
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

fn make_cloexec_pipe() -> (OwnedFd, OwnedFd) {
    let mut fds = [0 as libc::c_int; 2];
    #[allow(unsafe_code)]
    // SAFETY: `fds` is a valid 2-element `c_int` array for POSIX `pipe(2)`.
    let rc = unsafe { libc::pipe(fds.as_mut_ptr()) };
    assert_eq!(rc, 0, "pipe(2) failed");
    #[allow(unsafe_code)]
    // SAFETY: pipe succeeded; the read end is new and not owned elsewhere.
    let rd = unsafe { OwnedFd::from_raw_fd(fds[0]) };
    #[allow(unsafe_code)]
    // SAFETY: the write end is a distinct new descriptor, also taken only once.
    let wr = unsafe { OwnedFd::from_raw_fd(fds[1]) };
    for fd in [rd.as_raw_fd(), wr.as_raw_fd()] {
        #[allow(unsafe_code)]
        // SAFETY: `fd` is a valid open pipe descriptor owned above.
        unsafe {
            assert_eq!(libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC), 0);
        }
    }
    (rd, wr)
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
    unsafe { command.pre_exec(attach) };
}

#[test]
fn sandbox_guest_and_sandbox_run_normal_exit_kill_setsid_daemon() {
    let setsid_and_exit = format!(
        "{}; while [ ! -f ready ]; do sleep 0.02; done; sleep 0.1; exit 0",
        setsid_spawn_snippet("heart", "ready")
    );

    // 1. Standalone `sandbox-guest` (no Linux PID namespace): must kill the reparented `setsid`
    // daemon before returning its `exit: 0` receipt.
    {
        let dir = tempfile::tempdir().expect("workspace tempdir");
        let run_tmp = tempfile::tempdir().expect("isolated temp dir");
        let heart = dir.path().join("heart");

        let child = Command::new(HOST_NODE_BIN)
            .arg("sandbox-guest")
            .arg(dir.path())
            .arg("--sh")
            .env("TMPDIR", run_tmp.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .process_group(0)
            .spawn()
            .expect("spawn sandbox-guest");
        let mut guard = ChildGroupGuard::new(child);

        let mut payload = vec![0x42u8; 16];
        payload.extend_from_slice(format!("20\0{setsid_and_exit}").as_bytes());
        let framed = frames(&payload, 1 << 16);

        let mut stdin = guard.take_stdin().expect("sandbox-guest stdin");
        stdin.write_all(&framed).expect("write framed request");
        stdin.flush().expect("flush framed request");

        let status = guard
            .wait_within(Duration::from_secs(5))
            .expect("sandbox-guest must exit cleanly after normal exit 0");
        drop(stdin);
        assert!(
            status.success(),
            "sandbox-guest must succeed for exit 0: {status:?}"
        );
        assert!(
            heart_len(&heart) > 0,
            "setsid daemon must have started before sh exited 0"
        );
        assert_heart_stops_growing(&heart, STOP_WITHIN);
    }

    // 2. Full fenced `sandbox-run --sh`: `setsid` daemon must NOT outlive normal `exit 0`.
    {
        let dir = tempfile::tempdir().expect("workspace tempdir");
        let scratch = tempfile::tempdir().expect("scratch tempdir");
        let run_tmp = tempfile::tempdir().expect("isolated temp dir");
        let heart = dir.path().join("heart");
        let admit = format!("tmp:{}", scratch.path().display());

        let out = Command::new(HOST_NODE_BIN)
            .args(["sandbox-run", "--sh", "--admit", &admit])
            .arg(dir.path())
            .arg(&setsid_and_exit)
            .env("TMPDIR", run_tmp.path())
            .stdin(Stdio::null())
            .output()
            .expect("run sandbox-run");
        assert!(
            out.status.success(),
            "sandbox-run must succeed for exit 0: status={:?} stderr={}",
            out.status,
            String::from_utf8_lossy(&out.stderr)
        );
        let receipt: Value = serde_json::from_slice(&out.stdout).expect("JSON receipt");
        assert_eq!(receipt["exit"], json!(0), "receipt={receipt}");
        assert!(
            heart_len(&heart) > 0,
            "setsid daemon must have started before sh exited 0"
        );
        assert_heart_stops_growing(&heart, STOP_WITHIN);
    }
}

#[test]
fn sandbox_guest_stdin_close_kills_setsid_and_job_control_descendants() {
    let dir = tempfile::tempdir().expect("workspace tempdir");
    let run_tmp = tempfile::tempdir().expect("isolated temp dir");
    let heart_setsid = dir.path().join("heart_setsid");
    let heart_job = dir.path().join("heart_job");
    let cmd = format!(
        "{}; {} sleep 60",
        setsid_spawn_snippet("heart_setsid", "ready_setsid"),
        job_control_spawn_snippet("heart_job")
    );

    let child = Command::new(HOST_NODE_BIN)
        .arg("sandbox-guest")
        .arg(dir.path())
        .arg("--sh")
        .env("TMPDIR", run_tmp.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .expect("spawn sandbox-guest");
    let mut guard = ChildGroupGuard::new(child);

    let mut payload = vec![0x42u8; 16];
    payload.extend_from_slice(format!("20\0{cmd}").as_bytes());
    let framed = frames(&payload, 1 << 16);

    let mut stdin = guard.take_stdin().expect("sandbox-guest stdin");
    stdin.write_all(&framed).expect("write framed request");
    stdin.flush().expect("flush framed request");

    wait_heart_grows(&heart_setsid);
    wait_heart_grows(&heart_job);

    drop(stdin);

    let status = guard
        .wait_within(STOP_WITHIN)
        .expect("sandbox-guest must exit promptly when stdin closes");
    assert!(
        !status.success(),
        "sandbox-guest must not succeed after parent stdin EOF: {status:?}"
    );
    assert_heart_stops_growing(&heart_setsid, STOP_WITHIN);
    assert_heart_stops_growing(&heart_job, STOP_WITHIN);
}

#[test]
fn sandbox_run_sigterm_and_native_stop_kill_setsid_and_job_control_descendants() {
    let cmd = format!(
        "{}; {} sleep 60",
        setsid_spawn_snippet("heart_setsid", "ready_setsid"),
        job_control_spawn_snippet("heart_job")
    );

    // Part A: `SIGTERM` directly to `sandbox-run` stops both `setsid` and `set -m` descendants.
    if std::env::var_os(ISOLATED_NATIVE_STOP_ENV).is_none() {
        let dir = tempfile::tempdir().expect("workspace tempdir");
        let scratch = tempfile::tempdir().expect("scratch tempdir");
        let run_tmp = tempfile::tempdir().expect("isolated temp dir");
        let heart_setsid = dir.path().join("heart_setsid");
        let heart_job = dir.path().join("heart_job");
        let admit = format!("tmp:{}", scratch.path().display());

        let child = Command::new(HOST_NODE_BIN)
            .args(["sandbox-run", "--sh", "--admit", &admit])
            .arg(dir.path())
            .arg(&cmd)
            .env("TMPDIR", run_tmp.path())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .process_group(0)
            .spawn()
            .expect("spawn sandbox-run");
        let mut guard = ChildGroupGuard::new(child);

        wait_heart_grows(&heart_setsid);
        wait_heart_grows(&heart_job);
        signal_pid(guard.id(), libc::SIGTERM);

        let status = guard
            .wait_within(STOP_WITHIN)
            .expect("sandbox-run must exit promptly after SIGTERM");
        assert_eq!(status.code(), Some(128 + libc::SIGTERM), "{status:?}");
        assert_heart_stops_growing(&heart_setsid, STOP_WITHIN);
        assert_heart_stops_growing(&heart_job, STOP_WITHIN);

        let leaked = build_copy_dirs(run_tmp.path());
        assert!(
            leaked.is_empty(),
            "oneiron-build-* dirs leaked after SIGTERM: {leaked:?}"
        );
    }

    // Part B: `ProcessPort::with_native_stop` revoke stops both `setsid` and `set -m` descendants.
    if std::env::var_os("ONEIRON_PROGRAM").as_deref() != Some(OsStr::new(HOST_NODE_BIN))
        || std::env::var_os(ISOLATED_NATIVE_STOP_ENV).is_none()
    {
        let run_tmp = tempfile::tempdir().expect("isolated temp dir for native_stop");
        let module = module_path!()
            .split_once("::")
            .map_or(String::new(), |(_, path)| format!("{path}::"));
        let out = Command::new(std::env::current_exe().expect("current test exe"))
            .args([
                "--exact",
                &format!(
                    "{module}sandbox_run_sigterm_and_native_stop_kill_setsid_and_job_control_descendants"
                ),
                "--nocapture",
            ])
            .env("ONEIRON_PROGRAM", HOST_NODE_BIN)
            .env("TMPDIR", run_tmp.path())
            .env(ISOLATED_NATIVE_STOP_ENV, "1")
            .stdin(Stdio::null())
            .output()
            .expect("re-exec test with ONEIRON_PROGRAM");
        assert!(
            out.status.success(),
            "native_stop setsid/job-control revoke failed:\nstdout:\n{}\nstderr:\n{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr),
        );
        return;
    }

    let dir = tempfile::tempdir().expect("workspace tempdir");
    let heart_setsid = dir.path().join("heart_setsid");
    let heart_job = dir.path().join("heart_job");
    let act = Id::of(
        Purpose::new("test.fenced_stop_with_host.setsid_native_stop"),
        &[b"act"],
    );
    let payload = json!({
        "worktree": dir.path(),
        "command": cmd,
        "env": [],
        "keep": 20,
        "tree": false,
        "owners": false,
        "fenced": true,
    });
    let wire = WireRequest {
        act,
        number: 0,
        destination: "@this-machine".into(),
        method: "POST".into(),
        path: "/program/run".into(),
        query: vec![],
        headers: vec![],
        header: None,
        payload: payload.to_string().into_bytes(),
        is_look_up: false,
        within_ms: None,
    };
    let bytes = postcard::to_allocvec(&wire).expect("encode wire request");

    let revoked = Arc::new(AtomicBool::new(false));
    let revoked_read = Arc::clone(&revoked);
    let far = Instant::now() + Duration::from_secs(30);
    let port = ProcessPort::default().with_native_stop(act, &bytes, far, move || {
        (!revoked_read.load(Ordering::SeqCst)).then_some(far)
    });

    thread::scope(|scope| {
        let run = scope.spawn(|| port.send(act, &bytes));
        wait_heart_grows(&heart_setsid);
        wait_heart_grows(&heart_job);
        let revoked_at = Instant::now();
        revoked.store(true, Ordering::SeqCst);
        let outcome = run.join().expect("native_stop send thread");
        let took = revoked_at.elapsed();
        assert!(
            took < Duration::from_secs(5),
            "native_stop revoke took too long: {took:?} ({outcome:?})"
        );
        if let SendOutcome::Sent { answer } = &outcome {
            let far_answer = FarAnswer::read(answer).expect("decode FarAnswer");
            let body: Value = serde_json::from_slice(&far_answer.body).expect("JSON body");
            assert_ne!(
                body["exit"],
                json!(0),
                "revoked fenced run must not succeed: {body}"
            );
        }
    });

    assert_heart_stops_growing(&heart_setsid, STOP_WITHIN);
    assert_heart_stops_growing(&heart_job, STOP_WITHIN);
}

#[test]
fn sandbox_run_host_fd_eof_kills_guest_and_descendants_without_closing_guest_stdin() {
    const HOST_WATCH_FD: libc::c_int = 42;

    // 1. FD hygiene: the `--host-fd` read descriptor must NOT leak into the guest command,
    // and a control run proves the probe reports `LEAKED` when fd 42 is actually open.
    {
        let probe = format!(
            "( : <&{fd} ) 2>/dev/null && echo LEAKED || echo CLEAN",
            fd = HOST_WATCH_FD,
        );
        let run_probe = |script: &str| -> Value {
            let dir = tempfile::tempdir().expect("workspace tempdir");
            let scratch = tempfile::tempdir().expect("scratch tempdir");
            let run_tmp = tempfile::tempdir().expect("isolated temp dir");
            let admit = format!("tmp:{}", scratch.path().display());
            let (host_rd, host_wr) = make_cloexec_pipe();

            let mut command = Command::new(HOST_NODE_BIN);
            command
                .args([
                    "sandbox-run",
                    "--sh",
                    "--admit",
                    &admit,
                    "--host-fd",
                    &HOST_WATCH_FD.to_string(),
                ])
                .arg(dir.path())
                .arg(script)
                .env("TMPDIR", run_tmp.path())
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            attach_inherited_fd(&mut command, host_rd.as_raw_fd(), HOST_WATCH_FD);
            let child = command.spawn().expect("spawn sandbox-run with --host-fd");
            drop(host_rd);
            let out = child.wait_with_output().expect("wait sandbox-run");
            drop(host_wr);
            assert!(
                out.status.success(),
                "sandbox-run failed: status={:?} stderr={}",
                out.status,
                String::from_utf8_lossy(&out.stderr)
            );
            let receipt: Value = serde_json::from_slice(&out.stdout).expect("JSON receipt");
            assert_eq!(receipt["exit"], json!(0), "receipt={receipt}");
            receipt
        };

        let check_fd = format!("bash -c '{probe}'");
        let receipt = run_probe(&check_fd);
        assert_eq!(
            receipt["last"],
            json!("CLEAN"),
            "host death-watch fd must not leak into guest command: {receipt}"
        );

        let control_fd = format!("bash -c 'exec {fd}</dev/null; {probe}'", fd = HOST_WATCH_FD);
        let control_receipt = run_probe(&control_fd);
        assert_eq!(
            control_receipt["last"],
            json!("LEAKED"),
            "fd leak probe control must observe open fd {HOST_WATCH_FD}: {control_receipt}"
        );
    }

    // 2. Host-pipe EOF teardown: closing ONLY the host death-watch pipe write end (while
    // `sandbox-run`'s stdin is `/dev/null` and the guest's stdin pipe stays untouched) triggers
    // immediate teardown of the guest, its `setsid` daemon, and its `set -m` job-control child.
    {
        let dir = tempfile::tempdir().expect("workspace tempdir");
        let scratch = tempfile::tempdir().expect("scratch tempdir");
        let run_tmp = tempfile::tempdir().expect("isolated temp dir");
        let admit = format!("tmp:{}", scratch.path().display());
        let heart_fg = dir.path().join("heart_fg");
        let heart_setsid = dir.path().join("heart_setsid");
        let heart_job = dir.path().join("heart_job");
        let cmd = format!(
            "{}; {} trap '' TERM; i=0; while [ $i -lt 400 ]; do echo tick >> heart_fg; sleep 0.05; i=$((i + 1)); done",
            setsid_spawn_snippet("heart_setsid", "ready_setsid"),
            job_control_spawn_snippet("heart_job"),
        );

        let (host_rd, host_wr) = make_cloexec_pipe();
        let mut command = Command::new(HOST_NODE_BIN);
        command
            .args([
                "sandbox-run",
                "--sh",
                "--admit",
                &admit,
                "--host-fd",
                &HOST_WATCH_FD.to_string(),
            ])
            .arg(dir.path())
            .arg(&cmd)
            .env("TMPDIR", run_tmp.path())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .process_group(0);
        attach_inherited_fd(&mut command, host_rd.as_raw_fd(), HOST_WATCH_FD);
        let child = command.spawn().expect("spawn sandbox-run with --host-fd");
        drop(host_rd);
        let mut guard = ChildGroupGuard::new(child);

        wait_heart_grows(&heart_fg);
        wait_heart_grows(&heart_setsid);
        wait_heart_grows(&heart_job);

        // Simulate instant host death (even if an intermediate watcher shell died simultaneously):
        // drop ONLY the host pipe write end without sending any signal or closing guest stdin.
        drop(host_wr);

        let status = guard
            .wait_within(STOP_WITHIN)
            .expect("sandbox-run must exit promptly on --host-fd EOF");
        assert!(
            !status.success(),
            "sandbox-run must not exit 0 after --host-fd EOF: {status:?}"
        );
        assert_heart_stops_growing(&heart_fg, STOP_WITHIN);
        assert_heart_stops_growing(&heart_setsid, STOP_WITHIN);
        assert_heart_stops_growing(&heart_job, STOP_WITHIN);

        let leaked = build_copy_dirs(run_tmp.path());
        assert!(
            leaked.is_empty(),
            "oneiron-build-* dirs leaked after --host-fd EOF: {leaked:?}"
        );
    }
}

#[test]
fn fenced_double_fork_cleared_env_daemon_is_killed_on_normal_exit_host_kill_and_revoke() {
    let daemon_and_exit_zero = format!(
        "{}; while [ ! -f ready ] || [ ! -s heart ]; do sleep 0.02; done; exit 0",
        double_fork_cleared_env_daemon_snippet("heart", "ready")
    );
    let daemon_and_exit_fail = format!(
        "{}; while [ ! -f ready ] || [ ! -s heart ]; do sleep 0.02; done; exit 7",
        double_fork_cleared_env_daemon_snippet("heart", "ready")
    );
    let daemon_and_sleep = format!(
        "{}; while [ ! -f ready ]; do sleep 0.02; done; sleep 60",
        double_fork_cleared_env_daemon_snippet("heart", "ready")
    );

    if std::env::var_os(ISOLATED_NATIVE_STOP_ENV).is_none() {
        // 1. Normal exit (`exit 0`): double-fork cleared-env daemon must NOT outlive normal end.
        {
            let dir = tempfile::tempdir().expect("workspace tempdir");
            let scratch = tempfile::tempdir().expect("scratch tempdir");
            let run_tmp = tempfile::tempdir().expect("isolated temp dir");
            let heart = dir.path().join("heart");
            let admit = format!("tmp:{}", scratch.path().display());

            let out = Command::new(HOST_NODE_BIN)
                .args(["sandbox-run", "--sh", "--admit", &admit])
                .arg(dir.path())
                .arg(&daemon_and_exit_zero)
                .env("TMPDIR", run_tmp.path())
                .stdin(Stdio::null())
                .output()
                .expect("run sandbox-run normal exit");
            assert!(
                out.status.success(),
                "sandbox-run must succeed for exit 0: status={:?} stderr={}",
                out.status,
                String::from_utf8_lossy(&out.stderr)
            );
            let receipt: Value = serde_json::from_slice(&out.stdout).expect("JSON receipt");
            assert_eq!(receipt["exit"], json!(0), "receipt={receipt}");
            assert!(
                heart_len(&heart) > 0,
                "double-fork daemon must have started before normal exit 0"
            );
            assert_heart_stops_growing(&heart, STOP_WITHIN);
        }

        // 2. Failed exit (`exit 7`): double-fork cleared-env daemon must NOT outlive failed end.
        {
            let dir = tempfile::tempdir().expect("workspace tempdir");
            let scratch = tempfile::tempdir().expect("scratch tempdir");
            let run_tmp = tempfile::tempdir().expect("isolated temp dir");
            let heart = dir.path().join("heart");
            let admit = format!("tmp:{}", scratch.path().display());

            let out = Command::new(HOST_NODE_BIN)
                .args(["sandbox-run", "--sh", "--admit", &admit])
                .arg(dir.path())
                .arg(&daemon_and_exit_fail)
                .env("TMPDIR", run_tmp.path())
                .stdin(Stdio::null())
                .output()
                .expect("run sandbox-run failed exit");
            assert!(
                out.status.success(),
                "sandbox-run must return JSON receipt for exit 7: status={:?} stderr={}",
                out.status,
                String::from_utf8_lossy(&out.stderr)
            );
            let receipt: Value = serde_json::from_slice(&out.stdout).expect("JSON receipt");
            assert_eq!(receipt["exit"], json!(7), "receipt={receipt}");
            assert!(
                heart_len(&heart) > 0,
                "double-fork daemon must have started before failed exit 7"
            );
            assert_heart_stops_growing(&heart, STOP_WITHIN);
        }

        // 3. Stdin-close / killed `sandbox-run` (`SIGKILL` closes fenced `sandbox-guest` stdin):
        // double-fork cleared-env daemon must be killed promptly.
        {
            let dir = tempfile::tempdir().expect("workspace tempdir");
            let scratch = tempfile::tempdir().expect("scratch tempdir");
            let run_tmp = tempfile::tempdir().expect("isolated temp dir");
            let heart = dir.path().join("heart");
            let admit = format!("tmp:{}", scratch.path().display());

            let child = Command::new(HOST_NODE_BIN)
                .args(["sandbox-run", "--sh", "--admit", &admit])
                .arg(dir.path())
                .arg(&daemon_and_sleep)
                .env("TMPDIR", run_tmp.path())
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .process_group(0)
                .spawn()
                .expect("spawn sandbox-run for SIGKILL");
            let mut guard = ChildGroupGuard::new(child);

            wait_heart_grows(&heart);
            signal_pid(guard.id(), libc::SIGKILL);

            let status = guard
                .wait_within(STOP_WITHIN)
                .expect("sandbox-run must reap after SIGKILL");
            assert!(!status.success(), "SIGKILLed sandbox-run must not succeed");
            assert_heart_stops_growing(&heart, STOP_WITHIN);
        }

        // 4. Host-kill (`--host-fd` EOF): double-fork cleared-env daemon must be killed promptly.
        {
            const HOST_WATCH_FD: libc::c_int = 42;
            let dir = tempfile::tempdir().expect("workspace tempdir");
            let scratch = tempfile::tempdir().expect("scratch tempdir");
            let run_tmp = tempfile::tempdir().expect("isolated temp dir");
            let heart = dir.path().join("heart");
            let admit = format!("tmp:{}", scratch.path().display());
            let (host_rd, host_wr) = make_cloexec_pipe();

            let mut command = Command::new(HOST_NODE_BIN);
            command
                .args([
                    "sandbox-run",
                    "--sh",
                    "--admit",
                    &admit,
                    "--host-fd",
                    &HOST_WATCH_FD.to_string(),
                ])
                .arg(dir.path())
                .arg(&daemon_and_sleep)
                .env("TMPDIR", run_tmp.path())
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .process_group(0);
            attach_inherited_fd(&mut command, host_rd.as_raw_fd(), HOST_WATCH_FD);
            let child = command.spawn().expect("spawn sandbox-run with --host-fd");
            drop(host_rd);
            let mut guard = ChildGroupGuard::new(child);

            wait_heart_grows(&heart);
            drop(host_wr);

            let status = guard
                .wait_within(STOP_WITHIN)
                .expect("sandbox-run must exit promptly on --host-fd EOF");
            assert!(
                !status.success(),
                "sandbox-run must not exit 0 after --host-fd EOF: {status:?}"
            );
            assert_heart_stops_growing(&heart, STOP_WITHIN);
            let leaked = build_copy_dirs(run_tmp.path());
            assert!(
                leaked.is_empty(),
                "oneiron-build-* dirs leaked after --host-fd EOF: {leaked:?}"
            );
        }
    }

    // 5. Revoked stop (`ProcessPort::with_native_stop`): double-fork cleared-env daemon must be
    // killed promptly when the grant is revoked.
    if std::env::var_os("ONEIRON_PROGRAM").as_deref() != Some(OsStr::new(HOST_NODE_BIN))
        || std::env::var_os(ISOLATED_NATIVE_STOP_ENV).is_none()
    {
        let run_tmp = tempfile::tempdir().expect("isolated temp dir for native_stop");
        let module = module_path!()
            .split_once("::")
            .map_or(String::new(), |(_, path)| format!("{path}::"));
        let out = Command::new(std::env::current_exe().expect("current test exe"))
            .args([
                "--exact",
                &format!(
                    "{module}fenced_double_fork_cleared_env_daemon_is_killed_on_normal_exit_host_kill_and_revoke"
                ),
                "--nocapture",
            ])
            .env("ONEIRON_PROGRAM", HOST_NODE_BIN)
            .env("TMPDIR", run_tmp.path())
            .env(ISOLATED_NATIVE_STOP_ENV, "1")
            .stdin(Stdio::null())
            .output()
            .expect("re-exec test with ONEIRON_PROGRAM");
        assert!(
            out.status.success(),
            "native_stop double-fork daemon revoke failed:\nstdout:\n{}\nstderr:\n{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr),
        );
        return;
    }

    let dir = tempfile::tempdir().expect("workspace tempdir");
    let heart = dir.path().join("heart");
    let act = Id::of(
        Purpose::new("test.fenced_stop_with_host.double_fork_native_stop"),
        &[b"act"],
    );
    let payload = json!({
        "worktree": dir.path(),
        "command": daemon_and_sleep,
        "env": [],
        "keep": 20,
        "tree": false,
        "owners": false,
        "fenced": true,
    });
    let wire = WireRequest {
        act,
        number: 0,
        destination: "@this-machine".into(),
        method: "POST".into(),
        path: "/program/run".into(),
        query: vec![],
        headers: vec![],
        header: None,
        payload: payload.to_string().into_bytes(),
        is_look_up: false,
        within_ms: None,
    };
    let bytes = postcard::to_allocvec(&wire).expect("encode wire request");

    let revoked = Arc::new(AtomicBool::new(false));
    let revoked_read = Arc::clone(&revoked);
    let far = Instant::now() + Duration::from_secs(30);
    let port = ProcessPort::default().with_native_stop(act, &bytes, far, move || {
        (!revoked_read.load(Ordering::SeqCst)).then_some(far)
    });

    thread::scope(|scope| {
        let run = scope.spawn(|| port.send(act, &bytes));
        wait_heart_grows(&heart);
        let revoked_at = Instant::now();
        revoked.store(true, Ordering::SeqCst);
        let outcome = run.join().expect("native_stop send thread");
        let took = revoked_at.elapsed();
        assert!(
            took < Duration::from_secs(5),
            "native_stop revoke took too long: {took:?} ({outcome:?})"
        );
        if let SendOutcome::Sent { answer } = &outcome {
            let far_answer = FarAnswer::read(answer).expect("decode FarAnswer");
            let body: Value = serde_json::from_slice(&far_answer.body).expect("JSON body");
            assert_ne!(
                body["exit"],
                json!(0),
                "revoked fenced run must not succeed: {body}"
            );
        }
    });

    assert_heart_stops_growing(&heart, STOP_WITHIN);
}
