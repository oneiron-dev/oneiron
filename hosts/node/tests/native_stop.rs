//! Exercise `ProcessPort::with_native_stop` through real fenced `sandbox-run` / `sandbox-guest`
//! runs behind `host.fence.linux_landlock_run`.

use core_base::fingerprint::{Id, Purpose};
use core_gate::effect::{OutsidePort, SendOutcome, WireRequest};
use core_pack_api::FarAnswer;
use host_node::outside::ProcessPort;
use serde_json::{Value, json};
use std::fs::{self, OpenOptions};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

const HOST_NODE_BIN: &str = env!("CARGO_BIN_EXE_host-node");
const SECOND: Duration = Duration::from_secs(1);

// Fixture run inside the Landlock sandbox:
// - `coop`: parent + double-forked setsid child both trap SIGTERM, record markers, and exit.
// - `stubborn`: parent traps SIGTERM and exits; double-forked setsid child traps SIGTERM, records
//   `child_term`, and stays alive writing `beats` while holding an exclusive flock on `slot`.
// - `stubborn_redir`: same as `stubborn`, with the escaped child redirecting stdio to `/dev/null`.
const TREE_FIXTURE: &str = r#"
import fcntl, os, pathlib, signal, sys, time

mode = sys.argv[1]
d = pathlib.Path(".")
slot = open(d / "slot", "ab")
fcntl.flock(slot.fileno(), fcntl.LOCK_EX | fcntl.LOCK_NB)
(d / "ns").write_text(os.readlink("/proc/self/ns/pid"))

def on_parent_term(sig, frame):
    (d / "parent_term").write_text(str(time.monotonic()))
    os._exit(0)

signal.signal(signal.SIGTERM, on_parent_term)

if os.fork() == 0:
    if os.fork() != 0:
        os._exit(0)
    os.setsid()
    if mode in ("stubborn_redir", "coop_redir", "coop_slow_redir"):
        devnull = os.open("/dev/null", os.O_RDWR)
        os.dup2(devnull, 0)
        os.dup2(devnull, 1)
        os.dup2(devnull, 2)
        os.close(devnull)
    def on_child_term(sig, frame):
        (d / "child_term").write_text(str(time.monotonic()))
        if mode in ("coop", "coop_redir"):
            os._exit(0)
        if mode == "coop_slow_redir":
            time.sleep(0.35)
            (d / "child_cleaned").write_text("1")
            os._exit(0)
    signal.signal(signal.SIGTERM, on_child_term)
    (d / "child_ready").write_text("1")
    with open(d / "beats", "ab", buffering=0) as beats:
        while True:
            beats.write(b"+")
            time.sleep(0.025)

os.wait()
(d / "ready").write_text("1")
while True:
    time.sleep(0.5)
"#;

fn id(tag: &str) -> Id {
    Id::of(Purpose::new("test.native_stop"), &[tag.as_bytes()])
}

fn wire_req(
    dir: &Path,
    tag: &str,
    command: &str,
    owners: bool,
    fenced: bool,
    tree: bool,
) -> WireRequest {
    let payload = json!({
        "worktree": dir.to_string_lossy(),
        "command": command,
        "env": [],
        "keep": 20,
        "tree": tree,
        "owners": owners,
        "fenced": fenced,
    });
    WireRequest {
        act: id(tag),
        number: 0,
        destination: "@this-machine".into(),
        method: "POST".into(),
        path: "/program/run".into(),
        query: Vec::new(),
        headers: Vec::new(),
        header: None,
        payload: payload.to_string().into_bytes(),
        is_look_up: false,
        within_ms: None,
    }
}

fn encode(req: &WireRequest) -> Vec<u8> {
    postcard::to_allocvec(req).expect("wire request encodes")
}

fn body(outcome: SendOutcome) -> Value {
    let SendOutcome::Sent { answer } = outcome else {
        panic!("expected Sent, got {outcome:?}");
    };
    let answer = FarAnswer::read(&answer).expect("FarAnswer reads");
    assert_eq!(answer.status, 200);
    serde_json::from_slice(&answer.body).expect("JSON body")
}

fn assert_not_success(outcome: &SendOutcome) {
    if let SendOutcome::Sent { answer } = outcome
        && let Some(far) = FarAnswer::read(answer)
        && let Ok(val) = serde_json::from_slice::<Value>(&far.body)
    {
        assert_ne!(val["exit"], json!(0), "stopped/denied run must not exit 0");
    }
}

fn assert_denied(port: ProcessPort, act: Id, bytes: &[u8], marker: &Path) {
    let outcome = port.send(act, bytes);
    assert!(
        matches!(outcome, SendOutcome::Failed { .. }),
        "expected Failed before spawn, got {outcome:?}"
    );
    assert!(!marker.exists(), "command must not have spawned");
}

fn wait_until(limit: Instant, what: &str, mut cond: impl FnMut() -> bool) {
    while !cond() {
        assert!(Instant::now() < limit, "timed out waiting for {what}");
        thread::sleep(Duration::from_millis(15));
    }
}

fn ns_live_count(ns_link: &str) -> usize {
    let Ok(entries) = fs::read_dir("/proc") else {
        return 0;
    };
    let mut count = 0;
    for entry in entries.flatten() {
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if !name.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let Ok(target) = fs::read_link(entry.path().join("ns/pid")) else {
            continue;
        };
        if target.to_string_lossy() != ns_link {
            continue;
        }
        let status = fs::read_to_string(entry.path().join("status")).unwrap_or_default();
        let zombie = status
            .lines()
            .find_map(|l| l.strip_prefix("State:"))
            .is_some_and(|s| {
                let code = s.trim_start();
                code.starts_with('Z') || code.starts_with('X')
            });
        if !zombie {
            count += 1;
        }
    }
    count
}

fn assert_tree_empty_independently(dir: &Path) {
    if let Ok(ns) = fs::read_to_string(dir.join("ns")) {
        let ns = ns.trim();
        assert_eq!(ns_live_count(ns), 0, "guest namespace {ns} still has procs");
    }
    if dir.join("slot").exists() {
        let slot = OpenOptions::new()
            .write(true)
            .open(dir.join("slot"))
            .expect("open slot file");
        assert!(
            slot.try_lock().is_ok(),
            "slot lock still held by leaked descendant"
        );
    }
    if let Ok(before) = fs::read(dir.join("beats")) {
        thread::sleep(Duration::from_millis(150));
        let after = fs::read(dir.join("beats")).expect("read beats");
        assert_eq!(before, after, "leaked process wrote after stop");
    }
}

fn proc_stat_pgrp(pid: u32) -> Option<(bool, u32)> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let (_, rest) = stat.rsplit_once(") ")?;
    let mut fields = rest.split_whitespace();
    let state = fields.next()?;
    let _ppid = fields.next()?;
    let pgrp = fields.next()?.parse::<u32>().ok()?;
    Some((state.starts_with('Z') || state.starts_with('X'), pgrp))
}

fn proc_stat_state(pid: u32) -> Option<char> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let (_, rest) = stat.rsplit_once(") ")?;
    rest.split_whitespace().next()?.chars().next()
}

fn proc_stat_ppid(pid: u32) -> Option<u32> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let (_, rest) = stat.rsplit_once(") ")?;
    let mut fields = rest.split_whitespace();
    let _state = fields.next()?;
    fields.next()?.parse::<u32>().ok()
}

fn pgid_counts(pgid: u32) -> (usize, usize) {
    let Ok(entries) = fs::read_dir("/proc") else {
        return (0, 0);
    };
    let mut live = 0;
    let mut total = 0;
    for entry in entries.flatten() {
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|s| s.parse::<u32>().ok())
        else {
            continue;
        };
        if let Some((zombie, pgrp)) = proc_stat_pgrp(pid)
            && pgrp == pgid
        {
            total += 1;
            if !zombie {
                live += 1;
            }
        }
    }
    (live, total)
}

fn open_fd_count() -> usize {
    fs::read_dir("/proc/self/fd")
        .expect("read /proc/self/fd")
        .count()
}

fn denied_wire_mismatches(dir: &Path, marker: &Path, later: Instant) {
    let action = id("admit");
    let base = wire_req(dir, "admit", "touch ran", false, true, false);
    let admitted = encode(&base);
    let make_port =
        || ProcessPort::default().with_native_stop(action, &admitted, later, move || Some(later));

    // Wrong act argument.
    assert_denied(make_port(), id("other"), &admitted, marker);

    // Every WireRequest field mutated individually must fail closed.
    let mut mutations: Vec<WireRequest> = Vec::new();
    let mut r = base.clone();
    r.act = id("other");
    mutations.push(r);
    let mut r = base.clone();
    r.number = 1;
    mutations.push(r);
    let mut r = base.clone();
    r.destination = "@other".into();
    mutations.push(r);
    let mut r = base.clone();
    r.method = "GET".into();
    mutations.push(r);
    let mut r = base.clone();
    r.path = "/program/other".into();
    mutations.push(r);
    let mut r = base.clone();
    r.query = vec![("k".into(), "v".into())];
    mutations.push(r);
    let mut r = base.clone();
    r.headers = vec![("x-k".into(), "v".into())];
    mutations.push(r);
    let mut r = base.clone();
    r.header = Some(("x-h".into(), b"v".to_vec()));
    mutations.push(r);
    let mut r = base.clone();
    r.is_look_up = true;
    mutations.push(r);
    let mut r = base.clone();
    r.within_ms = Some(9999);
    mutations.push(r);
    let mut r = base.clone();
    r.payload = b"{}".to_vec();
    mutations.push(r);

    for mutated in mutations {
        assert_denied(make_port(), action, &encode(&mutated), marker);
    }
}

fn denied_before_spawn() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let marker = dir.join("ran");
    let later = Instant::now() + 20 * SECOND;
    let action = id("deny");
    let base = wire_req(dir, "deny", "touch ran", false, true, false);
    let bytes = encode(&base);

    denied_wire_mismatches(dir, &marker, later);

    // Initially revoked.
    let revoked = ProcessPort::default().with_native_stop(action, &bytes, later, || None);
    assert_denied(revoked, action, &bytes, &marker);

    // Expired deadline.
    let past = Instant::now() - SECOND;
    let expired =
        ProcessPort::default().with_native_stop(action, &bytes, past, move || Some(later));
    assert_denied(expired, action, &bytes, &marker);

    // `read()` returns past Instant.
    let read_past =
        ProcessPort::default().with_native_stop(action, &bytes, later, move || Some(past));
    assert_denied(read_past, action, &bytes, &marker);

    // Spent `within_ms` (both 0 and elapsed before send).
    let mut zero_req = base.clone();
    zero_req.within_ms = Some(0);
    let zero_bytes = encode(&zero_req);
    let zero_port =
        ProcessPort::default().with_native_stop(action, &zero_bytes, later, move || Some(later));
    assert_denied(zero_port, action, &zero_bytes, &marker);

    let mut short_req = base.clone();
    short_req.within_ms = Some(40);
    let short_bytes = encode(&short_req);
    let short_port =
        ProcessPort::default().with_native_stop(action, &short_bytes, later, move || Some(later));
    thread::sleep(Duration::from_millis(80));
    assert_denied(short_port, action, &short_bytes, &marker);

    // Sticky revocation: flipping `read` back to `Some(later)` cannot revive a revoked permit.
    let allow = Arc::new(AtomicBool::new(false));
    let allow_c = allow.clone();
    let sticky = ProcessPort::default().with_native_stop(action, &bytes, later, move || {
        allow_c.load(Ordering::Acquire).then_some(later)
    });
    assert_denied(sticky.clone(), action, &bytes, &marker);
    allow.store(true, Ordering::Release);
    assert_denied(sticky, action, &bytes, &marker);

    // Fresh-read loss (blocking forever) fails closed promptly (<= 450 ms + margin).
    let (block_tx, block_rx) = mpsc::channel::<()>();
    let block_rx = std::sync::Mutex::new(block_rx);
    let slow = ProcessPort::default().with_native_stop(action, &bytes, later, move || {
        let _ = block_rx.lock().unwrap().recv();
        Some(later)
    });
    let t0 = Instant::now();
    assert_denied(slow, action, &bytes, &marker);
    assert!(
        t0.elapsed() < Duration::from_millis(800),
        "blocked fresh read took {:?}",
        t0.elapsed()
    );
    drop(block_tx);

    // Panicking `read` fails closed.
    let panicking = ProcessPort::default().with_native_stop(action, &bytes, later, || {
        panic!("controller reader crashed");
    });
    assert_denied(panicking, action, &bytes, &marker);

    // Mutating fenced/owners/admit against an admitted fenced wire must fail closed, and a
    // hidden vault folder is never accepted as a native worktree.
    let owners_bytes = encode(&wire_req(dir, "deny", "touch ran", true, true, false));
    assert_denied(
        ProcessPort::default().with_native_stop(action, &bytes, later, move || Some(later)),
        action,
        &owners_bytes,
        &marker,
    );
    let unfenced_bytes = encode(&wire_req(dir, "deny", "touch ran", false, false, false));
    assert_denied(
        ProcessPort::default().with_native_stop(action, &bytes, later, move || Some(later)),
        action,
        &unfenced_bytes,
        &marker,
    );
    let mut widen_req = base.clone();
    widen_req.payload = json!({
        "worktree": dir.to_string_lossy(),
        "command": "touch ran",
        "env": [],
        "keep": 20,
        "owners": false,
        "fenced": true,
        "admit": "sockets:local",
    })
    .to_string()
    .into_bytes();
    let widen_bytes = encode(&widen_req);
    assert_denied(
        ProcessPort::default().with_native_stop(action, &bytes, later, move || Some(later)),
        action,
        &widen_bytes,
        &marker,
    );
    let hidden = dir.to_string_lossy().into_owned();
    let vault_port = ProcessPort::of_vault(&hidden, &hidden, &[], &[]).with_native_stop(
        action,
        &bytes,
        later,
        move || Some(later),
    );
    assert_denied(vault_port, action, &bytes, &marker);

    // Unrelated non-native `ProcessPort` is never affected by worker env/command text.
    let mut plain_req = wire_req(dir, "plain", "echo ok", true, false, false);
    plain_req.payload = json!({
        "worktree": dir.to_string_lossy(),
        "command": "echo NATIVE_STOP_IGNORED",
        "env": [["NATIVE_STOP", "1"], ["ONEIRON_NATIVE_STOP", "1"]],
        "keep": 4,
        "owners": true,
        "fenced": false,
    })
    .to_string()
    .into_bytes();
    let plain_body = body(ProcessPort::default().send(id("plain"), &encode(&plain_req)));
    assert_eq!(plain_body["exit"], json!(0));
    assert_eq!(plain_body["out"], json!(["NATIVE_STOP_IGNORED"]));
}

fn denied_after_git_tree_check() {
    for mode in ["revoke", "slow_revoke", "within", "hang"] {
        let tmp = tempfile::tempdir().unwrap();
        let bin = tmp.path().join("bin");
        let wt = tmp.path().join("wt");
        fs::create_dir_all(&bin).unwrap();
        fs::create_dir_all(&wt).unwrap();
        let git_ran = wt.join("git_ran");
        let git_done = wt.join("git_done");
        let script = match mode {
            "revoke" => format!(
                "#!/bin/sh\ntouch {}\necho 0123456789abcdef\nexit 0\n",
                git_ran.display()
            ),
            "slow_revoke" => format!(
                "#!/bin/sh\ntouch {}\nsleep 0.45\ntouch {}\necho 0123456789abcdef\nexit 0\n",
                git_ran.display(),
                git_done.display()
            ),
            "hang" => format!("#!/bin/sh\ntouch {}\nsleep 30\nexit 0\n", git_ran.display()),
            _ => format!(
                "#!/bin/sh\ntouch {}\nsleep 0.15\necho 0123456789abcdef\nexit 0\n",
                git_ran.display()
            ),
        };
        let git_path = bin.join("git");
        fs::write(&git_path, script).unwrap();
        fs::set_permissions(&git_path, fs::Permissions::from_mode(0o755)).unwrap();

        let old_path = std::env::var("PATH").unwrap_or_default();
        let new_path = format!("{}:{old_path}", bin.display());
        let status = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "native_stop", "--nocapture"])
            .env("PATH", new_path)
            .env("FIXTURE_GIT_MODE", mode)
            .env("FIXTURE_GIT_DIR", &wt)
            .status()
            .unwrap();
        assert!(status.success(), "git tree gate fixture {mode} failed");
        assert!(git_ran.exists(), "fake git must have run for {mode}");
        if mode == "slow_revoke" {
            assert!(git_done.exists(), "slow fake git must finish before denial");
        }
        assert!(!wt.join("spawned").exists(), "tool spawned after {mode}");
    }
}

fn run_git_fixture(mode: &str, dir: &Path) {
    let action = id("tree_gate");
    let mut req = wire_req(dir, "tree_gate", "touch spawned", false, true, true);
    if mode == "within" {
        req.within_ms = Some(80);
    }
    let bytes = encode(&req);
    let later = Instant::now() + 20 * SECOND;
    let git_ran = dir.join("git_ran");
    let mode_owned = mode.to_string();
    let t0 = Instant::now();
    let port = ProcessPort::default().with_native_stop(action, &bytes, later, move || {
        if matches!(mode_owned.as_str(), "revoke" | "slow_revoke" | "hang") && git_ran.exists() {
            return None;
        }
        Some(later)
    });
    assert_denied(port, action, &bytes, &dir.join("spawned"));
    assert!(
        t0.elapsed() < 3 * SECOND,
        "git tree gate {mode} took too long: {:?}",
        t0.elapsed()
    );
}

fn allowed_and_fenced_boundaries() {
    let tmp = tempfile::tempdir().unwrap();
    let outside_tmp = tempfile::tempdir().unwrap();
    let wt = tmp.path().join("wt");
    let secret_dir = outside_tmp.path().join("secrets");
    fs::create_dir_all(&wt).unwrap();
    fs::create_dir_all(&secret_dir).unwrap();
    let secret_file = secret_dir.join("key.pem");
    fs::write(&secret_file, "SECRET_KEY_MATERIAL").unwrap();
    let outside_file = outside_tmp.path().join("outside");
    let _tcp = std::net::TcpListener::bind("127.0.0.1:0").unwrap();

    // Clone isolation: cloning base before `with_native_stop` keeps base unaffected.
    let base_port = ProcessPort::default();
    let action = id("ok_run");
    let tcp_port = _tcp.local_addr().unwrap().port();
    let host_tmp_escape =
        std::env::temp_dir().join(format!("host-node-native-escape-{}", std::process::id()));
    let _ = fs::remove_file(&host_tmp_escape);
    let cmd = format!(
        "echo hello\n\
         echo work > inside.txt\n\
         echo scratch > /tmp/guest_scratch.txt\n\
         (cat {} 2>/dev/null && echo LEAK_KEY) || echo NO_KEY\n\
         (echo bad > {} 2>/dev/null && echo LEAK_WRITE) || echo NO_OUTSIDE\n\
         echo iso > {} 2>/dev/null || true\n\
         /usr/bin/python3 -I -S -c 'import socket\ntry:\n s = socket.socket(socket.AF_INET, socket.SOCK_STREAM)\n s.connect((\"127.0.0.1\", {}))\n print(\"LEAK_NET\")\nexcept OSError:\n print(\"NO_NET\")'\n",
        secret_file.display(),
        outside_file.display(),
        host_tmp_escape.display(),
        tcp_port,
    );
    let req = wire_req(&wt, "ok_run", &cmd, false, true, false);
    let bytes = encode(&req);
    let later = Instant::now() + 20 * SECOND;
    let native_port = base_port
        .clone()
        .with_native_stop(action, &bytes, later, move || Some(later));

    let res = body(native_port.send(action, &bytes));
    assert_eq!(res["exit"], json!(0));
    assert_eq!(res["fence"], json!("host.fence.linux_landlock_run"));
    let out = res["out"].to_string();
    assert!(out.contains("hello"), "{res}");
    assert!(out.contains("NO_KEY"), "{res}");
    assert!(out.contains("NO_OUTSIDE"), "{res}");
    assert!(out.contains("NO_NET"), "{res}");
    assert!(!out.contains("LEAK_"), "{res}");
    assert_eq!(res["admitted"], json!(""));
    assert!(!outside_file.exists());
    assert!(!host_tmp_escape.exists());
    assert_eq!(
        fs::read_to_string(wt.join("inside.txt")).unwrap().trim(),
        "work"
    );

    // A legitimate fenced run finishing well before a short deadline still succeeds cleanly.
    let fast_action = id("short_ok");
    let fast_req = wire_req(&wt, "short_ok", "echo fast_ok", false, true, false);
    let fast_bytes = encode(&fast_req);
    let short_dl = Instant::now() + Duration::from_millis(5000);
    let fast_port =
        base_port
            .clone()
            .with_native_stop(fast_action, &fast_bytes, short_dl, move || Some(short_dl));
    let fast_res = body(fast_port.send(fast_action, &fast_bytes));
    assert_eq!(fast_res["exit"], json!(0));
    assert_eq!(fast_res["fence"], json!("host.fence.linux_landlock_run"));
    assert_eq!(fast_res["out"], json!(["fast_ok"]));

    // Non-native base clone still runs an unrelated request cleanly.
    let plain_req = wire_req(&wt, "base_ok", "echo plain_ok", true, false, false);
    let plain_res = body(base_port.send(id("base_ok"), &encode(&plain_req)));
    assert_eq!(plain_res["exit"], json!(0));
    assert_eq!(plain_res["out"], json!(["plain_ok"]));
}

fn exercise_stop(mode: &str, trigger: &str) {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    fs::write(dir.join("fixture.py"), TREE_FIXTURE).unwrap();
    let cmd = format!("exec /usr/bin/python3 -I -S fixture.py {mode}");
    let mut req = wire_req(dir, "tree", &cmd, false, true, false);
    if trigger == "within_ms" {
        req.within_ms = Some(5500);
    }
    let bytes = encode(&req);
    let far = Instant::now() + 30 * SECOND;
    let alive = Arc::new(AtomicBool::new(true));
    let cutoff = Arc::new(std::sync::Mutex::new(far));
    let block_now = Arc::new(AtomicBool::new(false));
    let (unblock_tx, unblock_rx) = mpsc::channel::<()>();
    let unblock_rx = Arc::new(std::sync::Mutex::new(unblock_rx));
    let read_calls = Arc::new(AtomicUsize::new(0));

    let alive_c = alive.clone();
    let cutoff_c = cutoff.clone();
    let block_c = block_now.clone();
    let rx_c = unblock_rx.clone();
    let calls_c = read_calls.clone();
    let trigger_owned = trigger.to_string();

    let bound_at = Instant::now();
    let initial_dl = if trigger == "deadline" {
        bound_at + Duration::from_millis(5500)
    } else {
        far
    };
    let port = ProcessPort::default().with_native_stop(id("tree"), &bytes, initial_dl, move || {
        let n = calls_c.fetch_add(1, Ordering::Relaxed);
        if block_c.load(Ordering::Acquire) {
            let _ = rx_c.lock().unwrap().recv();
            return None;
        }
        if !alive_c.load(Ordering::Acquire) {
            return None;
        }
        let cur = *cutoff_c.lock().unwrap();
        // After tightening on `short_lease` / `earlier`, attempt to extend back to `far`.
        if matches!(trigger_owned.as_str(), "short_lease" | "earlier") && cur < far && n % 2 == 1 {
            return Some(far);
        }
        Some(cur)
    });

    let clone_port = port.clone();
    let bytes_c = bytes.clone();
    let handle = thread::spawn(move || port.send(id("tree"), &bytes_c));

    wait_until(
        Instant::now() + 10 * SECOND,
        &format!("{mode}/{trigger} ready"),
        || {
            dir.join("ready").exists()
                && dir.join("child_ready").exists()
                && dir.join("beats").exists()
        },
    );

    // Concurrent send on a cloned port while slot is active must fail closed.
    let concurrent = clone_port.send(id("tree"), &bytes);
    assert!(
        matches!(concurrent, SendOutcome::Failed { .. }),
        "concurrent send must fail while slot held: {concurrent:?}"
    );

    let set_at = Instant::now();
    let is_deadline = matches!(
        trigger,
        "short_lease" | "earlier" | "within_ms" | "deadline" | "past_cutoff"
    );
    let t_trigger = match trigger {
        "revoked" => {
            alive.store(false, Ordering::Release);
            set_at
        }
        "fresh_loss" => {
            block_now.store(true, Ordering::Release);
            set_at
        }
        "short_lease" => {
            let target = set_at + Duration::from_millis(1300);
            *cutoff.lock().unwrap() = target;
            target
        }
        "earlier" => {
            let target = set_at + Duration::from_millis(400);
            *cutoff.lock().unwrap() = target;
            target
        }
        "past_cutoff" => {
            let target = set_at - Duration::from_millis(10);
            *cutoff.lock().unwrap() = target;
            set_at
        }
        "within_ms" => bound_at + Duration::from_millis(5500),
        "deadline" => initial_dl,
        other => panic!("unknown trigger {other}"),
    };

    if trigger != "past_cutoff" {
        wait_until(
            Instant::now() + 5 * SECOND,
            &format!("{mode}/{trigger} child_term"),
            || dir.join("child_term").exists(),
        );
        let term_at = Instant::now();
        if is_deadline {
            assert!(
                term_at < t_trigger,
                "{mode}/{trigger}: TERM must arrive before deadline (overshot by {:?})",
                term_at.saturating_duration_since(t_trigger)
            );
        } else {
            let term_elapsed = term_at.saturating_duration_since(t_trigger);
            assert!(
                term_elapsed < 2 * SECOND,
                "{mode}/{trigger}: TERM arrived too late: {term_elapsed:?}"
            );
        }
    }

    let outcome = handle.join().unwrap();
    let done_at = Instant::now();
    assert_not_success(&outcome);
    if is_deadline {
        let past_deadline = done_at.saturating_duration_since(t_trigger);
        assert!(
            past_deadline < Duration::from_millis(500),
            "{mode}/{trigger}: tree outlived deadline by {past_deadline:?}"
        );
        if trigger == "short_lease" {
            let from_read = done_at.saturating_duration_since(set_at);
            assert!(
                from_read <= Duration::from_millis(1850),
                "{mode}/{trigger}: 1.3 s shortened lease took {from_read:?}"
            );
        }
        if mode.starts_with("stubborn") && trigger != "past_cutoff" {
            assert!(
                done_at + Duration::from_millis(50) >= t_trigger,
                "{mode}/{trigger}: stubborn descendant was killed early before deadline"
            );
        }
    } else {
        let done_elapsed = done_at.saturating_duration_since(t_trigger);
        assert!(
            done_elapsed < 4 * SECOND,
            "{mode}/{trigger}: tree not empty by 4 s: {done_elapsed:?}"
        );
        if mode.starts_with("stubborn") {
            assert!(
                done_elapsed >= Duration::from_millis(1800),
                "{mode}/{trigger}: stubborn descendant lost 2 s TERM grace: {done_elapsed:?}"
            );
        }
    }
    if mode == "coop_slow_redir" {
        assert!(
            dir.join("child_cleaned").exists(),
            "{mode}/{trigger}: cooperative redirected descendant missed cleanup"
        );
    }
    if trigger != "past_cutoff" {
        assert!(
            dir.join("parent_term").exists(),
            "{mode}/{trigger}: parent did not see TERM"
        );
    }
    assert_tree_empty_independently(dir);
    drop(unblock_tx);
}

fn exercise_shell_waiting_coop(redirected: bool) {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let cmd = if redirected {
        "trap 'sleep 0.12\ntouch cleaned\necho caught > term\nexit 0' TERM\n\
         readlink /proc/self/ns/pid > ns\n\
         touch ready\n\
         sleep 60 >/dev/null 2>&1\n"
    } else {
        "trap 'sleep 0.12\ntouch cleaned\necho caught > term\nexit 0' TERM\n\
         readlink /proc/self/ns/pid > ns\n\
         touch ready\n\
         sleep 60\n"
    };
    let req = wire_req(dir, "sh_wait", cmd, false, true, false);
    let bytes = encode(&req);
    let far = Instant::now() + 30 * SECOND;
    let alive = Arc::new(AtomicBool::new(true));
    let alive_c = alive.clone();
    let port = ProcessPort::default().with_native_stop(id("sh_wait"), &bytes, far, move || {
        alive_c.load(Ordering::Acquire).then_some(far)
    });
    let bytes_c = bytes.clone();
    let handle = thread::spawn(move || port.send(id("sh_wait"), &bytes_c));
    wait_until(Instant::now() + 10 * SECOND, "shell ready", || {
        dir.join("ready").exists()
    });
    let t0 = Instant::now();
    alive.store(false, Ordering::Release);
    let outcome = handle.join().unwrap();
    assert_not_success(&outcome);
    assert!(
        dir.join("cleaned").exists(),
        "waiting shell cleanup subprocess must finish"
    );
    assert!(
        dir.join("term").exists(),
        "waiting shell must run TERM trap"
    );
    assert!(
        t0.elapsed() < 2 * SECOND,
        "cooperative shell took {:?}",
        t0.elapsed()
    );
    assert_tree_empty_independently(dir);
}

fn exercise_controller_loss(mode: &str) {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    fs::write(dir.join("fixture.py"), TREE_FIXTURE).unwrap();
    let mut ctrl = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "native_stop", "--nocapture"])
        .env("FIXTURE_CONTROLLER", dir)
        .env("FIXTURE_CONTROLLER_MODE", mode)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    wait_until(
        Instant::now() + 10 * SECOND,
        &format!("controller {mode} ready"),
        || {
            dir.join("ready").exists()
                && dir.join("child_ready").exists()
                && dir.join("beats").exists()
        },
    );
    let lost = Instant::now();
    ctrl.kill().unwrap();
    let _ = ctrl.wait();

    wait_until(
        Instant::now() + 3 * SECOND,
        &format!("controller {mode} child_term"),
        || dir.join("child_term").exists(),
    );
    assert!(
        lost.elapsed() < 2 * SECOND,
        "controller loss {mode}: TERM took {:?}",
        lost.elapsed()
    );

    let ns = fs::read_to_string(dir.join("ns")).unwrap();
    let ns = ns.trim().to_string();
    wait_until(
        Instant::now() + 4 * SECOND,
        &format!("controller {mode} empty"),
        || ns_live_count(&ns) == 0,
    );
    let empty_elapsed = lost.elapsed();
    assert!(
        empty_elapsed < 4 * SECOND,
        "controller loss {mode}: empty took {empty_elapsed:?}"
    );
    if matches!(mode, "stubborn" | "stubborn_redir" | "py_h2" | "sh_h1") {
        assert!(
            empty_elapsed >= Duration::from_millis(1800),
            "controller loss {mode}: stubborn descendant lost 2 s TERM grace: {empty_elapsed:?}"
        );
    }
    if mode != "sh_h1" {
        assert!(
            dir.join("parent_term").exists(),
            "controller loss {mode}: parent missed TERM"
        );
    }
    assert!(
        !dir.join("late_write").exists(),
        "controller loss {mode}: late write occurred"
    );
    assert_tree_empty_independently(dir);
}

const SH_ESC_CMD: &str = r#"trap 'echo p > parent_term
exit 0' TERM
readlink /proc/self/ns/pid > ns
setsid /bin/sh -c 'trap "echo c > child_term" TERM
touch child_ready
while true
do
  printf + >> beats
  sleep 0.025
done' >/dev/null 2>&1 </dev/null &
touch ready
sleep 60
"#;

const SH_H1_CMD: &str = r#"readlink /proc/self/ns/pid > ns
setsid /bin/sh -c 'trap "echo c > child_term" TERM
touch child_ready
while true
do
  printf + >> beats
  sleep 0.2
done' >/dev/null 2>&1 </dev/null &
touch ready
while [ ! -f child_term ]
do
  sleep 0.05
done
echo late > late_write
"#;

fn exercise_untrapped_root_escaped_child() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let req = wire_req(dir, "sh_h1", SH_H1_CMD, false, true, false);
    let bytes = encode(&req);
    let far = Instant::now() + 30 * SECOND;
    let alive = Arc::new(AtomicBool::new(true));
    let alive_c = alive.clone();
    let port = ProcessPort::default().with_native_stop(id("sh_h1"), &bytes, far, move || {
        alive_c.load(Ordering::Acquire).then_some(far)
    });
    let bytes_c = bytes.clone();
    let handle = thread::spawn(move || port.send(id("sh_h1"), &bytes_c));
    wait_until(Instant::now() + 10 * SECOND, "sh_h1 ready", || {
        dir.join("ready").exists() && dir.join("child_ready").exists() && dir.join("beats").exists()
    });
    let t0 = Instant::now();
    alive.store(false, Ordering::Release);
    let outcome = handle.join().unwrap();
    let elapsed = t0.elapsed();
    assert_not_success(&outcome);
    assert!(
        dir.join("child_term").exists(),
        "H1 escaped child missed TERM"
    );
    assert!(
        !dir.join("late_write").exists(),
        "H1 untrapped root ran late write"
    );
    assert!(elapsed < 4 * SECOND, "H1 stop took {elapsed:?}");
    assert_tree_empty_independently(dir);
}

fn exercise_wrapped_python_escaped_redir(mode: &str, redirect_wrapper: bool) {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    fs::write(dir.join("fixture.py"), TREE_FIXTURE).unwrap();
    let redir = if redirect_wrapper {
        " >/dev/null 2>&1"
    } else {
        ""
    };
    let cmd = format!(
        "touch started\n/usr/bin/python3 -I -S fixture.py {mode}{redir}\necho late > late_write\n"
    );
    let req = wire_req(dir, "py_h2", &cmd, false, true, false);
    let bytes = encode(&req);
    let far = Instant::now() + 30 * SECOND;
    let alive = Arc::new(AtomicBool::new(true));
    let alive_c = alive.clone();
    let port = ProcessPort::default().with_native_stop(id("py_h2"), &bytes, far, move || {
        alive_c.load(Ordering::Acquire).then_some(far)
    });
    let bytes_c = bytes.clone();
    let handle = thread::spawn(move || port.send(id("py_h2"), &bytes_c));
    wait_until(Instant::now() + 10 * SECOND, "py_h2 ready", || {
        dir.join("ready").exists() && dir.join("child_ready").exists() && dir.join("beats").exists()
    });
    let t0 = Instant::now();
    alive.store(false, Ordering::Release);
    let outcome = handle.join().unwrap();
    let elapsed = t0.elapsed();
    assert_not_success(&outcome);
    assert!(
        dir.join("child_term").exists(),
        "H2 escaped child missed TERM"
    );
    assert!(
        dir.join("parent_term").exists(),
        "H2 wrapped python missed TERM"
    );
    assert!(
        !dir.join("late_write").exists(),
        "H2 wrapper ran late write"
    );
    assert!(elapsed < 4 * SECOND, "H2 stop took {elapsed:?}");
    assert_tree_empty_independently(dir);
}

fn exercise_shell_escaped_and_fg_sleep() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let cmd = SH_ESC_CMD;
    let req = wire_req(dir, "sh_esc", cmd, false, true, false);
    let bytes = encode(&req);
    let far = Instant::now() + 30 * SECOND;
    let alive = Arc::new(AtomicBool::new(true));
    let alive_c = alive.clone();
    let port = ProcessPort::default().with_native_stop(id("sh_esc"), &bytes, far, move || {
        alive_c.load(Ordering::Acquire).then_some(far)
    });
    let bytes_c = bytes.clone();
    let handle = thread::spawn(move || port.send(id("sh_esc"), &bytes_c));
    wait_until(Instant::now() + 10 * SECOND, "sh_esc ready", || {
        dir.join("ready").exists() && dir.join("child_ready").exists() && dir.join("beats").exists()
    });
    let t0 = Instant::now();
    alive.store(false, Ordering::Release);
    let outcome = handle.join().unwrap();
    let elapsed = t0.elapsed();
    assert_not_success(&outcome);
    assert!(dir.join("child_term").exists(), "escaped shell missed TERM");
    assert!(dir.join("parent_term").exists(), "root shell missed TERM");
    assert!(elapsed < 4 * SECOND, "sh_esc stop took {elapsed:?}");
    assert_tree_empty_independently(dir);
}

fn exercise_real_git_tree_and_admitted_act() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let git = |args: &[&str]| {
        assert!(
            Command::new("git")
                .args(args)
                .current_dir(dir)
                .output()
                .unwrap()
                .status
                .success()
        );
    };
    git(&["init", "-q"]);
    fs::write(
        dir.join("a"),
        "one
",
    )
    .unwrap();
    git(&["add", "a"]);
    git(&[
        "-c",
        "user.name=t",
        "-c",
        "user.email=t@example.invalid",
        "-c",
        "commit.gpgsign=false",
        "commit",
        "-q",
        "-m",
        "init",
    ]);
    let head = String::from_utf8(
        Command::new("git")
            .args(["rev-parse", "HEAD"])
            .current_dir(dir)
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap();
    // Bind outer `act` distinct from inner `wire.act` to prove exact `(act, admitted_wire)` binding.
    let req = wire_req(dir, "inner_act", "echo git_ok", false, true, true);
    let bytes = encode(&req);
    let outer_act = id("outer_act");
    let later = Instant::now() + 20 * SECOND;
    let port =
        ProcessPort::default().with_native_stop(outer_act, &bytes, later, move || Some(later));
    let res = body(port.send(outer_act, &bytes));
    assert_eq!(res["exit"], json!(0));
    assert_eq!(res["fence"], json!("host.fence.linux_landlock_run"));
    assert_eq!(
        res["tree"],
        json!({ "commit": head.trim(), "changed": false })
    );
}

const OWNERS_PGID_STUBBORN_CMD: &str = r#"/bin/sh -c '
  trap "" TERM
  echo $$ > child_pid
  touch child_ready
  while true
  do
    printf + >> beats
    sleep 0.025
  done
' >/dev/null 2>&1 </dev/null &
echo $$ > root_pid
touch ready
while true
do
  sleep 0.5
done
"#;

const OWNERS_PGID_COOP_CMD: &str = r#"/bin/sh -c '
  trap "echo c > child_term; exit 0" TERM
  echo $$ > child_pid
  touch child_ready
  while true
  do
    printf + >> beats
    sleep 0.025
  done
' >/dev/null 2>&1 </dev/null &
trap 'echo p > parent_term; exit 0' TERM
echo $$ > root_pid
touch ready
while true
do
  sleep 0.05
done
"#;

const OWNERS_PGID_ORPHAN_STUBBORN_CMD: &str = r#"/bin/sh -c '
  trap "" TERM
  echo $$ > child_pid
  touch child_ready
  while true
  do
    printf + >> beats
    sleep 0.025
  done
' >/dev/null 2>&1 </dev/null &
echo $$ > root_pid
touch ready
while [ ! -f exit_root ]
do
  sleep 0.02
done
exit 0
"#;

const OWNERS_TRAP_PGID_CMD: &str = r#"echo $$ > root_pid
trap '
  trap "" TERM
  /bin/sh -c "
    echo \$\$ > child_pid
    touch child_ready
    while true
    do
      printf + >> beats
      sleep 0.025
    done
  " >/dev/null 2>&1 </dev/null &
  touch parent_term
  exit 0
' TERM
touch ready
while true
do
  sleep 0.05
done
"#;

fn read_pid_file(path: &Path) -> Option<u32> {
    fs::read_to_string(path)
        .ok()
        .and_then(|s| s.trim().parse::<u32>().ok())
}

fn exercise_owners_controller_loss_pgid_survivor() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let mut ctrl = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "native_stop", "--nocapture"])
        .env("FIXTURE_CONTROLLER", dir)
        .env("FIXTURE_CONTROLLER_MODE", "owners_pgid_stubborn")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    wait_until(
        Instant::now() + 10 * SECOND,
        "owners_pgid_stubborn ready",
        || {
            dir.join("ready").exists()
                && dir.join("child_ready").exists()
                && dir.join("beats").exists()
                && read_pid_file(&dir.join("root_pid")).is_some()
                && read_pid_file(&dir.join("child_pid")).is_some()
        },
    );
    let root_pid = read_pid_file(&dir.join("root_pid")).unwrap();
    let child_pid = read_pid_file(&dir.join("child_pid")).unwrap();
    assert_ne!(child_pid, root_pid, "child must be distinct from root sh");
    assert_eq!(
        proc_stat_pgrp(child_pid),
        Some((false, root_pid)),
        "stubborn child must share root process group"
    );

    let lost = Instant::now();
    ctrl.kill().unwrap();
    let _ = ctrl.wait();

    wait_until(
        Instant::now() + 4 * SECOND,
        "owners_pgid_stubborn empty",
        || pgid_counts(root_pid) == (0, 0) && proc_stat_pgrp(child_pid).is_none(),
    );
    let empty_elapsed = lost.elapsed();
    assert!(
        empty_elapsed < 4 * SECOND,
        "owners controller loss took {empty_elapsed:?}"
    );
    assert!(
        empty_elapsed >= Duration::from_millis(1800),
        "owners controller loss skipped 2 s TERM grace: {empty_elapsed:?}"
    );
    assert_tree_empty_independently(dir);
}

struct CtrlCleanupGuard {
    ctrl: Option<std::process::Child>,
    pgid: Option<u32>,
}

impl CtrlCleanupGuard {
    fn kill_ctrl(&mut self) {
        if let Some(mut ctrl) = self.ctrl.take() {
            let _ = ctrl.kill();
            let _ = ctrl.wait();
        }
    }

    fn disarm(&mut self) {
        self.ctrl = None;
        self.pgid = None;
    }
}

impl Drop for CtrlCleanupGuard {
    fn drop(&mut self) {
        self.kill_ctrl();
        if let Some(pgid) = self.pgid.take() {
            let _ = Command::new("/bin/sh")
                .args([
                    "-c",
                    r#"kill -s KILL -- "-$1" 2>/dev/null || true"#,
                    "sh",
                    &pgid.to_string(),
                ])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
    }
}

fn exercise_owners_controller_loss_coop() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let ctrl = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "native_stop", "--nocapture"])
        .env("FIXTURE_CONTROLLER", dir)
        .env("FIXTURE_CONTROLLER_MODE", "owners_pgid_coop")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut guard = CtrlCleanupGuard {
        ctrl: Some(ctrl),
        pgid: None,
    };
    wait_until(
        Instant::now() + 10 * SECOND,
        "owners_pgid_coop ready",
        || {
            dir.join("ready").exists()
                && dir.join("child_ready").exists()
                && dir.join("beats").exists()
                && read_pid_file(&dir.join("root_pid")).is_some()
                && read_pid_file(&dir.join("child_pid")).is_some()
        },
    );
    let root_pid = read_pid_file(&dir.join("root_pid")).unwrap();
    let child_pid = read_pid_file(&dir.join("child_pid")).unwrap();
    guard.pgid = Some(root_pid);
    assert_ne!(child_pid, root_pid, "child must be distinct from root sh");
    assert_eq!(
        proc_stat_pgrp(child_pid),
        Some((false, root_pid)),
        "cooperative child must share root process group"
    );

    let lost = Instant::now();
    guard.kill_ctrl();

    wait_until(
        Instant::now() + 3 * SECOND,
        "owners_pgid_coop TERM markers and empty",
        || {
            dir.join("parent_term").exists()
                && dir.join("child_term").exists()
                && pgid_counts(root_pid) == (0, 0)
                && proc_stat_pgrp(child_pid).is_none()
        },
    );
    let empty_elapsed = lost.elapsed();
    assert!(
        dir.join("parent_term").exists(),
        "cooperative owners controller loss: root missed SIGTERM"
    );
    assert!(
        dir.join("child_term").exists(),
        "cooperative owners controller loss: child missed SIGTERM"
    );
    assert!(
        empty_elapsed < Duration::from_millis(1500),
        "cooperative owners controller loss took {empty_elapsed:?}; expected prompt SIGTERM exit < 1.5 s"
    );
    assert_tree_empty_independently(dir);
    guard.disarm();
}

fn exercise_owners_controller_loss_orphaned_pgid_survivor() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let ctrl = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "native_stop", "--nocapture"])
        .env("FIXTURE_CONTROLLER", dir)
        .env("FIXTURE_CONTROLLER_MODE", "owners_pgid_orphan_stubborn")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let ctrl_pid = ctrl.id();
    let mut guard = CtrlCleanupGuard {
        ctrl: Some(ctrl),
        pgid: None,
    };
    wait_until(
        Instant::now() + 10 * SECOND,
        "owners_pgid_orphan_stubborn ready",
        || {
            dir.join("ready").exists()
                && dir.join("child_ready").exists()
                && dir.join("beats").exists()
                && read_pid_file(&dir.join("root_pid")).is_some()
                && read_pid_file(&dir.join("child_pid")).is_some()
        },
    );
    let root_pid = read_pid_file(&dir.join("root_pid")).unwrap();
    let child_pid = read_pid_file(&dir.join("child_pid")).unwrap();
    guard.pgid = Some(root_pid);
    assert_ne!(child_pid, root_pid, "child must be distinct from root sh");
    assert_eq!(
        proc_stat_pgrp(child_pid),
        Some((false, root_pid)),
        "stubborn child must share root process group"
    );

    // Freeze the controller so root exits cleanly before controller loss / scan_host_tree runs,
    // leaving an orphaned SIGTERM-ignoring survivor in PGID `root_pid`.
    let stop_status = Command::new("/bin/sh")
        .args(["-c", r#"kill -s STOP "$1""#, "sh", &ctrl_pid.to_string()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .expect("send SIGSTOP to controller");
    assert!(stop_status.success(), "failed to pause controller");
    wait_until(Instant::now() + 3 * SECOND, "controller stopped", || {
        matches!(proc_stat_state(ctrl_pid), Some('T' | 't'))
    });

    fs::write(dir.join("exit_root"), b"1").unwrap();
    wait_until(
        Instant::now() + 3 * SECOND,
        "root exited before controller loss",
        || {
            proc_stat_pgrp(root_pid).is_none_or(|(zombie, _)| zombie)
                && proc_stat_ppid(child_pid) != Some(root_pid)
        },
    );
    assert_eq!(
        proc_stat_pgrp(child_pid),
        Some((false, root_pid)),
        "orphaned stubborn child must remain live in PGID {root_pid} before controller loss"
    );

    let lost = Instant::now();
    guard.kill_ctrl();

    wait_until(
        Instant::now() + 4 * SECOND,
        "owners_pgid_orphan_stubborn empty",
        || pgid_counts(root_pid) == (0, 0) && proc_stat_pgrp(child_pid).is_none(),
    );
    let empty_elapsed = lost.elapsed();
    assert!(
        empty_elapsed < 4 * SECOND,
        "orphaned owners controller loss took {empty_elapsed:?}"
    );
    assert!(
        empty_elapsed >= Duration::from_millis(1800),
        "orphaned owners controller loss exited early before 2 s TERM grace: {empty_elapsed:?}"
    );
    assert_tree_empty_independently(dir);
    guard.disarm();
}

fn exercise_owners_trap_spawned_pgid_survivor(trigger: &str) {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let tag = format!("owners_trap_{trigger}");
    let req = wire_req(dir, &tag, OWNERS_TRAP_PGID_CMD, true, false, false);
    let bytes = encode(&req);
    let far = Instant::now() + 30 * SECOND;
    let alive = Arc::new(AtomicBool::new(true));
    let cutoff = Arc::new(std::sync::Mutex::new(far));
    let alive_c = alive.clone();
    let cutoff_c = cutoff.clone();

    let port = ProcessPort::default().with_native_stop(id(&tag), &bytes, far, move || {
        if !alive_c.load(Ordering::Acquire) {
            return None;
        }
        Some(*cutoff_c.lock().unwrap())
    });
    let clone_port = port.clone();
    let bytes_c = bytes.clone();
    let tag_c = tag.clone();
    let handle = thread::spawn(move || port.send(id(&tag_c), &bytes_c));

    wait_until(
        Instant::now() + 10 * SECOND,
        &format!("owners_trap/{trigger} ready"),
        || dir.join("ready").exists() && read_pid_file(&dir.join("root_pid")).is_some(),
    );
    let root_pid = read_pid_file(&dir.join("root_pid")).unwrap();

    let set_at = Instant::now();
    let t_trigger = match trigger {
        "revoked" => {
            alive.store(false, Ordering::Release);
            set_at
        }
        "short_lease" => {
            let target = set_at + Duration::from_millis(1200);
            *cutoff.lock().unwrap() = target;
            target
        }
        other => panic!("unknown owners trigger {other}"),
    };

    wait_until(
        Instant::now() + 5 * SECOND,
        &format!("owners_trap/{trigger} child_ready"),
        || {
            dir.join("parent_term").exists()
                && dir.join("child_ready").exists()
                && dir.join("beats").exists()
                && read_pid_file(&dir.join("child_pid")).is_some()
        },
    );
    let child_pid = read_pid_file(&dir.join("child_pid")).unwrap();
    assert_ne!(child_pid, root_pid);

    if trigger == "revoked" {
        // Root sh has already exited via `exit 0`; the slot must remain held while the PGID
        // member is still alive during grace.
        let concurrent = clone_port.send(id(&tag), &bytes);
        assert!(
            matches!(concurrent, SendOutcome::Failed { .. }),
            "slot released while PGID survivor still active: {concurrent:?}"
        );
    }

    let outcome = handle.join().unwrap();
    let done_at = Instant::now();
    assert_not_success(&outcome);

    // Zero PGID members must remain before `send()` returns and releases the slot.
    assert_eq!(
        pgid_counts(root_pid),
        (0, 0),
        "owners_trap/{trigger}: PGID {root_pid} still had members when send() returned"
    );
    assert!(
        proc_stat_pgrp(child_pid).is_none(),
        "owners_trap/{trigger}: trap child {child_pid} still alive when send() returned"
    );

    if trigger == "revoked" {
        let done_elapsed = done_at.saturating_duration_since(t_trigger);
        assert!(
            done_elapsed >= Duration::from_millis(1800),
            "owners_trap/{trigger}: returned early before 2 s grace: {done_elapsed:?}"
        );
        assert!(
            done_elapsed < 4 * SECOND,
            "owners_trap/{trigger}: took too long: {done_elapsed:?}"
        );
    } else {
        assert!(
            done_at + Duration::from_millis(50) >= t_trigger,
            "owners_trap/{trigger}: returned early before deadline"
        );
        let past_deadline = done_at.saturating_duration_since(t_trigger);
        assert!(
            past_deadline < Duration::from_millis(500),
            "owners_trap/{trigger}: outlived deadline by {past_deadline:?}"
        );
    }
    assert_tree_empty_independently(dir);
}

fn exercise_owners_short_lived_children_fd_bounded() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let cmd =
        "i=0\nwhile [ \"$i\" -lt 90 ]\ndo\n  sleep 0.03\n  i=$((i + 1))\ndone\necho done_90\n";
    let req = wire_req(dir, "owners_fd", cmd, true, false, false);
    let bytes = encode(&req);
    let far = Instant::now() + 30 * SECOND;
    let port =
        ProcessPort::default().with_native_stop(id("owners_fd"), &bytes, far, move || Some(far));

    let baseline_fds = open_fd_count();
    let done = Arc::new(AtomicBool::new(false));
    let done_c = done.clone();
    let bytes_c = bytes.clone();
    let handle = thread::spawn(move || {
        let out = port.send(id("owners_fd"), &bytes_c);
        done_c.store(true, Ordering::Release);
        out
    });

    let mut peak_fds = baseline_fds;
    while !done.load(Ordering::Acquire) {
        peak_fds = peak_fds.max(open_fd_count());
        thread::sleep(Duration::from_millis(25));
    }

    let res = body(handle.join().unwrap());
    assert_eq!(res["exit"], json!(0));
    assert_eq!(res["out"], json!(["done_90"]));

    let after_fds = open_fd_count();
    assert!(
        peak_fds <= baseline_fds + 24,
        "open FD count grew excessively during 90 short-lived children: baseline={baseline_fds}, peak={peak_fds}"
    );
    assert!(
        after_fds <= baseline_fds + 4,
        "open FD count leaked after run: baseline={baseline_fds}, after={after_fds}"
    );
}

fn run_controller_fixture(dir: &Path, mode: &str) {
    let (owners, fenced, cmd) = match mode {
        "owners_pgid_stubborn" => (true, false, OWNERS_PGID_STUBBORN_CMD.to_string()),
        "owners_pgid_coop" => (true, false, OWNERS_PGID_COOP_CMD.to_string()),
        "owners_pgid_orphan_stubborn" => (true, false, OWNERS_PGID_ORPHAN_STUBBORN_CMD.to_string()),
        "sh_esc" => (false, true, SH_ESC_CMD.to_string()),
        "sh_h1" => (false, true, SH_H1_CMD.to_string()),
        "py_h2" => (
            false,
            true,
            "touch started
/usr/bin/python3 -I -S fixture.py stubborn_redir
echo late > late_write
"
            .to_string(),
        ),
        "py_coop_redir" => (
            false,
            true,
            "touch started
/usr/bin/python3 -I -S fixture.py coop_redir >/dev/null 2>&1
echo late > late_write
"
            .to_string(),
        ),
        _ => (
            false,
            true,
            format!("exec /usr/bin/python3 -I -S fixture.py {mode}"),
        ),
    };
    let req = wire_req(dir, "ctrl", &cmd, owners, fenced, false);
    let bytes = encode(&req);
    let far = Instant::now() + 30 * SECOND;
    let port = ProcessPort::default().with_native_stop(id("ctrl"), &bytes, far, move || Some(far));
    let out = port.send(id("ctrl"), &bytes);
    panic!("controller returned before SIGKILL: {out:?}");
}

#[test]
fn native_stop() {
    if let (Some(mode), Some(dir)) = (
        std::env::var_os("FIXTURE_GIT_MODE"),
        std::env::var_os("FIXTURE_GIT_DIR"),
    ) {
        run_git_fixture(&mode.to_string_lossy(), Path::new(&dir));
        return;
    }
    if let Some(dir) = std::env::var_os("FIXTURE_CONTROLLER") {
        let mode = std::env::var("FIXTURE_CONTROLLER_MODE").unwrap_or_else(|_| "stubborn".into());
        run_controller_fixture(Path::new(&dir), &mode);
        return;
    }

    denied_before_spawn();
    denied_after_git_tree_check();
    allowed_and_fenced_boundaries();

    // Keep both a plain non-native neighbour and a fenced neighbour alive across every stop.
    let plain_tmp = tempfile::tempdir().unwrap();
    let plain_dir = plain_tmp.path();
    let plain_cmd =
        "touch ready\nwhile [ ! -f finish ]\ndo\n sleep 0.05\ndone\necho neighbour_ok\n";
    let ntag = format!("neighbour-{}", std::process::id());
    let plain_req = encode(&wire_req(plain_dir, &ntag, plain_cmd, true, false, false));
    let plain_handle = thread::spawn(move || ProcessPort::default().send(id(&ntag), &plain_req));
    wait_until(
        Instant::now() + 10 * SECOND,
        "plain neighbour ready",
        || plain_dir.join("ready").exists(),
    );

    let fenced_tmp = tempfile::tempdir().unwrap();
    let fenced_dir = fenced_tmp.path();
    let fenced_cmd = "touch ready\nwhile [ ! -f finish ]\ndo\n sleep 0.05\ndone\necho fenced_ok\n";
    let fenced_neighbour = Command::new(HOST_NODE_BIN)
        .args([
            "sandbox-run",
            "--sh",
            "--keep",
            "4",
            &fenced_dir.to_string_lossy(),
            fenced_cmd,
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    wait_until(
        Instant::now() + 10 * SECOND,
        "fenced neighbour ready",
        || fenced_dir.join("ready").exists(),
    );

    exercise_stop("coop", "revoked");
    exercise_stop("coop_slow_redir", "revoked");
    exercise_stop("stubborn", "revoked");
    exercise_stop("stubborn_redir", "revoked");
    exercise_stop("coop", "short_lease");
    exercise_stop("stubborn", "short_lease");
    exercise_stop("stubborn_redir", "short_lease");
    exercise_stop("stubborn", "earlier");
    exercise_stop("stubborn", "past_cutoff");
    exercise_stop("stubborn", "fresh_loss");
    exercise_stop("stubborn", "within_ms");
    exercise_stop("stubborn", "deadline");
    exercise_real_git_tree_and_admitted_act();
    exercise_shell_waiting_coop(false);
    exercise_shell_waiting_coop(true);
    exercise_shell_escaped_and_fg_sleep();
    exercise_untrapped_root_escaped_child();
    exercise_wrapped_python_escaped_redir("stubborn_redir", false);
    exercise_wrapped_python_escaped_redir("coop_redir", true);
    exercise_controller_loss("coop");
    exercise_controller_loss("stubborn");
    exercise_controller_loss("stubborn_redir");
    exercise_controller_loss("sh_esc");
    exercise_controller_loss("sh_h1");
    exercise_controller_loss("py_h2");
    exercise_controller_loss("py_coop_redir");
    exercise_owners_controller_loss_pgid_survivor();
    exercise_owners_controller_loss_coop();
    exercise_owners_controller_loss_orphaned_pgid_survivor();
    exercise_owners_trap_spawned_pgid_survivor("revoked");
    exercise_owners_trap_spawned_pgid_survivor("short_lease");
    exercise_owners_short_lived_children_fd_bounded();

    // Verify both neighbours stayed intact throughout every stop and finish cleanly.
    fs::write(plain_dir.join("finish"), b"1").unwrap();
    let plain_out = body(plain_handle.join().unwrap());
    assert_eq!(plain_out["exit"], json!(0));
    assert_eq!(
        plain_out["out"],
        json!(["neighbour_ok"]),
        "plain_out={plain_out}"
    );

    fs::write(fenced_dir.join("finish"), b"1").unwrap();
    let fenced_out = fenced_neighbour.wait_with_output().unwrap();
    assert!(fenced_out.status.success());
    let fenced_json: Value = serde_json::from_slice(&fenced_out.stdout).unwrap();
    assert_eq!(fenced_json["exit"], json!(0));
    assert_eq!(fenced_json["out"], json!(["fenced_ok"]));
}
