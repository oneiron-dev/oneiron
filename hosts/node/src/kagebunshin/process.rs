//! Owned process groups. Every harness turn starts as the leader of a process group of its own (`process_group(0)`),
//! and the run id names that group: `/stop` and `cancel_run(run_id)` send `SIGTERM` to the whole group, wait a
//! grace, then `SIGKILL` what is left. The leader is reaped as it ends (a zombie is never counted alive), and no
//! `/proc/*/environ` scan for a run mark is needed for a group this host started.

use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

/// A run's stop switch, shared by the supervisor (which flips it) and the turn (which watches it).
pub type CancelToken = Arc<AtomicBool>;

pub fn cancel_token() -> CancelToken {
    Arc::new(AtomicBool::new(false))
}

/// The process group of a running turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GroupHandle {
    pub pid: u32,
    pub pgid: i32,
}

/// Send `signal` to the whole group: `Ok(false)` when no process of it is left.
pub fn signal_group(pgid: i32, signal: i32) -> io::Result<bool> {
    if pgid <= 1 {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "no such group"));
    }
    // SAFETY: killpg only reads its two integer arguments.
    if unsafe { libc::killpg(pgid, signal) } == 0 {
        return Ok(true);
    }
    let error = io::Error::last_os_error();
    match error.raw_os_error() {
        Some(libc::ESRCH) => Ok(false),
        _ => Err(error),
    }
}

/// Whether no process of the group is left (a zombie leader still counts until it is reaped: reap it first).
pub fn group_gone(pgid: i32) -> bool {
    matches!(signal_group(pgid, 0), Ok(false))
}

/// What ending a group took.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Ended {
    pub termed: bool,
    pub killed: bool,
}

/// End a group this host owns: `SIGTERM`, reaping the leader as it goes, then `SIGKILL` after `grace`.
pub fn end_group(child: &mut Child, pgid: i32, grace: Duration) -> Ended {
    let mut ended = Ended {
        termed: signal_group(pgid, libc::SIGTERM).unwrap_or(false),
        killed: false,
    };
    let began = Instant::now();
    loop {
        let _ = child.try_wait();
        if group_gone(pgid) {
            let _ = child.wait();
            return ended;
        }
        if began.elapsed() >= grace {
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    let hard = Instant::now();
    while signal_group(pgid, libc::SIGKILL).unwrap_or(false) && hard.elapsed() < Duration::from_secs(5) {
        ended.killed = true;
        let _ = child.try_wait();
        thread::sleep(Duration::from_millis(10));
    }
    let _ = child.wait();
    ended
}

/// The runs this host carries, by run id: each one's stop switch and, once started, its process group.
#[derive(Clone, Default)]
pub struct RunTable {
    inner: Arc<Mutex<HashMap<String, (CancelToken, Option<GroupHandle>)>>>,
}

impl RunTable {
    pub fn register(&self, run: &str) -> CancelToken {
        let token = cancel_token();
        self.inner
            .lock()
            .unwrap()
            .insert(run.to_owned(), (token.clone(), None));
        token
    }

    pub fn set_group(&self, run: &str, group: GroupHandle) {
        if let Some(entry) = self.inner.lock().unwrap().get_mut(run) {
            entry.1 = Some(group);
        }
    }

    pub fn group_of(&self, run: &str) -> Option<GroupHandle> {
        self.inner.lock().unwrap().get(run).and_then(|e| e.1)
    }

    pub fn runs(&self) -> Vec<String> {
        self.inner.lock().unwrap().keys().cloned().collect()
    }

    pub fn forget(&self, run: &str) {
        self.inner.lock().unwrap().remove(run);
    }

    /// `/stop` for one run: flip its switch (the turn ends itself and reaps its leader), and end its group from here
    /// too (`SIGTERM`, grace, `SIGKILL`), so that a turn stuck outside its watch loop stops all the same. `false`
    /// when the run is not carried here.
    pub fn cancel(&self, run: &str, grace: Duration) -> bool {
        let Some((token, group)) = self.inner.lock().unwrap().get(run).cloned() else {
            return false;
        };
        token.store(true, Ordering::Release);
        if let Some(group) = group {
            let _ = signal_group(group.pgid, libc::SIGTERM);
            let began = Instant::now();
            while !group_gone(group.pgid) && began.elapsed() < grace {
                thread::sleep(Duration::from_millis(10));
            }
            while signal_group(group.pgid, libc::SIGKILL).unwrap_or(false)
                && began.elapsed() < grace + Duration::from_secs(5)
            {
                thread::sleep(Duration::from_millis(10));
            }
        }
        true
    }
}

/// One harness command to run as a group of its own.
#[derive(Clone, Debug, Default)]
pub struct RunSpec {
    pub argv: Vec<String>,
    pub cwd: Option<PathBuf>,
    /// Set exactly (the clone env is explicit, never only inherited).
    pub env: Vec<(String, String)>,
    pub env_remove: Vec<String>,
    pub stdin: Vec<u8>,
    pub grace: Duration,
    pub tick: Duration,
    pub deadline: Option<Duration>,
}

/// What a fork's harness never inherits from the supervisor: the room seat's own room, thread and answer, and the
/// service manager's notify socket.
pub const CLONE_ENV_REMOVE: [&str; 4] = ["ONEIRON_ROOM", "ONEIRON_THREAD", "ONEIRON_ANSWERS", "NOTIFY_SOCKET"];

impl RunSpec {
    pub fn new(argv: Vec<String>) -> Self {
        Self {
            argv,
            env_remove: CLONE_ENV_REMOVE.iter().map(|s| (*s).to_owned()).collect(),
            grace: Duration::from_secs(8),
            tick: Duration::from_millis(50),
            ..Self::default()
        }
    }
}

/// What the running turn tells its watcher, and asks it.
pub trait RunWatch {
    fn started(&mut self, _group: GroupHandle) {}
    fn line(&mut self, _line: &str) {}
    fn tick(&mut self) {}
    fn cancelled(&self) -> bool {
        false
    }
}

/// How a group run ended.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RunExit {
    pub code: Option<i32>,
    pub signal: Option<i32>,
    pub cancelled: bool,
    pub timed_out: bool,
    pub lines: Vec<String>,
    pub stderr_tail: String,
}

const STDERR_KEPT: usize = 64 * 1024;

/// Spawn, retrying a moment on `ETXTBSY`: a harness script written just now may still be open for writing in a
/// process another thread forked at that instant (it closes at that child's exec).
pub fn spawn_retrying(cmd: &mut Command) -> io::Result<Child> {
    let mut tries = 0;
    loop {
        match cmd.spawn() {
            Err(e) if e.raw_os_error() == Some(libc::ETXTBSY) && tries < 50 => {
                tries += 1;
                thread::sleep(Duration::from_millis(20));
            }
            other => return other,
        }
    }
}

/// Run `spec` as a process group of its own, streaming its stdout lines to `watch` as they come, ticking `watch`
/// (its heartbeat) every `spec.tick`, and ending the group on `watch.cancelled()` or at the deadline. After the
/// leader exits, anything it left in its group is ended too.
pub fn run_group(spec: &RunSpec, watch: &mut dyn RunWatch) -> io::Result<RunExit> {
    let (program, args) = spec
        .argv
        .split_first()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "empty command"))?;
    let mut cmd = Command::new(program);
    cmd.args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0);
    if let Some(cwd) = &spec.cwd {
        cmd.current_dir(cwd);
    }
    for key in &spec.env_remove {
        cmd.env_remove(key);
    }
    cmd.envs(spec.env.iter().map(|(k, v)| (k, v)));
    let mut child = spawn_retrying(&mut cmd)?;
    let group = GroupHandle {
        pid: child.id(),
        pgid: child.id() as i32,
    };
    watch.started(group);
    // Stdin on its own thread: a harness that writes before it reads never deadlocks against us.
    if let Some(mut stdin) = child.stdin.take() {
        let input = spec.stdin.clone();
        thread::spawn(move || {
            let _ = stdin.write_all(&input);
        });
    }
    let (send, recv) = mpsc::channel::<String>();
    let stdout = child.stdout.take().expect("piped stdout");
    thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            let Ok(line) = line else { break };
            if send.send(line).is_err() {
                break;
            }
        }
    });
    let tail = Arc::new(Mutex::new(Vec::<u8>::new()));
    let stderr = child.stderr.take().expect("piped stderr");
    let kept = Arc::clone(&tail);
    thread::spawn(move || {
        let mut stderr = stderr;
        let mut buf = [0u8; 4096];
        while let Ok(n) = stderr.read(&mut buf) {
            if n == 0 {
                break;
            }
            let mut kept = kept.lock().unwrap();
            kept.extend_from_slice(&buf[..n]);
            let over = kept.len().saturating_sub(STDERR_KEPT);
            kept.drain(..over);
        }
    });
    let began = Instant::now();
    let mut last_tick = Instant::now();
    let mut exit = RunExit::default();
    let mut status = None;
    let mut exited_at: Option<Instant> = None;
    loop {
        match recv.recv_timeout(spec.tick.min(Duration::from_millis(20))) {
            Ok(line) => {
                watch.line(&line);
                exit.lines.push(line);
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                if status.is_some() {
                    break;
                }
                thread::sleep(Duration::from_millis(5));
            }
        }
        // A process that left the group (its own session) may keep the pipe open: never wait on it for long.
        if exited_at.is_some_and(|at| at.elapsed() > Duration::from_secs(2)) {
            break;
        }
        if last_tick.elapsed() >= spec.tick {
            last_tick = Instant::now();
            watch.tick();
        }
        if status.is_none() {
            if watch.cancelled() {
                end_group(&mut child, group.pgid, spec.grace);
                exit.cancelled = true;
            } else if spec.deadline.is_some_and(|d| began.elapsed() >= d) {
                end_group(&mut child, group.pgid, spec.grace);
                exit.timed_out = true;
            }
            if let Some(s) = child.try_wait()? {
                status = Some(s);
                exited_at = Some(Instant::now());
                // What the leader left behind in its group ends with it.
                if !group_gone(group.pgid) {
                    end_group(&mut child, group.pgid, Duration::from_millis(500));
                }
            }
        }
    }
    if let Some(s) = status {
        exit.code = s.code();
        exit.signal = s.signal();
    }
    // The stderr reader ends with the group; a moment for it to hand over its tail.
    thread::sleep(Duration::from_millis(5));
    exit.stderr_tail = String::from_utf8_lossy(&tail.lock().unwrap()).into_owned();
    Ok(exit)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Watch {
        group: Option<GroupHandle>,
        lines: Vec<String>,
        ticks: usize,
        cancel_after_line: Option<String>,
        cancelled: bool,
    }

    impl RunWatch for Watch {
        fn started(&mut self, group: GroupHandle) {
            self.group = Some(group);
        }
        fn line(&mut self, line: &str) {
            self.lines.push(line.to_owned());
            if self.cancel_after_line.as_deref() == Some(line) {
                self.cancelled = true;
            }
        }
        fn tick(&mut self) {
            self.ticks += 1;
        }
        fn cancelled(&self) -> bool {
            self.cancelled
        }
    }

    fn watch(cancel_after: Option<&str>) -> Watch {
        Watch {
            group: None,
            lines: vec![],
            ticks: 0,
            cancel_after_line: cancel_after.map(str::to_owned),
            cancelled: false,
        }
    }

    #[test]
    fn a_group_run_streams_lines_ticks_and_reads_stdin() {
        let mut spec = RunSpec::new(vec![
            "sh".into(),
            "-c".into(),
            "read x; echo got:$x; sleep 0.2; echo two; echo err >&2".into(),
        ]);
        spec.stdin = b"hello\n".to_vec();
        spec.tick = Duration::from_millis(20);
        let mut w = watch(None);
        let exit = run_group(&spec, &mut w).unwrap();
        assert_eq!(exit.code, Some(0));
        assert_eq!(w.lines, ["got:hello", "two"]);
        assert!(w.ticks >= 3, "ticks while the turn runs: {}", w.ticks);
        assert!(exit.stderr_tail.contains("err"));
        assert!(w.group.is_some_and(|g| g.pgid == g.pid as i32));
    }

    #[test]
    fn a_cancel_ends_the_whole_group_including_a_grandchild_that_ignores_term() {
        let dir = tempfile::tempdir().unwrap();
        let pidfile = dir.path().join("grandchild.pid");
        let script = format!(
            "sh -c 'trap \"\" TERM; echo $$ > {p}; exec sleep 30' & sleep 0.2; echo ready; sleep 30",
            p = pidfile.display()
        );
        let mut spec = RunSpec::new(vec!["sh".into(), "-c".into(), script]);
        spec.grace = Duration::from_millis(300);
        let mut w = watch(Some("ready"));
        let began = Instant::now();
        let exit = run_group(&spec, &mut w).unwrap();
        assert!(exit.cancelled);
        assert!(began.elapsed() < Duration::from_secs(10));
        let group = w.group.unwrap();
        assert!(group_gone(group.pgid), "no process of the run's group is left");
        let grandchild: i32 = std::fs::read_to_string(&pidfile).unwrap().trim().parse().unwrap();
        // SAFETY: kill with signal 0 only probes.
        assert_eq!(unsafe { libc::kill(grandchild, 0) }, -1);
    }

    #[test]
    fn the_run_table_cancels_by_run_id_from_another_thread() {
        let table = RunTable::default();
        let token = table.register("run-a");
        let t2 = table.clone();
        let handle = thread::spawn(move || {
            struct W(CancelToken, RunTable);
            impl RunWatch for W {
                fn started(&mut self, g: GroupHandle) {
                    self.1.set_group("run-a", g);
                }
                fn cancelled(&self) -> bool {
                    self.0.load(Ordering::Acquire)
                }
            }
            let spec = RunSpec::new(vec!["sleep".into(), "30".into()]);
            run_group(&spec, &mut W(token, t2)).unwrap()
        });
        let began = Instant::now();
        while table.group_of("run-a").is_none() {
            thread::sleep(Duration::from_millis(5));
        }
        assert!(!table.cancel("run-b", Duration::from_millis(100)));
        assert!(table.cancel("run-a", Duration::from_millis(500)));
        let exit = handle.join().unwrap();
        assert!(exit.cancelled || exit.signal.is_some());
        assert!(began.elapsed() < Duration::from_secs(10));
        assert!(group_gone(table.group_of("run-a").unwrap().pgid));
    }
}
