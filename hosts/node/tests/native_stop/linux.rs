//! Linux gives this test both process-tree observations in /proc and a per-thread monotonic clock.

use super::*;
use std::cell::Cell;
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};

static SHOWN: AtomicU64 = AtomicU64::new(0);
static LOOKS: AtomicU64 = AtomicU64::new(0);

thread_local! {
    static BY_HAND: Cell<bool> = const { Cell::new(false) };
}

// Instant uses clock_gettime on Linux. Only threads inside by_hand see the controlled clock.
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

pub(super) fn by_hand<T>(run: impl FnOnce() -> T) -> T {
    BY_HAND.set(true);
    let done = run();
    BY_HAND.set(false);
    done
}

// If an assertion unwinds, dropping the clock runs out the lease before the thread is joined.
pub(super) struct Clock(pub(super) Instant);

impl Clock {
    pub(super) fn stopped() -> Clock {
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

    fn to(&mut self, at: Instant) {
        SHOWN.fetch_add((at - self.0).as_nanos() as u64, SeqCst);
        self.0 = self.0.max(at);
    }

    // Advance time only as fast as the port observes it, so scheduling delays cost no grace.
    pub(super) fn until<T>(
        &mut self,
        last: Instant,
        what: &str,
        mut there: impl FnMut() -> Option<T>,
    ) -> T {
        wait_for(what, || {
            let found = there();
            if found.is_none() && LOOKS.swap(0, SeqCst) > 0 {
                self.to(last.min(self.0 + Duration::from_millis(20)));
            }
            found
        })
    }

    // The fence can outlive the tree. Wait for a heartbeat after the port has seen this instant.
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

    // The port must answer after the tree is gone, within one second of its own time.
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

// With bash the EXIT trap must follow the TERM trap. In the other order bash can lose TERM
// between fork and exec. The child marks its own exit to distinguish it from a kill.
fn tree(root: &str, session: &str, on_term: &str, quiet: bool) -> String {
    let pipes = if quiet {
        ">/dev/null 2>&1 </dev/null"
    } else {
        ""
    };
    format!(
        r#"{session} /bin/sh -c '
trap ": > child_term; {on_term}" TERM
trap ": > left" EXIT
touch child_ready
while :; do printf + >> beats; sleep 0.025; done' {pipes} &
{root}"#
    )
}

const ROOT: &str = "trap ': > parent_term; exit 0' TERM
touch ready
while [ ! -f leave ]; do sleep 0.05; done";
const BARE_ROOT: &str = "touch ready
while [ ! -f child_term ]; do sleep 0.05; done
sleep 0.1
touch late_write";
const ESCAPED: &str = "setsid";

struct Case {
    name: &'static str,
    command: String,
    owners: bool,
    stubborn: bool,
    marks: &'static [&'static str],
}

fn cases() -> [Case; 9] {
    let case = |name, command, owners, stubborn, marks| Case {
        name,
        command,
        owners,
        stubborn,
        marks,
    };
    const PAIR: &[&str] = &["parent_term", "child_term"];
    // The shell must already be waiting on sleep before a signal arrives.
    let waiting = "trap ': > parent_term; sleep 0.12; touch cleaned; exit 0' TERM
trap ': > left' EXIT
touch ready
/bin/sh -c ': > child_ready; exec sleep 600'";
    let started_by_trap = r#"trap 'trap "" TERM
while :; do printf + >> beats; sleep 0.025; done >/dev/null 2>&1 &
: > parent_term
exit 0' TERM
touch ready child_ready
while :; do sleep 0.05; done"#;
    let cleanup = tree(ROOT, ESCAPED, "sleep 0.35; touch cleaned; exit 0", true);
    let fenced = |on_term, quiet| tree(ROOT, ESCAPED, on_term, quiet);
    let own = |on_term| tree(ROOT, "", on_term, true);
    [
        case("both leave", fenced("exit 0", false), false, false, PAIR),
        case(
            "slow cleanup",
            cleanup,
            false,
            false,
            &["parent_term", "child_term", "cleaned"],
        ),
        case("escaped", fenced("", false), false, true, PAIR),
        case("escaped without pipes", fenced("", true), false, true, PAIR),
        case(
            "root without trap",
            tree(BARE_ROOT, ESCAPED, "", true),
            false,
            true,
            &["child_term"],
        ),
        case(
            "waiting shell",
            waiting.into(),
            false,
            false,
            &["parent_term", "cleaned"],
        ),
        case("owner both leave", own("exit 0"), true, false, PAIR),
        case("owner one stays", own(""), true, true, PAIR),
        case(
            "owner started by trap",
            started_by_trap.into(),
            true,
            true,
            &["parent_term"],
        ),
    ]
}

fn named(name: &str) -> Case {
    cases().into_iter().find(|c| c.name == name).unwrap()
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

fn revoked(case: &Case) {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path();
    let bytes = encode(&request(act(), dir, &case.command, case.owners));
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
            // Freeze time before grace expires so only voluntary cleanup can complete.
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
    let mut wire = request(act(), dir, &tree(ROOT, ESCAPED, "", true), false);
    let clock = Clock::stopped();
    let bound = clock.0;
    let (end, far) = (bound + Duration::from_millis(1_300), bound + FAR);
    wire.within_ms = (which == "within").then_some(1_300);
    let bytes = encode(&wire);
    let deadline = if which == "deadline" { end } else { far };
    let (port, lease) = by_hand(|| leased(&bytes, deadline, Lease::Until(far)));
    thread::scope(|scope| {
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

// A stop signal reaches one thread before the rest of its group.
fn stands_still(pid: u32) -> bool {
    let mut threads = fs::read_dir(format!("/proc/{pid}/task")).unwrap().flatten();
    threads.all(|thread| {
        fs::read_to_string(thread.path().join("stat")).is_ok_and(|stat| {
            stat.rsplit_once(") ")
                .is_some_and(|(_, rest)| rest.starts_with('T'))
        })
    })
}

// In the orphaned case the root exits while the controller is stopped.
fn controller_lost(name: &str, orphaned: bool) {
    let case = &named(name);
    let home = tempfile::tempdir().unwrap();
    let dir = home.path();
    let mut controller = again("controller", dir)
        .env("STOP_CASE", name)
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    started(dir);
    // The port starts its watcher after the tree. A controller that is lost in between leaves its tree to itself: that gap
    // is the port's, and no check here covers it.
    wait_for("the watcher", || watcher(controller.id()));
    if orphaned {
        assert!(
            Command::new("/bin/kill")
                .args(["-STOP", &controller.id().to_string()])
                .status()
                .unwrap()
                .success()
        );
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
    // Scheduling can add to a real-time grace but cannot make it shorter.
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

// Replay the live watcher's command with its input closed and a controlled date executable.
fn the_watcher_keeps_the_grace() {
    let (home, bin) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (dir, bin) = (home.path(), bin.path());
    // The first two dates mark startup and controller loss. Start advancing on the third request.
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
    let bytes = encode(&request(act(), dir, stays, true));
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

pub(super) fn controller(dir: &Path) {
    let far = Instant::now() + FAR;
    let case = named(&std::env::var("STOP_CASE").unwrap());
    let bytes = encode(&request(act(), dir, &case.command, case.owners));
    // A clock that stalls cannot consume the 333 ms lease-read timeout.
    let _clock = Clock::stopped();
    let ended = by_hand(|| leased(&bytes, far, Lease::Until(far)).0.send(act(), &bytes));
    panic!("the controller is killed before its tree ends: {ended:?}");
}
pub(super) fn stops() {
    the_watcher_keeps_the_grace();
    beside_a_neighbour(|| cases().iter().for_each(revoked));
    beside_a_neighbour(|| {
        for which in ["shortened", "past", "silent", "within", "deadline"] {
            cut_off(which);
        }
    });
    beside_a_neighbour(|| {
        for name in [
            "both leave",
            "escaped without pipes",
            "root without trap",
            "owner both leave",
            "owner one stays",
        ] {
            controller_lost(name, false);
        }
        controller_lost("owner one stays", true);
    });
}
