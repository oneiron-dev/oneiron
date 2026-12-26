//! `ProcessPort::with_native_stop` on real child programs, fenced (`sandbox-run`) and not: what is admitted, when a
//! running tree is told to stop, and that nothing of it outlives the stop.

use core_base::fingerprint::{Id, Purpose};
use core_gate::effect::{OutsidePort, SendOutcome, WireRequest};
use core_pack_api::FarAnswer;
use host_node::outside::ProcessPort;
use proofs_host::program::{fed, script, wait_for};
use serde_json::{Value, json};
use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread::{self, sleep};
use std::time::{Duration, Instant};

const SECOND: Duration = Duration::from_secs(1);

fn ms(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

fn act() -> Id {
    Id::of(Purpose::new("test.native_stop"), &[b"act"])
}

/// The request that runs `command` in `dir`: the Owner's own program, or one behind the fence.
fn request(dir: &Path, command: &str, owners: bool) -> WireRequest {
    let payload = json!({"worktree": dir, "command": command, "env": [], "keep": 20, "tree": false, "owners": owners, "fenced": !owners});
    WireRequest {
        act: act(),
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
    }
}

fn encode(request: &WireRequest) -> Vec<u8> {
    postcard::to_allocvec(request).unwrap()
}

fn body(outcome: SendOutcome) -> Value {
    let SendOutcome::Sent { answer } = outcome else {
        panic!("sent: {outcome:?}")
    };
    serde_json::from_slice(&FarAnswer::read(&answer).unwrap().body).unwrap()
}

/// What the controller answers when the port asks whether the run may go on.
#[derive(Clone, Copy)]
enum Lease {
    Until(Instant),
    /// Shortened, and every second reading tries to widen it again.
    Shortened(Instant),
    Revoked,
    /// The controller does not answer.
    Silent,
}

/// A port bound to `bytes` until `end` whose lease the test changes while the program runs.
fn leased(bytes: &[u8], end: Instant, first: Lease) -> (ProcessPort, Arc<Mutex<Lease>>) {
    let lease = Arc::new(Mutex::new(first));
    let (read, wide) = (lease.clone(), Mutex::new(false));
    let port = ProcessPort::default().with_native_stop(act(), bytes, end, move || {
        loop {
            match *read.lock().unwrap() {
                Lease::Until(at) => return Some(at),
                Lease::Shortened(at) => {
                    let mut wide = wide.lock().unwrap();
                    *wide = !*wide;
                    return Some(if *wide { at + 30 * SECOND } else { at });
                }
                Lease::Revoked => return None,
                Lease::Silent => {}
            }
            sleep(ms(20));
        }
    });
    (port, lease)
}

/// The programs that still run in `dir`, seen from outside.
fn living(dir: &Path) -> usize {
    let ended = |stat: String| {
        stat.rsplit_once(") ")
            .is_none_or(|(_, rest)| rest.starts_with(['Z', 'X']))
    };
    let processes = fs::read_dir("/proc")
        .unwrap()
        .flatten()
        .map(|entry| entry.path());
    processes
        .filter(|at| {
            fs::read_link(at.join("cwd")).is_ok_and(|cwd| cwd == dir)
                && !fs::read_to_string(at.join("stat")).map_or(true, ended)
        })
        .count()
}

/// A shell that starts a second program and works on. On TERM the second one does `on_term`; it leaves the first one's
/// session with `setsid`, and the first one's pipes with `quiet`. The marks are written by the shell itself: a program that
/// a trap starts outside the fence is told to stop too.
fn tree(root: &str, session: &str, on_term: &str, quiet: bool) -> String {
    let pipes = if quiet {
        ">/dev/null 2>&1 </dev/null"
    } else {
        ""
    };
    format!(
        "{session} /bin/sh -c 'trap \": > child_term; {on_term}\" TERM\ntouch child_ready\nwhile :\ndo printf + >> beats; sleep 0.025\ndone' {pipes} &\n{root}"
    )
}

const ROOT: &str =
    "trap ': > parent_term; exit 0' TERM\ntouch ready\nwhile :\ndo sleep 0.05\ndone\n";
/// Without a trap: it must be gone before it can write again.
const BARE_ROOT: &str =
    "touch ready\nwhile [ ! -f child_term ]\ndo sleep 0.05\ndone\nsleep 0.1\ntouch late_write\n";
const ESCAPED: &str = "setsid";

struct Case {
    name: &'static str,
    command: String,
    owners: bool,
    /// Something of the tree ignores TERM: it keeps its two seconds, and no more.
    stubborn: bool,
    marks: &'static [&'static str],
}

fn cases() -> Vec<Case> {
    let case = |name, command, owners, stubborn, marks| Case {
        name,
        command,
        owners,
        stubborn,
        marks,
    };
    vec![
        case("both leave on TERM", tree(ROOT, ESCAPED, "exit 0", false), false, false, &["parent_term", "child_term"]),
        case("a slow clean-up is waited for", tree(ROOT, ESCAPED, "sleep 0.35; touch cleaned; exit 0", true), false, false, &["parent_term", "cleaned"]),
        case("an escaped one stays", tree(ROOT, ESCAPED, "", false), false, true, &["parent_term", "child_term"]),
        case("an escaped one without pipes stays", tree(ROOT, ESCAPED, "", true), false, true, &["parent_term", "child_term"]),
        case("a root without a trap", tree(BARE_ROOT, ESCAPED, "", true), false, true, &["child_term"]),
        case("a shell that waits for a program", "trap 'sleep 0.12; touch cleaned; exit 0' TERM\ntouch ready child_ready\nsleep 60\n".into(), false, false, &["cleaned"]),
        case("the Owner's own, both leave", tree(ROOT, "", "exit 0", true), true, false, &["parent_term", "child_term"]),
        case("the Owner's own, one stays", tree(ROOT, "", "", true), true, true, &["parent_term", "child_term"]),
        case("the Owner's own, started by the trap", "trap 'trap \"\" TERM; sleep 60 >/dev/null 2>&1 & : > parent_term; exit 0' TERM\ntouch ready child_ready\nwhile :\ndo sleep 0.05\ndone\n".into(), true, true, &["parent_term"]),
    ]
}

fn started(dir: &Path) {
    wait_for("the tree", || {
        (dir.join("ready").exists() && dir.join("child_ready").exists()).then_some(())
    });
    assert!(living(dir) > 0, "the count sees the running tree");
}

fn nothing_is_left(case: &Case, dir: &Path) {
    assert_eq!(living(dir), 0, "{}", case.name);
    for mark in case.marks {
        assert!(dir.join(mark).exists(), "{}: {mark}", case.name);
    }
    assert!(!dir.join("late_write").exists(), "{}", case.name);
}

/// A revoked tree is told at once: it ends at will, or after two seconds of grace, and only then does the port answer.
fn revoked(case: &Case) {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path();
    let bytes = encode(&request(dir, &case.command, case.owners));
    let far = Instant::now() + 20 * SECOND;
    let (port, lease) = leased(&bytes, far, Lease::Until(far));
    let second = port.clone();
    thread::scope(|scope| {
        let run = scope.spawn(|| port.send(act(), &bytes));
        started(dir);
        assert!(
            matches!(second.send(act(), &bytes), SendOutcome::Failed { .. }),
            "one run at a time"
        );
        let told = Instant::now();
        *lease.lock().unwrap() = Lease::Revoked;
        let outcome = run.join().unwrap();
        let took = told.elapsed();
        assert!(
            took < 4 * SECOND && (took >= ms(1_800)) == case.stubborn,
            "{}: {took:?}",
            case.name
        );
        assert!(
            !matches!(&outcome, SendOutcome::Sent { .. }) || body(outcome)["exit"] != 0,
            "{}",
            case.name
        );
    });
    nothing_is_left(case, dir);
}

/// Every end the run may have is kept by a tree that ignores TERM: told before it, gone at it, not killed long before.
fn cut_off(which: &str) {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path();
    let mut wire = request(dir, &tree(ROOT, ESCAPED, "", true), false);
    let bound = Instant::now();
    let far = bound + 20 * SECOND;
    let first = bound + ms(6_000);
    wire.within_ms = (which == "within").then_some(6_000);
    let bytes = encode(&wire);
    let (port, lease) = leased(
        &bytes,
        if which == "deadline" { first } else { far },
        Lease::Until(far),
    );
    thread::scope(|scope| {
        let run = scope.spawn(|| port.send(act(), &bytes));
        started(dir);
        let now = Instant::now();
        let (change, end) = match which {
            "shortened" => (Some(Lease::Shortened(now + ms(1_300))), now + ms(1_300)),
            "past" => (Some(Lease::Until(now - ms(10))), now),
            "silent" => (Some(Lease::Silent), now + ms(3_000)),
            _ => (None, first),
        };
        if let Some(change) = change {
            *lease.lock().unwrap() = change;
        }
        if which != "past" {
            wait_for("TERM", || dir.join("child_term").exists().then_some(()));
            assert!(Instant::now() < end, "{which}: told before the end");
        }
        run.join().unwrap();
        let done = Instant::now();
        assert!(done < end + SECOND, "{which}: {:?} late", done - end);
        assert!(
            which == "silent" || done + ms(50) >= end,
            "{which}: killed early"
        );
        *lease.lock().unwrap() = Lease::Revoked;
    });
    assert_eq!(living(dir), 0, "{which}");
}

/// Whether every thread of the process `pid` stands still. The signal that stops a process is taken by one of its threads,
/// and the others run on until that one has told them.
fn stands_still(pid: u32) -> bool {
    let mut threads = fs::read_dir(format!("/proc/{pid}/task")).unwrap().flatten();
    threads.all(|thread| {
        fs::read_to_string(thread.path().join("stat")).is_ok_and(|stat| {
            stat.rsplit_once(") ")
                .is_some_and(|(_, rest)| rest.starts_with('T'))
        })
    })
}

/// The controller itself is killed: the tree is told, gets the same grace, and is gone. With `orphaned` the tree's root
/// left before, while the controller could not see it.
fn controller_lost(index: usize, orphaned: bool) {
    let case = &cases()[index];
    let home = tempfile::tempdir().unwrap();
    let dir = home.path();
    let mut controller = again("controller", dir)
        .env("STOP_CASE", index.to_string())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    started(dir);
    if orphaned {
        let signal = |name: &str, pid: &str| {
            assert!(
                Command::new("/bin/kill")
                    .args([name, pid])
                    .status()
                    .unwrap()
                    .success()
            )
        };
        signal("-STOP", &controller.id().to_string());
        wait_for("the controller to stand still", || {
            stands_still(controller.id()).then_some(())
        });
        let before = living(dir);
        fs::write(dir.join("leave"), "").unwrap();
        wait_for("the root to leave", || (living(dir) < before).then_some(()));
    }
    let lost = Instant::now();
    controller.kill().unwrap();
    controller.wait().unwrap();
    wait_for("the tree to end", || (living(dir) == 0).then_some(()));
    let took = lost.elapsed();
    assert!(
        took < 4 * SECOND && (took >= ms(1_800)) == case.stubborn,
        "{}: {took:?}",
        case.name
    );
    if !orphaned {
        nothing_is_left(case, dir);
    }
}

/// This test's program again, in one of its other roles.
fn again(role: &str, dir: &Path) -> Command {
    let mut command = Command::new(std::env::current_exe().unwrap());
    let module = module_path!()
        .split_once("::")
        .map_or(String::new(), |(_, path)| format!("{path}::"));
    command
        .args(["--exact", &format!("{module}native_stop"), "--nocapture"])
        .env("STOP_ROLE", role)
        .env("STOP_DIR", dir);
    command
}

/// The roles of [`again`]: a controller that waits for its tree, and a run whose check of the git tree loses its lease.
fn role(role: &str, dir: &Path) {
    let far = Instant::now() + 20 * SECOND;
    if role == "controller" {
        let case = &cases()[std::env::var("STOP_CASE")
            .unwrap()
            .parse::<usize>()
            .unwrap()];
        let root = format!(
            "{}\n",
            case.command.replace(
                "while :\ndo sleep 0.05",
                "while [ ! -f leave ]\ndo sleep 0.05"
            )
        );
        let bytes = encode(&request(dir, &root, case.owners));
        leased(&bytes, far, Lease::Until(far)).0.send(act(), &bytes);
        panic!("the controller is killed before its tree ends");
    }
    let mut wire = request(dir, "touch ran", false);
    let mut payload: Value = serde_json::from_slice(&wire.payload).unwrap();
    payload["tree"] = json!(true);
    wire.payload = payload.to_string().into_bytes();
    let (bytes, asked) = (encode(&wire), dir.join("git_ran"));
    let port = ProcessPort::default()
        .with_native_stop(act(), &bytes, far, move || (!asked.exists()).then_some(far));
    let start = Instant::now();
    assert!(matches!(
        port.send(act(), &bytes),
        SendOutcome::Failed { .. }
    ));
    assert!(start.elapsed() < 3 * SECOND);
}

/// Nothing starts unless the request is the admitted one, byte for byte, and its lease stands at that moment.
fn denied_before_it_starts() {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path();
    let wire = request(dir, "touch ran", false);
    let bytes = encode(&wire);
    let later = Instant::now() + 20 * SECOND;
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
        let start = Instant::now();
        denied(&port, act(), &bytes, why);
        assert!(start.elapsed() < SECOND, "{why}");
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

/// The lease is read again after the check of the git tree, also while git itself hangs.
fn denied_after_the_git_tree() {
    for wait in ["0", "30"] {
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
    let mut wire = request(dir, &command, false);
    wire.payload = String::from_utf8(wire.payload)
        .unwrap()
        .replace("\"tree\":false", "\"tree\":true")
        .into_bytes();
    let bytes = encode(&wire);
    let later = Instant::now() + 20 * SECOND;
    let done = body(
        leased(&bytes, later, Lease::Until(later))
            .0
            .send(act(), &bytes),
    );
    assert_eq!(
        (
            &done["exit"],
            &done["fence"],
            &done["out"],
            &done["admitted"]
        ),
        (
            &json!(0),
            &json!("host.fence.linux_landlock_run"),
            &json!(["hello"]),
            &json!("")
        ),
        "{done}"
    );
    assert_eq!(
        (
            &done["tree"]["changed"],
            done["tree"]["commit"].as_str().map(str::len)
        ),
        (&json!(false), Some(40)),
        "{done}"
    );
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
        dir,
        "i=0\nwhile [ $i -lt 60 ]\ndo sleep 0.02; i=$((i + 1))\ndone\necho counted\n",
        true,
    ));
    let later = Instant::now() + 20 * SECOND;
    let (port, _lease) = leased(&bytes, later, Lease::Until(later));
    let open = || fs::read_dir("/proc/self/fd").unwrap().count();
    let before = open();
    thread::scope(|scope| {
        let run = scope.spawn(|| port.send(act(), &bytes));
        let mut most = before;
        while !run.is_finished() {
            most = most.max(open());
            sleep(ms(25));
        }
        assert_eq!(body(run.join().unwrap())["out"], json!(["counted"]));
        assert!(
            most <= before + 24,
            "{before} files open before, {most} during the run"
        );
    });
}

/// Runs `stops` beside another run, which none of them may reach. The trees of `stops` come one after another, so that the
/// time a bound allows one tree is not spent on the starts and the stops of the others. The other run ends by itself after
/// half a minute: each group of stops has one of its own.
fn beside_a_neighbour(stops: impl FnOnce()) {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path();
    let neighbour = encode(&request(
        dir,
        "touch ready\ni=0\nwhile [ ! -f finish ] && [ $i -lt 600 ]\ndo sleep 0.05; i=$((i + 1))\ndone\necho finished\n",
        true,
    ));
    thread::scope(|scope| {
        let neighbour = scope.spawn(|| body(ProcessPort::default().send(act(), &neighbour)));
        wait_for("the neighbour", || dir.join("ready").exists().then_some(()));
        stops();
        fs::write(dir.join("finish"), "").unwrap();
        assert_eq!(
            neighbour.join().unwrap()["out"],
            json!(["finished"]),
            "no stop reaches another run"
        );
    });
}

#[test]
fn native_stop() {
    if let (Ok(name), Some(dir)) = (std::env::var("STOP_ROLE"), std::env::var_os("STOP_DIR")) {
        return role(&name, Path::new(&dir));
    }
    denied_before_it_starts();
    denied_after_the_git_tree();
    the_fence_stands();
    the_sandbox_command();
    short_programs_leave_no_file_open();
    beside_a_neighbour(|| cases().iter().for_each(revoked));
    beside_a_neighbour(|| {
        for which in ["shortened", "past", "silent", "within", "deadline"] {
            cut_off(which);
        }
    });
    beside_a_neighbour(|| {
        for (index, orphaned) in [
            (0, false),
            (3, false),
            (4, false),
            (6, false),
            (7, false),
            (7, true),
        ] {
            controller_lost(index, orphaned);
        }
    });
}
