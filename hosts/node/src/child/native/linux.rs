//! Linux confinement, read-only sealed memfds, peer credential verification, and framed
//! `AF_UNIX`/`SCM_RIGHTS` transport for [`super::NativeSupervisor`] and
//! [`super::NativeChildLease`].
//!
//! Reuses the existing `pub(super)` confinement primitives in `child/linux.rs` and the proved
//! [`Fence::landlock_run_admitting`] fence (`sockets: true`) without widening or weakening it.

use super::super::linux::{
    Confinement, ProcessHandle, ended_unreaped, enter, process_handle, read_sealed, sealed_copy,
    signal_group, wait_ended,
};
use super::super::{ChildBudget, FENCE_NOT_PROVED, Fence, PinnedBuild};
use core_base::register::Refusal;
use std::ffi::{CString, OsStr};
use std::fs::{DirBuilder, File, Permissions};
use std::io::{self, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt, PermissionsExt};
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[cfg(target_arch = "x86_64")]
mod numbers {
    pub const READ: usize = 0;
    pub const CLOSE: usize = 3;
    pub const SENDMSG: usize = 46;
    pub const RECVMSG: usize = 47;
    pub const GETSOCKOPT: usize = 55;
    pub const FCNTL: usize = 72;
    pub const GETEUID: usize = 107;
    pub const PPOLL: usize = 271;
    pub const MEMFD_CREATE: usize = 319;
}

#[cfg(target_arch = "aarch64")]
mod numbers {
    pub const READ: usize = 63;
    pub const CLOSE: usize = 57;
    pub const SENDMSG: usize = 211;
    pub const RECVMSG: usize = 212;
    pub const GETSOCKOPT: usize = 209;
    pub const FCNTL: usize = 25;
    pub const GETEUID: usize = 175;
    pub const PPOLL: usize = 73;
    pub const MEMFD_CREATE: usize = 279;
}

use numbers::{CLOSE, FCNTL, GETEUID, GETSOCKOPT, MEMFD_CREATE, PPOLL, READ, RECVMSG, SENDMSG};

const MFD_CLOEXEC: usize = 1;
const MFD_ALLOW_SEALING: usize = 2;
const F_GETFL: usize = 3;
const F_ADD_SEALS: usize = 1033;
const F_GET_SEALS: usize = 1034;
const O_ACCMODE: usize = 3;
const O_RDONLY: usize = 0;
const F_SEAL_SEAL: usize = 1;
const F_SEAL_SHRINK: usize = 2;
const F_SEAL_GROW: usize = 4;
const F_SEAL_WRITE: usize = 8;
const ALL_SEALS: usize = F_SEAL_SEAL | F_SEAL_SHRINK | F_SEAL_GROW | F_SEAL_WRITE;

const SOL_SOCKET: i32 = 1;
const SO_PEERCRED: i32 = 17;
const SCM_RIGHTS: i32 = 1;

const MSG_CTRUNC: i32 = 0x8;
const MSG_DONTWAIT: usize = 0x40;
const MSG_NOSIGNAL: usize = 0x4000;
const MSG_CMSG_CLOEXEC: usize = 0x4000_0000;

const POLLIN: i16 = 0x1;
const POLLOUT: i16 = 0x4;
const POLLERR: i16 = 0x8;
const POLLHUP: i16 = 0x10;
const POLLRDHUP: i16 = 0x2000;

const EINTR: i32 = 4;
const EAGAIN: i32 = 11;

/// Maximum Linux `sockaddr_un.sun_path` byte length (excluding trailing NUL).
const MAX_UNIX_SOCKET_PATH_BYTES: usize = 107;
/// Slice duration for polling loops so grant revocation is observed promptly.
const POLL_SLICE: Duration = Duration::from_millis(25);

#[repr(C)]
struct IoVec {
    iov_base: *mut u8,
    iov_len: usize,
}

#[repr(C)]
struct MsgHdr {
    msg_name: *mut u8,
    msg_namelen: u32,
    msg_iov: *mut IoVec,
    msg_iovlen: usize,
    msg_control: *mut u8,
    msg_controllen: usize,
    msg_flags: i32,
}

#[repr(C)]
struct CmsgHdr {
    cmsg_len: usize,
    cmsg_level: i32,
    cmsg_type: i32,
}

#[repr(C)]
struct Ucred {
    pid: i32,
    uid: u32,
    gid: u32,
}

#[repr(C)]
struct PollFd {
    fd: i32,
    events: i16,
    revents: i16,
}

#[repr(C)]
struct Timespec {
    tv_sec: i64,
    tv_nsec: i64,
}

const _: () = assert!(
    size_of::<MsgHdr>() == 56
        && size_of::<CmsgHdr>() == 16
        && size_of::<IoVec>() == 16
        && size_of::<Ucred>() == 12
        && size_of::<PollFd>() == 8
        && size_of::<Timespec>() == 16
);

#[allow(unsafe_code)]
fn call(number: usize, args: [usize; 5]) -> io::Result<usize> {
    let result: isize;
    // SAFETY: each syscall receives integers or pointers valid for the duration of the syscall.
    #[cfg(target_arch = "x86_64")]
    unsafe {
        std::arch::asm!(
            "syscall",
            inlateout("rax") number as isize => result,
            in("rdi") args[0],
            in("rsi") args[1],
            in("rdx") args[2],
            in("r10") args[3],
            in("r8") args[4],
            lateout("rcx") _,
            lateout("r11") _,
            options(nostack)
        );
    }
    // SAFETY: as above.
    #[cfg(target_arch = "aarch64")]
    unsafe {
        std::arch::asm!(
            "svc 0",
            in("x8") number,
            inlateout("x0") args[0] as isize => result,
            in("x1") args[1],
            in("x2") args[2],
            in("x3") args[3],
            in("x4") args[4],
            options(nostack)
        );
    }
    if result < 0 {
        Err(io::Error::from_raw_os_error(-result as i32))
    } else {
        Ok(result as usize)
    }
}

pub(super) fn current_euid() -> u32 {
    call(GETEUID, [0; 5]).unwrap_or(u32::MAX as usize) as u32
}

/// A Linux memfd carrying sealed bytes, reopened strictly `O_RDONLY` via `/proc/self/fd/<fd>`
/// with the writable creator descriptor already closed.
///
/// The type guarantees no unsealed or writable creator fd can ever be handed to a child on fd 0
/// or sent over `SCM_RIGHTS`.
pub(super) struct SealedReadOnlyFd(File);

impl SealedReadOnlyFd {
    pub(super) fn from_bytes(bytes: &[u8]) -> io::Result<SealedReadOnlyFd> {
        const NAME: &[u8] = b"host-node-native-ro\0";
        let raw = call(
            MEMFD_CREATE,
            [
                NAME.as_ptr() as usize,
                MFD_CLOEXEC | MFD_ALLOW_SEALING,
                0,
                0,
                0,
            ],
        )?;
        #[allow(unsafe_code)]
        // SAFETY: `raw` is a fresh descriptor owned exclusively here.
        let mut creator = File::from(unsafe { OwnedFd::from_raw_fd(raw as RawFd) });
        creator.write_all(bytes)?;
        call(
            FCNTL,
            [creator.as_raw_fd() as usize, F_ADD_SEALS, ALL_SEALS, 0, 0],
        )?;
        let proc_path = format!("/proc/self/fd/{}", creator.as_raw_fd());
        let ro = File::options().read(true).write(false).open(proc_path)?;
        drop(creator);

        let flags = call(FCNTL, [ro.as_raw_fd() as usize, F_GETFL, 0, 0, 0])?;
        if (flags & O_ACCMODE) != O_RDONLY {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "reopened sealed memfd is not O_RDONLY",
            ));
        }
        let seals = call(FCNTL, [ro.as_raw_fd() as usize, F_GET_SEALS, 0, 0, 0])?;
        if (seals & ALL_SEALS) != ALL_SEALS {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "reopened sealed memfd is missing required seals",
            ));
        }
        Ok(SealedReadOnlyFd(ro))
    }

    pub(super) fn into_stdio(self) -> Stdio {
        Stdio::from(self.0)
    }

    pub(super) fn as_raw_fd(&self) -> RawFd {
        self.0.as_raw_fd()
    }
}

pub(super) type SealedExecutable = File;

pub(super) fn seal_executable(bytes: &[u8]) -> io::Result<SealedExecutable> {
    sealed_copy(bytes)
}

pub(super) fn read_sealed_executable(copy: &mut SealedExecutable) -> io::Result<Vec<u8>> {
    read_sealed(copy)
}

pub(super) fn create_private_run_dir(root: Option<&Path>) -> io::Result<PathBuf> {
    let base = match root {
        Some(path) => {
            std::fs::create_dir_all(path)?;
            std::fs::canonicalize(path)?
        }
        None => std::fs::canonicalize("/tmp")?,
    };
    let euid = current_euid();
    for _ in 0..64 {
        let mut rand = [0u8; 6];
        getrandom::getrandom(&mut rand)
            .map_err(|why| io::Error::other(format!("random run dir name failed: {why}")))?;
        let mut name = String::with_capacity(15);
        name.push_str("nf-");
        for byte in rand {
            use std::fmt::Write as _;
            let _ = write!(&mut name, "{byte:02x}");
        }
        let candidate = base.join(name);
        match DirBuilder::new().mode(0o700).create(&candidate) {
            Ok(()) => {
                std::fs::set_permissions(&candidate, Permissions::from_mode(0o700))?;
                let canon = std::fs::canonicalize(&candidate)?;
                let meta = std::fs::symlink_metadata(&canon)?;
                if !meta.is_dir() || (meta.mode() & 0o777) != 0o700 || meta.uid() != euid {
                    let _ = std::fs::remove_dir(&canon);
                    return Err(io::Error::new(
                        io::ErrorKind::PermissionDenied,
                        "private run directory failed mode/owner verification",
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
        "could not allocate unique private run directory",
    ))
}

pub(super) fn socket_path_for(run_dir: &Path) -> io::Result<PathBuf> {
    let path = run_dir.join("neon.sock");
    if path.as_os_str().as_bytes().len() > MAX_UNIX_SOCKET_PATH_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "socket path exceeds AF_UNIX sun_path limit",
        ));
    }
    Ok(path)
}

pub(super) fn prepare_fence(
    build: &PinnedBuild,
    run_dir: &Path,
    _sandbox_exec: Option<&Path>,
) -> Result<Fence, Refusal> {
    let readable = crate::sandbox_run::readable();
    let probe = PinnedBuild {
        hash: build.hash,
        program: build.program.clone(),
        args: Vec::new(),
    };
    Fence::landlock_run_admitting(
        &probe,
        readable,
        run_dir.to_path_buf(),
        Vec::new(),
        true,
        None,
    )
    .ok_or_else(|| {
        Refusal::new(
            FENCE_NOT_PROVED,
            "Linux Landlock run fence with local sockets is not proved on this machine",
        )
    })
}

pub(super) fn build_confined_command(
    build: &PinnedBuild,
    copy: &SealedExecutable,
    fence: &Fence,
    budget: &ChildBudget,
    mode_args: &[&OsStr],
    model_fd: SealedReadOnlyFd,
) -> io::Result<(Command, Option<File>)> {
    let readable = fence
        .readable
        .as_deref()
        .ok_or_else(|| io::Error::new(io::ErrorKind::Unsupported, "unconfined fence"))?;
    let name = build
        .program
        .file_name()
        .unwrap_or(build.program.as_os_str());
    let mut c_args = Vec::with_capacity(1 + build.args.len() + mode_args.len());
    c_args.push(CString::new(name.as_bytes()).map_err(io::Error::other)?);
    for arg in &build.args {
        c_args.push(CString::new(arg.as_bytes()).map_err(io::Error::other)?);
    }
    for arg in mode_args {
        c_args.push(CString::new(arg.as_bytes()).map_err(io::Error::other)?);
    }
    let (confinement, gate) = Confinement::new(
        readable,
        &fence.writable,
        fence.wide,
        fence.sockets,
        fence.tmp.as_deref(),
        &fence.files,
        copy.as_raw_fd(),
        c_args,
        budget.memory_bytes,
        budget.processes,
        budget.descriptors,
    )?;
    let confinement = confinement.ending_with_starter();

    let mut command = Command::new(format!("/proc/self/fd/{}", copy.as_raw_fd()));
    command
        .args(&build.args)
        .args(mode_args)
        .env_clear()
        .current_dir("/")
        .stdin(model_fd.into_stdio())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .process_group(0);
    command.arg0(name);

    #[allow(unsafe_code)]
    // SAFETY: `enter` invokes only async-signal-safe raw syscalls on state prepared before fork.
    unsafe {
        command.pre_exec(move || enter(Some(&confinement)));
    }
    Ok((command, Some(gate)))
}

pub(super) type NativeProcessHandle = ProcessHandle;

pub(super) fn find_guest(child_pid: u32) -> Option<(u32, NativeProcessHandle)> {
    let record =
        std::fs::read_to_string(format!("/proc/{child_pid}/task/{child_pid}/children")).ok()?;
    let guest_pid = record.split_whitespace().next()?.parse::<u32>().ok()?;
    let handle = process_handle(guest_pid)?;
    Some((guest_pid, handle))
}

pub(super) fn kill_group(pgid: u32, sig: usize) {
    signal_group(pgid, sig);
}

pub(super) fn wait_guest_reaped(guest: &(u32, NativeProcessHandle)) {
    wait_ended(&guest.1);
    // A pidfd signals readability as soon as the guest enters EXIT_ZOMBIE, before init or a
    // subreaper finishes reaping the reparented grandchild. Wait briefly while `/proc/<pid>`
    // still reports a zombie/dead task so callers observe the child tree fully reaped.
    let stat_path = format!("/proc/{}/stat", guest.0);
    let deadline = Instant::now() + Duration::from_secs(2);
    while let Ok(stat) = std::fs::read_to_string(&stat_path) {
        let state = stat
            .rsplit_once(") ")
            .and_then(|(_, rest)| rest.bytes().next());
        if !matches!(state, Some(b'Z' | b'X' | b'x')) || Instant::now() >= deadline {
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

pub(super) fn child_ended_unreaped(pid: u32) -> bool {
    ended_unreaped(pid)
}

pub(super) fn stream_closed(fd: RawFd) -> bool {
    matches!(
        poll_once(fd, POLLIN | POLLRDHUP, Duration::ZERO),
        Ok(revents) if (revents & (POLLHUP | POLLERR | POLLRDHUP)) != 0
    )
}

fn peer_cred(stream: &UnixStream) -> io::Result<Ucred> {
    let mut cred = Ucred {
        pid: -1,
        uid: u32::MAX,
        gid: u32::MAX,
    };
    let mut len = size_of::<Ucred>() as u32;
    call(
        GETSOCKOPT,
        [
            stream.as_raw_fd() as usize,
            SOL_SOCKET as usize,
            SO_PEERCRED as usize,
            (&raw mut cred) as usize,
            (&raw mut len) as usize,
        ],
    )?;
    if len != size_of::<Ucred>() as u32 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "unexpected SO_PEERCRED payload length",
        ));
    }
    Ok(cred)
}

fn peer_in_child_namespace(peer_pid: i32, guest_pid: u32) -> bool {
    let Ok(peer_pid) = u32::try_from(peer_pid) else {
        return false;
    };
    if peer_pid == 0 {
        return false;
    }
    let Ok(self_ns) = std::fs::read_link("/proc/self/ns/pid") else {
        return false;
    };
    let Ok(guest_ns) = std::fs::read_link(format!("/proc/{guest_pid}/ns/pid")) else {
        return false;
    };
    let Ok(peer_ns) = std::fs::read_link(format!("/proc/{peer_pid}/ns/pid")) else {
        return false;
    };
    guest_ns != self_ns && peer_ns == guest_ns
}

pub(super) fn verify_socket_and_connect(
    run_dir: &Path,
    socket_path: &Path,
    guest_pid: u32,
    guest_alive: impl Fn() -> bool,
) -> Result<UnixStream, String> {
    let euid = current_euid();
    let dir_meta = std::fs::symlink_metadata(run_dir)
        .map_err(|why| format!("run directory metadata failed: {why}"))?;
    if !dir_meta.is_dir() || (dir_meta.mode() & 0o777) != 0o700 || dir_meta.uid() != euid {
        return Err("private run directory mode or owner changed".into());
    }
    let sock_meta_before = std::fs::symlink_metadata(socket_path)
        .map_err(|why| format!("socket missing or inaccessible: {why}"))?;
    if !sock_meta_before.file_type().is_socket()
        || (sock_meta_before.mode() & 0o777) != 0o600
        || sock_meta_before.uid() != euid
        || sock_meta_before.nlink() != 1
    {
        return Err("socket has wrong file type, mode, owner, or link count".into());
    }
    let before_id = (sock_meta_before.dev(), sock_meta_before.ino());
    let stream = UnixStream::connect(socket_path)
        .map_err(|why| format!("could not connect to child socket: {why}"))?;
    let sock_meta_after = std::fs::symlink_metadata(socket_path)
        .map_err(|why| format!("socket disappeared during connect: {why}"))?;
    if (sock_meta_after.dev(), sock_meta_after.ino()) != before_id {
        return Err("socket inode changed during connect".into());
    }
    let cred = peer_cred(&stream).map_err(|why| format!("SO_PEERCRED failed: {why}"))?;
    if cred.uid != euid {
        return Err(format!(
            "SO_PEERCRED uid mismatch: peer {} != host {euid}",
            cred.uid
        ));
    }
    if !peer_in_child_namespace(cred.pid, guest_pid) || !guest_alive() {
        return Err(format!(
            "SO_PEERCRED pid {} is not correlated to confined child {guest_pid}",
            cred.pid
        ));
    }
    Ok(stream)
}

fn poll_once(fd: RawFd, events: i16, timeout: Duration) -> io::Result<i16> {
    let mut pfd = PollFd {
        fd,
        events,
        revents: 0,
    };
    let ts = Timespec {
        tv_sec: i64::try_from(timeout.as_secs()).unwrap_or(i64::MAX),
        tv_nsec: i64::from(timeout.subsec_nanos()),
    };
    match call(
        PPOLL,
        [(&raw mut pfd) as usize, 1, (&raw const ts) as usize, 0, 8],
    ) {
        Ok(0) => Ok(0),
        Ok(_) => Ok(pfd.revents),
        Err(err) if err.raw_os_error() == Some(EINTR) => Ok(0),
        Err(err) => Err(err),
    }
}

#[derive(Debug)]
pub(super) enum IoError {
    Timeout,
    TooLarge,
    Eof,
    Revoked,
    ControlTruncated,
    Os(io::Error),
}

pub(super) fn check_revoked_result<T>(
    result: Result<T, IoError>,
    is_revoked: &impl Fn() -> bool,
) -> Result<T, IoError> {
    if is_revoked() {
        Err(IoError::Revoked)
    } else {
        result
    }
}

/// Whether bytes, or the end of the peer, wait on `fd` within `timeout`; nothing is read.
pub(super) fn readable_within(fd: RawFd, timeout: Duration) -> io::Result<bool> {
    poll_once(fd, POLLIN, timeout).map(|revents| revents != 0)
}

pub(super) fn read_stdout(
    fd: RawFd,
    stop_at_newline: bool,
    max_bytes: u64,
    deadline: Instant,
    is_revoked: impl Fn() -> bool,
) -> Result<Vec<u8>, IoError> {
    // Allow trailing CRLF before enforcing `max_bytes` on the stripped line.
    let hard_cap = max_bytes.saturating_add(2);
    let mut out = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        if is_revoked() {
            return Err(IoError::Revoked);
        }
        let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
            return check_revoked_result(Err(IoError::Timeout), &is_revoked);
        };
        let revents = match poll_once(fd, POLLIN, remaining.min(POLL_SLICE)) {
            Ok(revents) => revents,
            Err(err) => return check_revoked_result(Err(IoError::Os(err)), &is_revoked),
        };
        if is_revoked() {
            return Err(IoError::Revoked);
        }
        if revents == 0 {
            if Instant::now() >= deadline {
                return check_revoked_result(Err(IoError::Timeout), &is_revoked);
            }
            continue;
        }
        if revents & (POLLIN | POLLHUP | POLLERR) == 0 {
            continue;
        }
        let to_read = if stop_at_newline { 1 } else { chunk.len() };
        match call(
            READ,
            [fd as usize, chunk.as_mut_ptr() as usize, to_read, 0, 0],
        ) {
            Ok(0) => return check_revoked_result(Ok(out), &is_revoked),
            Ok(n) => {
                out.extend_from_slice(&chunk[..n]);
                if out.len() as u64 > hard_cap {
                    return check_revoked_result(Err(IoError::TooLarge), &is_revoked);
                }
                if stop_at_newline && out.ends_with(b"\n") {
                    return check_revoked_result(Ok(out), &is_revoked);
                }
            }
            Err(err) if err.raw_os_error() == Some(EINTR) => continue,
            Err(err) if err.raw_os_error() == Some(EAGAIN) => continue,
            Err(err) => return check_revoked_result(Err(IoError::Os(err)), &is_revoked),
        }
    }
}

fn cmsg_align(len: usize) -> usize {
    let align = size_of::<usize>();
    (len.saturating_add(align - 1)) & !(align - 1)
}

/// Extracts all file descriptors carried by `SOL_SOCKET`/`SCM_RIGHTS` control messages in `control`.
pub(super) fn parse_scm_rights_fds(control: &[u8]) -> Vec<RawFd> {
    let mut fds = Vec::new();
    let mut pos = 0usize;
    let hdr_size = size_of::<CmsgHdr>();
    while pos.saturating_add(hdr_size) <= control.len() {
        // The native-endian layout is the one written by send_one_byte_with_fd below.
        // The 16-byte header fits, but the incoming slice need not be aligned.
        let bytes = &control[pos..pos + hdr_size];
        let hdr = CmsgHdr {
            cmsg_len: usize::from_ne_bytes(bytes[..8].try_into().unwrap()),
            cmsg_level: i32::from_ne_bytes(bytes[8..12].try_into().unwrap()),
            cmsg_type: i32::from_ne_bytes(bytes[12..16].try_into().unwrap()),
        };
        if hdr.cmsg_len < hdr_size || pos.saturating_add(hdr.cmsg_len) > control.len() {
            break;
        }
        if hdr.cmsg_level == SOL_SOCKET && hdr.cmsg_type == SCM_RIGHTS {
            let data = &control[pos + hdr_size..pos + hdr.cmsg_len];
            for chunk in data.chunks_exact(size_of::<i32>()) {
                let fd = i32::from_ne_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
                if fd >= 0 {
                    fds.push(fd);
                }
            }
        }
        let step = cmsg_align(hdr.cmsg_len);
        if step == 0 {
            break;
        }
        pos = pos.saturating_add(step);
    }
    fds
}

fn close_unexpected_fds(control: &[u8]) {
    for fd in parse_scm_rights_fds(control) {
        let _ = call(CLOSE, [fd as usize, 0, 0, 0, 0]);
    }
}

#[repr(C, align(8))]
struct CmsgOneFd([u8; 24]);

fn send_one_byte_with_fd(
    fd: RawFd,
    byte: u8,
    attach_fd: RawFd,
    deadline: Instant,
    is_revoked: &impl Fn() -> bool,
) -> Result<(), IoError> {
    let mut b = [byte];
    let mut iov = [IoVec {
        iov_base: b.as_mut_ptr(),
        iov_len: 1,
    }];
    let mut cbuf = CmsgOneFd([0u8; 24]);
    let cmsg_len: usize = size_of::<CmsgHdr>() + size_of::<i32>();
    cbuf.0[0..8].copy_from_slice(&cmsg_len.to_ne_bytes());
    cbuf.0[8..12].copy_from_slice(&SOL_SOCKET.to_ne_bytes());
    cbuf.0[12..16].copy_from_slice(&SCM_RIGHTS.to_ne_bytes());
    cbuf.0[16..20].copy_from_slice(&attach_fd.to_ne_bytes());

    let msg = MsgHdr {
        msg_name: std::ptr::null_mut(),
        msg_namelen: 0,
        msg_iov: iov.as_mut_ptr(),
        msg_iovlen: 1,
        msg_control: cbuf.0.as_mut_ptr(),
        msg_controllen: cbuf.0.len(),
        msg_flags: 0,
    };

    loop {
        if is_revoked() {
            return Err(IoError::Revoked);
        }
        let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
            return check_revoked_result(Err(IoError::Timeout), is_revoked);
        };
        let revents = match poll_once(fd, POLLOUT, remaining.min(POLL_SLICE)) {
            Ok(revents) => revents,
            Err(err) => return check_revoked_result(Err(IoError::Os(err)), is_revoked),
        };
        if is_revoked() {
            return Err(IoError::Revoked);
        }
        if revents == 0 {
            if Instant::now() >= deadline {
                return check_revoked_result(Err(IoError::Timeout), is_revoked);
            }
            continue;
        }
        match call(
            SENDMSG,
            [
                fd as usize,
                (&raw const msg) as usize,
                MSG_NOSIGNAL | MSG_DONTWAIT,
                0,
                0,
            ],
        ) {
            Ok(0) => return check_revoked_result(Err(IoError::Eof), is_revoked),
            Ok(_) => return check_revoked_result(Ok(()), is_revoked),
            Err(err) if err.raw_os_error() == Some(EINTR) => continue,
            Err(err) if err.raw_os_error() == Some(EAGAIN) => continue,
            Err(err) => return check_revoked_result(Err(IoError::Os(err)), is_revoked),
        }
    }
}

fn send_slice_all(
    fd: RawFd,
    mut slice: &[u8],
    deadline: Instant,
    is_revoked: &impl Fn() -> bool,
) -> Result<(), IoError> {
    while !slice.is_empty() {
        if is_revoked() {
            return Err(IoError::Revoked);
        }
        let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
            return check_revoked_result(Err(IoError::Timeout), is_revoked);
        };
        let revents = match poll_once(fd, POLLOUT, remaining.min(POLL_SLICE)) {
            Ok(revents) => revents,
            Err(err) => return check_revoked_result(Err(IoError::Os(err)), is_revoked),
        };
        if is_revoked() {
            return Err(IoError::Revoked);
        }
        if revents == 0 {
            if Instant::now() >= deadline {
                return check_revoked_result(Err(IoError::Timeout), is_revoked);
            }
            continue;
        }
        let mut iov = [IoVec {
            iov_base: slice.as_ptr().cast_mut(),
            iov_len: slice.len(),
        }];
        let msg = MsgHdr {
            msg_name: std::ptr::null_mut(),
            msg_namelen: 0,
            msg_iov: iov.as_mut_ptr(),
            msg_iovlen: 1,
            msg_control: std::ptr::null_mut(),
            msg_controllen: 0,
            msg_flags: 0,
        };
        match call(
            SENDMSG,
            [
                fd as usize,
                (&raw const msg) as usize,
                MSG_NOSIGNAL | MSG_DONTWAIT,
                0,
                0,
            ],
        ) {
            Ok(0) => return check_revoked_result(Err(IoError::Eof), is_revoked),
            Ok(n) => slice = &slice[n..],
            Err(err) if err.raw_os_error() == Some(EINTR) => continue,
            Err(err) if err.raw_os_error() == Some(EAGAIN) => continue,
            Err(err) => return check_revoked_result(Err(IoError::Os(err)), is_revoked),
        }
    }
    check_revoked_result(Ok(()), is_revoked)
}

pub(super) fn send_frame_io(
    fd: RawFd,
    header: &[u8; 8],
    payload: &[u8],
    region_fd: Option<&SealedReadOnlyFd>,
    deadline: Instant,
    is_revoked: impl Fn() -> bool,
) -> Result<(), IoError> {
    if let Some(region) = region_fd {
        send_one_byte_with_fd(fd, header[0], region.as_raw_fd(), deadline, &is_revoked)?;
        send_slice_all(fd, &header[1..], deadline, &is_revoked)?;
        send_slice_all(fd, payload, deadline, &is_revoked)?;
    } else {
        send_slice_all(fd, header, deadline, &is_revoked)?;
        send_slice_all(fd, payload, deadline, &is_revoked)?;
    }
    check_revoked_result(Ok(()), &is_revoked)
}

pub(super) fn recv_exact_io(
    fd: RawFd,
    buf: &mut [u8],
    deadline: Instant,
    is_revoked: impl Fn() -> bool,
) -> Result<(), IoError> {
    let mut offset = 0usize;
    let mut control_words = [0u64; 64];
    while offset < buf.len() {
        if is_revoked() {
            return Err(IoError::Revoked);
        }
        let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
            return check_revoked_result(Err(IoError::Timeout), &is_revoked);
        };
        let revents = match poll_once(fd, POLLIN, remaining.min(POLL_SLICE)) {
            Ok(revents) => revents,
            Err(err) => return check_revoked_result(Err(IoError::Os(err)), &is_revoked),
        };
        if is_revoked() {
            return Err(IoError::Revoked);
        }
        if revents == 0 {
            if Instant::now() >= deadline {
                return check_revoked_result(Err(IoError::Timeout), &is_revoked);
            }
            continue;
        }
        let mut iov = [IoVec {
            iov_base: buf[offset..].as_mut_ptr(),
            iov_len: buf.len() - offset,
        }];
        let control_len = size_of_val(&control_words);
        let mut msg = MsgHdr {
            msg_name: std::ptr::null_mut(),
            msg_namelen: 0,
            msg_iov: iov.as_mut_ptr(),
            msg_iovlen: 1,
            msg_control: control_words.as_mut_ptr().cast(),
            msg_controllen: control_len,
            msg_flags: 0,
        };
        match call(
            RECVMSG,
            [
                fd as usize,
                (&raw mut msg) as usize,
                MSG_CMSG_CLOEXEC | MSG_DONTWAIT,
                0,
                0,
            ],
        ) {
            Ok(n) => {
                let used = msg.msg_controllen.min(control_len);
                #[allow(unsafe_code)]
                // SAFETY: `control_words` is initialized `[u64; 64]`; viewing `used` bytes is valid.
                let control_bytes = unsafe {
                    std::slice::from_raw_parts(control_words.as_ptr().cast::<u8>(), used)
                };
                close_unexpected_fds(control_bytes);
                if is_revoked() {
                    return Err(IoError::Revoked);
                }
                if (msg.msg_flags & MSG_CTRUNC) != 0 {
                    return check_revoked_result(Err(IoError::ControlTruncated), &is_revoked);
                }
                if n == 0 {
                    return check_revoked_result(Err(IoError::Eof), &is_revoked);
                }
                offset += n;
            }
            Err(err) if err.raw_os_error() == Some(EINTR) => continue,
            Err(err) if err.raw_os_error() == Some(EAGAIN) => continue,
            Err(err) => return check_revoked_result(Err(IoError::Os(err)), &is_revoked),
        }
    }
    check_revoked_result(Ok(()), &is_revoked)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::net::UnixListener;

    #[test]
    fn rights_headers_decode_at_unaligned_offsets_and_skip_padding() {
        let mut bytes = vec![0];
        for fd in [7_i32, 31] {
            bytes.extend_from_slice(&20_usize.to_ne_bytes());
            bytes.extend_from_slice(&SOL_SOCKET.to_ne_bytes());
            bytes.extend_from_slice(&SCM_RIGHTS.to_ne_bytes());
            bytes.extend_from_slice(&fd.to_ne_bytes());
            bytes.extend_from_slice(&[0; 4]);
        }
        let control = &bytes[1..];
        assert_eq!(parse_scm_rights_fds(control), [7, 31]);
        assert_eq!(parse_scm_rights_fds(&control[..43]), [7]);
        assert!(parse_scm_rights_fds(&control[..15]).is_empty());
    }

    struct ConfinedGuest {
        bwrap: std::process::Child,
        guest: Option<(u32, NativeProcessHandle)>,
        reaped: bool,
    }

    impl Drop for ConfinedGuest {
        fn drop(&mut self) {
            const SIGKILL: usize = 9;
            if !self.reaped {
                kill_group(self.bwrap.id(), SIGKILL);
                let _ = self.bwrap.kill();
                let _ = self.bwrap.wait();
                self.reaped = true;
            }
            if let Some(guest) = &self.guest {
                wait_guest_reaped(guest);
            }
        }
    }

    // Guards against a same-user impostor binding the worker socket instead of the guest.
    #[test]
    fn a_socket_peer_outside_the_guests_namespace_is_refused() {
        let root = tempfile::tempdir().unwrap();
        let run_dir = root.path().join("run");
        std::fs::create_dir(&run_dir).unwrap();
        std::fs::set_permissions(&run_dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        let socket = run_dir.join("worker.sock");
        let _impostor = UnixListener::bind(&socket).unwrap();
        std::fs::set_permissions(&socket, std::fs::Permissions::from_mode(0o600)).unwrap();

        let self_ns = std::fs::read_link("/proc/self/ns/pid").unwrap();
        let bwrap = Command::new("bwrap")
            .args([
                "--ro-bind",
                "/",
                "/",
                "--dev",
                "/dev",
                "--proc",
                "/proc",
                "--unshare-pid",
                "--die-with-parent",
                "/bin/sleep",
                "30",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0)
            .spawn()
            .expect("bwrap spawns confined guest");
        let mut confined = ConfinedGuest {
            bwrap,
            guest: None,
            reaped: false,
        };

        let deadline = Instant::now() + Duration::from_secs(10);
        let (guest_pid, guest_ns) = loop {
            let bwrap_pid = confined.bwrap.id();
            if let Ok(record) =
                std::fs::read_to_string(format!("/proc/{bwrap_pid}/task/{bwrap_pid}/children"))
            {
                let mut found = None;
                for token in record.split_whitespace() {
                    if let Ok(cand) = token.parse::<u32>()
                        && let Ok(ns) = std::fs::read_link(format!("/proc/{cand}/ns/pid"))
                        && ns != self_ns
                        && let Some(handle) = process_handle(cand)
                    {
                        found = Some((cand, handle, ns));
                        break;
                    }
                }
                if let Some((cand, handle, ns)) = found {
                    confined.guest = Some((cand, handle));
                    break (cand, ns);
                }
            }
            if let Some(status) = confined.bwrap.try_wait().unwrap() {
                confined.reaped = true;
                panic!("bwrap exited before guest entered child pid namespace: {status}");
            }
            assert!(
                Instant::now() < deadline,
                "timed out waiting for confined guest in child pid namespace"
            );
            std::thread::sleep(Duration::from_millis(5));
        };

        assert_ne!(
            guest_ns, self_ns,
            "guest must run in a distinct child pid namespace"
        );
        assert!(
            peer_in_child_namespace(guest_pid as i32, guest_pid),
            "guest itself must be accepted as in its own child pid namespace"
        );
        assert!(
            !peer_in_child_namespace(std::process::id() as i32, guest_pid),
            "host-namespace peer must be refused against confined guest"
        );

        let refused = verify_socket_and_connect(&run_dir, &socket, guest_pid, || true);
        drop(confined);
        let err = refused
            .err()
            .expect("a peer outside the guest namespace is refused");
        assert!(err.contains("not correlated"), "{err}");
    }
}
