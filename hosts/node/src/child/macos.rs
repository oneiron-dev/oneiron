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
    FenceProof, SeatbeltPolicy, SeatbeltProbeKind, SeatbeltProbePlan, UnfencedTracking,
    plan_seatbelt_probes, render_profile,
};
use super::{ChildBudget, ChildPolicy, Fence, PinnedBuild};
use crate::sandbox_run::{
    DescendantState, KillBoundary, ProcStartTime, SafeKillTarget, macos_list_all_pids,
    macos_query_pgrp_members, macos_walk_descendants, make_host_death_pipe, query_proc_macos,
    query_proc_macos_with_uid, scan_responsible_with, send_safe_target,
};
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{CStr, CString, OsStr};
use std::fs::{DirBuilder, File, OpenOptions};
use std::io::{self, Read, Seek, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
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

type SetDisclaimFn = unsafe extern "C" fn(*mut libc::posix_spawnattr_t, libc::c_int) -> libc::c_int;
type GetResponsiblePidFn = unsafe extern "C" fn(libc::pid_t) -> libc::pid_t;

const SET_DISCLAIM_SYMBOL: &CStr = c"responsibility_spawnattrs_setdisclaim";
const GET_RESPONSIBLE_SYMBOL: &CStr = c"responsibility_get_pid_responsible_for_pid";

#[derive(Clone, Copy)]
struct ResponsibleSymbols {
    set_disclaim: SetDisclaimFn,
    get_responsible_pid: GetResponsiblePidFn,
}

#[cfg(test)]
static TEST_SYMBOL_OVERRIDE: Mutex<Option<(&'static CStr, &'static CStr)>> = Mutex::new(None);

/// Keeps a planted [`TEST_SYMBOL_OVERRIDE`] apart from the tests that need the real symbols: the
/// override's guard holds it for writing, each of those tests holds it for reading.
#[cfg(test)]
static TEST_SYMBOL_LOCK: std::sync::RwLock<()> = std::sync::RwLock::new(());

/// A planted override. It owns the write half of [`TEST_SYMBOL_LOCK`] for its entire lifetime.
#[cfg(test)]
struct SymbolOverrideGuard {
    _exclusive: std::sync::RwLockWriteGuard<'static, ()>,
}

#[cfg(test)]
impl SymbolOverrideGuard {
    fn install(set_name: &'static CStr, get_name: &'static CStr) -> Self {
        let exclusive = TEST_SYMBOL_LOCK
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        *TEST_SYMBOL_OVERRIDE
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some((set_name, get_name));
        Self {
            _exclusive: exclusive,
        }
    }
}

#[cfg(test)]
impl Drop for SymbolOverrideGuard {
    fn drop(&mut self) {
        // Fields drop after this body, so the override is gone before the write guard lets go.
        *TEST_SYMBOL_OVERRIDE
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = None;
    }
}

/// Held by a test that expects the real `dlsym` symbols: no override can be planted meanwhile.
#[cfg(test)]
fn lock_real_responsible_symbols() -> std::sync::RwLockReadGuard<'static, ()> {
    TEST_SYMBOL_LOCK
        .read()
        .unwrap_or_else(PoisonError::into_inner)
}

fn dlsym_responsible_pair(set_name: &CStr, get_name: &CStr) -> Option<ResponsibleSymbols> {
    #[allow(unsafe_code)]
    // SAFETY: `dlsym(RTLD_DEFAULT, cstr)` resolves symbols dynamically at runtime with no
    // linked imports; null pointers are rejected before transmuting to their exact Darwin C ABIs.
    unsafe {
        let set_ptr = libc::dlsym(libc::RTLD_DEFAULT, set_name.as_ptr());
        let get_ptr = libc::dlsym(libc::RTLD_DEFAULT, get_name.as_ptr());
        if set_ptr.is_null() || get_ptr.is_null() {
            return None;
        }
        Some(ResponsibleSymbols {
            set_disclaim: std::mem::transmute::<*mut libc::c_void, SetDisclaimFn>(set_ptr),
            get_responsible_pid: std::mem::transmute::<*mut libc::c_void, GetResponsiblePidFn>(
                get_ptr,
            ),
        })
    }
}

fn lookup_responsible_symbols() -> Option<ResponsibleSymbols> {
    #[cfg(test)]
    {
        let (set_name, get_name) = TEST_SYMBOL_OVERRIDE
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .unwrap_or((SET_DISCLAIM_SYMBOL, GET_RESPONSIBLE_SYMBOL));
        dlsym_responsible_pair(set_name, get_name)
    }
    #[cfg(not(test))]
    {
        static SYMBOLS: OnceLock<Option<ResponsibleSymbols>> = OnceLock::new();
        *SYMBOLS.get_or_init(|| dlsym_responsible_pair(SET_DISCLAIM_SYMBOL, GET_RESPONSIBLE_SYMBOL))
    }
}

/// Queries `responsibility_get_pid_responsible_for_pid(pid)` via runtime `dlsym` only.
/// Returns `None` if the symbol is unavailable or the call returns `<= 0`.
pub(crate) fn query_responsible_pid(pid: i32) -> Option<i32> {
    if pid <= 1 {
        return None;
    }
    let syms = lookup_responsible_symbols()?;
    #[allow(unsafe_code)]
    // SAFETY: `syms.get_responsible_pid` was resolved from `RTLD_DEFAULT` and takes a scalar `pid_t`.
    let resp = unsafe { (syms.get_responsible_pid)(pid as libc::pid_t) };
    (resp > 0).then_some(resp as i32)
}

/// Scans all live processes for those whose macOS responsible PID equals `responsible_root`
/// (ONLY when `responsible_root` is `Some` after a verified disclaimed spawn), adding them to
/// `state` through [`KillBoundary`] and start-time checks.
pub(crate) fn scan_responsible(
    responsible_root: Option<i32>,
    state: &mut DescendantState,
    my_euid: libc::uid_t,
) -> Vec<i32> {
    scan_responsible_with(
        responsible_root,
        state,
        my_euid,
        macos_list_all_pids,
        query_proc_macos_with_uid,
        query_responsible_pid,
    )
}

/// Prepared `posix_spawn(..., POSIX_SPAWN_SETEXEC, ...)` payload built before `fork` so `pre_exec`
/// performs zero allocations and zero locks while applying Darwin `posix_spawnattr_t` attributes
/// (such as `responsibility_spawnattrs_setdisclaim` and `POSIX_SPAWN_START_SUSPENDED`) on top of
/// `enter_child` (`FD_CLOEXEC`, `RLIMIT_CORE = 0`, `RLIMIT_NOFILE`, clean env, `/`, `setpgid`).
struct PreparedPosixExec {
    exe: CString,
    _args: Box<[CString]>,
    argv_ptrs: Box<[*mut libc::c_char]>,
    _envs: Box<[CString]>,
    envp_ptrs: Box<[*mut libc::c_char]>,
    attr: libc::posix_spawnattr_t,
}

#[allow(unsafe_code)]
// SAFETY: `PreparedPosixExec` owns its `CString` buffers and `posix_spawnattr_t` exclusively; it
// is constructed before `fork`, read-only inside `pre_exec`, and destroyed once in the parent.
unsafe impl Send for PreparedPosixExec {}
#[allow(unsafe_code)]
unsafe impl Sync for PreparedPosixExec {}

impl Drop for PreparedPosixExec {
    fn drop(&mut self) {
        if !self.attr.is_null() {
            #[allow(unsafe_code)]
            // SAFETY: `self.attr` was initialized by `posix_spawnattr_init`.
            unsafe {
                let _ = libc::posix_spawnattr_destroy(&raw mut self.attr);
            }
            self.attr = std::ptr::null_mut();
        }
    }
}

struct SpawnAttrGuard(libc::posix_spawnattr_t);

impl Drop for SpawnAttrGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            #[allow(unsafe_code)]
            // SAFETY: `self.0` was initialized by `posix_spawnattr_init`.
            unsafe {
                let _ = libc::posix_spawnattr_destroy(&raw mut self.0);
            }
        }
    }
}

impl PreparedPosixExec {
    fn new(
        exe: &Path,
        arg0: &OsStr,
        args: &[String],
        envs: &[String],
        flags: libc::c_short,
        disclaim: Option<SetDisclaimFn>,
    ) -> io::Result<Self> {
        let exe = CString::new(exe.as_os_str().as_bytes())
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "NUL in executable path"))?;
        let mut c_args = Vec::with_capacity(args.len() + 1);
        c_args.push(
            CString::new(arg0.as_bytes())
                .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "NUL in arg0"))?,
        );
        for arg in args {
            c_args.push(
                CString::new(arg.as_bytes())
                    .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "NUL in argument"))?,
            );
        }
        let c_args = c_args.into_boxed_slice();
        let mut argv_ptrs: Vec<*mut libc::c_char> =
            c_args.iter().map(|s| s.as_ptr().cast_mut()).collect();
        argv_ptrs.push(std::ptr::null_mut());

        let mut c_envs = Vec::with_capacity(envs.len());
        for pair in envs {
            c_envs.push(
                CString::new(pair.as_bytes())
                    .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "NUL in env"))?,
            );
        }
        let c_envs = c_envs.into_boxed_slice();
        let mut envp_ptrs: Vec<*mut libc::c_char> =
            c_envs.iter().map(|s| s.as_ptr().cast_mut()).collect();
        envp_ptrs.push(std::ptr::null_mut());

        let mut attr: libc::posix_spawnattr_t = std::ptr::null_mut();
        #[allow(unsafe_code)]
        // SAFETY: `attr` is a valid stack slot for `posix_spawnattr_init`.
        let init_rc = unsafe { libc::posix_spawnattr_init(&raw mut attr) };
        if init_rc != 0 {
            return Err(io::Error::from_raw_os_error(init_rc));
        }
        let mut attr_guard = SpawnAttrGuard(attr);
        #[allow(unsafe_code)]
        // SAFETY: `attr_guard.0` is an initialized `posix_spawnattr_t`.
        let flags_rc = unsafe { libc::posix_spawnattr_setflags(&raw mut attr_guard.0, flags) };
        if flags_rc != 0 {
            return Err(io::Error::from_raw_os_error(flags_rc));
        }
        if let Some(set_disclaim) = disclaim {
            #[allow(unsafe_code)]
            // SAFETY: `set_disclaim` was dynamically resolved via `dlsym` and takes
            // `(posix_spawnattr_t *, int)`.
            let disc_rc = unsafe { set_disclaim(&raw mut attr_guard.0, 1) };
            if disc_rc != 0 {
                return Err(io::Error::from_raw_os_error(disc_rc));
            }
        }
        let attr = attr_guard.0;
        attr_guard.0 = std::ptr::null_mut();
        Ok(Self {
            exe,
            _args: c_args,
            argv_ptrs: argv_ptrs.into_boxed_slice(),
            _envs: c_envs,
            envp_ptrs: envp_ptrs.into_boxed_slice(),
            attr,
        })
    }

    /// Invokes `posix_spawn` with `POSIX_SPAWN_SETEXEC` inside `pre_exec`. Does not return on
    /// success; returns the POSIX error code on failure so the caller can fall back cleanly.
    fn exec_in_child(&self) -> libc::c_int {
        #[allow(unsafe_code)]
        // SAFETY: All pointers belong to `self`, built before `fork`, with NULL-terminated argv/envp.
        unsafe {
            libc::posix_spawn(
                std::ptr::null_mut(),
                self.exe.as_ptr(),
                std::ptr::null(),
                &raw const self.attr,
                self.argv_ptrs.as_ptr(),
                self.envp_ptrs.as_ptr(),
            )
        }
    }
}

/// Spawn metadata carried from [`build_command`] to [`attach_guest`] for macOS runs.
pub(super) struct MacSpawnPlan {
    unfenced: bool,
    disclaim_requested: bool,
    disclaim_prepared: bool,
    start_suspended: bool,
}

/// Builds the macOS command for starting `build` from its sealed `0500` copy behind `fence`.
///
/// When `fence` is a proved Seatbelt fence, spawns `<sandbox-exec> -p <profile> -- <copy> <args>`
/// with no dynamic symbol lookup and no start-hold changes.
/// When `fence` is unproven (`FenceProof::Unproven`) and `policy.disclaims_responsibility()` is
/// true, dynamically resolves `responsibility_spawnattrs_setdisclaim` and
/// `responsibility_get_pid_responsible_for_pid` via `dlsym` (never linked), prepares
/// `POSIX_SPAWN_SETEXEC | POSIX_SPAWN_START_SUSPENDED` with disclaim enabled, and falls back
/// cleanly to the public path without refusal if either symbol is missing or returns an error.
pub(super) fn build_command(
    build: &PinnedBuild,
    copy: SealedCopy,
    fence: &Fence,
    budget: &ChildBudget,
    policy: ChildPolicy,
) -> io::Result<(Command, Option<File>, RunCleanup, MacSpawnPlan)> {
    let fd_limit = parent_fd_limit();
    let name = build
        .program
        .file_name()
        .unwrap_or(build.program.as_os_str());
    let unfenced = fence.proof == FenceProof::Unproven;
    let disclaim_requested = unfenced && policy.disclaims_responsibility();
    let mut disclaim_prepared = false;
    let mut start_suspended = false;
    let mut prepared_exec: Option<PreparedPosixExec> = None;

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
        if disclaim_requested {
            let flags =
                (libc::POSIX_SPAWN_SETEXEC | libc::POSIX_SPAWN_START_SUSPENDED) as libc::c_short;
            if let Some(syms) = lookup_responsible_symbols()
                && let Ok(prepared) = PreparedPosixExec::new(
                    copy.path(),
                    name,
                    &build.args,
                    &[],
                    flags,
                    Some(syms.set_disclaim),
                )
            {
                disclaim_prepared = true;
                start_suspended = true;
                prepared_exec = Some(prepared);
            }
        }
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
        .stderr(fence.errors())
        .process_group(0);
    let desc_limit = fence.readable.as_ref().map(|_| budget.descriptors);
    #[allow(unsafe_code)]
    // SAFETY: `enter_child` calls only async-signal-safe POSIX functions (`fcntl`, `setrlimit`),
    // and `PreparedPosixExec::exec_in_child` invokes `posix_spawn(SETEXEC)` on pre-allocated data.
    unsafe {
        command.pre_exec(move || {
            enter_child(fd_limit, desc_limit)?;
            if let Some(ref prepared) = prepared_exec {
                // On success `POSIX_SPAWN_SETEXEC` replaces the process image and never returns.
                // On error, fall through to `Command::spawn`'s normal `execvp` so an unavailable
                // or rejected spawnattr never refuses an unfenced run.
                let _ = prepared.exec_in_child();
            }
            Ok(())
        });
    }
    let plan = MacSpawnPlan {
        unfenced,
        disclaim_requested,
        disclaim_prepared,
        start_suspended,
    };
    Ok((command, None, RunCleanup(Some(copy)), plan))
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
/// `proc_listpgrppids` walks, optionally ADDING responsible-process sweeps at kill/teardown time
/// when `responsible_root` was disclaimed and verified, guarding every signal through
/// [`KillBoundary`] and [`SafeKillTarget`].
struct MacDescendantTracker {
    root_pid: i32,
    root_start: ProcStartTime,
    my_euid: libc::uid_t,
    responsible_root: Option<i32>,
    state: Mutex<DescendantState>,
    stop: AtomicBool,
    torn_down: AtomicBool,
    wake_wr: Mutex<Option<OwnedFd>>,
    watcher: Mutex<Option<std::thread::JoinHandle<()>>>,
}

impl MacDescendantTracker {
    fn start(child_pid: u32, responsible_root: Option<i32>) -> Arc<Self> {
        let root_pid = child_pid as i32;
        #[allow(unsafe_code)]
        // SAFETY: POSIX `getpid` and `geteuid` take no pointers.
        let (self_pid, my_euid) = unsafe { (libc::getpid(), libc::geteuid()) };
        let root_info = query_proc_macos(root_pid);
        let root_start = root_info
            .map(|info| info.start)
            .unwrap_or(ProcStartTime::ZERO);
        let run_start = root_info
            .or_else(|| query_proc_macos(self_pid))
            .map(|info| info.start)
            .unwrap_or(ProcStartTime::ZERO);
        let boundary = KillBoundary::current_with_start(run_start);
        let mut initial_state = DescendantState::new(boundary);
        if let Some(info) = root_info {
            let _ = initial_state.observe(info);
        }
        let _ = macos_walk_descendants(&[root_pid], &mut initial_state);
        let initial_pids = initial_state.tracked_pids();

        let (wake_rd, wake_wr) = match make_host_death_pipe() {
            Ok((rd, wr)) => (Some(rd), Some(wr)),
            Err(_) => (None, None),
        };

        // Synchronously open `kqueue` and attach `EVFILT_PROC` to `root_pid` (and initial children)
        // BEFORE releasing any suspended guest so zero fork events precede root attachment.
        #[allow(unsafe_code)]
        // SAFETY: `kqueue(2)` takes no pointers.
        let kq_raw = unsafe { libc::kqueue() };
        let mut attached = BTreeSet::new();
        let pre_kq = if kq_raw >= 0 {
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
            register_kqueue_proc(kq.as_raw_fd(), root_pid, &mut attached);
            for pid in initial_pids {
                register_kqueue_proc(kq.as_raw_fd(), pid, &mut attached);
            }
            Some(kq)
        } else {
            None
        };

        let tracker = Arc::new(Self {
            root_pid,
            root_start,
            my_euid,
            responsible_root: responsible_root.filter(|&p| p == root_pid && p > 1),
            state: Mutex::new(initial_state),
            stop: AtomicBool::new(false),
            torn_down: AtomicBool::new(false),
            wake_wr: Mutex::new(wake_wr),
            watcher: Mutex::new(None),
        });
        let watcher_ref = Arc::clone(&tracker);
        if let Ok(handle) = std::thread::Builder::new()
            .name("macos descendant tracker".into())
            .spawn(move || watcher_ref.run_loop(pre_kq, wake_rd, attached))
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

    fn run_loop(&self, kq: Option<OwnedFd>, wake_rd: Option<OwnedFd>, mut attached: BTreeSet<i32>) {
        let Some(kq) = kq else {
            self.run_poll_fallback();
            return;
        };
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

    /// ADDS live processes whose macOS responsible PID equals `self.responsible_root` into `state`
    /// ONLY while `root_pid` is still alive with its original start time (never replacing today's
    /// public tracker and never matching a recycled PID).
    fn scan_responsible_locked(&self, state: &mut DescendantState) {
        let Some(resp_root) = self.responsible_root else {
            return;
        };
        let root_still_ours = query_proc_macos(resp_root)
            .is_some_and(|info| !info.zombie && info.start == self.root_start);
        if !root_still_ours {
            return;
        }
        let extra = scan_responsible(Some(resp_root), state, self.my_euid);
        if !extra.is_empty() {
            let _ = macos_walk_descendants(&extra, state);
        }
    }

    fn is_root_target(&self, target: SafeKillTarget) -> bool {
        let arg = target.raw_kill_arg();
        arg == self.root_pid as libc::pid_t || arg == -(self.root_pid as libc::pid_t)
    }

    fn scan_and_signal(&self, sig: libc::c_int) -> usize {
        let include_responsible = sig != libc::SIGSTOP && sig != libc::SIGCONT;
        let targets = {
            let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            let _ = macos_walk_descendants(&[], &mut state);
            if include_responsible {
                self.scan_responsible_locked(&mut state);
            }
            state.plan_targets(query_proc_macos, macos_query_pgrp_members)
        };
        let count = targets.len();
        // Signal non-root descendants first so `root_pid` stays alive during responsible-PID discovery.
        let mut root_targets = Vec::new();
        for target in targets {
            if self.is_root_target(target) {
                root_targets.push(target);
            } else {
                send_safe_target(target, sig);
            }
        }
        for target in root_targets {
            send_safe_target(target, sig);
        }
        count
    }

    /// Sweeps and kills surviving non-root descendants BEFORE `root_pid` is allowed to exit
    /// (called from `ChildLease::reap` while `root_pid` is still alive, before Darwin reassigns
    /// any detached daemon's responsible PID to itself on guest exit).
    fn sweep_descendants_before_exit(&self) {
        if self.responsible_root.is_none() {
            return;
        }
        let deadline = Instant::now() + Duration::from_millis(250);
        loop {
            let targets: Vec<SafeKillTarget> = {
                let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
                let _ = macos_walk_descendants(&[], &mut state);
                self.scan_responsible_locked(&mut state);
                state
                    .plan_targets(query_proc_macos, macos_query_pgrp_members)
                    .into_iter()
                    .filter(|target| !self.is_root_target(*target))
                    .collect()
            };
            if targets.is_empty() {
                return;
            }
            for target in targets {
                send_safe_target(target, libc::SIGKILL);
            }
            if Instant::now() >= deadline {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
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

pub(super) fn sweep_before_exit(handle: &ProcessHandle) {
    handle.tracker.sweep_descendants_before_exit();
}

/// Attaches descendant tracking to `child_pid` (synchronously attaching `kqueue` before releasing
/// any start-hold suspension) and verifies whether opt-in responsibility disclaim succeeded.
pub(super) fn attach_guest(
    child_pid: u32,
    held: bool,
    plan: MacSpawnPlan,
) -> (Option<(u32, ProcessHandle)>, Option<UnfencedTracking>) {
    let pid_i32 = child_pid as i32;
    let disclaimed_ok = plan.disclaim_requested
        && plan.disclaim_prepared
        && query_responsible_pid(pid_i32) == Some(pid_i32);
    let responsible_root = disclaimed_ok.then_some(pid_i32);
    let tracking = if plan.unfenced {
        Some(if !plan.disclaim_requested {
            UnfencedTracking::Public
        } else if disclaimed_ok {
            UnfencedTracking::PublicAndResponsible
        } else {
            UnfencedTracking::PublicFallbackUnavailable
        })
    } else {
        None
    };

    let attached = if held {
        let tracker = MacDescendantTracker::start(child_pid, responsible_root);
        Some((
            child_pid,
            ProcessHandle {
                root_pid: child_pid,
                tracker,
            },
        ))
    } else {
        None
    };

    if plan.start_suspended && pid_i32 > 1 {
        #[allow(unsafe_code)]
        // SAFETY: `child_pid` was just spawned suspended by us and is still unreaped.
        unsafe {
            let _ = libc::kill(pid_i32 as libc::pid_t, libc::SIGCONT);
        }
    }

    (attached, tracking)
}

/// On macOS `sandbox-exec` execs the guest in-place in `child_pid`; attach descendant tracking
/// immediately before the guest receives its first step.
pub(super) fn find_guest(child_pid: u32) -> Option<(u32, ProcessHandle)> {
    let tracker = MacDescendantTracker::start(child_pid, None);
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

#[cfg(test)]
mod responsible {
    use super::*;
    use crate::child::{
        ChildBudget, ChildPolicy, ChildSpec, FenceRecord, SEATBELT_RUN_FENCE, Supervisor,
    };
    use crate::sandbox_run::{ShellReceipt, program_receipt_json, shell_receipt_json};
    use core_base::fingerprint::{Id, Purpose};
    use core_base::register::Name;
    use core_pack_api::ContentHash;
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::process::ExitStatusExt;

    fn test_budget() -> ChildBudget {
        ChildBudget {
            step: Duration::from_secs(10),
            answer_bytes: 1 << 16,
            frame_bytes: 4096,
            memory_bytes: 2 << 30,
            processes: 32,
            descriptors: 128,
            setting: Name::new("test.macos.responsible.budget"),
        }
    }

    fn compile_c_helper(dir: &Path, name: &str, src: &str) -> PathBuf {
        let c_path = dir.join(format!("{name}.c"));
        let bin_path = dir.join(name);
        std::fs::write(&c_path, src).expect("write helper C source");
        let out = Command::new("/usr/bin/cc")
            .args(["-O2"])
            .arg(&c_path)
            .arg("-o")
            .arg(&bin_path)
            .output()
            .expect("invoke cc");
        assert!(
            out.status.success(),
            "cc failed for {name}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        std::fs::set_permissions(&bin_path, std::fs::Permissions::from_mode(0o700))
            .expect("chmod helper");
        bin_path
    }

    /// Minimal framed guest binary speaking `ChildLease`'s 5-byte frame + 16-byte tag protocol.
    /// Supports commands:
    /// - `info`: replies `<pid> <resp_pid> <rlim_cur> <rlim_max>`
    /// - `double_fork <pidfile>`: double-forks + `setsid` + `env -i /bin/sleep 30`, writes daemon
    ///   PID to `<pidfile>`, waits for intermediate child, replies `<daemon_pid>`
    /// - `self_disclaim <pidfile>`: forks a child that spawns a grandchild via `posix_spawn` with
    ///   `responsibility_spawnattrs_setdisclaim(&attr, 1)`, writes `<grandchild_pid> <resp_pid>`
    ///   to `<pidfile>`, and replies `<grandchild_pid> <resp_pid>`
    fn compile_framed_guest(dir: &Path) -> PathBuf {
        let src = r#"
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <signal.h>
#include <spawn.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/resource.h>
#include <sys/wait.h>
#include <unistd.h>

typedef int (*setdisclaim_fn)(posix_spawnattr_t *attrs, int disclaim);
typedef pid_t (*getresp_fn)(pid_t pid);

static int read_exact(int fd, void *buf, size_t len) {
    unsigned char *p = (unsigned char *)buf;
    size_t got = 0;
    while (got < len) {
        ssize_t n = read(fd, p + got, len - got);
        if (n <= 0) return -1;
        got += (size_t)n;
    }
    return 0;
}

static int write_exact(int fd, const void *buf, size_t len) {
    const unsigned char *p = (const unsigned char *)buf;
    size_t sent = 0;
    while (sent < len) {
        ssize_t n = write(fd, p + sent, len - sent);
        if (n <= 0) return -1;
        sent += (size_t)n;
    }
    return 0;
}

static void send_reply(const unsigned char tag[16], const char *body) {
    size_t blen = strlen(body);
    uint32_t total = (uint32_t)(16 + blen);
    unsigned char hdr[5];
    hdr[0] = (unsigned char)(total & 0xff);
    hdr[1] = (unsigned char)((total >> 8) & 0xff);
    hdr[2] = (unsigned char)((total >> 16) & 0xff);
    hdr[3] = (unsigned char)((total >> 24) & 0xff);
    hdr[4] = 0;
    (void)write_exact(1, hdr, 5);
    (void)write_exact(1, tag, 16);
    if (blen > 0) (void)write_exact(1, body, blen);
}

int main(void) {
    unsigned char hdr[5];
    if (read_exact(0, hdr, 5) != 0) return 1;
    uint32_t len = (uint32_t)hdr[0] | ((uint32_t)hdr[1] << 8)
        | ((uint32_t)hdr[2] << 16) | ((uint32_t)hdr[3] << 24);
    if (len < 16 || len > 4096) return 1;
    unsigned char buf[4097];
    if (read_exact(0, buf, len) != 0) return 1;
    buf[len] = 0;
    const unsigned char *tag = buf;
    const char *cmd = (const char *)(buf + 16);

    char reply[256] = "ok";
    if (strcmp(cmd, "info") == 0) {
        struct rlimit rl = {1, 1};
        (void)getrlimit(RLIMIT_CORE, &rl);
        getresp_fn getresp = (getresp_fn)dlsym(
            RTLD_DEFAULT,
            "responsibility_get_pid_responsible_for_pid"
        );
        pid_t resp = getresp ? getresp(getpid()) : -1;
        snprintf(
            reply,
            sizeof(reply),
            "%d %d %llu %llu",
            (int)getpid(),
            (int)resp,
            (unsigned long long)rl.rlim_cur,
            (unsigned long long)rl.rlim_max
        );
    } else if (strncmp(cmd, "double_fork ", 12) == 0) {
        const char *pidfile = cmd + 12;
        int pfd[2];
        if (pipe(pfd) != 0) return 2;
        pid_t c1 = fork();
        if (c1 == 0) {
            close(pfd[0]);
            (void)setsid();
            pid_t c2 = fork();
            if (c2 == 0) {
                close(pfd[1]);
                int devnull = open("/dev/null", O_RDWR);
                if (devnull >= 0) {
                    dup2(devnull, 0);
                    dup2(devnull, 1);
                    dup2(devnull, 2);
                    if (devnull > 2) close(devnull);
                }
                char *argv[] = {"sleep", "30", NULL};
                char *envp[] = {NULL};
                execve("/bin/sleep", argv, envp);
                _exit(127);
            }
            if (c2 > 0) {
                int df = open(pidfile, O_WRONLY | O_CREAT | O_TRUNC, 0600);
                if (df >= 0) {
                    char tmp[32];
                    int n = snprintf(tmp, sizeof(tmp), "%d\n", (int)c2);
                    (void)write(df, tmp, (size_t)n);
                    close(df);
                }
                (void)write(pfd[1], &c2, sizeof(c2));
            }
            close(pfd[1]);
            _exit(0);
        }
        close(pfd[1]);
        pid_t dpid = -1;
        (void)read(pfd[0], &dpid, sizeof(dpid));
        close(pfd[0]);
        if (c1 > 0) (void)waitpid(c1, NULL, 0);
        snprintf(reply, sizeof(reply), "%d", (int)dpid);
    } else if (strncmp(cmd, "self_disclaim ", 14) == 0) {
        const char *pidfile = cmd + 14;
        int pfd[2];
        if (pipe(pfd) != 0) return 3;
        pid_t child = fork();
        if (child == 0) {
            close(pfd[0]);
            setdisclaim_fn setdisclaim = (setdisclaim_fn)dlsym(
                RTLD_DEFAULT,
                "responsibility_spawnattrs_setdisclaim"
            );
            getresp_fn getresp = (getresp_fn)dlsym(
                RTLD_DEFAULT,
                "responsibility_get_pid_responsible_for_pid"
            );
            posix_spawnattr_t attr;
            posix_spawnattr_init(&attr);
            if (setdisclaim) (void)setdisclaim(&attr, 1);
            posix_spawnattr_setflags(&attr, POSIX_SPAWN_SETPGROUP);
            posix_spawnattr_setpgroup(&attr, 0);
            posix_spawn_file_actions_t fa;
            posix_spawn_file_actions_init(&fa);
            posix_spawn_file_actions_addopen(&fa, 0, "/dev/null", O_RDONLY, 0);
            posix_spawn_file_actions_addopen(&fa, 1, "/dev/null", O_WRONLY, 0);
            posix_spawn_file_actions_addopen(&fa, 2, "/dev/null", O_WRONLY, 0);
            char *argv[] = {"sleep", "30", NULL};
            char *envp[] = {NULL};
            pid_t gc = -1;
            int rc = posix_spawn(&gc, "/bin/sleep", &fa, &attr, argv, envp);
            posix_spawn_file_actions_destroy(&fa);
            posix_spawnattr_destroy(&attr);
            pid_t gc_resp = (rc == 0 && gc > 0 && getresp) ? getresp(gc) : -1;
            pid_t pair[2] = { gc, gc_resp };
            int df = open(pidfile, O_WRONLY | O_CREAT | O_TRUNC, 0600);
            if (df >= 0) {
                char tmp[64];
                int n = snprintf(tmp, sizeof(tmp), "%d %d\n", (int)gc, (int)gc_resp);
                (void)write(df, tmp, (size_t)n);
                close(df);
            }
            (void)write(pfd[1], pair, sizeof(pair));
            close(pfd[1]);
            sleep(30);
            _exit(0);
        }
        close(pfd[1]);
        pid_t pair[2] = {-1, -1};
        (void)read(pfd[0], pair, sizeof(pair));
        close(pfd[0]);
        snprintf(reply, sizeof(reply), "%d %d", (int)pair[0], (int)pair[1]);
    }

    send_reply(tag, reply);
    unsigned char drain;
    while (read(0, &drain, 1) > 0) {}
    return 0;
}
"#;
        compile_c_helper(dir, "framed_guest", src)
    }

    fn pid_alive(pid: i32) -> bool {
        if pid <= 1 {
            return false;
        }
        #[allow(unsafe_code)]
        unsafe {
            libc::kill(pid as libc::pid_t, 0) == 0
        }
    }

    fn wait_pid_dead(pid: i32, limit: Duration) -> bool {
        let deadline = Instant::now() + limit;
        while Instant::now() < deadline {
            if !pid_alive(pid) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        !pid_alive(pid)
    }

    fn unproven_fence(tmp: &Path, build: &PinnedBuild) -> Fence {
        let missing_exec = tmp.join("missing-sandbox-exec");
        let ws = tmp.join("ws");
        std::fs::create_dir_all(&ws).expect("create ws");
        let fence = Fence::seatbelt_run_with_sandbox_exec_or_unproven(
            &missing_exec,
            build,
            vec![PathBuf::from("/usr"), PathBuf::from("/bin")],
            ws,
        );
        assert!(!fence.is_proved(), "fence must be unproven");
        fence
    }

    /// An unrelated `/bin/sleep 60`, killed and reaped on drop, also when an assertion panics.
    struct UnrelatedSleep(std::process::Child);

    impl UnrelatedSleep {
        fn spawn() -> Self {
            Self(
                Command::new("/bin/sleep")
                    .arg("60")
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                    .expect("spawn unrelated sibling"),
            )
        }

        fn pid(&self) -> i32 {
            self.0.id() as i32
        }

        /// `Some` once the process has ended, also while it is still an unreaped zombie.
        fn try_wait(&mut self) -> std::io::Result<Option<std::process::ExitStatus>> {
            self.0.try_wait()
        }
    }

    impl Drop for UnrelatedSleep {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    /// 12 busy CPU spinner threads, told to stop and joined on drop, also when an assertion panics.
    struct BusySpinners {
        stop_spin: Arc<AtomicBool>,
        spinners: Vec<std::thread::JoinHandle<()>>,
    }

    impl BusySpinners {
        fn start() -> Self {
            let mut busy = Self {
                stop_spin: Arc::new(AtomicBool::new(false)),
                spinners: Vec::new(),
            };
            for _ in 0..12 {
                let stop = Arc::clone(&busy.stop_spin);
                busy.spinners.push(std::thread::spawn(move || {
                    let mut x: u64 = 1;
                    while !stop.load(Ordering::Relaxed) {
                        for _ in 0..10_000 {
                            x = x.wrapping_mul(6364136223846793005).wrapping_add(1);
                        }
                        std::hint::black_box(x);
                    }
                }));
            }
            busy
        }
    }

    impl Drop for BusySpinners {
        fn drop(&mut self) {
            self.stop_spin.store(true, Ordering::SeqCst);
            for spinner in self.spinners.drain(..) {
                let _ = spinner.join();
            }
        }
    }

    /// (a) Setting OFF: spawn works as today with public calls only, `RLIMIT_CORE = 0`,
    /// guest is NOT disclaimed to itself, and record names `public`.
    #[test]
    fn point_a_setting_off_uses_public_tracker_and_records_public() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let guest_bin = compile_framed_guest(tmp.path());
        let bytes = std::fs::read(&guest_bin).expect("read guest");
        let build = PinnedBuild {
            hash: ContentHash::of(&bytes),
            program: guest_bin,
            args: Vec::new(),
        };
        let fence = unproven_fence(tmp.path(), &build);
        let sup = Supervisor::new(vec![build.clone()], vec![fence]);
        let mut lease = sup
            .start(&ChildSpec {
                policy: ChildPolicy::Guest,
                build: build.hash,
                fence: SEATBELT_RUN_FENCE,
                grant: Id::of(Purpose::new("test.macos.resp.a"), &[b"off"]),
                budget: test_budget(),
            })
            .expect("unfenced start with Setting OFF");
        assert!(lease.fence_record().is_unproven());
        assert_eq!(
            lease.fence_record().tracking(),
            Some(UnfencedTracking::Public)
        );

        let reply = String::from_utf8(lease.step(b"info").expect("step info")).expect("utf8");
        let parts: Vec<i64> = reply
            .split_whitespace()
            .map(|s| s.parse::<i64>().expect("parse int"))
            .collect();
        assert_eq!(parts.len(), 4, "reply={reply}");
        let (child_pid, child_resp, rlim_cur, rlim_max) = (parts[0], parts[1], parts[2], parts[3]);
        assert_eq!((rlim_cur, rlim_max), (0, 0), "RLIMIT_CORE must remain 0");
        assert_ne!(
            child_resp, child_pid,
            "Setting OFF must NOT disclaim guest responsibility (got resp={child_resp} pid={child_pid})"
        );
        let status = lease.reap().expect("reap");
        assert!(status.success(), "status={status:?}");
    }

    /// (b) Setting ON (compact regression for `done.sh`): under 12 busy CPU spinners, double-fork
    /// + `setsid` + `env -i` daemons have 0 leftovers; idle run has 0 leftovers; unrelated sibling
    /// process is NEVER killed.
    #[test]
    fn point_b_setting_on_disclaims_kills_double_fork_env_i_daemons_and_spares_unrelated() {
        let _real_symbols = lock_real_responsible_symbols();
        let tmp = tempfile::tempdir().expect("tempdir");
        let guest_bin = compile_framed_guest(tmp.path());
        let bytes = std::fs::read(&guest_bin).expect("read guest");
        let build = PinnedBuild {
            hash: ContentHash::of(&bytes),
            program: guest_bin,
            args: Vec::new(),
        };

        let mut unrelated = UnrelatedSleep::spawn();
        let unrelated_pid = unrelated.pid();

        // Verify idle case (0 leftovers) + RLIMIT_CORE=0 + disclaimed responsible PID.
        {
            let fence = unproven_fence(tmp.path(), &build);
            let sup = Supervisor::new(vec![build.clone()], vec![fence]);
            let mut lease = sup
                .start(&ChildSpec {
                    policy: ChildPolicy::GuestDisclaimed,
                    build: build.hash,
                    fence: SEATBELT_RUN_FENCE,
                    grant: Id::of(Purpose::new("test.macos.resp.b"), &[b"info"]),
                    budget: test_budget(),
                })
                .expect("start disclaimed info");
            assert_eq!(
                lease.fence_record().tracking(),
                Some(UnfencedTracking::PublicAndResponsible)
            );
            let reply = String::from_utf8(lease.step(b"info").expect("step info")).expect("utf8");
            let parts: Vec<i64> = reply
                .split_whitespace()
                .map(|s| s.parse::<i64>().expect("parse int"))
                .collect();
            assert_eq!(
                parts[0], parts[1],
                "disclaimed guest must be its own responsible PID"
            );
            assert_eq!((parts[2], parts[3]), (0, 0), "RLIMIT_CORE must remain 0");
            assert!(lease.reap().expect("reap").success());
        }

        // 12 busy CPU spinner threads to load the Mac's cores during 12 double-fork trials.
        let spinners = BusySpinners::start();

        let mut leftovers = 0usize;
        for trial in 0..12u32 {
            let pidfile = tmp.path().join(format!("daemon-{trial}.pid"));
            let fence = unproven_fence(tmp.path(), &build);
            let sup = Supervisor::new(vec![build.clone()], vec![fence]);
            let mut lease = sup
                .start(&ChildSpec {
                    policy: ChildPolicy::GuestDisclaimed,
                    build: build.hash,
                    fence: SEATBELT_RUN_FENCE,
                    grant: Id::of(Purpose::new("test.macos.resp.b"), &[&trial.to_le_bytes()]),
                    budget: test_budget(),
                })
                .expect("start disclaimed under load");
            assert_eq!(
                lease.fence_record().tracking(),
                Some(UnfencedTracking::PublicAndResponsible)
            );
            let cmd = format!("double_fork {}", pidfile.display());
            let reply = String::from_utf8(lease.step(cmd.as_bytes()).expect("step double_fork"))
                .expect("utf8");
            let daemon_pid: i32 = reply.trim().parse().expect("daemon pid");
            assert!(daemon_pid > 1, "daemon must have spawned: {daemon_pid}");
            let _ = lease.reap();
            if !wait_pid_dead(daemon_pid, Duration::from_millis(500)) {
                leftovers += 1;
                #[allow(unsafe_code)]
                unsafe {
                    let _ = libc::kill(daemon_pid as libc::pid_t, libc::SIGKILL);
                }
            }
        }

        drop(spinners);

        // A killed sibling is a zombie until it is reaped, and `pid_alive` still finds a zombie.
        assert!(
            unrelated.try_wait().expect("try_wait unrelated").is_none(),
            "unrelated sibling process must NOT have exited or been killed"
        );
        assert!(
            pid_alive(unrelated_pid),
            "unrelated sibling process must NEVER be killed"
        );
        drop(unrelated);
        assert_eq!(
            leftovers, 0,
            "0 double-fork setsid env-i daemons may outlive disclaimed runs"
        );
    }

    /// (c) Setting ON with a planted non-existent symbol name: unfenced run starts and ends with
    /// NO refusal, and its record states `public_fallback_unavailable`.
    #[test]
    fn point_c_setting_on_missing_symbol_falls_back_without_refusal() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let guest_bin = compile_framed_guest(tmp.path());
        let bytes = std::fs::read(&guest_bin).expect("read guest");
        let build = PinnedBuild {
            hash: ContentHash::of(&bytes),
            program: guest_bin,
            args: Vec::new(),
        };
        let fence = unproven_fence(tmp.path(), &build);
        let sup = Supervisor::new(vec![build.clone()], vec![fence]);
        let _override = SymbolOverrideGuard::install(
            c"oneiron_nonexistent_responsibility_setdisclaim",
            c"oneiron_nonexistent_responsibility_get_pid",
        );
        let mut lease = sup
            .start(&ChildSpec {
                policy: ChildPolicy::GuestDisclaimed,
                build: build.hash,
                fence: SEATBELT_RUN_FENCE,
                grant: Id::of(Purpose::new("test.macos.resp.c"), &[b"missing"]),
                budget: test_budget(),
            })
            .expect("missing responsibility symbol must NOT refuse unfenced start");
        assert!(lease.fence_record().is_unproven());
        assert_eq!(
            lease.fence_record().tracking(),
            Some(UnfencedTracking::PublicFallbackUnavailable)
        );
        let reply = String::from_utf8(lease.step(b"info").expect("step info")).expect("utf8");
        assert!(!reply.is_empty());
        assert!(lease.reap().expect("reap").success());
    }

    /// (d) Setting ON, child that disclaims itself: a guest whose child calls
    /// `responsibility_spawnattrs_setdisclaim` on a grandchild (leaving the guest's responsible
    /// chain) is STILL followed and killed by today's public tracker, with 0 leftovers.
    #[test]
    fn point_d_setting_on_self_disclaiming_grandchild_killed_by_public_tracker() {
        let _real_symbols = lock_real_responsible_symbols();
        let tmp = tempfile::tempdir().expect("tempdir");
        let guest_bin = compile_framed_guest(tmp.path());
        let bytes = std::fs::read(&guest_bin).expect("read guest");
        let build = PinnedBuild {
            hash: ContentHash::of(&bytes),
            program: guest_bin,
            args: Vec::new(),
        };
        let pidfile = tmp.path().join("self_disclaim.pid");
        let fence = unproven_fence(tmp.path(), &build);
        let sup = Supervisor::new(vec![build.clone()], vec![fence]);
        let mut lease = sup
            .start(&ChildSpec {
                policy: ChildPolicy::GuestDisclaimed,
                build: build.hash,
                fence: SEATBELT_RUN_FENCE,
                grant: Id::of(Purpose::new("test.macos.resp.d"), &[b"self-disclaim"]),
                budget: test_budget(),
            })
            .expect("start disclaimed guest");
        let guest_pid = lease.guest_id().expect("guest pid") as i32;
        assert_eq!(
            lease.fence_record().tracking(),
            Some(UnfencedTracking::PublicAndResponsible)
        );

        let cmd = format!("self_disclaim {}", pidfile.display());
        let reply = String::from_utf8(lease.step(cmd.as_bytes()).expect("step self_disclaim"))
            .expect("utf8");
        let parts: Vec<i32> = reply
            .split_whitespace()
            .map(|s| s.parse::<i32>().expect("parse pid"))
            .collect();
        assert_eq!(parts.len(), 2, "reply={reply}");
        let (grandchild_pid, grandchild_resp) = (parts[0], parts[1]);
        assert!(grandchild_pid > 1, "grandchild spawned: {grandchild_pid}");
        assert_eq!(
            grandchild_resp, grandchild_pid,
            "grandchild must have disclaimed responsibility to itself"
        );
        assert_ne!(
            grandchild_resp, guest_pid,
            "grandchild must have left the guest's responsible chain"
        );
        std::thread::sleep(Duration::from_millis(50));
        assert!(
            pid_alive(grandchild_pid),
            "grandchild alive before teardown"
        );

        lease.cancel();
        let dead = wait_pid_dead(grandchild_pid, Duration::from_millis(500));
        if !dead {
            #[allow(unsafe_code)]
            unsafe {
                let _ = libc::kill(grandchild_pid as libc::pid_t, libc::SIGKILL);
            }
        }
        assert!(
            dead,
            "self-disclaiming grandchild (pid {grandchild_pid}) must be killed by public tracker"
        );
    }

    /// (e) Run record invariance: fenced JSON record is byte-for-byte identical to today (no new
    /// keys), while unfenced JSON records carry all 3 tracking means.
    #[test]
    fn point_e_run_record_invariance_on_macos() {
        let proved = FenceRecord::proved(SEATBELT_RUN_FENCE);
        let proved_shell = ShellReceipt {
            fence: SEATBELT_RUN_FENCE,
            exit: Some(0),
            signal: None,
            last: "ok".into(),
            out: vec!["ok".into()],
            err: Vec::new(),
            admitted: String::new(),
            carried: String::new(),
            fence_record: proved.clone(),
        };
        let fenced_json = shell_receipt_json(&proved_shell, "echo ok").to_string();
        let expected_fenced = serde_json::json!({
            "fence": SEATBELT_RUN_FENCE.as_str(),
            "fence_proved": true,
            "admitted": "",
            "carried": "",
            "command": "echo ok",
            "exit": 0,
            "last": "ok",
            "out": ["ok"],
            "err": [],
        })
        .to_string();
        assert_eq!(fenced_json, expected_fenced);

        let prog_inner = serde_json::json!({"exit": 0, "last": "ok"});
        let fenced_prog =
            program_receipt_json(&SEATBELT_RUN_FENCE, &proved, "run.sh", &prog_inner).to_string();
        let expected_prog = serde_json::json!({
            "fence": SEATBELT_RUN_FENCE.as_str(),
            "fence_proved": true,
            "command": "run.sh",
            "exit": 0,
            "last": "ok",
        })
        .to_string();
        assert_eq!(fenced_prog, expected_prog);

        for (tracking, expected) in [
            (UnfencedTracking::Public, "public"),
            (
                UnfencedTracking::PublicAndResponsible,
                "public_and_responsible",
            ),
            (
                UnfencedTracking::PublicFallbackUnavailable,
                "public_fallback_unavailable",
            ),
        ] {
            let rec = FenceRecord::unproven_with_tracking(
                SEATBELT_RUN_FENCE,
                "seatbelt unproved",
                tracking,
            );
            let shell = ShellReceipt {
                fence_record: rec.clone(),
                ..proved_shell.clone()
            };
            let s_val = shell_receipt_json(&shell, "echo ok");
            assert_eq!(s_val["fence_proved"], false);
            assert_eq!(s_val["tracking"], expected);
            let p_val = program_receipt_json(&SEATBELT_RUN_FENCE, &rec, "run.sh", &prog_inner);
            assert_eq!(p_val["fence_proved"], false);
            assert_eq!(p_val["tracking"], expected);
        }
    }

    /// A planted override keeps the tests that expect the real symbols out for as long as it
    /// lives, and is cleared before the first of them gets in.
    #[test]
    fn symbol_override_keeps_real_symbol_tests_out_until_it_is_cleared() {
        let planted = SymbolOverrideGuard::install(
            c"oneiron_nonexistent_responsibility_setdisclaim",
            c"oneiron_nonexistent_responsibility_get_pid",
        );
        assert!(lookup_responsible_symbols().is_none());
        assert!(
            matches!(
                TEST_SYMBOL_LOCK.try_read(),
                Err(std::sync::TryLockError::WouldBlock)
            ),
            "a planted override must hold the lock for its entire lifetime"
        );
        let real_symbol_test = std::thread::spawn(|| {
            let _real_symbols = lock_real_responsible_symbols();
            lookup_responsible_symbols().is_some()
        });
        drop(planted);
        assert!(
            real_symbol_test.join().expect("join real-symbol test"),
            "the override must be cleared before its lock is released"
        );
    }

    /// `try_wait` shows a sibling killed from outside before its drop, which `point_b` relies on.
    #[test]
    fn unrelated_sleep_try_wait_detects_killed_zombie() {
        let mut unrelated = UnrelatedSleep::spawn();
        assert!(
            unrelated.try_wait().expect("try_wait running").is_none(),
            "a running sibling must have no exit status"
        );
        #[allow(unsafe_code)]
        // SAFETY: `kill` takes no pointers; the pid is our own child, not reaped yet.
        let sent = unsafe { libc::kill(unrelated.pid() as libc::pid_t, libc::SIGKILL) };
        assert_eq!(sent, 0, "SIGKILL must reach the sibling");

        let deadline = Instant::now() + Duration::from_secs(10);
        let mut status = unrelated.try_wait().expect("try_wait killed");
        while status.is_none() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
            status = unrelated.try_wait().expect("try_wait killed");
        }
        let status = status.expect("try_wait must catch the killed sibling before its drop");
        assert_eq!(status.signal(), Some(libc::SIGKILL), "status={status:?}");
    }

    /// An assertion that fails while the unrelated process and the spinners run leaves neither.
    #[test]
    fn failed_assertion_leaves_no_unrelated_process_and_no_spinner() {
        let mut started = None;
        let failed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let unrelated = UnrelatedSleep::spawn();
            let busy = BusySpinners::start();
            started = Some((unrelated.pid(), Arc::downgrade(&busy.stop_spin)));
            assert!(!pid_alive(unrelated.pid()), "fails while both run");
        }));
        assert!(failed.is_err(), "the assertion must fail mid-test");
        let (unrelated_pid, stop_spin) = started.expect("both started");
        assert!(
            !pid_alive(unrelated_pid),
            "the unrelated process must be killed and reaped"
        );
        assert_eq!(
            stop_spin.strong_count(),
            0,
            "every spinner thread must have ended"
        );
    }
}
