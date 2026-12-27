//! `ProcessPort::with_native_stop` on real child programs, fenced (`sandbox-run`) and not: what is admitted, when a
//! running tree is told to stop, and that nothing of it outlives the stop. What happens by itself is waited for with the
//! kit's patience. Where the time is the subject, the test holds the port's clock and moves it ([`Clock`]).

use core_base::fingerprint::{Id, Purpose};
use core_gate::effect::{OutsidePort, SendOutcome, WireRequest};
use core_pack_api::FarAnswer;
use host_node::outside::ProcessPort;
use proofs_host::program::{PATIENCE, fed, script, wait_for};
use serde_json::{Value, json};
use std::cell::Cell;
use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::thread::{self, sleep};
use std::time::{Duration, Instant};

const SECOND: Duration = Duration::from_secs(1);
/// What a tree that was told to stop has before it is killed.
const GRACE: Duration = Duration::from_secs(2);
/// An end no test comes to: all the waits of one, each with the kit's patience, are over before it.
const FAR: Duration = PATIENCE.saturating_mul(10);

/// What the test's [`Clock`] shows, in nanoseconds of the system's steady clock.
static SHOWN: AtomicU64 = AtomicU64::new(0);
/// How often the port has looked at it since the test last cleared this.
static LOOKS: AtomicU64 = AtomicU64::new(0);

thread_local! {
    /// Whether this thread is told the time by the test's [`Clock`].
    static BY_HAND: Cell<bool> = const { Cell::new(false) };
}

/// The port takes its time from `Instant::now`, which asks the C library's `clock_gettime`. This program defines that name
/// itself: a thread inside [`by_hand`] is told what the test's [`Clock`] shows, any other one what the system says. It
/// stands here and not in the laboratory, where every test program would get it.
#[cfg(target_os = "linux")]
#[allow(unsafe_code)]
// SAFETY: the name has the C library's own arguments and answers, and hands on every question it does not answer itself.
#[unsafe(no_mangle)]
unsafe extern "C" fn clock_gettime(
    clock: libc::clockid_t,
    time: *mut libc::timespec,
) -> libc::c_int {
    if clock != libc::CLOCK_MONOTONIC || !BY_HAND.get() {
        // SAFETY: these are the caller's own arguments, for the system call of this name.
        return unsafe { libc::syscall(libc::SYS_clock_gettime, clock, time) } as libc::c_int;
    }
    LOOKS.fetch_add(1, SeqCst);
    let shown = Duration::from_nanos(SHOWN.load(SeqCst));
    // SAFETY: clock_gettime's caller supplies a writable timespec for the result.
    unsafe {
        time.write(libc::timespec {
            tv_sec: shown.as_secs() as _,
            tv_nsec: shown.subsec_nanos() as _,
        });
    }
    0
}

/// Runs `run` on the time of the test's [`Clock`].
fn by_hand<T>(run: impl FnOnce() -> T) -> T {
    BY_HAND.set(true);
    let done = run();
    BY_HAND.set(false);
    done
}

/// The port's clock in the test's hand, with the time it shows. It stands until the test moves it. When it is dropped the
/// time runs out: a check that fails then ends the port's run and does not wait for it.
struct Clock(Instant);

impl Clock {
    /// It stands at the system's present.
    fn stopped() -> Clock {
        SHOWN.store(0, SeqCst);
        let mut clock = Clock(by_hand(Instant::now));
        clock.to(Instant::now());
        assert_eq!(
            by_hand(Instant::now),
            clock.0,
            "the port reads the clock this test holds"
        );
        clock
    }

    /// Moves it on to `at`. It never goes back.
    fn to(&mut self, at: Instant) {
        SHOWN.fetch_add((at - self.0).as_nanos() as u64, SeqCst);
        self.0 = self.0.max(at);
    }

    /// Waits for `there` while the clock goes on, never past `last`: a step each time the port has looked at it, and no
    /// faster than the system's. A busy host slows it, and takes no time from the port or from its tree.
    fn until<T>(&mut self, last: Instant, what: &str, mut there: impl FnMut() -> Option<T>) -> T {
        wait_for(what, || {
            let found = there();
            if found.is_none() && LOOKS.swap(0, SeqCst) > 0 {
                self.to(last.min(self.0 + Duration::from_millis(20)));
            }
            found
        })
    }

    /// At `at` the tree still runs: the port has looked at that time in turn after turn of its loop, and then the tree goes
    /// on with its beats. That a process is there would not tell: what runs a tree behind the fence outlives it a little.
    fn kept(&mut self, at: Instant, dir: &Path, name: &str) {
        self.to(at);
        LOOKS.store(0, SeqCst);
        let gone = || living(dir) == 0;
        wait_for("the port to look at its clock", || {
            (LOOKS.load(SeqCst) > 30 || gone()).then_some(())
        });
        let beats = || fs::metadata(dir.join("beats")).map_or(0, |beats| beats.len());
        let before = beats();
        wait_for(&format!("{name}: another beat"), || {
            (beats() > before || gone()).then_some(())
        });
        assert!(!gone(), "{name}: killed early");
    }

    /// The tree is gone while the clock goes on to `last`, and no later. Only then does the port answer: within a second of
    /// its own time.
    fn gone(&mut self, last: Instant, dir: &Path, name: &str, answered: impl Fn() -> bool) {
        self.until(last, &format!("{name}: its end"), || {
            let answered = answered();
            let gone = living(dir) == 0;
            assert!(gone || !answered, "{name}: answered before its end");
            gone.then_some(())
        });
        self.until(self.0 + SECOND, &format!("{name}: the answer"), || {
            answered().then_some(())
        });
    }
}

impl Drop for Clock {
    fn drop(&mut self) {
        self.to(self.0 + 2 * FAR);
    }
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

/// What the port answers to `bytes`, whose lease stands. Its clock goes on with it, so that a busy host does not make the
/// controller look silent. `meanwhile` is done again and again until then.
fn sent(bytes: &[u8], mut meanwhile: impl FnMut()) -> SendOutcome {
    let far = Instant::now() + FAR;
    let (port, _lease) = leased(bytes, far, Lease::Until(far));
    thread::scope(|scope| {
        let mut clock = Clock::stopped();
        let run = scope.spawn(|| by_hand(|| port.send(act(), bytes)));
        clock.until(far, "the answer", || {
            meanwhile();
            run.is_finished().then_some(())
        });
        run.join().unwrap()
    })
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
/// a trap starts outside the fence is told to stop too. The second one's last act, when it leaves by itself, is the mark
/// `left`; one that is killed does not write it. The trap for it is set after the one for TERM: the other way round, bash
/// forgets a TERM that meets it between the fork and the exec of a program, and the program runs on.
fn tree(root: &str, session: &str, on_term: &str, quiet: bool) -> String {
    let pipes = if quiet {
        ">/dev/null 2>&1 </dev/null"
    } else {
        ""
    };
    format!(
        "{session} /bin/sh -c 'trap \": > child_term; {on_term}\" TERM\ntrap \": > left\" EXIT\ntouch child_ready\nwhile :\ndo printf + >> beats; sleep 0.025\ndone' {pipes} &\n{root}"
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
    /// What the tree writes. The name of a mark that is written as soon as TERM comes through ends with `_term`.
    marks: &'static [&'static str],
}

/// The one `sleep 600` is longer than the kit waits: a signal ends it, or its case fails. That program says itself that it
/// runs: before that, its shell does not wait for it yet.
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
        case("a slow clean-up is waited for", tree(ROOT, ESCAPED, "sleep 0.35; touch cleaned; exit 0", true), false, false, &["parent_term", "child_term", "cleaned"]),
        case("an escaped one stays", tree(ROOT, ESCAPED, "", false), false, true, &["parent_term", "child_term"]),
        case("an escaped one without pipes stays", tree(ROOT, ESCAPED, "", true), false, true, &["parent_term", "child_term"]),
        case("a root without a trap", tree(BARE_ROOT, ESCAPED, "", true), false, true, &["child_term"]),
        case("a shell that waits for a program", "trap ': > parent_term; sleep 0.12; touch cleaned; exit 0' TERM\ntrap ': > left' EXIT\ntouch ready\n/bin/sh -c ': > child_ready; exec sleep 600'\n".into(), false, false, &["parent_term", "cleaned"]),
        case("the Owner's own, both leave", tree(ROOT, "", "exit 0", true), true, false, &["parent_term", "child_term"]),
        case("the Owner's own, one stays", tree(ROOT, "", "", true), true, true, &["parent_term", "child_term"]),
        case("the Owner's own, started by the trap", "trap 'trap \"\" TERM; while :; do printf + >> beats; sleep 0.025; done >/dev/null 2>&1 & : > parent_term; exit 0' TERM\ntouch ready child_ready\nwhile :\ndo sleep 0.05\ndone\n".into(), true, true, &["parent_term"]),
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
    assert_eq!(
        dir.join("left").exists(),
        !case.stubborn,
        "{}: it leaves by itself, or stays and is killed",
        case.name
    );
    assert!(!dir.join("late_write").exists(), "{}", case.name);
}

/// A revoked tree is told at once: it ends at will, or after two seconds of grace, and only then does the port answer.
fn revoked(case: &Case) {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path();
    let bytes = encode(&request(dir, &case.command, case.owners));
    let far = Instant::now() + FAR;
    let (port, lease) = leased(&bytes, far, Lease::Until(far));
    let second = port.clone();
    thread::scope(|scope| {
        let mut clock = Clock::stopped();
        let run = scope.spawn(|| by_hand(|| port.send(act(), &bytes)));
        started(dir);
        assert!(
            matches!(second.send(act(), &bytes), SendOutcome::Failed { .. }),
            "one run at a time"
        );
        let end = clock.0 + GRACE;
        let told = || {
            let mut marks = case.marks.iter().filter(|mark| mark.ends_with("_term"));
            marks.all(|mark| dir.join(mark).exists()).then_some(())
        };
        let term = format!("{}: TERM", case.name);
        *lease.lock().unwrap() = Lease::Revoked;
        if case.stubborn {
            wait_for(&term, told);
            clock.kept(end - Duration::from_millis(1), dir, case.name);
            clock.gone(end, dir, case.name, || run.is_finished());
        } else {
            // Nothing is killed, for the clock never comes to the end of the grace: what is gone left by itself. From TERM
            // on it goes no further than the longest clean-up, however long a busy host takes for that.
            clock.until(end - Duration::from_millis(1), &term, told);
            let last = (end - Duration::from_millis(1)).min(clock.0 + Duration::from_millis(350));
            clock.gone(last, dir, case.name, || run.is_finished());
        }
        let outcome = run.join().unwrap();
        assert!(
            !matches!(&outcome, SendOutcome::Sent { .. }) || body(outcome)["exit"] != 0,
            "{}",
            case.name
        );
    });
    nothing_is_left(case, dir);
}

/// Every end the run may have is kept by a tree that ignores TERM: told before it, gone at it, not killed before.
fn cut_off(which: &str) {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path();
    let mut wire = request(dir, &tree(ROOT, ESCAPED, "", true), false);
    let clock = Clock::stopped();
    let bound = clock.0;
    let (end, far) = (bound + Duration::from_millis(1_300), bound + FAR);
    wire.within_ms = (which == "within").then_some(1_300);
    let bytes = encode(&wire);
    let deadline = if which == "deadline" { end } else { far };
    let (port, lease) = by_hand(|| leased(&bytes, deadline, Lease::Until(far)));
    thread::scope(|scope| {
        // It moves in here, so that a check that fails drops it before the run is waited for.
        let mut clock = clock;
        let run = scope.spawn(|| by_hand(|| port.send(act(), &bytes)));
        started(dir);
        let told = || dir.join("child_term").exists().then_some(());
        let term = format!("{which}: TERM before the end");
        let end = match which {
            "past" => {
                *lease.lock().unwrap() = Lease::Until(bound - Duration::from_millis(10));
                bound
            }
            "silent" => {
                *lease.lock().unwrap() = Lease::Silent;
                clock.until(bound + SECOND, &term, told);
                // It was told between `bound` and now, and its two seconds count from then.
                let end = clock.0 + GRACE;
                clock.kept(bound + GRACE, dir, which);
                end
            }
            _ => {
                if which == "shortened" {
                    *lease.lock().unwrap() = Lease::Shortened(end, 0);
                    // With the third question the port has the answers to two: a wide one and the short one.
                    let asked = || matches!(*lease.lock().unwrap(), Lease::Shortened(_, 3..));
                    wait_for("the port to ask", || asked().then_some(()));
                }
                clock.until(end - Duration::from_millis(1), &term, told);
                clock.kept(end - Duration::from_millis(1), dir, which);
                end
            }
        };
        clock.gone(end, dir, which, || run.is_finished());
        run.join().unwrap();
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
        .spawn()
        .unwrap();
    started(dir);
    // The port starts its watcher after the tree. A controller that is lost in between leaves its tree to itself: that gap
    // is the port's, and no check here covers it.
    wait_for("the watcher", || watcher(controller.id()));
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
    // The watcher goes by the system's clock, which no test moves: a busy host makes its two seconds longer, never
    // shorter. The marks tell who left by itself and who was killed; `the_watcher_keeps_the_grace` tells that the
    // watcher allows no more.
    let took = lost.elapsed();
    assert!(
        !case.stubborn || took >= GRACE,
        "{}: killed early, after {took:?}",
        case.name
    );
    if !orphaned {
        nothing_is_left(case, dir);
    }
}

/// The command of the watcher that the port in the process `host` has started beside its tree: a shell with its script, the
/// script's name, the tree's group and the longest the run may last.
fn watcher(host: u32) -> Option<Vec<String>> {
    let host = host.to_string();
    let mut processes = fs::read_dir("/proc").unwrap().flatten();
    processes.find_map(|entry| {
        let stat = fs::read_to_string(entry.path().join("stat")).ok()?;
        let words = fs::read_to_string(entry.path().join("cmdline")).ok()?;
        let words: Vec<String> = words.split_terminator('\0').map(String::from).collect();
        let parent = stat.rsplit_once(") ")?.1.split(' ').nth(1)?;
        (parent == host && words.len() == 6 && words[3] == "sh").then_some(words)
    })
}

/// The watcher that a lost controller leaves behind allows the same two seconds, and no more. It asks `date` for the time,
/// so the command of a running watcher is started again here, word for word, where it finds a `date` of the test's. Nobody
/// holds the input of this one: its controller is lost.
fn the_watcher_keeps_the_grace() {
    let (home, bin) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (dir, bin) = (home.path(), bin.path());
    // It asks when it starts, when it finds itself alone, and then in each turn of its loop. From the third time on the
    // answer is what the test shows. That is never the time it was left at: the watcher would count its turns instead.
    script(
        bin,
        "date",
        &format!(
            "#!/bin/sh\ncd {}\necho >> looks\n[ $(wc -l < looks) -gt 2 ] && cat shows || echo 1000000\n",
            bin.display()
        ),
    );
    let alone_for = |ms: u32| {
        fs::write(bin.join("next"), format!("{}\n", 1_000_000 + ms)).unwrap();
        fs::rename(bin.join("next"), bin.join("shows")).unwrap();
    };
    let looks = || fs::metadata(bin.join("looks")).unwrap().len();
    alone_for(1);
    let stays =
        "trap ': > child_term' TERM\ntouch ready child_ready\nwhile :\ndo sleep 0.05\ndone\n";
    let bytes = encode(&request(dir, stays, true));
    let far = Instant::now() + FAR;
    let (port, _lease) = leased(&bytes, far, Lease::Until(far));
    thread::scope(|scope| {
        let mut clock = Clock::stopped();
        let run = scope.spawn(|| by_hand(|| port.send(act(), &bytes)));
        started(dir);
        let words = wait_for("the watcher", || watcher(std::process::id()));
        let mut alone = Command::new(&words[0])
            .args(&words[1..])
            .env_clear()
            .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        wait_for("TERM", || dir.join("child_term").exists().then_some(()));
        alone_for(1_999);
        let seen = looks();
        wait_for("the watcher to look at the time", || {
            (looks() > seen + 2 || living(dir) == 0).then_some(())
        });
        assert!(living(dir) > 0, "the watcher killed early");
        alone_for(2_000);
        clock.gone(clock.0, dir, "the watcher", || run.is_finished());
        run.join().unwrap();
        alone.wait().unwrap();
    });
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
    let far = Instant::now() + FAR;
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
        // The port ends a run whose lease it could not read for a third of a second. On a busy host the thread that reads
        // may have to wait for its turn that long; on a clock that stands no time passes over it.
        let _clock = Clock::stopped();
        let ended = by_hand(|| leased(&bytes, far, Lease::Until(far)).0.send(act(), &bytes));
        panic!("the controller is killed before its tree ends: {ended:?}");
    }
    let mut wire = request(dir, "touch ran", false);
    let mut payload: Value = serde_json::from_slice(&wire.payload).unwrap();
    payload["tree"] = json!(true);
    wire.payload = payload.to_string().into_bytes();
    let (bytes, asked) = (encode(&wire), dir.join("git_ran"));
    let port = ProcessPort::default()
        .with_native_stop(act(), &bytes, far, move || (!asked.exists()).then_some(far));
    thread::scope(|scope| {
        let mut clock = Clock::stopped();
        let last = clock.0 + 3 * SECOND;
        let run = scope.spawn(|| by_hand(|| port.send(act(), &bytes)));
        wait_for("git", || dir.join("git_ran").exists().then_some(()));
        clock.until(last, "the port to leave git", || {
            run.is_finished().then_some(())
        });
        assert!(matches!(run.join().unwrap(), SendOutcome::Failed { .. }));
    });
}

/// Nothing starts unless the request is the admitted one, byte for byte, and its lease stands at that moment.
fn denied_before_it_starts() {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path();
    let wire = request(dir, "touch ran", false);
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
        thread::scope(|scope| {
            let mut clock = Clock::stopped();
            let last = clock.0 + SECOND;
            let run = scope.spawn(|| by_hand(|| denied(&port, act(), &bytes, why)));
            clock.until(last, why, || run.is_finished().then_some(()));
        });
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
    let mut wire = request(dir, &command, false);
    wire.payload = String::from_utf8(wire.payload)
        .unwrap()
        .replace("\"tree\":false", "\"tree\":true")
        .into_bytes();
    let done = body(sent(&encode(&wire), || ()));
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
    let open = || fs::read_dir("/proc/self/fd").unwrap().count();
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

/// Runs `stops` beside another run, which none of them may reach. The trees of `stops` come one after another, and the
/// other run stays until the last of them is gone, however long they take. Each group of stops has one of its own.
fn beside_a_neighbour(stops: impl FnOnce()) {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path();
    let neighbour = encode(&request(
        dir,
        "touch ready\nwhile [ ! -f finish ]\ndo sleep 0.05\ndone\necho finished\n",
        true,
    ));
    thread::scope(|scope| {
        let neighbour = scope.spawn(|| body(ProcessPort::default().send(act(), &neighbour)));
        let finish = Finish(dir);
        wait_for("the neighbour", || dir.join("ready").exists().then_some(()));
        stops();
        drop(finish);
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
    the_watcher_keeps_the_grace();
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
