//! Turn guards require Linux PID namespaces. Other hosts must refuse before either permission.
#[path = "../src/clock/guard.rs"]
mod guard;

use guard::Spec;
use proofs_host::program::PATIENCE;
use std::{path::Path, time::Duration};

// Every step can take PATIENCE. Only the test moving the start back should trigger the deadline.
const DEADLINE: Duration = Duration::from_secs(3 * PATIENCE.as_secs());

fn turn(dir: &Path) -> Spec {
    let (_, test) = concat!(module_path!(), "::clock_turn_guard")
        .split_once("::")
        .unwrap();
    Spec {
        program: std::env::current_exe().unwrap(),
        args: ["--exact", test, "--nocapture"].map(Into::into).into(),
        env: vec![("GUARD_ROLE".into(), "runner".into())],
        cwd: dir.into(),
        input: vec![],
        deadline: DEADLINE,
    }
}

#[test]
fn clock_turn_guard() {
    #[cfg(target_os = "linux")]
    linux::run();

    #[cfg(not(target_os = "linux"))]
    {
        let home = tempfile::tempdir().unwrap();
        let slot = tempfile::tempfile().unwrap();
        let spec = Spec {
            program: "/usr/bin/touch".into(),
            args: vec!["invoked".into()],
            ..turn(home.path())
        };
        let invoked = spec.cwd.join("invoked");
        let denied = guard::supervise(
            spec,
            slot,
            &mut |_| panic!("permission requested on an unsupported host"),
            &|| false,
        );
        for error in [guard::request_exec().unwrap_err(), denied.unwrap_err()] {
            assert_eq!(error.kind(), std::io::ErrorKind::Unsupported);
            assert_eq!(error.to_string(), "clock guard requires Linux");
        }
        assert!(!invoked.try_exists().unwrap());
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use super::guard::{Cause, Outcome, Stage, request_exec, supervise};
    use super::{DEADLINE, Spec, turn};
    use proofs_host::program::wait_for;
    use std::fs::{self, File, TryLockError};
    use std::os::unix::process::{CommandExt, ExitStatusExt};
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread;
    use std::time::{Duration, Instant};

    const GRACE: Duration = Duration::from_secs(2);

    const TREE: &str = r#"
trap ': > told; exit 0' TERM
setsid /bin/sh -c 'trap ": > child_told; [ -e stays ] || { : > child_left; exit 0; }" TERM
read -r pid rest < /proc/self/stat
echo $pid > beats
: > ready
while :; do printf + >> beats; sleep 0.025; done' >/dev/null 2>&1 &
while :; do sleep 0.05; done
"#;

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

    fn controller(dir: &Path) {
        let start = Instant::now();
        let slot = File::create(dir.join("slot")).unwrap();
        slot.lock().unwrap();
        supervise(turn(dir), slot, &mut |_| Some(start), &|| false).unwrap();
    }

    fn writer(dir: &Path) -> PathBuf {
        let beats = fs::read_to_string(dir.join("beats")).unwrap();
        Path::new("/proc").join(beats.lines().next().unwrap())
    }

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

    fn stopped_inside_a_permission() {
        let (home, slot) = new_turn(false);
        let (dir, stop, start) = (home.path(), AtomicBool::new(false), Instant::now());
        let mut permit = |stage| {
            if stage == Stage::Exec {
                let runner =
                    Path::new("/proc").join(fs::read_to_string(dir.join("invoked")).unwrap());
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
            (Cause::Stopped, Some(libc::SIGTERM))
        );
        assert!(!dir.join("ready").exists());
    }

    fn ended(stays: bool, by_stop: bool) {
        let (home, slot) = new_turn(stays);
        let (dir, stop, start) = (home.path(), AtomicBool::new(false), OnceLock::new());
        let soft = DEADLINE - GRACE;
        // Leave the harness five grace periods to start before TERM is due.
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
        // The tree must keep the slot through its entire grace period after controller death.
        assert!(matches!(slot.try_lock(), Err(TryLockError::WouldBlock)));
        wait_for("TERM", || dir.join("told").exists().then_some(()));
        wait_for("the slot", || slot.try_lock().ok());
        assert!(at.elapsed() >= GRACE);
        silent(dir);
    }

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
        let flood = "import sys
assert sys.argv[1:] == ['one ; $ *']
sys.stderr.write('e' * (2 << 20))
sys.stdout.write('first' + 'x' * (2 << 20))
assert sys.stdin.read() == '*' * (2 << 20)
sys.exit(17)";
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

    pub(super) fn run() {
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
}
