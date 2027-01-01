//! ProcessPort admission and lease enforcement on real programs.

#[cfg(target_os = "linux")]
#[path = "native_stop/linux.rs"]
mod linux;
#[path = "native_stop/program.rs"]
mod program;

use core_base::fingerprint::{Id, Purpose};
use core_gate::effect::{OutsidePort, SendOutcome, WireRequest};
use host_node::outside::ProcessPort;
use program::{body, encode, request};
use proofs_host::program::{PATIENCE, fed, script, wait_for};
use serde_json::{Value, json};
use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::thread::{self, sleep};
use std::time::{Duration, Instant};

const SECOND: Duration = Duration::from_secs(1);
const GRACE: Duration = Duration::from_secs(2);
const FAR: Duration = PATIENCE.saturating_mul(10);

fn act() -> Id {
    Id::of(Purpose::new("test.native_stop"), &[b"act"])
}

/// What the controller answers when the port asks whether the run may go on.
#[derive(Clone, Copy)]
enum Lease {
    Until(Instant),
    /// Shortened, and every second reading, from the first, tries to widen it again. The readings are counted.
    Shortened(Instant, u32),
    Revoked,
    /// The controller does not answer.
    Silent,
}

/// A port bound to `bytes` until `end` whose lease the test changes while the program runs.
fn leased(bytes: &[u8], end: Instant, first: Lease) -> (ProcessPort, Arc<Mutex<Lease>>) {
    let lease = Arc::new(Mutex::new(first));
    let read = lease.clone();
    let port = ProcessPort::default().with_native_stop(act(), bytes, end, move || {
        loop {
            match &mut *read.lock().unwrap() {
                Lease::Until(at) => return Some(*at),
                Lease::Shortened(at, readings) => {
                    *readings += 1;
                    let wide = *readings % 2 == 1;
                    return Some(if wide { *at + 30 * SECOND } else { *at });
                }
                Lease::Revoked => return None,
                Lease::Silent => {}
            }
            sleep(Duration::from_millis(20));
        }
    });
    (port, lease)
}

// Linux can hold the port's monotonic clock still between polls. Other hosts run in real time.
fn bounded<T: Send>(limit: Duration, send: impl FnOnce() -> T + Send, mut poll: impl FnMut()) -> T {
    thread::scope(|scope| {
        #[cfg(target_os = "linux")]
        let mut clock = linux::Clock::stopped();
        #[cfg(target_os = "linux")]
        let run = scope.spawn(|| linux::by_hand(send));
        #[cfg(not(target_os = "linux"))]
        let run = scope.spawn(send);

        let done = || {
            poll();
            run.is_finished().then_some(())
        };
        #[cfg(target_os = "linux")]
        clock.until(clock.0 + limit, "the answer", done);
        #[cfg(not(target_os = "linux"))]
        proofs_host::program::wait_within(limit, "the answer", done);
        run.join().unwrap()
    })
}

fn sent(bytes: &[u8], poll: impl FnMut()) -> SendOutcome {
    let far = Instant::now() + FAR;
    let (port, _) = leased(bytes, far, Lease::Until(far));
    bounded(FAR, || port.send(act(), bytes), poll)
}

fn again(role: &str, dir: &Path) -> Command {
    let (_, test) = concat!(module_path!(), "::native_stop")
        .split_once("::")
        .unwrap();
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args(["--exact", test, "--nocapture"])
        .env("STOP_ROLE", role)
        .env("STOP_DIR", dir);
    command
}

fn git_loses_lease(dir: &Path) {
    let far = Instant::now() + FAR;
    let mut wire = request(act(), dir, "touch ran", false);
    let mut payload: Value = serde_json::from_slice(&wire.payload).unwrap();
    payload["tree"] = json!(true);
    wire.payload = payload.to_string().into_bytes();
    let (bytes, asked) = (encode(&wire), dir.join("git_ran"));
    let port = ProcessPort::default()
        .with_native_stop(act(), &bytes, far, move || (!asked.exists()).then_some(far));
    let sent = bounded(
        3 * SECOND,
        || port.send(act(), &bytes),
        || {
            wait_for("git", || dir.join("git_ran").exists().then_some(()));
        },
    );
    assert!(matches!(sent, SendOutcome::Failed { .. }));
}

/// Nothing starts unless the request is the admitted one, byte for byte, and its lease stands at that moment.
fn denied_before_it_starts() {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path();
    let wire = request(act(), dir, "touch ran", false);
    let bytes = encode(&wire);
    let later = Instant::now() + FAR;
    let past = Instant::now() - SECOND;
    let denied = |port: &ProcessPort, id: Id, sent: &[u8], why: &str| {
        assert!(
            matches!(port.send(id, sent), SendOutcome::Failed { .. }),
            "{why}"
        );
        assert!(!dir.join("ran").exists(), "{why}");
    };
    let good = || leased(&bytes, later, Lease::Until(later)).0;
    denied(
        &good(),
        Id::of(Purpose::new("test.native_stop"), &[b"other"]),
        &bytes,
        "another act",
    );
    let changes: [(&str, fn(&mut WireRequest)); 10] = [
        ("number", |r| r.number = 1),
        ("destination", |r| r.destination = "@other".into()),
        ("method", |r| r.method = "GET".into()),
        ("path", |r| r.path = "/program/other".into()),
        ("query", |r| r.query = vec![("k".into(), "v".into())]),
        ("headers", |r| r.headers = vec![("k".into(), "v".into())]),
        ("header", |r| r.header = Some(("k".into(), b"v".to_vec()))),
        ("look-up", |r| r.is_look_up = true),
        ("within", |r| r.within_ms = Some(9_999)),
        ("payload", |r| {
            r.payload = String::from_utf8(r.payload.clone())
                .unwrap()
                .replace("\"fenced\":true", "\"fenced\":false")
                .into_bytes()
        }),
    ];
    for (why, change) in changes {
        let mut changed = wire.clone();
        change(&mut changed);
        assert_ne!(encode(&changed), bytes, "{why}");
        denied(&good(), act(), &encode(&changed), why);
    }
    for (why, end, lease) in [
        ("ended", past, Lease::Until(later)),
        ("lease in the past", later, Lease::Until(past)),
        ("silent", later, Lease::Silent),
    ] {
        let (port, lease) = leased(&bytes, end, lease);
        bounded(SECOND, || denied(&port, act(), &bytes, why), || ());
        *lease.lock().unwrap() = Lease::Revoked;
    }
    let (port, lease) = leased(&bytes, later, Lease::Revoked);
    denied(&port, act(), &bytes, "revoked");
    *lease.lock().unwrap() = Lease::Until(later);
    denied(&port, act(), &bytes, "once revoked, always revoked");
    denied(
        &ProcessPort::default()
            .with_native_stop(act(), &bytes, later, || panic!("the reader fails")),
        act(),
        &bytes,
        "a reader that fails",
    );
    let mut spent = wire.clone();
    spent.within_ms = Some(0);
    let spent = encode(&spent);
    denied(
        &leased(&spent, later, Lease::Until(later)).0,
        act(),
        &spent,
        "no time left",
    );
    let vault = dir.to_str().unwrap();
    denied(
        &ProcessPort::of_vault(vault, vault, &[], &[]).with_native_stop(
            act(),
            &bytes,
            later,
            move || Some(later),
        ),
        act(),
        &bytes,
        "the vault's own folder",
    );
}

/// The lease is read again after the check of the git tree, also while git itself hangs, longer than the kit waits.
fn denied_after_the_git_tree() {
    for wait in ["0", "600"] {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path();
        let bin = tempfile::tempdir().unwrap();
        script(
            bin.path(),
            "git",
            &format!(
                "#!/bin/sh\ntouch {}\nsleep {wait}\necho 0123456789abcdef\n",
                dir.join("git_ran").display()
            ),
        );
        let path = format!("{}:/usr/bin:/bin", bin.path().display());
        let run = fed(again("git", dir).env("PATH", path), b"");
        assert!(run.status.success(), "{run:?}");
        assert!(dir.join("git_ran").exists() && !dir.join("ran").exists());
    }
}

/// An admitted run works in its folder and reaches nothing else: no other file, no network. Its tree is told.
fn the_fence_stands() {
    let (home, outside) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let dir = home.path();
    let git = |args: &[&str]| {
        assert!(
            Command::new("git")
                .args([
                    "-c",
                    "user.name=t",
                    "-c",
                    "user.email=t@example.invalid",
                    "-c",
                    "commit.gpgsign=false"
                ])
                .args(args)
                .current_dir(dir)
                .output()
                .unwrap()
                .status
                .success()
        )
    };
    git(&["init", "-q"]);
    git(&["commit", "-q", "--allow-empty", "-m", "first"]);
    let secret = script(outside.path(), "key", "SECRET");
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let command = format!(
        "echo hello\ncat {} 2>/dev/null && echo LEAK\n(echo bad > {}) 2>/dev/null && echo LEAK\n/usr/bin/python3 -I -S -c 'import socket; socket.create_connection((\"127.0.0.1\", {}))' 2>/dev/null && echo LEAK\necho work > inside\n",
        secret.display(),
        outside.path().join("written").display(),
        listener.local_addr().unwrap().port()
    );
    let mut wire = request(act(), dir, &command, false);
    wire.payload = String::from_utf8(wire.payload)
        .unwrap()
        .replace("\"tree\":false", "\"tree\":true")
        .into_bytes();
    let done = body(sent(&encode(&wire), || ()));
    let fence = if cfg!(target_os = "macos") {
        "host.fence.macos_seatbelt_run"
    } else {
        "host.fence.linux_landlock_run"
    };
    assert_eq!(done["exit"], 0, "{done}");
    assert_eq!(done["fence"], fence, "{done}");
    assert_eq!(done["out"], json!(["hello"]), "{done}");
    assert_eq!(done["admitted"], "", "{done}");
    assert_eq!(done["tree"]["changed"], false, "{done}");
    assert_eq!(done["tree"]["commit"].as_str().unwrap().len(), 40, "{done}");
    assert!(dir.join("inside").exists() && !outside.path().join("written").exists());
}

/// The same fence from the command line: one line of JSON, with the last lines the command wrote.
fn the_sandbox_command() {
    let home = tempfile::tempdir().unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_host-node"));
    command.args(["sandbox-run", "--sh", "--keep", "1"]);
    let line = "echo first; echo $NAME; exit 3";
    let done = fed(command.arg(home.path()).args([line, "NAME=last"]), b"");
    let done: Value = serde_json::from_str(&proofs_host::program::said(done)).unwrap();
    assert_eq!((&done["exit"], &done["out"]), (&json!(3), &json!(["last"])));
}

/// Many short programs of one run leave no open file behind in the host.
fn short_programs_leave_no_file_open() {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path();
    let bytes = encode(&request(
        act(),
        dir,
        "i=0\nwhile [ $i -lt 60 ]\ndo sleep 0.02; i=$((i + 1))\ndone\necho counted\n",
        true,
    ));
    let fd = if cfg!(target_os = "linux") {
        "/proc/self/fd"
    } else {
        "/dev/fd"
    };
    let open = || fs::read_dir(fd).unwrap().count();
    let before = open();
    let mut most = before;
    let outcome = sent(&bytes, || most = most.max(open()));
    assert_eq!(body(outcome)["out"], json!(["counted"]));
    assert!(
        most <= before + 24,
        "{before} files open before, {most} during the run"
    );
}

/// Tells the neighbour in this folder to finish when it is dropped, by a check that fails too.
struct Finish<'a>(&'a Path);

impl Drop for Finish<'_> {
    fn drop(&mut self) {
        fs::write(self.0.join("finish"), "").unwrap();
    }
}

// A separate run must survive every stop in its group.
fn beside_a_neighbour(stops: impl FnOnce()) {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path();
    let neighbour = encode(&request(
        act(),
        dir,
        "touch ready\nwhile [ ! -f finish ]\ndo sleep 0.05\ndone\necho finished\n",
        true,
    ));
    thread::scope(|scope| {
        let neighbour = scope.spawn(|| body(ProcessPort::default().send(act(), &neighbour)));
        let finish = Finish(dir);
        wait_for("the neighbour", || {
            assert!(!neighbour.is_finished(), "the neighbour already exited");
            dir.join("ready").exists().then_some(())
        });
        stops();
        drop(finish);
        assert_eq!(
            neighbour.join().unwrap()["out"],
            json!(["finished"]),
            "no stop reaches another run"
        );
    });
}

#[cfg(not(target_os = "linux"))]
fn real_clock_stops() {
    // No /proc or controlled monotonic clock. Observe progress through the program's own writes.
    for reason in [
        "revoked",
        "shortened",
        "past",
        "silent",
        "within",
        "deadline",
    ] {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path();
        let command =
            "trap ': > told' TERM\ntouch ready\nwhile :; do printf + >> beats; sleep 0.025; done";
        let mut wire = request(act(), dir, command, true);
        let budget = 4 * SECOND;
        wire.within_ms = (reason == "within").then_some(4_000);
        let bytes = encode(&wire);
        let bound = Instant::now();
        let end = bound + budget;
        let far = bound + 12 * SECOND;
        let deadline = if reason == "deadline" { end } else { far };
        let (port, lease) = leased(&bytes, deadline, Lease::Until(far));
        let beats = || fs::metadata(dir.join("beats")).unwrap().len();
        thread::scope(|scope| {
            let run = scope.spawn(|| port.send(act(), &bytes));
            wait_for("running", || {
                assert!(!run.is_finished(), "{reason}: program already exited");
                dir.join("beats").exists().then_some(())
            });
            assert!(matches!(
                port.clone().send(act(), &bytes),
                SendOutcome::Failed { .. }
            ));
            let at = Instant::now();
            *lease.lock().unwrap() = match reason {
                "revoked" => Lease::Revoked,
                "shortened" => Lease::Shortened(end, 0),
                "past" => Lease::Until(bound - SECOND),
                "silent" => Lease::Silent,
                _ => Lease::Until(far),
            };
            let outcome = run.join().unwrap();
            let elapsed = at.elapsed();
            assert!(elapsed < budget + 2 * SECOND, "{reason}: {elapsed:?}");
            if reason == "shortened" {
                assert!(matches!(*lease.lock().unwrap(), Lease::Shortened(_, 3..)));
            }
            *lease.lock().unwrap() = Lease::Revoked;
            if reason != "past" {
                assert!(dir.join("told").exists(), "{reason}: missed TERM");
                let earliest = if matches!(reason, "revoked" | "silent") {
                    at + GRACE
                } else {
                    end
                };
                assert!(Instant::now() >= earliest, "{reason}: killed early");
            }
            if matches!(outcome, SendOutcome::Sent { .. }) {
                assert_ne!(body(outcome)["exit"], 0, "{reason}");
            }
            let size = beats();
            sleep(Duration::from_millis(250));
            assert_eq!(beats(), size, "{reason}: still writing");
        });
    }
}

#[test]
fn native_stop() {
    if let (Ok(name), Some(dir)) = (std::env::var("STOP_ROLE"), std::env::var_os("STOP_DIR")) {
        return match name.as_str() {
            "git" => git_loses_lease(Path::new(&dir)),
            #[cfg(target_os = "linux")]
            "controller" => linux::controller(Path::new(&dir)),
            _ => panic!("unexpected child: {name}"),
        };
    }
    denied_before_it_starts();
    denied_after_the_git_tree();
    the_fence_stands();
    the_sandbox_command();
    short_programs_leave_no_file_open();
    #[cfg(target_os = "linux")]
    linux::stops();
    #[cfg(not(target_os = "linux"))]
    beside_a_neighbour(real_clock_stops);
}
