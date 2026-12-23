//! macOS child supervision and Seatbelt (`sandbox-exec`) confinement primitives.
//!
//! Mirrors `child/linux.rs` without Linux-only `/proc`, `memfd_create`, or Landlock syscalls:
//! - Sealed executable copy: private `0700` directory holding a `0500` (read + execute, no write)
//!   file verified by `(dev, ino, uid, mode)` and kept alive until the child exits/is reaped.
//! - Confinement: macOS Seatbelt SBPL profile rendered by [`super::seatbelt`] and enforced via
//!   `/usr/bin/sandbox-exec -p <profile> -- <copy> <args...>`.
//! - Close-on-exec hygiene: `pre_exec` marks every host descriptor `>= 3` as `FD_CLOEXEC` and
//!   sets `RLIMIT_CORE = 0` (and caps `RLIMIT_NOFILE` safely).
//! - Group kill and non-reaping exit probe: POSIX `kill(-pgid, sig)` and `waitid(P_PID, WNOWAIT)`.

use super::seatbelt::{
    FenceProof, SeatbeltPolicy, SeatbeltProbeKind, SeatbeltProbePlan, plan_seatbelt_probes,
    render_profile,
};
use super::{ChildBudget, ChildPolicy, Fence, PinnedBuild};
use crate::sandbox_run::{
    DescendantState, KillBoundary, ProcStartTime, SafeKillTarget, macos_query_pgrp_members,
    macos_walk_descendants, make_host_death_pipe, query_proc_macos, send_safe_target,
};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{DirBuilder, File, OpenOptions};
use std::io::{self, Read, Seek, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt, OpenOptionsExt};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError, Weak};
use std::time::{Duration, Instant};

pub(super) fn current_euid() -> u32 {
    #[allow(unsafe_code)]
    // SAFETY: POSIX `geteuid` has no preconditions or side effects.
    unsafe {
        libc::geteuid()
    }
}

/// Private `0700` directory holding a single `0500` executable copy of a pinned build.
/// Removed automatically when dropped (held by `Running` / `NativeRunning` until reap/kill so
/// `sandbox-exec` never races with cleanup before `execvp`).
pub(super) struct SealedCopy {
    file: File,
    dir: PathBuf,
    path: PathBuf,
}

impl SealedCopy {
    pub(super) fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for SealedCopy {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Keeps the macOS sealed executable directory alive for the lifetime of the child process.
pub(super) struct RunCleanup(#[allow(dead_code)] Option<SealedCopy>);

struct TempDirGuard(Option<PathBuf>);

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        if let Some(dir) = self.0.take() {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

fn create_private_temp_dir_in(base: &Path, prefix: &str) -> io::Result<PathBuf> {
    let base = std::fs::canonicalize(base)?;
    let euid = current_euid();
    for _ in 0..64 {
        let mut rand = [0u8; 6];
        getrandom::getrandom(&mut rand)
            .map_err(|why| io::Error::other(format!("random temp dir name failed: {why}")))?;
        let mut name = String::with_capacity(prefix.len() + 13);
        name.push_str(prefix);
        name.push('-');
        for byte in rand {
            use std::fmt::Write as _;
            let _ = write!(&mut name, "{byte:02x}");
        }
        let candidate = base.join(name);
        match DirBuilder::new().mode(0o700).create(&candidate) {
            Ok(()) => {
                let canon = std::fs::canonicalize(&candidate)?;
                let meta = std::fs::symlink_metadata(&canon)?;
                if !meta.is_dir() || (meta.mode() & 0o777) != 0o700 || meta.uid() != euid {
                    let _ = std::fs::remove_dir(&canon);
                    return Err(io::Error::new(
                        io::ErrorKind::PermissionDenied,
                        "private directory failed mode/owner verification",
                    ));
                }
                return Ok(canon);
            }
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "could not allocate unique private directory",
    ))
}

fn create_private_temp_dir(prefix: &str) -> io::Result<PathBuf> {
    let base =
        std::fs::canonicalize(std::env::temp_dir()).or_else(|_| std::fs::canonicalize("/tmp"))?;
    create_private_temp_dir_in(&base, prefix)
}

/// Writes `bytes` into a private `0700` directory as a `0500` (read+exec, non-writable) file,
/// reopens it strictly `O_RDONLY | O_NOFOLLOW`, and verifies `(dev, ino, uid, mode)`.
pub(super) fn sealed_copy(bytes: &[u8]) -> io::Result<SealedCopy> {
    let dir = create_private_temp_dir("oneiron-build")?;
    let mut guard = TempDirGuard(Some(dir.clone()));
    let path = dir.join("build");
    let mut writer = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)?;
    writer.write_all(bytes)?;
    writer.flush()?;
    let created_meta = writer.metadata()?;
    #[allow(unsafe_code)]
    // SAFETY: `writer` is a live open file descriptor owned exclusively here.
    let rc = unsafe { libc::fchmod(writer.as_raw_fd(), 0o500) };
    if rc != 0 {
        return Err(io::Error::last_os_error());
    }
    drop(writer);

    let ro = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(&path)?;
    let ro_meta = ro.metadata()?;
    let euid = current_euid();
    if ro_meta.dev() != created_meta.dev()
        || ro_meta.ino() != created_meta.ino()
        || ro_meta.uid() != euid
        || (ro_meta.mode() & 0o777) != 0o500
    {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "sealed build copy failed inode/owner/mode verification",
        ));
    }
    let canon_path = std::fs::canonicalize(&path)?;
    let _ = guard.0.take();
    Ok(SealedCopy {
        file: ro,
        dir,
        path: canon_path,
    })
}

/// Reads the whole of a sealed copy from its start.
pub(super) fn read_sealed(copy: &mut SealedCopy) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    copy.file.rewind()?;
    copy.file.read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// Computes an upper bound on open file descriptors in the parent before `fork`, so `pre_exec`
/// can mark all descriptors `>= 3` as `FD_CLOEXEC` without allocating or blocking.
pub(super) fn parent_fd_limit() -> i32 {
    let mut highest: i32 = 256;
    if let Ok(entries) = std::fs::read_dir("/dev/fd") {
        for entry in entries.flatten() {
            if let Some(fd) = entry
                .file_name()
                .to_str()
                .and_then(|s| s.parse::<i32>().ok())
            {
                highest = highest.max(fd + 1);
            }
        }
    }
    (highest.saturating_add(64)).clamp(1024, 65536)
}

/// Async-signal-safe `pre_exec` hook for macOS children: marks every descriptor `3..fd_limit`
/// close-on-exec (preserving Rust's internal `Command` error pipe until `exec`), disables core
/// dumps, and safely applies `RLIMIT_NOFILE` when confined.
pub(super) fn enter_child(fd_limit: i32, descriptors: Option<u32>) -> io::Result<()> {
    for fd in 3..fd_limit {
        #[allow(unsafe_code)]
        // SAFETY: POSIX `fcntl(F_SETFD, FD_CLOEXEC)` is async-signal-safe; `EBADF` is ignored.
        unsafe {
            let _ = libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC);
        }
    }
    let zero_core = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    #[allow(unsafe_code)]
    // SAFETY: `setrlimit(RLIMIT_CORE)` takes a valid stack struct and is async-signal-safe.
    unsafe {
        let _ = libc::setrlimit(libc::RLIMIT_CORE, &zero_core);
    }
    if let Some(desc) = descriptors {
        let mut cur = libc::rlimit {
            rlim_cur: 0,
            rlim_max: 0,
        };
        #[allow(unsafe_code)]
        // SAFETY: `getrlimit`/`setrlimit` take valid stack structs.
        unsafe {
            if libc::getrlimit(libc::RLIMIT_NOFILE, &mut cur) == 0 {
                let target = u64::from(desc).max(64).min(cur.rlim_max);
                let next = libc::rlimit {
                    rlim_cur: target,
                    rlim_max: cur.rlim_max,
                };
                let _ = libc::setrlimit(libc::RLIMIT_NOFILE, &next);
            }
        }
    }
    Ok(())
}

fn canonicalize_all(paths: &[PathBuf]) -> io::Result<Vec<PathBuf>> {
    paths.iter().map(std::fs::canonicalize).collect()
}

fn split_carried_files(files: &[PathBuf]) -> io::Result<(Vec<PathBuf>, Vec<PathBuf>)> {
    let mut regular = Vec::new();
    let mut sockets = Vec::new();
    for file in files {
        let canon = std::fs::canonicalize(file)?;
        let meta = std::fs::symlink_metadata(&canon)?;
        if meta.file_type().is_socket() {
            sockets.push(canon);
        } else {
            regular.push(canon);
        }
    }
    Ok((regular, sockets))
}

/// Probes Seatbelt (`sandbox_exec`) on this macOS machine using ONLY a fresh canary directory
/// inside a temporary folder owned by this process (never targeting any real system or user path).
///
/// Proves active enforcement under the rendered SBPL profile:
/// 1. `sandbox_exec` accepts the generated SBPL profile and runs a clean allowed probe (`/bin/sh`).
/// 2. When a temp dir exists outside all readable, writable, and carried paths (`ReadAndWrite`),
///    `sandbox_exec` actively denies both reading a fresh temp canary file and writing a new file
///    in that canary dir.
/// 3. When reading covers every candidate temp dir (for example `--admit read:/`) while a temp dir
///    exists outside `writable` (`WriteOnly`), `sandbox_exec` actively denies writing a new file
///    in that canary dir (and the file does not exist afterward).
/// 4. When `writable` covers every candidate temp dir (for example `--admit write:/`), fails
///    closed rather than claiming `FenceProof::Proved` without an active denial proof.
pub(super) fn prove_seatbelt(
    sandbox_exec: &Path,
    readable: &[PathBuf],
    writable: &[PathBuf],
    files: &[PathBuf],
    wide: bool,
    sockets: bool,
) -> Result<(), String> {
    let meta = std::fs::metadata(sandbox_exec).map_err(|why| {
        format!(
            "seatbelt launcher {} is unavailable: {why}",
            sandbox_exec.display()
        )
    })?;
    if !meta.is_file() || (meta.mode() & 0o111) == 0 {
        return Err(format!(
            "seatbelt launcher {} is not an executable file",
            sandbox_exec.display()
        ));
    }

    let sh = std::fs::canonicalize("/bin/sh").unwrap_or_else(|_| PathBuf::from("/bin/sh"));
    let mut probe_readable = canonicalize_all(readable)
        .map_err(|why| format!("could not canonicalize readable paths: {why}"))?;
    for base in ["/bin", "/usr"] {
        if let Ok(canon) = std::fs::canonicalize(base)
            && !probe_readable.contains(&canon)
        {
            probe_readable.push(canon);
        }
    }
    let canon_writable = canonicalize_all(writable)
        .map_err(|why| format!("could not canonicalize writable paths: {why}"))?;
    let (regular_files, socket_files) = split_carried_files(files)
        .map_err(|why| format!("could not canonicalize carried files: {why}"))?;

    let read_allowed: Vec<PathBuf> = probe_readable
        .iter()
        .chain(regular_files.iter())
        .chain(socket_files.iter())
        .cloned()
        .collect();
    let raw_candidates = [
        std::env::temp_dir(),
        PathBuf::from("/private/var/tmp"),
        PathBuf::from("/private/tmp"),
        PathBuf::from("/var/tmp"),
        PathBuf::from("/tmp"),
    ];
    let mut candidates = Vec::new();
    for raw in raw_candidates {
        let Ok(canon) = std::fs::canonicalize(raw) else {
            continue;
        };
        if canon.is_dir() && !candidates.contains(&canon) {
            candidates.push(canon);
        }
    }
    let plans = plan_seatbelt_probes(&candidates, &read_allowed, &canon_writable);
    let mut last_err: Option<String> = None;
    let mut chosen: Option<(SeatbeltProbePlan, PathBuf)> = None;
    for plan in plans {
        match create_private_temp_dir_in(plan.base(), "oneiron-sb-probe") {
            Ok(dir) => {
                chosen = Some((plan, dir));
                break;
            }
            Err(why) => {
                last_err = Some(format!(
                    "could not create seatbelt probe dir in {}: {why}",
                    plan.base().display()
                ));
            }
        }
    }
    let Some((plan, probe_dir)) = chosen else {
        return Err(last_err.unwrap_or_else(|| {
            "no temp directory outside writable seatbelt paths is available for probe canary"
                .to_string()
        }));
    };
    let _guard = TempDirGuard(Some(probe_dir.clone()));
    let canary_dir = probe_dir.join("canary");
    DirBuilder::new()
        .mode(0o700)
        .create(&canary_dir)
        .map_err(|why| format!("could not create seatbelt canary dir: {why}"))?;
    let canary_file = match plan.kind() {
        SeatbeltProbeKind::ReadAndWrite => {
            let file = canary_dir.join("secret.txt");
            std::fs::write(&file, b"seatbelt-probe-canary")
                .map_err(|why| format!("could not write seatbelt canary file: {why}"))?;
            Some(file)
        }
        SeatbeltProbeKind::WriteOnly => None,
    };
    let canary_write = canary_dir.join("denied.txt");

    let policy = SeatbeltPolicy::for_child(
        sh.clone(),
        probe_readable,
        canon_writable,
        regular_files,
        socket_files,
        wide,
        sockets,
    );
    let profile = render_profile(&policy)
        .map_err(|why| format!("could not render seatbelt profile: {why}"))?;

    // 1. Verify allowed execution succeeds under the rendered profile.
    let ok_out = Command::new(sandbox_exec)
        .args(["-p", &profile, "--"])
        .arg(&sh)
        .args(["-c", "exit 0"])
        .env_clear()
        .current_dir("/")
        .stdin(Stdio::null())
        .output()
        .map_err(|why| format!("failed to run seatbelt probe: {why}"))?;
    if !ok_out.status.success() {
        return Err(format!(
            "seatbelt profile failed allowed probe ({}): {}",
            ok_out.status,
            String::from_utf8_lossy(&ok_out.stderr).trim()
        ));
    }

    // 2. When a non-readable canary dir was selected, verify Seatbelt actively denies reading it.
    if let Some(canary_file) = canary_file {
        let deny_read = Command::new(sandbox_exec)
            .args(["-p", &profile, "--"])
            .arg(&sh)
            .args(["-c", "/bin/cat \"$1\" >/dev/null 2>&1", "_"])
            .arg(&canary_file)
            .env_clear()
            .current_dir("/")
            .stdin(Stdio::null())
            .output()
            .map_err(|why| format!("failed to run seatbelt denial probe: {why}"))?;
        if deny_read.status.success() {
            return Err("seatbelt did not deny reading temp canary file outside workspace".into());
        }
    }

    // 3. Always verify Seatbelt actively denies writing inside the outside canary dir (required
    //    for both ReadAndWrite and WriteOnly plans, e.g. `--admit read:/`).
    debug_assert!(plan.proves_write_denial());
    let deny_write = Command::new(sandbox_exec)
        .args(["-p", &profile, "--"])
        .arg(&sh)
        .args(["-c", "printf x > \"$1\"", "_"])
        .arg(&canary_write)
        .env_clear()
        .current_dir("/")
        .stdin(Stdio::null())
        .output()
        .map_err(|why| format!("failed to run seatbelt write denial probe: {why}"))?;
    if deny_write.status.success() || std::fs::symlink_metadata(&canary_write).is_ok() {
        return Err("seatbelt did not deny writing temp canary file outside writable paths".into());
    }
    Ok(())
}

/// Builds the macOS command for starting `build` from its sealed `0500` copy behind `fence`.
///
/// When `fence` is a proved Seatbelt fence, spawns `<sandbox-exec> -p <profile> -- <copy> <args>`.
/// When `fence` is `Fence::process()` or an unproven macOS Seatbelt fallback (which carries
/// `FENCE_UNPROVEN_BADGE` on the lease), spawns `<copy> <args>` directly with clean environment,
/// `/` working directory, `process_group(0)`, and `FD_CLOEXEC` cleanup.
pub(super) fn build_command(
    build: &PinnedBuild,
    copy: SealedCopy,
    fence: &Fence,
    budget: &ChildBudget,
    _policy: ChildPolicy,
) -> io::Result<(Command, Option<File>, RunCleanup)> {
    let fd_limit = parent_fd_limit();
    let name = build
        .program
        .file_name()
        .unwrap_or(build.program.as_os_str());
    let mut command = if let (Some(readable), FenceProof::Proved) = (&fence.readable, fence.proof) {
        let canon_readable = canonicalize_all(readable)?;
        let canon_writable = canonicalize_all(&fence.writable)?;
        let (regular_files, socket_files) = split_carried_files(&fence.files)?;
        let sb_policy = SeatbeltPolicy::for_child(
            copy.path().to_path_buf(),
            canon_readable,
            canon_writable,
            regular_files,
            socket_files,
            fence.wide,
            fence.sockets,
        );
        let profile = render_profile(&sb_policy)?;
        let mut cmd = Command::new(fence.sandbox_exec_path());
        cmd.args(["-p", &profile, "--"])
            .arg(copy.path())
            .args(&build.args);
        cmd
    } else {
        let mut cmd = Command::new(copy.path());
        cmd.args(&build.args);
        cmd.arg0(name);
        cmd
    };
    command
        .env_clear()
        .current_dir("/")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .process_group(0);
    let desc_limit = fence.readable.as_ref().map(|_| budget.descriptors);
    #[allow(unsafe_code)]
    // SAFETY: `enter_child` calls only async-signal-safe POSIX functions (`fcntl`, `setrlimit`).
    unsafe {
        command.pre_exec(move || enter_child(fd_limit, desc_limit));
    }
    Ok((command, None, RunCleanup(Some(copy))))
}

fn active_trackers() -> &'static Mutex<BTreeMap<u32, Weak<MacDescendantTracker>>> {
    static TRACKERS: OnceLock<Mutex<BTreeMap<u32, Weak<MacDescendantTracker>>>> = OnceLock::new();
    TRACKERS.get_or_init(|| Mutex::new(BTreeMap::new()))
}

fn register_kqueue_proc(kq: libc::c_int, pid: i32, attached: &mut BTreeSet<i32>) {
    if pid <= 1 || !attached.insert(pid) {
        return;
    }
    let ev = libc::kevent {
        ident: pid as libc::uintptr_t,
        filter: libc::EVFILT_PROC,
        flags: libc::EV_ADD | libc::EV_ENABLE | libc::EV_CLEAR,
        fflags: libc::NOTE_FORK | libc::NOTE_EXIT,
        data: 0,
        udata: std::ptr::null_mut(),
    };
    #[allow(unsafe_code)]
    // SAFETY: `ev` is a valid stack `kevent` registering `EVFILT_PROC` on `kq`.
    let rc = unsafe {
        libc::kevent(
            kq,
            &raw const ev,
            1,
            std::ptr::null_mut(),
            0,
            std::ptr::null(),
        )
    };
    if rc < 0 {
        attached.remove(&pid);
    }
}

/// Continuously tracks all descendant PIDs and external descendant PGIDs (including `setsid`
/// daemons and `set -m` job-control children) of a macOS supervised child via `kqueue`
/// `EVFILT_PROC` (`NOTE_FORK | NOTE_EXIT`) plus recursive `proc_listchildpids` /
/// `proc_listpgrppids` walks, guarding every signal through [`KillBoundary`] and
/// [`SafeKillTarget`].
struct MacDescendantTracker {
    root_pid: i32,
    state: Mutex<DescendantState>,
    stop: AtomicBool,
    torn_down: AtomicBool,
    wake_wr: Mutex<Option<OwnedFd>>,
    watcher: Mutex<Option<std::thread::JoinHandle<()>>>,
}

impl MacDescendantTracker {
    fn start(child_pid: u32) -> Arc<Self> {
        let root_pid = child_pid as i32;
        #[allow(unsafe_code)]
        // SAFETY: POSIX `getpid` takes no pointers.
        let self_pid = unsafe { libc::getpid() };
        let run_start = query_proc_macos(root_pid)
            .or_else(|| query_proc_macos(self_pid))
            .map(|info| info.start)
            .unwrap_or(ProcStartTime::ZERO);
        let boundary = KillBoundary::current_with_start(run_start);
        let mut initial_state = DescendantState::new(boundary);
        if let Some(info) = query_proc_macos(root_pid) {
            let _ = initial_state.observe(info);
        }
        let _ = macos_walk_descendants(&[root_pid], &mut initial_state);
        let initial_pids = initial_state.tracked_pids();

        let (wake_rd, wake_wr) = match make_host_death_pipe() {
            Ok((rd, wr)) => (Some(rd), Some(wr)),
            Err(_) => (None, None),
        };
        let tracker = Arc::new(Self {
            root_pid,
            state: Mutex::new(initial_state),
            stop: AtomicBool::new(false),
            torn_down: AtomicBool::new(false),
            wake_wr: Mutex::new(wake_wr),
            watcher: Mutex::new(None),
        });
        let watcher_ref = Arc::clone(&tracker);
        if let Ok(handle) = std::thread::Builder::new()
            .name("macos descendant tracker".into())
            .spawn(move || watcher_ref.run_loop(wake_rd, initial_pids))
        {
            *tracker
                .watcher
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = Some(handle);
        }
        {
            let mut map = active_trackers()
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            map.retain(|_, weak| weak.strong_count() > 0);
            map.insert(child_pid, Arc::downgrade(&tracker));
        }
        tracker
    }

    fn run_loop(&self, wake_rd: Option<OwnedFd>, initial_pids: Vec<i32>) {
        #[allow(unsafe_code)]
        // SAFETY: `kqueue(2)` takes no pointers.
        let kq_raw = unsafe { libc::kqueue() };
        if kq_raw < 0 {
            self.run_poll_fallback();
            return;
        }
        #[allow(unsafe_code)]
        // SAFETY: `kq_raw` is a freshly opened kqueue descriptor.
        let kq = unsafe {
            let _ = libc::fcntl(kq_raw, libc::F_SETFD, libc::FD_CLOEXEC);
            OwnedFd::from_raw_fd(kq_raw)
        };
        if let Some(ref wrd) = wake_rd {
            let wake_ev = libc::kevent {
                ident: wrd.as_raw_fd() as libc::uintptr_t,
                filter: libc::EVFILT_READ,
                flags: libc::EV_ADD | libc::EV_ENABLE,
                fflags: 0,
                data: 0,
                udata: std::ptr::null_mut(),
            };
            #[allow(unsafe_code)]
            // SAFETY: `wake_ev` is a valid stack `kevent` registering `wrd` on `kq`.
            unsafe {
                let _ = libc::kevent(
                    kq.as_raw_fd(),
                    &raw const wake_ev,
                    1,
                    std::ptr::null_mut(),
                    0,
                    std::ptr::null(),
                );
            }
        }
        let mut attached = BTreeSet::new();
        register_kqueue_proc(kq.as_raw_fd(), self.root_pid, &mut attached);
        for pid in initial_pids {
            register_kqueue_proc(kq.as_raw_fd(), pid, &mut attached);
        }
        #[allow(unsafe_code)]
        // SAFETY: `kevent` is a plain C struct safe to zero-initialize.
        let mut events: [libc::kevent; 16] = unsafe { std::mem::zeroed() };
        let timeout = libc::timespec {
            tv_sec: 0,
            tv_nsec: 250_000_000,
        };
        while !self.stop.load(Ordering::SeqCst) {
            #[allow(unsafe_code)]
            // SAFETY: `events` and `timeout` are valid stack values for `kevent`.
            let n = unsafe {
                libc::kevent(
                    kq.as_raw_fd(),
                    std::ptr::null(),
                    0,
                    events.as_mut_ptr(),
                    events.len() as libc::c_int,
                    &raw const timeout,
                )
            };
            if n < 0 {
                if io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                break;
            }
            let mut wake_hit = false;
            for ev in &events[..n as usize] {
                let filter = ev.filter;
                let ident = ev.ident as libc::c_int;
                let flags = ev.flags;
                let fflags = ev.fflags;
                if filter == libc::EVFILT_READ
                    && wake_rd.as_ref().is_some_and(|w| w.as_raw_fd() == ident)
                {
                    wake_hit = true;
                    break;
                }
                if filter == libc::EVFILT_PROC
                    && ((fflags & libc::NOTE_EXIT) != 0 || (flags & libc::EV_ERROR) != 0)
                {
                    attached.remove(&ident);
                }
            }
            if wake_hit || self.stop.load(Ordering::SeqCst) {
                break;
            }
            let newly_found = {
                let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
                macos_walk_descendants(&[], &mut state)
            };
            for pid in newly_found {
                register_kqueue_proc(kq.as_raw_fd(), pid, &mut attached);
            }
        }
    }

    fn run_poll_fallback(&self) {
        while !self.stop.load(Ordering::SeqCst) {
            {
                let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
                let _ = macos_walk_descendants(&[], &mut state);
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    }

    fn scan_and_signal(&self, sig: libc::c_int) -> usize {
        let targets = {
            let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            let _ = macos_walk_descendants(&[], &mut state);
            state.plan_targets(query_proc_macos, macos_query_pgrp_members)
        };
        let count = targets.len();
        for target in targets {
            send_safe_target(target, sig);
        }
        count
    }

    fn teardown(&self) {
        if self.torn_down.swap(true, Ordering::SeqCst) {
            return;
        }
        self.stop.store(true, Ordering::SeqCst);
        drop(
            self.wake_wr
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take(),
        );
        if let Some(handle) = self
            .watcher
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
        {
            let _ = handle.join();
        }
        let deadline = Instant::now() + Duration::from_millis(250);
        loop {
            let remaining = self.scan_and_signal(libc::SIGKILL);
            if remaining == 0 || Instant::now() >= deadline {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

/// Sends `signal` to every tracked descendant PGID and PID of `group`, plus process group `group`
/// itself (strictly validated through [`SafeKillTarget`]; never calls `kill(-1)`).
pub(super) fn signal_group(group: u32, signal: usize) {
    let sig = signal as libc::c_int;
    let tracker = active_trackers()
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&group)
        .and_then(Weak::upgrade);
    if let Some(tracker) = tracker {
        let _ = tracker.scan_and_signal(sig);
    } else if let Ok(root_pid) = i32::try_from(group)
        && root_pid > 1
    {
        let run_start = query_proc_macos(root_pid)
            .map(|info| info.start)
            .unwrap_or(ProcStartTime::ZERO);
        let boundary = KillBoundary::current_with_start(run_start);
        let mut state = DescendantState::new(boundary);
        if let Some(info) = query_proc_macos(root_pid) {
            let _ = state.observe(info);
        }
        let _ = macos_walk_descendants(&[root_pid], &mut state);
        for target in state.plan_targets(query_proc_macos, macos_query_pgrp_members) {
            send_safe_target(target, sig);
        }
    }
    if let Ok(pgid) = i32::try_from(group) {
        let boundary = KillBoundary::current_with_start(ProcStartTime::ZERO);
        if let Some(target) = SafeKillTarget::pgid(&boundary, pgid) {
            send_safe_target(target, sig);
        }
    }
}

/// Landlock is Linux-only; macOS uses Seatbelt.
pub(super) fn landlock_version() -> Option<u32> {
    None
}

/// Handle on a macOS supervised child process and its live descendant tracker.
pub(super) struct ProcessHandle {
    root_pid: u32,
    tracker: Arc<MacDescendantTracker>,
}

impl Drop for ProcessHandle {
    fn drop(&mut self) {
        self.tracker.teardown();
        let mut map = active_trackers()
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if map
            .get(&self.root_pid)
            .is_some_and(|weak| weak.strong_count() <= 1)
        {
            map.remove(&self.root_pid);
        }
    }
}

pub(super) fn wait_ended(handle: &ProcessHandle) {
    handle.tracker.teardown();
}

/// On macOS `sandbox-exec` execs the guest in-place in `child_pid`; attach descendant tracking
/// immediately before the guest receives its first step.
pub(super) fn find_guest(child_pid: u32) -> Option<(u32, ProcessHandle)> {
    let tracker = MacDescendantTracker::start(child_pid);
    Some((
        child_pid,
        ProcessHandle {
            root_pid: child_pid,
            tracker,
        },
    ))
}

/// Non-reaping check whether child `pid` has exited (`waitid(P_PID, WEXITED | WNOHANG | WNOWAIT)`).
pub(super) fn ended_unreaped(pid: u32) -> bool {
    #[allow(unsafe_code)]
    // SAFETY: `siginfo_t` is a plain C struct; `waitid` writes to it and checks without reaping.
    unsafe {
        let mut info: libc::siginfo_t = std::mem::zeroed();
        let ret = libc::waitid(
            libc::P_PID,
            pid as libc::id_t,
            &mut info,
            libc::WEXITED | libc::WNOHANG | libc::WNOWAIT,
        );
        ret == 0 && info.si_pid != 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn prove_seatbelt_proves_write_fence_when_read_root_admitted() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let workspace = tmp.path().join("workspace");
        std::fs::create_dir_all(&workspace).expect("create workspace");

        let sandbox_exec = Path::new(super::super::seatbelt::DEFAULT_SANDBOX_EXEC);
        assert!(
            prove_seatbelt(
                sandbox_exec,
                &[PathBuf::from("/")],
                &[workspace.clone()],
                &[],
                true,
                false,
            )
            .is_ok(),
            "prove_seatbelt must prove write fence when read:/ is admitted"
        );

        // Fail closed when writable covers root (no outside temp canary base exists).
        assert!(
            prove_seatbelt(
                sandbox_exec,
                &[PathBuf::from("/")],
                &[PathBuf::from("/")],
                &[],
                true,
                false,
            )
            .is_err(),
            "prove_seatbelt must fail closed when write:/ covers every temp canary base"
        );

        // A non-enforcing passthrough launcher must be rejected by the write-denial probe.
        let fake_exec = tmp.path().join("passthrough-sandbox-exec");
        std::fs::write(&fake_exec, "#!/bin/sh\nshift 3\nexec \"$@\"\n").expect("write fake exec");
        std::fs::set_permissions(&fake_exec, std::fs::Permissions::from_mode(0o700))
            .expect("chmod fake exec");
        assert!(
            prove_seatbelt(
                &fake_exec,
                &[PathBuf::from("/")],
                &[workspace],
                &[],
                true,
                false,
            )
            .is_err(),
            "passthrough launcher must fail write-denial probe"
        );
    }
}
