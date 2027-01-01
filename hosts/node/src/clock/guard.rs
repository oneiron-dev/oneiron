//! One Linux turn. The controller never signals a pid. Its child is pid 1 in a fresh
//! namespace and owns the other copy of the lock until there is nobody left to wait for.
//! The only writer of the lifetime socket is here, not in the runner or its descendants.

use std::ffi::OsString;
use std::io::{self, Read, Write};
use std::net::Shutdown;
use std::os::fd::{AsFd, AsRawFd};
use std::os::unix::net::UnixStream;
use std::os::unix::process::ExitStatusExt;
use std::path::PathBuf;
use std::process::ExitStatus;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

pub(crate) struct Spec {
    pub(crate) program: PathBuf,
    pub(crate) cwd: PathBuf,
    pub(crate) args: Vec<OsString>,
    pub(crate) env: Vec<(OsString, OsString)>,
    pub(crate) input: Vec<u8>,
    pub(crate) deadline: Duration,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stage {
    Release,
    Exec,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Cause {
    Exited,
    Denied,
    Stopped,
    Deadline,
}

#[derive(Debug)]
pub(crate) struct Outcome {
    pub(crate) status: Option<ExitStatus>,
    pub(crate) elapsed: Duration,
    pub(crate) cause: Cause,
    pub(crate) killed: bool,
    pub(crate) report: Vec<u8>,
}

const REPORT_LIMIT: u64 = 1 << 20;
const GRACE: Duration = Duration::from_secs(2);
const POLL: Duration = Duration::from_millis(10);
type Permit<'a> = dyn FnMut(Stage) -> Option<Instant> + 'a;
type Stop<'a> = dyn Fn() -> bool + Send + Sync + 'a;

/// Called once by the runner. Only its first exec gets the dedicated gate (fd 3).
#[cfg(any(target_os = "linux", test))]
pub(crate) fn request_exec() -> io::Result<bool> {
    linux::ask()
}

fn drain(mut pipe: io::PipeReader, keep: u64) -> io::Result<Vec<u8>> {
    let mut report = Vec::new();
    pipe.by_ref().take(keep).read_to_end(&mut report)?;
    io::copy(&mut pipe, &mut io::sink())?;
    Ok(report)
}

// A stop shuts down just the writing half. The watcher can still return the real wait
// status, including when the runner died during a slow permission check.
fn poll_stop(stop: &Stop<'_>, done: mpsc::Receiver<()>) {
    while !stop() {
        if done.recv_timeout(POLL) != Err(mpsc::RecvTimeoutError::Timeout) {
            return;
        }
    }
}

struct Watcher<'a> {
    pid: i32,
    control: &'a UnixStream,
}

impl Watcher<'_> {
    fn wait(&mut self) -> io::Result<()> {
        linux::wait(std::mem::take(&mut self.pid))
    }
}

impl Drop for Watcher<'_> {
    fn drop(&mut self) {
        // Also on a failed thread start, I/O error or unwinding permission callback.
        if self.pid != 0 {
            let _ = self.control.shutdown(Shutdown::Write);
            let _ = self.wait();
        }
    }
}

// The runner reports ready before it reads its release pipe. Negative replies at either
// point are setup/exec/wait errors, never invented program exit codes.
fn reply(mut control: &UnixStream) -> io::Result<i32> {
    let mut buf = [0; 4];
    control.read_exact(&mut buf)?;
    match i32::from_ne_bytes(buf) {
        n if n < 0 => Err(io::Error::from_raw_os_error(-n)),
        n => Ok(n),
    }
}

fn denied(cause: Cause, start: Option<Instant>) -> Outcome {
    Outcome {
        status: None,
        elapsed: start.map_or(Duration::ZERO, |t| t.elapsed()),
        cause,
        killed: false,
        report: Vec::new(),
    }
}

struct Gates<'a> {
    control: &'a UnixStream,
    gate: UnixStream,
    epoch: Instant,
    budget: Duration,
}

impl Gates<'_> {
    fn open(&mut self, permit: &mut Permit<'_>, stop: &Stop<'_>) -> io::Result<Outcome> {
        reply(self.control)?;
        if stop() {
            return Ok(denied(Cause::Stopped, None));
        }
        let Some(start) = permit(Stage::Release) else {
            return Ok(denied(Cause::Denied, None));
        };
        if stop() {
            return Ok(denied(Cause::Stopped, Some(start)));
        }
        // For short turns leave at least half the budget to run. Transfer absolute times
        // on the monotonic clock shared across clone, not a fresh budget after the hooks.
        let soft = self.budget - GRACE.min(self.budget / 2);
        let now = Instant::now();
        let used = now.saturating_duration_since(start);
        if used >= soft {
            return Ok(denied(Cause::Deadline, Some(start)));
        }
        let at = |limit: Duration| {
            let since_clone = now.duration_since(self.epoch).saturating_add(limit - used);
            u64::try_from(since_clone.as_nanos())
                .unwrap_or(u64::MAX)
                .to_ne_bytes()
        };
        let schedule = [at(soft), at(self.budget)].concat();
        if let Err(e) = self.control.write_all(&schedule) {
            if e.kind() == io::ErrorKind::BrokenPipe && stop() {
                return Ok(denied(Cause::Stopped, Some(start)));
            }
            return Err(e);
        }
        let refusal = self.exec(permit, stop, start, soft)?;
        let status = reply(self.control)?;
        let cause = match reply(self.control)? {
            linux::STOP => Cause::Stopped,
            linux::TIME => Cause::Deadline,
            _ => refusal.unwrap_or(Cause::Exited),
        };
        Ok(Outcome {
            status: Some(ExitStatus::from_raw(status)),
            elapsed: start.elapsed(),
            cause,
            killed: reply(self.control)? != 0,
            report: Vec::new(),
        })
    }

    fn exec(
        &mut self,
        permit: &mut Permit<'_>,
        stop: &Stop<'_>,
        start: Instant,
        soft: Duration,
    ) -> io::Result<Option<Cause>> {
        if self.gate.read(&mut [0])? == 0 {
            return Ok(None); // The program can exit without ever asking for an exec.
        }
        let cancelled = || {
            if stop() {
                Some(Cause::Stopped)
            } else if start.elapsed() >= soft {
                Some(Cause::Deadline)
            } else {
                None
            }
        };
        let refusal = cancelled().or_else(|| {
            let approved = permit(Stage::Exec) == Some(start);
            cancelled().or((!approved).then_some(Cause::Denied))
        });
        // A stop or deadline can have closed the gate while permit was running.
        if let Err(e) = self.gate.write_all(&[refusal.is_none() as u8])
            && !matches!(
                e.kind(),
                io::ErrorKind::BrokenPipe | io::ErrorKind::ConnectionReset
            )
        {
            return Err(e);
        }
        let _ = self.gate.shutdown(Shutdown::Both);
        Ok(refusal)
    }
}

pub(crate) fn supervise(
    spec: Spec,
    slot: impl AsFd,
    permit: &mut dyn FnMut(Stage) -> Option<Instant>,
    stop: &(dyn Fn() -> bool + Send + Sync),
) -> io::Result<Outcome> {
    supervise_with_mode(spec, false, slot, permit, stop)
}

#[allow(dead_code)]
pub(crate) fn supervise_house(
    spec: Spec,
    slot: impl AsFd,
    permit: &mut dyn FnMut(Stage) -> Option<Instant>,
    stop: &(dyn Fn() -> bool + Send + Sync),
) -> io::Result<Outcome> {
    supervise_with_mode(spec, true, slot, permit, stop)
}

fn supervise_with_mode(
    spec: Spec,
    house: bool,
    slot: impl AsFd,
    permit: &mut dyn FnMut(Stage) -> Option<Instant>,
    stop: &(dyn Fn() -> bool + Send + Sync),
) -> io::Result<Outcome> {
    let (stdin, mut input) = io::pipe()?;
    let (output, stdout) = io::pipe()?;
    let (errors, stderr) = io::pipe()?;
    let (gate, runner) = UnixStream::pair()?;
    let (control, init) = UnixStream::pair()?;
    let epoch = Instant::now();
    let fds = [
        stdin.as_raw_fd(),
        stdout.as_raw_fd(),
        stderr.as_raw_fd(),
        runner.as_raw_fd(),
        slot.as_fd().as_raw_fd(),
        init.as_raw_fd(),
    ];
    let pid = linux::launch(&spec, house, fds, epoch)?;
    drop((stdin, stdout, stderr, runner, init));
    let mut gates = Gates {
        control: &control,
        gate,
        epoch,
        budget: spec.deadline,
    };
    // A single observed stop is final, even if the hook returns much later.
    let latched = AtomicBool::new(false);
    let cancelled = || {
        if !latched.load(Ordering::Acquire) && stop() {
            latched.store(true, Ordering::Release);
            let _ = control.shutdown(Shutdown::Write);
        }
        latched.load(Ordering::Acquire)
    };
    thread::scope(|scope| {
        let mut watcher = Watcher {
            pid,
            control: &control,
        };
        let (done, end) = mpsc::channel();
        let poll = thread::Builder::new().spawn_scoped(scope, || poll_stop(&cancelled, end))?;
        let out = thread::Builder::new().spawn_scoped(scope, || drain(output, REPORT_LIMIT))?;
        let err = thread::Builder::new().spawn_scoped(scope, || drain(errors, 0))?;
        let feed =
            thread::Builder::new().spawn_scoped(scope, move || input.write_all(&spec.input))?;
        let mut outcome = gates.open(permit, &cancelled)?;
        control.shutdown(Shutdown::Write)?;
        watcher.wait()?;
        drop(done);
        poll.join().unwrap();
        outcome.report = out.join().unwrap()?;
        err.join().unwrap()?;
        match feed.join().unwrap() {
            Err(e) if e.kind() != io::ErrorKind::BrokenPipe => return Err(e),
            _ => {}
        }
        Ok(outcome)
    })
}

#[cfg(target_os = "linux")]
mod linux {
    use super::{GRACE, POLL, Spec};
    use std::ffi::{CString, OsStr, c_char, c_long};
    use std::io;
    use std::os::unix::ffi::OsStrExt;
    use std::time::{Duration, Instant};

    // After clone the controller's other threads no longer exist. Use only stack values,
    // prebuilt buffers, the monotonic clock, and Linux calls; never allocate or unwind.
    #[cfg(target_arch = "x86_64")]
    const CLONE: c_long = 56;
    #[cfg(target_arch = "aarch64")]
    const CLONE: c_long = 220;
    const NEW_USER_PID: i32 = 0x1000_0000 | 0x2000_0000;
    const SIGCHLD: i32 = 17;
    const TERM: i32 = 15;
    const KILL: i32 = 9;
    const CLOEXEC: i32 = 0o2000000;
    const MSG_NOSIGNAL: i32 = 0x4000;
    const PR_SET_PDEATHSIG: i32 = 1;
    const PR_SET_CHILD_SUBREAPER: i32 = 36;
    const MAX_DESCENDANTS: usize = 512;
    const GATE: i32 = 3;
    const SLOT: i32 = 4;
    const CONTROL: i32 = 5;
    pub(super) const STOP: i32 = 1;
    pub(super) const TIME: i32 = 2;

    #[repr(C)]
    struct PollFd {
        fd: i32,
        events: i16,
        revents: i16,
    }

    unsafe extern "C" {
        fn syscall(number: c_long, ...) -> c_long;
        fn getuid() -> u32;
        fn getgid() -> u32;
        fn getppid() -> i32;
        fn setsid() -> i32;
        fn setpgid(pid: i32, group: i32) -> i32;
        fn prctl(option: i32, ...) -> i32;
        fn signal(sig: i32, handler: usize) -> usize;
        fn sigprocmask(how: i32, set: *const u64, old: *mut u64) -> i32;
        fn chdir(path: *const c_char) -> i32;
        fn open(path: *const c_char, flags: i32, ...) -> i32;
        fn close(fd: i32) -> i32;
        fn close_range(low: u32, high: u32, flags: i32) -> i32;
        fn fcntl(fd: i32, cmd: i32, ...) -> i32;
        fn dup3(from: i32, to: i32, flags: i32) -> i32;
        fn pipe2(ends: *mut i32, flags: i32) -> i32;
        fn send(fd: i32, buf: *const u8, len: usize, flags: i32) -> isize;
        fn write(fd: i32, buf: *const u8, len: usize) -> isize;
        fn read(fd: i32, buf: *mut u8, len: usize) -> isize;
        fn poll(fds: *mut PollFd, count: usize, timeout: i32) -> i32;
        fn kill(pid: i32, sig: i32) -> i32;
        fn execve(path: *const c_char, argv: *const usize, env: *const usize) -> i32;
        fn waitpid(pid: i32, status: *mut i32, options: i32) -> i32;
        fn _exit(code: i32) -> !;
    }

    fn checked(n: i32) -> io::Result<i32> {
        if n < 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(n)
        }
    }

    fn retry(mut call: impl FnMut() -> i32) -> io::Result<i32> {
        loop {
            match checked(call()) {
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                result => return result,
            }
        }
    }

    fn receive(fd: i32, mut buf: &mut [u8]) -> io::Result<bool> {
        while !buf.is_empty() {
            // SAFETY: writable slice of the indicated length (at most 16 bytes).
            let n = retry(|| unsafe { read(fd, buf.as_mut_ptr(), buf.len()) as i32 })?;
            if n == 0 {
                return Ok(false);
            }
            buf = &mut buf[n as usize..];
        }
        Ok(true)
    }

    pub(super) fn ask() -> io::Result<bool> {
        // SAFETY: F_SETFD takes one integer. Keep the borrowed gate out of exec.
        checked(unsafe { fcntl(GATE, 2, 1) })?; // F_SETFD, FD_CLOEXEC
        // SAFETY: send reads exactly one live byte and retains no pointer.
        retry(|| unsafe { send(GATE, &1, 1, MSG_NOSIGNAL) as i32 })?;
        let mut answer = [0];
        Ok(receive(GATE, &mut answer)? && answer == [1])
    }

    fn text(s: &OsStr) -> io::Result<CString> {
        CString::new(s.as_bytes()).map_err(Into::into)
    }

    fn pointers(strings: &[CString]) -> Vec<usize> {
        strings
            .iter()
            .map(|s| s.as_ptr() as usize)
            .chain([0])
            .collect()
    }

    struct Launch {
        cwd: CString,
        program: CString,
        argv: Vec<usize>,
        envp: Vec<usize>,
        uid: String,
        gid: String,
        house: bool,
        controller_pid: i32,
        epoch: Instant,
    }

    pub(super) fn launch(
        spec: &Spec,
        house: bool,
        fds: [i32; 6],
        epoch: Instant,
    ) -> io::Result<i32> {
        let program = text(spec.program.as_os_str())?;
        let mut args = vec![program.clone()];
        for arg in &spec.args {
            args.push(text(arg)?);
        }
        let mut env = Vec::new();
        for (name, value) in &spec.env {
            if name.is_empty() || name.as_bytes().contains(&b'=') {
                return Err(io::ErrorKind::InvalidInput.into());
            }
            let mut pair = name.clone();
            pair.push("=");
            pair.push(value);
            env.push(text(&pair)?);
        }
        // SAFETY: getuid takes no arguments.
        let uid = unsafe { getuid() };
        // SAFETY: getgid likewise just queries this process's identity.
        let gid = unsafe { getgid() };
        // SAFETY: getpid queries this process's own pid before fork.
        let controller_pid = if house { unsafe { libc::getpid() } } else { 0 };
        let launch = Launch {
            cwd: text(spec.cwd.as_os_str())?,
            program,
            argv: pointers(&args),
            envp: pointers(&env),
            uid: if house {
                String::new()
            } else {
                format!("{uid} {uid} 1")
            },
            gid: if house {
                String::new()
            } else {
                format!("{gid} {gid} 1")
            },
            house,
            controller_pid,
            epoch,
        };
        let pid = fork(if house { 0 } else { NEW_USER_PID })?;
        if pid == 0 {
            // The child owns copies of args and env and never returns through Rust.
            if arrange(fds).is_err() {
                // SAFETY: CONTROL may not yet be ours. EOF reports setup failure.
                unsafe { _exit(1) }
            }
            let result = launch.init();
            finish(result);
        }
        Ok(pid)
    }

    fn fork(flags: i32) -> io::Result<i32> {
        // SAFETY: fork semantics (no sharing of VM, stack, files, or signal handlers).
        checked(unsafe { syscall(CLONE, flags | SIGCHLD, 0usize, 0usize, 0usize, 0usize) as i32 })
    }

    fn send_word(n: i32) -> io::Result<()> {
        // SAFETY: the four bytes live through the send. A dead controller is harmless.
        let sent =
            retry(|| unsafe { send(CONTROL, n.to_ne_bytes().as_ptr(), 4, MSG_NOSIGNAL) as i32 })?;
        if sent != 4 {
            return Err(io::ErrorKind::WriteZero.into());
        }
        Ok(())
    }

    fn finish(result: io::Result<()>) -> ! {
        let failed = result.is_err();
        if let Err(e) = result {
            let _ = send_word(-e.raw_os_error().unwrap_or(5));
        }
        // SAFETY: never run the controller's destructors in either child.
        unsafe { _exit(failed as i32) }
    }

    fn arrange(mut fds: [i32; 6]) -> io::Result<()> {
        // Move the sources above all destinations, even when 0, 1 or 2 were vacant.
        for fd in &mut fds {
            // SAFETY: F_DUPFD_CLOEXEC takes an integer lower bound.
            *fd = checked(unsafe { fcntl(*fd, 1030, 6) })?; // F_DUPFD_CLOEXEC
        }
        for (to, fd) in fds.into_iter().enumerate() {
            let flags = if to < SLOT as usize { 0 } else { CLOEXEC };
            // SAFETY: this is a private table and the new sources cannot overlap 0..6.
            checked(unsafe { dup3(fd, to as i32, flags) })?;
        }
        // SAFETY: in this child only the six destinations are needed from here on.
        checked(unsafe { close_range(6, u32::MAX, 0) })?;
        Ok(())
    }

    fn mapping(path: &std::ffi::CStr, value: &str) -> io::Result<()> {
        // SAFETY: a terminated path, and O_WRONLY requires no mode argument.
        let fd = checked(unsafe { open(path.as_ptr(), 1) })?;
        // SAFETY: value stays live and supplies exactly the byte count passed to write.
        let n = retry(|| unsafe { write(fd, value.as_ptr(), value.len()) as i32 })?;
        // SAFETY: this raw descriptor belongs solely to this open call.
        checked(unsafe { close(fd) })?;
        if n as usize != value.len() {
            return Err(io::ErrorKind::WriteZero.into());
        }
        Ok(())
    }

    impl Launch {
        fn init(&self) -> io::Result<()> {
            let init_pid = if self.house {
                // SAFETY: PR_SET_PDEATHSIG takes a signal number, not a pointer.
                checked(unsafe { prctl(PR_SET_PDEATHSIG, KILL, 0usize, 0usize, 0usize) })?;
                // SAFETY: getppid takes no arguments. Recheck after arming pdeathsig.
                if unsafe { getppid() } != self.controller_pid {
                    return Err(io::ErrorKind::BrokenPipe.into());
                }
                // SAFETY: PR_SET_CHILD_SUBREAPER takes a scalar flag (1).
                checked(unsafe { prctl(PR_SET_CHILD_SUBREAPER, 1usize, 0usize, 0usize, 0usize) })?;
                // SAFETY: getpid queries this supervisor's own pid in the host namespace.
                unsafe { libc::getpid() }
            } else {
                mapping(c"/proc/self/setgroups", "deny")?;
                mapping(c"/proc/self/uid_map", &self.uid)?;
                mapping(c"/proc/self/gid_map", &self.gid)?;
                1
            };
            let mut pipe = [0; 2];
            // SAFETY: setsid takes no arguments and runs in the private child.
            checked(unsafe { setsid() })?;
            // SAFETY: cwd is a live CString throughout the call.
            checked(unsafe { chdir(self.cwd.as_ptr()) })?;
            for sig in [SIGCHLD, TERM] {
                // SAFETY: these are catchable signals and zero denotes SIG_DFL on Linux.
                if unsafe { signal(sig, 0) } == usize::MAX {
                    return Err(io::Error::last_os_error());
                }
            }
            // SAFETY: a Linux sigset_t is 1024 bits. No old mask is requested.
            checked(unsafe { sigprocmask(2, [0u64; 16].as_ptr(), std::ptr::null_mut()) })?;
            // SAFETY: pipe has room for both descriptors.
            checked(unsafe { pipe2(pipe.as_mut_ptr(), CLOEXEC) })?;
            let leader = fork(0)?;
            if leader == 0 {
                finish(self.runner(pipe, init_pid));
            }
            // SAFETY: init's private table no longer needs these low descriptors.
            checked(unsafe { close_range(0, GATE as u32, 0) })?;
            // SAFETY: init owns this copy of the read end; only the runner uses it.
            checked(unsafe { close(pipe[0]) })?;
            // Don't wait forever for a schedule if the runner died before the ready word.
            let mut status = 0;
            while !poll_control(CONTROL, POLL)? {
                if reap(leader, &mut status)? != 0 {
                    return Err(io::ErrorKind::UnexpectedEof.into());
                }
            }
            let mut soft = [0; 8];
            let mut hard = [0; 8];
            let released = receive(CONTROL, &mut soft)? && receive(CONTROL, &mut hard)?;
            if released {
                // SAFETY: write borrows a single live byte for the duration of each call.
                retry(|| unsafe { write(pipe[1], &1, 1) as i32 })?;
            }
            // SAFETY: init owns the writer and never uses it again. EOF alone does not release.
            checked(unsafe { close(pipe[1]) })?;
            if !released {
                return wait(leader);
            }
            let mut tree = Tree::new(leader, init_pid, self.house, self.epoch, soft, hard);
            tree.watch()?;
            send_word(tree.status.ok_or(io::ErrorKind::InvalidData)?)?;
            send_word(tree.cause)?;
            send_word(tree.killed as i32)
        }

        fn runner(&self, pipe: [i32; 2], expected_ppid: i32) -> io::Result<()> {
            // SAFETY: PR_SET_PDEATHSIG takes a signal number, not a pointer.
            checked(unsafe { prctl(PR_SET_PDEATHSIG, KILL, 0usize, 0usize, 0usize) })?;
            // SAFETY: getppid takes no arguments. Recheck after arming the signal.
            if unsafe { getppid() } != expected_ppid {
                return Err(io::ErrorKind::BrokenPipe.into());
            }
            // SAFETY: both zeros select the calling child and its own process group.
            checked(unsafe { setpgid(0, 0) })?;
            // SAFETY: the runner no longer needs its private copy of the slot descriptor.
            checked(unsafe { close(SLOT) })?;
            // SAFETY: the runner owns this copy of the write end and keeps only the reader.
            checked(unsafe { close(pipe[1]) })?;
            send_word(0)?;
            if receive(pipe[0], &mut [0])? {
                // SAFETY: all strings and both null-terminated arrays were made before
                // clone. The release pipe and the setup/error channel are CLOEXEC.
                unsafe {
                    execve(
                        self.program.as_ptr(),
                        self.argv.as_ptr(),
                        self.envp.as_ptr(),
                    );
                }
                return Err(io::Error::last_os_error());
            }
            Ok(())
        }
    }

    pub(super) fn wait(pid: i32) -> io::Result<()> {
        let mut status = 0;
        // SAFETY: only the controller waits for this specific child.
        retry(|| unsafe { waitpid(pid, &mut status, 0) })?;
        if status != 0 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(())
    }

    fn poll_control(fd: i32, delay: Duration) -> io::Result<bool> {
        let mut event = PollFd {
            fd,
            events: 1,
            revents: 0,
        }; // POLLIN, including EOF
        // SAFETY: one pollfd valid across the call, bounded delay.
        let n = retry(|| unsafe { poll(&mut event, 1, delay.as_millis() as i32) })?;
        Ok(n > 0)
    }

    fn reap(pid: i32, status: &mut i32) -> io::Result<i32> {
        const NOHANG_ALL: i32 = 1 | 0x4000_0000;
        // SAFETY: only pid 1 of the namespace uses wait-any. The status is writable.
        retry(|| unsafe { waitpid(pid, status, NOHANG_ALL) })
    }

    struct Tree {
        leader: i32,
        init_pid: i32,
        house: bool,
        epoch: Instant,
        term_at: Duration,
        kill_at: Duration,
        status: Option<i32>,
        cause: i32,
        closing: bool,
        killed: bool,
        term_sent: [i32; MAX_DESCENDANTS],
        term_sent_len: usize,
    }

    impl Tree {
        fn new(
            leader: i32,
            init_pid: i32,
            house: bool,
            epoch: Instant,
            soft: [u8; 8],
            hard: [u8; 8],
        ) -> Self {
            Self {
                leader,
                init_pid,
                house,
                epoch,
                term_at: Duration::from_nanos(u64::from_ne_bytes(soft)),
                kill_at: Duration::from_nanos(u64::from_ne_bytes(hard)),
                status: None,
                cause: 0,
                closing: false,
                killed: false,
                term_sent: [0; MAX_DESCENDANTS],
                term_sent_len: 0,
            }
        }

        // Reap orphans as well as the leader, including clone children. A leader's
        // exit starts cleanup, not an early return with other processes still alive.
        fn watch(&mut self) -> io::Result<()> {
            loop {
                let mut status = 0;
                match reap(-1, &mut status) {
                    Err(e) if e.raw_os_error() == Some(10) => return Ok(()), // ECHILD
                    Err(e) => return Err(e),
                    Ok(pid) if pid == self.leader => self.status = Some(status),
                    Ok(0) => self.tick(POLL)?,
                    // Even a stream of exiting children must not starve the clock.
                    Ok(_) => self.tick(Duration::ZERO)?,
                }
            }
        }

        fn tick(&mut self, delay: Duration) -> io::Result<()> {
            let fd = if self.closing { -1 } else { CONTROL };
            let stopped = poll_control(fd, delay)?;
            let now = self.epoch.elapsed();
            if !self.closing {
                self.begin(now, stopped)?;
            } else if self.house && now < self.kill_at {
                broadcast_house_new_terms(
                    self.init_pid,
                    &mut self.term_sent,
                    &mut self.term_sent_len,
                );
            }
            if now >= self.kill_at {
                self.broadcast(KILL)?;
                self.killed = true;
            }
            Ok(())
        }

        fn begin(&mut self, now: Duration, stopped: bool) -> io::Result<()> {
            self.cause = if now >= self.term_at {
                TIME
            } else if stopped {
                STOP
            } else if self.status.is_some() {
                0
            } else {
                return Ok(());
            };
            self.closing = true;
            self.kill_at = self.kill_at.min(now + GRACE);
            self.broadcast(TERM)
        }

        fn broadcast(&mut self, signal: i32) -> io::Result<()> {
            if !self.house {
                return broadcast_namespace(signal);
            }
            let record = if signal == TERM {
                Some((&mut self.term_sent, &mut self.term_sent_len))
            } else {
                None
            };
            broadcast_house(self.init_pid, self.leader, signal, record);
            Ok(())
        }
    }

    fn broadcast_namespace(signal: i32) -> io::Result<()> {
        // SAFETY: called ONLY by pid 1 of the new namespace. -1 reaches every visible
        // process except init, including grandchildren which called setsid or setpgid.
        match checked(unsafe { kill(-1, signal) }) {
            Err(e) if e.raw_os_error() == Some(3) => Ok(()), // ESRCH: last child just exited
            result => result.map(drop),
        }
    }

    fn push_bytes(buf: &mut [u8], pos: &mut usize, src: &[u8]) -> bool {
        if *pos + src.len() > buf.len() {
            return false;
        }
        buf[*pos..*pos + src.len()].copy_from_slice(src);
        *pos += src.len();
        true
    }

    fn push_i32(buf: &mut [u8], pos: &mut usize, mut val: i32) -> bool {
        if val <= 0 {
            return false;
        }
        let mut digits = [0u8; 16];
        let mut n = 0usize;
        while val > 0 {
            digits[n] = b'0' + (val % 10) as u8;
            val /= 10;
            n += 1;
        }
        if *pos + n > buf.len() {
            return false;
        }
        while n > 0 {
            n -= 1;
            buf[*pos] = digits[n];
            *pos += 1;
        }
        true
    }

    fn contains_pid(pids: &[i32; MAX_DESCENDANTS], len: usize, pid: i32) -> bool {
        let mut i = 0usize;
        while i < len {
            if pids[i] == pid {
                return true;
            }
            i += 1;
        }
        false
    }

    fn push_unique_pid(
        pid: i32,
        init_pid: i32,
        pids: &mut [i32; MAX_DESCENDANTS],
        len: &mut usize,
    ) {
        if pid <= 1 || pid == init_pid || *len >= MAX_DESCENDANTS || contains_pid(pids, *len, pid) {
            return;
        }
        pids[*len] = pid;
        *len += 1;
    }

    fn read_children_file(
        pid: i32,
        tid: &[u8],
        init_pid: i32,
        pids: &mut [i32; MAX_DESCENDANTS],
        len: &mut usize,
    ) {
        let mut path = [0u8; 96];
        let mut pos = 0usize;
        if !push_bytes(&mut path, &mut pos, b"/proc/")
            || !push_i32(&mut path, &mut pos, pid)
            || !push_bytes(&mut path, &mut pos, b"/task/")
            || !push_bytes(&mut path, &mut pos, tid)
            || !push_bytes(&mut path, &mut pos, b"/children\0")
        {
            return;
        }
        // SAFETY: path is NUL-terminated on stack; O_RDONLY | O_CLOEXEC takes no mode argument.
        let fd = unsafe { open(path.as_ptr().cast(), libc::O_RDONLY | libc::O_CLOEXEC) };
        if fd < 0 {
            return;
        }
        let mut buf = [0u8; 2048];
        let mut cur: i32 = 0;
        let mut in_num = false;
        let mut overflow = false;
        loop {
            // SAFETY: buf is writable for buf.len() bytes.
            let n = unsafe { read(fd, buf.as_mut_ptr(), buf.len()) };
            if n < 0 {
                if io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                break;
            }
            if n == 0 {
                break;
            }
            for &b in &buf[..n as usize] {
                if b.is_ascii_digit() {
                    in_num = true;
                    if !overflow {
                        match cur
                            .checked_mul(10)
                            .and_then(|v| v.checked_add((b - b'0') as i32))
                        {
                            Some(next) => cur = next,
                            None => overflow = true,
                        }
                    }
                } else if in_num {
                    if !overflow {
                        push_unique_pid(cur, init_pid, pids, len);
                    }
                    cur = 0;
                    in_num = false;
                    overflow = false;
                }
            }
        }
        if in_num && !overflow {
            push_unique_pid(cur, init_pid, pids, len);
        }
        // SAFETY: fd was opened above and is owned exclusively by this function.
        unsafe {
            close(fd);
        }
    }

    fn scan_task_children(
        pid: i32,
        init_pid: i32,
        pids: &mut [i32; MAX_DESCENDANTS],
        len: &mut usize,
    ) {
        let mut path = [0u8; 64];
        let mut pos = 0usize;
        if !push_bytes(&mut path, &mut pos, b"/proc/")
            || !push_i32(&mut path, &mut pos, pid)
            || !push_bytes(&mut path, &mut pos, b"/task\0")
        {
            return;
        }
        // SAFETY: path is NUL-terminated on stack; O_RDONLY | O_DIRECTORY | O_CLOEXEC takes no mode.
        let dir_fd = unsafe {
            open(
                path.as_ptr().cast(),
                libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC,
            )
        };
        if dir_fd < 0 {
            return;
        }
        let mut dents = [0u8; 4096];
        loop {
            // SAFETY: SYS_getdents64 writes at most dents.len() bytes into dents.
            let nread = unsafe {
                syscall(
                    libc::SYS_getdents64,
                    dir_fd,
                    dents.as_mut_ptr(),
                    dents.len(),
                )
            };
            if nread <= 0 {
                break;
            }
            let nread = nread as usize;
            let mut off = 0usize;
            while off + 19 <= nread {
                let reclen = u16::from_ne_bytes([dents[off + 16], dents[off + 17]]) as usize;
                if reclen < 20 || off + reclen > nread {
                    break;
                }
                let name_area = &dents[off + 19..off + reclen];
                let mut name_len = 0usize;
                while name_len < name_area.len() && name_area[name_len] != 0 {
                    name_len += 1;
                }
                let name = &name_area[..name_len];
                if !name.is_empty() && name.iter().all(u8::is_ascii_digit) {
                    read_children_file(pid, name, init_pid, pids, len);
                }
                off += reclen;
            }
        }
        // SAFETY: dir_fd was opened above and is owned exclusively by this function.
        unsafe {
            close(dir_fd);
        }
    }

    fn collect_descendants(init_pid: i32, pids: &mut [i32; MAX_DESCENDANTS]) -> usize {
        pids[0] = init_pid;
        let mut len = 1usize;
        let mut cursor = 0usize;
        while cursor < len {
            let pid = pids[cursor];
            cursor += 1;
            scan_task_children(pid, init_pid, pids, &mut len);
        }
        len
    }

    fn signal_descendant(pid: i32, init_pid: i32, init_pgid: i32, signal: i32) {
        if pid <= 1 || pid == init_pid {
            return;
        }
        // SAFETY: getpgid queries process group without memory preconditions.
        let pgid = unsafe { libc::getpgid(pid) };
        if pgid > 1 && pgid != init_pgid {
            // SAFETY: pgid > 1 guarantees -pgid <= -2 (never -1 or 0) and differs from init_pgid.
            unsafe {
                let _ = kill(-pgid, signal);
            }
        }
        // SAFETY: pid > 1 and pid != init_pid.
        unsafe {
            let _ = kill(pid, signal);
        }
    }

    fn init_pgid_of(init_pid: i32) -> i32 {
        // SAFETY: getpgid queries init's own pgid.
        let pgid = unsafe { libc::getpgid(init_pid) };
        if pgid > 0 { pgid } else { init_pid }
    }

    fn broadcast_house(
        init_pid: i32,
        leader: i32,
        signal: i32,
        mut record_term: Option<(&mut [i32; MAX_DESCENDANTS], &mut usize)>,
    ) {
        let init_pgid = init_pgid_of(init_pid);
        // 1. Signal the leader's process group first (ignoring ESRCH).
        if leader > 1 && leader != init_pid && leader != init_pgid {
            // SAFETY: leader > 1 guarantees -leader <= -2 (never -1).
            unsafe {
                let _ = kill(-leader, signal);
            }
        }
        // 2. Recursively discover and signal all descendant PIDs of init_pid via /proc.
        let mut pids = [0i32; MAX_DESCENDANTS];
        let len = collect_descendants(init_pid, &mut pids);
        let mut i = 1usize;
        while i < len {
            let pid = pids[i];
            i += 1;
            if let Some((sent, sent_len)) = record_term.as_mut() {
                push_unique_pid(pid, init_pid, sent, sent_len);
            }
            signal_descendant(pid, init_pid, init_pgid, signal);
        }
    }

    fn broadcast_house_new_terms(
        init_pid: i32,
        sent: &mut [i32; MAX_DESCENDANTS],
        sent_len: &mut usize,
    ) {
        let init_pgid = init_pgid_of(init_pid);
        let mut pids = [0i32; MAX_DESCENDANTS];
        let len = collect_descendants(init_pid, &mut pids);
        let mut i = 1usize;
        while i < len {
            let pid = pids[i];
            i += 1;
            if !contains_pid(sent, *sent_len, pid) {
                push_unique_pid(pid, init_pid, sent, sent_len);
                signal_descendant(pid, init_pid, init_pgid, TERM);
            }
        }
    }
}

#[cfg(not(target_os = "linux"))]
mod linux {
    use super::Spec;
    use std::io;
    use std::time::Instant;

    pub(super) const STOP: i32 = 1;
    pub(super) const TIME: i32 = 2;

    fn unsupported() -> io::Error {
        io::Error::new(io::ErrorKind::Unsupported, "clock guard requires Linux")
    }

    #[cfg(test)]
    pub(super) fn ask() -> io::Result<bool> {
        Err(unsupported())
    }

    pub(super) fn launch(
        _spec: &Spec,
        _house: bool,
        _fds: [i32; 6],
        _epoch: Instant,
    ) -> io::Result<i32> {
        Err(unsupported())
    }

    pub(super) fn wait(_pid: i32) -> io::Result<()> {
        Err(unsupported())
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use std::fs::{self, File};

    fn is_esrch(pid: i32) -> bool {
        // SAFETY: signal 0 only checks process existence.
        let rc = unsafe { libc::kill(pid, 0) };
        rc == -1 && io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
    }

    #[test]
    fn house_guard_keeps_host_pid_ns_and_kills_detached_grandchild() {
        let dir = tempfile::tempdir().unwrap();
        let slot = File::create(dir.path().join("slot")).unwrap();
        let host_ns = fs::read_link("/proc/self/ns/pid")
            .unwrap()
            .to_string_lossy()
            .into_owned();

        // 1. Normal exit after spawning a detached `setsid /bin/sleep 60` grandchild:
        // child stays in the host PID namespace and the detached grandchild is dead (ESRCH)
        // before `supervise_house` returns.
        let spawn_detached = r#"
import os, pathlib, sys
pathlib.Path("child_ns").write_text(os.readlink("/proc/self/ns/pid"))
r, w = os.pipe()
pid = os.fork()
if pid == 0:
    os.close(r)
    os.setsid()
    os.write(w, str(os.getpid()).encode())
    os.close(w)
    devnull = os.open("/dev/null", os.O_RDWR)
    for fd in (0, 1, 2):
        os.dup2(devnull, fd)
    if devnull > 2:
        os.close(devnull)
    os.execv("/bin/sleep", ["sleep", "60"])
os.close(w)
gpid = os.read(r, 64).decode()
os.close(r)
pathlib.Path("grandchild_pid").write_text(gpid)
sys.exit(0)
"#;
        let start = Instant::now();
        let outcome = supervise_house(
            Spec {
                program: PathBuf::from("/usr/bin/python3"),
                cwd: dir.path().to_path_buf(),
                args: vec!["-I".into(), "-c".into(), spawn_detached.into()],
                env: vec![],
                input: vec![],
                deadline: Duration::from_secs(10),
            },
            slot.try_clone().unwrap(),
            &mut |_| Some(start),
            &|| false,
        )
        .unwrap();
        assert_eq!(outcome.cause, Cause::Exited, "{outcome:?}");
        assert!(outcome.status.is_some_and(|s| s.success()), "{outcome:?}");
        let child_ns = fs::read_to_string(dir.path().join("child_ns")).unwrap();
        assert_eq!(
            child_ns, host_ns,
            "house mode must keep the host PID namespace"
        );
        let gpid: i32 = fs::read_to_string(dir.path().join("grandchild_pid"))
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        assert!(gpid > 1, "unexpected grandchild pid {gpid}");
        assert!(
            is_esrch(gpid),
            "detached setsid sleep grandchild {gpid} must be dead (ESRCH) before guard returns"
        );

        // 2. SIGTERM-ignoring detached grandchild is killed (SIGKILL) and reaped on stop.
        // Causal ordering is owned by the test: `stubborn_pid` is atomically published only after
        // both parent and setsid grandchild install SIG_IGN for SIGTERM, and the stop callback
        // triggers only once `stubborn_pid` exists on disk.
        let stubborn_detached = r#"
import os, pathlib, signal, sys, time
signal.signal(signal.SIGTERM, signal.SIG_IGN)
r, w = os.pipe()
pid = os.fork()
if pid == 0:
    os.close(r)
    os.setsid()
    signal.signal(signal.SIGTERM, signal.SIG_IGN)
    os.write(w, str(os.getpid()).encode())
    os.close(w)
    while True:
        time.sleep(10)
os.close(w)
gpid = os.read(r, 64).decode()
os.close(r)
pathlib.Path("stubborn_pid.tmp").write_text(gpid)
os.replace("stubborn_pid.tmp", "stubborn_pid")
while True:
    time.sleep(10)
"#;
        let stubborn_path = dir.path().join("stubborn_pid");
        let mut start2 = None;
        let outcome2 = supervise_house(
            Spec {
                program: PathBuf::from("/usr/bin/python3"),
                cwd: dir.path().to_path_buf(),
                args: vec!["-I".into(), "-c".into(), stubborn_detached.into()],
                env: vec![],
                input: vec![],
                deadline: Duration::from_secs(10),
            },
            slot.try_clone().unwrap(),
            &mut |_| Some(*start2.get_or_insert_with(Instant::now)),
            &|| stubborn_path.exists(),
        )
        .unwrap();
        assert_eq!(outcome2.cause, Cause::Stopped, "{outcome2:?}");
        assert!(outcome2.killed, "{outcome2:?}");
        let stubborn_pid: i32 = fs::read_to_string(&stubborn_path)
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        assert!(stubborn_pid > 1);
        assert!(
            is_esrch(stubborn_pid),
            "stubborn detached grandchild {stubborn_pid} must be dead (ESRCH) before guard returns"
        );

        // 3. Dedicated fast Cause::Deadline sub-check using `/bin/sleep 60` (no Python startup
        // latency, no file-write race). `/bin/sleep` obeys SIGTERM at the soft deadline
        // (`budget - GRACE.min(budget / 2)` = 125 ms) before hard SIGKILL escalation
        // (`Outcome::killed` is set only on SIGKILL at `kill_at`, proven in part 2 above).
        let mut start3 = None;
        let outcome3 = supervise_house(
            Spec {
                program: PathBuf::from("/bin/sleep"),
                cwd: dir.path().to_path_buf(),
                args: vec!["60".into()],
                env: vec![],
                input: vec![],
                deadline: Duration::from_millis(250),
            },
            slot,
            &mut |_| Some(*start3.get_or_insert_with(Instant::now)),
            &|| false,
        )
        .unwrap();
        assert_eq!(outcome3.cause, Cause::Deadline, "{outcome3:?}");
        assert!(
            outcome3.killed
                || outcome3
                    .status
                    .is_some_and(|s| matches!(s.signal(), Some(libc::SIGTERM | libc::SIGKILL))),
            "house deadline must terminate /bin/sleep 60 via SIGTERM or SIGKILL: {outcome3:?}"
        );
    }
}
