//! The guard of one clock turn (`clock::guard`): the two permissions before the harness runs, the end of its whole
//! tree on a stop, a deadline or the loss of the controller, and what it hands back of a program's own end.
//!
//! A busy machine is late with every step. So the test waits for a step with the kit's patience, and reads in the marks
//! of the tree and in the outcome what happened. Where the time is the subject, it moves the turn's clock and asks only
//! that nothing came too early: no load makes that false.
#[path = "../src/clock/guard.rs"]
mod guard;

use guard::{Cause, Outcome, Spec, Stage, request_exec, supervise};
use proofs_host::program::{PATIENCE, wait_for};
use std::ffi::OsString;
use std::fs::{self, File, TryLockError};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

/// What the guard gives a tree between TERM and KILL.
const GRACE: Duration = Duration::from_secs(2);
/// The deadline of every turn here. Until a tree is told, a test waits for two things at most, for each no longer than
/// [`PATIENCE`]: so no turn comes to its deadline unless the test moves its start back.
const DEADLINE: Duration = Duration::from_secs(3 * PATIENCE.as_secs());

/// The harness: a shell and a program that left its session, both told TERM. With `stays` the second one does not
/// leave, and without it says that it left by itself. What it writes begins with its number in `/proc`.
const TREE: &str = r#"
trap ': > told; exit 0' TERM
setsid /bin/sh -c 'trap ": > child_told; [ -e stays ] || { : > child_left; exit 0; }" TERM
read -r pid rest < /proc/self/stat
echo $pid > beats
: > ready
while :; do printf + >> beats; sleep 0.025; done' >/dev/null 2>&1 &
while :; do sleep 0.05; done
"#;

/// The turn in `dir`: this test's program as the runner, which asks before it becomes the harness.
fn turn(dir: &Path) -> Spec {
    let module = module_path!()
        .split_once("::")
        .map_or(String::new(), |(_, path)| format!("{path}::"));
    Spec {
        program: std::env::current_exe().unwrap(),
        args: [
            "--exact".into(),
            format!("{module}clock_turn_guard"),
            "--nocapture".into(),
        ]
        .map(OsString::from)
        .into(),
        env: vec![("GUARD_ROLE".into(), "runner".into())],
        cwd: dir.into(),
        input: vec![],
        deadline: DEADLINE,
    }
}

fn runner() {
    fs::write(
        "invoked",
        fs::read_link("/proc/self").unwrap().to_str().unwrap(),
    )
    .unwrap();
    if request_exec().unwrap() {
        panic!("{}", Command::new("/bin/sh").args(["-c", TREE]).exec());
    }
    fs::write("denied", "").unwrap();
}

/// A controller of its own process: the tree ends with it.
fn controller(dir: &Path) {
    let start = Instant::now();
    let slot = File::create(dir.join("slot")).unwrap();
    slot.lock().unwrap();
    supervise(turn(dir), slot, &mut |_| Some(start), &|| false).unwrap();
}

/// The one program of the tree that writes, by its folder in `/proc`.
fn writer(dir: &Path) -> PathBuf {
    let beats = fs::read_to_string(dir.join("beats")).unwrap();
    Path::new("/proc").join(beats.lines().next().unwrap())
}

/// Nobody of the tree writes any more: the one that did is gone, not only slow, and both were told.
fn silent(dir: &Path) {
    assert!(!writer(dir).exists());
    assert!(dir.join("told").exists() && dir.join("child_told").exists());
}

fn new_turn(stays: bool) -> (tempfile::TempDir, File) {
    let home = tempfile::tempdir().unwrap();
    if stays {
        fs::write(home.path().join("stays"), "").unwrap();
    }
    let slot = File::create(home.path().join("slot")).unwrap();
    (home, slot)
}

/// Release comes before the runner starts, Exec before it becomes the harness; each may be refused. The guard itself
/// releases no turn that has only its grace left: TERM is due that long before the deadline.
fn permissions() {
    let (home, slot) = new_turn(false);
    let dir = home.path();
    let long_ago = Instant::now() - (DEADLINE - GRACE);
    for (start, cause) in [(None, Cause::Denied), (Some(long_ago), Cause::Deadline)] {
        let refused = supervise(
            turn(dir),
            slot.try_clone().unwrap(),
            &mut |_| start,
            &|| false,
        )
        .unwrap();
        assert_eq!((refused.cause, refused.status), (cause, None));
        assert!(!dir.join("invoked").exists());
    }
    let (start, mut stages) = (Instant::now(), vec![]);
    let mut permit = |stage| {
        stages.push((stage, dir.join("invoked").exists()));
        (stage == Stage::Release).then_some(start)
    };
    let refused = supervise(turn(dir), slot, &mut permit, &|| false).unwrap();
    assert_eq!(refused.cause, Cause::Denied);
    assert_eq!(stages, [(Stage::Release, false), (Stage::Exec, true)]);
    assert!(dir.join("denied").exists() && !dir.join("ready").exists());
}

/// A stop is heard while the second permission is still being asked for.
fn stopped_inside_a_permission() {
    let (home, slot) = new_turn(false);
    let (dir, stop, start) = (home.path(), AtomicBool::new(false), Instant::now());
    let mut permit = |stage| {
        if stage == Stage::Exec {
            let runner = Path::new("/proc").join(fs::read_to_string(dir.join("invoked")).unwrap());
            assert!(runner.exists());
            stop.store(true, Ordering::Release);
            wait_for("the runner's end", || (!runner.exists()).then_some(()));
        }
        Some(start)
    };
    let ended = supervise(turn(dir), slot, &mut permit, &|| {
        stop.load(Ordering::Acquire)
    })
    .unwrap();
    assert_eq!(
        (ended.cause, ended.status.unwrap().signal()),
        (Cause::Stopped, Some(15))
    );
    assert!(!dir.join("ready").exists());
}

/// A tree that is told, by a stop or the deadline, leaves at will. One that `stays` is killed once its grace is over.
fn ended(stays: bool, by_stop: bool) {
    let (home, slot) = new_turn(stays);
    let (dir, stop, start) = (home.path(), AtomicBool::new(false), OnceLock::new());
    let soft = DEADLINE - GRACE;
    // TERM is due at `soft`. A turn that nobody stops comes to it because its release hands over a start far back. Five
    // times the grace is left, and the harness is to be ready by then: a machine too busy for that lets no tree leave
    // within the grace either.
    let spent = if by_stop {
        Duration::ZERO
    } else {
        soft - 5 * GRACE
    };
    thread::scope(|scope| {
        let run = scope.spawn(|| {
            let mut permit = |_: Stage| Some(*start.get_or_init(|| Instant::now() - spent));
            supervise(turn(dir), slot, &mut permit, &|| {
                stop.load(Ordering::Acquire)
            })
            .unwrap()
        });
        wait_for("the harness", || dir.join("ready").exists().then_some(()));
        let start = *start.get().unwrap();
        let due = if by_stop {
            Instant::now()
        } else {
            start + soft
        };
        stop.store(by_stop, Ordering::Release);
        wait_for("TERM", || dir.join("child_told").exists().then_some(()));
        assert!(Instant::now() >= due, "told before its time");
        wait_for("the tree's end", || run.is_finished().then_some(()));
        let Outcome {
            status,
            cause,
            killed,
            elapsed,
            ..
        } = run.join().unwrap();
        assert_eq!((status.unwrap().code(), killed), (Some(0), stays));
        assert_eq!(dir.join("child_left").exists(), !stays);
        assert_eq!(
            cause,
            if by_stop {
                Cause::Stopped
            } else {
                Cause::Deadline
            }
        );
        let end = start + elapsed;
        assert!(end <= Instant::now(), "no more time than has passed");
        assert!(
            !stays || end >= due + GRACE,
            "two seconds of grace, for who needs them"
        );
    });
    silent(dir);
}

/// The slot stays locked until the lost controller's tree is gone.
fn controller_lost() {
    let (home, slot) = new_turn(true);
    let dir = home.path();
    let mut spec = turn(dir);
    spec.env = vec![
        ("GUARD_ROLE".into(), "controller".into()),
        ("GUARD_DIR".into(), dir.into()),
    ];
    let mut lost = Command::new(spec.program)
        .args(spec.args)
        .envs(spec.env)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    wait_for("the harness", || dir.join("ready").exists().then_some(()));
    assert!(writer(dir).exists());
    let at = Instant::now();
    lost.kill().unwrap();
    lost.wait().unwrap();
    // The dead controller holds nothing any more: it is the tree that keeps the slot, for its whole grace.
    assert!(matches!(slot.try_lock(), Err(TryLockError::WouldBlock)));
    wait_for("TERM", || dir.join("told").exists().then_some(()));
    wait_for("the slot", || slot.try_lock().ok());
    assert!(at.elapsed() >= GRACE);
    silent(dir);
}

/// A program that ends by itself: its input and output go through whole, up to the report's limit, and its own end is told.
fn own_end() {
    let (home, slot) = new_turn(false);
    let run = |program: &str, script: &str| {
        let start = Instant::now();
        let spec = Spec {
            program: program.into(),
            args: ["-I", "-c", script, "one ; $ *"].map(Into::into).into(),
            env: vec![],
            input: vec![42; 2 << 20],
            ..turn(home.path())
        };
        supervise(
            spec,
            slot.try_clone().unwrap(),
            &mut |_| Some(start),
            &|| false,
        )
    };
    let flood = "import sys\nassert sys.argv[1:] == ['one ; $ *']\nsys.stderr.write('e' * (2 << 20))\nsys.stdout.write('first' + 'x' * (2 << 20))\nassert sys.stdin.read() == '*' * (2 << 20)\nsys.exit(17)";
    let ended = run("/usr/bin/python3", flood).unwrap();
    assert_eq!(
        (ended.cause, ended.status.unwrap().code()),
        (Cause::Exited, Some(17))
    );
    assert!(ended.report.len() == 1 << 20 && ended.report.starts_with(b"firstx"));
    let ended = run("/usr/bin/python3", "import os; os.kill(os.getpid(), 10)").unwrap();
    assert_eq!(
        (ended.cause, ended.status.unwrap().signal()),
        (Cause::Exited, Some(10))
    );
    assert!(run("./absent", "").is_err());
}

#[test]
fn clock_turn_guard() {
    match std::env::var("GUARD_ROLE").as_deref() {
        Ok("runner") => return runner(),
        Ok(_) => return controller(Path::new(&std::env::var_os("GUARD_DIR").unwrap())),
        Err(_) => {}
    }
    thread::scope(|scope| {
        scope.spawn(permissions);
        scope.spawn(stopped_inside_a_permission);
        for (stays, by_stop) in [(false, true), (true, true), (false, false), (true, false)] {
            scope.spawn(move || ended(stays, by_stop));
        }
        scope.spawn(controller_lost);
        scope.spawn(own_end);
    });
}
