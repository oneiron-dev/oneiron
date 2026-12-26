//! macOS Seatbelt confinement, unlinked read-only descriptors, peer credential verification, and
//! framed `AF_UNIX`/`SCM_RIGHTS` transport for [`super::NativeSupervisor`] and
//! [`super::NativeChildLease`].
//!
//! Mirrors `child/native/linux.rs` on macOS:
//! - Launches pinned native workers behind macOS Seatbelt (`sandbox-exec`) matching Linux's
//!   Landlock directory, device, and local-socket-only network policy.
//! - Where Seatbelt cannot be proved on the host, does NOT refuse the start (`oneiron-arch-0066:196`):
//!   proceeds with clean environment/fd hygiene and records [`super::super::FENCE_UNPROVEN_BADGE`]
//!   on the run record.

use super::super::macos::{
    ProcessHandle, SealedCopy, current_euid, ended_unreaped, enter_child,
    find_guest as mac_find_guest, parent_fd_limit, read_sealed, sealed_copy, signal_group,
    wait_ended as mac_wait_ended,
};
use super::super::seatbelt::{DEFAULT_SANDBOX_EXEC, FenceProof, SeatbeltPolicy, render_profile};
use super::super::{ChildBudget, Fence, PinnedBuild};
use core_base::register::Refusal;
use std::ffi::OsStr;
use std::fs::{DirBuilder, File, OpenOptions, Permissions};
use std::io::{self, Seek, Write};
use std::os::fd::{AsRawFd, RawFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Maximum Darwin `sockaddr_un.sun_path` byte length (excluding trailing NUL).
const MAX_UNIX_SOCKET_PATH_BYTES: usize = 103;
/// Slice duration for polling loops so grant revocation is observed promptly.
const POLL_SLICE: Duration = Duration::from_millis(25);

pub(super) type SealedExecutable = SealedCopy;
pub(super) type NativeProcessHandle = ProcessHandle;

/// An unlinked `O_RDONLY` file descriptor holding immutable bytes on macOS, with the writable
/// creator descriptor closed and the directory entry unlinked before the child ever sees it.
///
/// Because no path remains and the sole open file description is `O_RDONLY`, the child cannot
/// write to fd 0 or any `SCM_RIGHTS` region descriptor (`EBADF`), matching Linux's sealed memfd.
pub(super) struct SealedReadOnlyFd(File);

impl SealedReadOnlyFd {
    pub(super) fn from_bytes(bytes: &[u8]) -> io::Result<SealedReadOnlyFd> {
        let base = std::fs::canonicalize(std::env::temp_dir())
            .or_else(|_| std::fs::canonicalize("/tmp"))?;
        let euid = current_euid();
        for _ in 0..64 {
            let mut rand = [0u8; 8];
            getrandom::getrandom(&mut rand)
                .map_err(|why| io::Error::other(format!("random region name failed: {why}")))?;
            let mut name = String::with_capacity(28);
            name.push_str("oneiron-ro-");
            for byte in rand {
                use std::fmt::Write as _;
                let _ = write!(&mut name, "{byte:02x}");
            }
            let path = base.join(name);
            let mut creator = match OpenOptions::new()
                .read(true)
                .write(true)
                .create_new(true)
                .mode(0o600)
                .custom_flags(libc::O_CLOEXEC | libc::O_NOFOLLOW)
                .open(&path)
            {
                Ok(f) => f,
                Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(err) => return Err(err),
            };
            let result = (|| -> io::Result<File> {
                creator.write_all(bytes)?;
                creator.flush()?;
                let creator_meta = creator.metadata()?;
                #[allow(unsafe_code)]
                // SAFETY: `creator` is an owned open descriptor.
                let rc = unsafe { libc::fchmod(creator.as_raw_fd(), 0o400) };
                if rc != 0 {
                    return Err(io::Error::last_os_error());
                }
                let mut ro = OpenOptions::new()
                    .read(true)
                    .write(false)
                    .custom_flags(libc::O_CLOEXEC | libc::O_NOFOLLOW)
                    .open(&path)?;
                let ro_meta = ro.metadata()?;
                if ro_meta.dev() != creator_meta.dev()
                    || ro_meta.ino() != creator_meta.ino()
                    || ro_meta.uid() != euid
                    || (ro_meta.mode() & 0o777) != 0o400
                {
                    return Err(io::Error::new(
                        io::ErrorKind::PermissionDenied,
                        "reopened read-only region failed inode/owner/mode verification",
                    ));
                }
                let _ = std::fs::remove_file(&path);
                drop(creator);

                #[allow(unsafe_code)]
                // SAFETY: `ro` is an owned open descriptor; `F_GETFL` takes no pointer.
                let flags = unsafe { libc::fcntl(ro.as_raw_fd(), libc::F_GETFL) };
                if flags < 0 {
                    return Err(io::Error::last_os_error());
                }
                if (flags & libc::O_ACCMODE) != libc::O_RDONLY {
                    return Err(io::Error::new(
                        io::ErrorKind::PermissionDenied,
                        "reopened region descriptor is not O_RDONLY",
                    ));
                }
                ro.rewind()?;
                Ok(ro)
            })();
            if result.is_err() {
                let _ = std::fs::remove_file(&path);
            }
            return result.map(SealedReadOnlyFd);
        }
        Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "could not allocate unique read-only region file",
        ))
    }

    pub(super) fn into_stdio(self) -> Stdio {
        Stdio::from(self.0)
    }

    pub(super) fn as_raw_fd(&self) -> RawFd {
        self.0.as_raw_fd()
    }
}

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

pub(super) fn write_strict_config(run_dir: &Path, json_bytes: &[u8]) -> io::Result<PathBuf> {
    let path = run_dir.join("config.json");
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)?;
    file.write_all(json_bytes)?;
    file.flush()?;
    Ok(path)
}

pub(super) fn socket_path_for(run_dir: &Path) -> io::Result<PathBuf> {
    let path = run_dir.join("neon.sock");
    if path.as_os_str().as_bytes().len() > MAX_UNIX_SOCKET_PATH_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "socket path exceeds Darwin AF_UNIX sun_path limit",
        ));
    }
    Ok(path)
}

/// Proves the macOS Seatbelt fence for the Neon worker, or proceeds with a visible unproven-fence
/// badge (`host.fence.unproven`) when Seatbelt cannot be proved on this host. Never refuses the
/// start on macOS (`oneiron-arch-0066-self-healing-v1.md:196`).
pub(super) fn prepare_fence(
    build: &PinnedBuild,
    run_dir: &Path,
    sandbox_exec: Option<&Path>,
) -> Result<Fence, Refusal> {
    let readable = crate::sandbox_run::readable();
    let probe = PinnedBuild {
        hash: build.hash,
        program: build.program.clone(),
        args: Vec::new(),
    };
    let launcher = sandbox_exec.unwrap_or_else(|| Path::new(DEFAULT_SANDBOX_EXEC));
    Ok(Fence::seatbelt_run_admitting_with_sandbox_exec_or_unproven(
        launcher,
        &probe,
        readable,
        run_dir.to_path_buf(),
        Vec::new(),
        true,
        None,
    ))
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
    let run_dir = fence
        .writable
        .first()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "missing native run dir"))?;
    let fd_limit = parent_fd_limit();
    let name = build
        .program
        .file_name()
        .unwrap_or(build.program.as_os_str());

    let mut command = if fence.proof == FenceProof::Proved {
        let canon_readable: Vec<PathBuf> = readable
            .iter()
            .filter_map(|p| std::fs::canonicalize(p).ok())
            .collect();
        let canon_run_dir = std::fs::canonicalize(run_dir)?;
        let policy = SeatbeltPolicy::for_neon_worker(
            copy.path().to_path_buf(),
            canon_readable,
            canon_run_dir,
        );
        let profile = render_profile(&policy)?;
        let mut cmd = Command::new(fence.sandbox_exec_path());
        cmd.args(["-p", &profile, "--"])
            .arg(copy.path())
            .args(&build.args)
            .args(mode_args);
        cmd
    } else {
        let mut cmd = Command::new(copy.path());
        cmd.args(&build.args).args(mode_args);
        cmd.arg0(name);
        cmd
    };

    command
        .env_clear()
        .current_dir("/")
        .stdin(model_fd.into_stdio())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .process_group(0);

    let desc_limit = Some(budget.descriptors);
    #[allow(unsafe_code)]
    // SAFETY: `enter_child` calls only async-signal-safe POSIX functions.
    unsafe {
        command.pre_exec(move || enter_child(fd_limit, desc_limit));
    }
    Ok((command, None))
}

pub(super) fn find_guest(child_pid: u32) -> Option<(u32, NativeProcessHandle)> {
    mac_find_guest(child_pid)
}

pub(super) fn kill_group(pgid: u32, sig: usize) {
    signal_group(pgid, sig);
}

pub(super) fn wait_guest_reaped(guest: &(u32, NativeProcessHandle)) {
    mac_wait_ended(&guest.1);
}

pub(super) fn child_ended_unreaped(pid: u32) -> bool {
    ended_unreaped(pid)
}

/// Non-blocking liveness probe for the peer side of an `AF_UNIX` stream descriptor.
///
/// Returns `true` when `poll(2)` reports hangup, error, or an invalid descriptor, or when
/// `POLLIN` is set and a non-blocking `MSG_PEEK` observes EOF (`0`) or a socket error. Unread
/// bytes from an open peer leave the socket buffer untouched and return `false`.
pub(super) fn stream_closed(fd: RawFd) -> bool {
    if fd < 0 {
        return true;
    }
    let Ok(revents) = poll_once(fd, libc::POLLIN, Duration::ZERO) else {
        return false;
    };
    if (revents & (libc::POLLHUP | libc::POLLERR | libc::POLLNVAL)) != 0 {
        return true;
    }
    if (revents & libc::POLLIN) == 0 {
        return false;
    }
    let mut byte = 0u8;
    loop {
        #[allow(unsafe_code)]
        // SAFETY: `byte` is a valid 1-byte writable stack buffer; `MSG_PEEK | MSG_DONTWAIT` does
        // not block or consume buffered bytes from the socket.
        let rc = unsafe {
            libc::recv(
                fd,
                (&raw mut byte).cast::<libc::c_void>(),
                1,
                libc::MSG_PEEK | libc::MSG_DONTWAIT,
            )
        };
        if rc == 0 {
            return true;
        }
        if rc > 0 {
            return false;
        }
        let err = io::Error::last_os_error();
        match err.kind() {
            io::ErrorKind::Interrupted => continue,
            io::ErrorKind::WouldBlock => return false,
            _ => return true,
        }
    }
}

fn disable_sigpipe(fd: RawFd) -> io::Result<()> {
    let one: libc::c_int = 1;
    #[allow(unsafe_code)]
    // SAFETY: `setsockopt(SO_NOSIGPIPE)` reads `one` for the duration of the call.
    let rc = unsafe {
        libc::setsockopt(
            fd,
            libc::SOL_SOCKET,
            libc::SO_NOSIGPIPE,
            (&raw const one).cast::<libc::c_void>(),
            size_of::<libc::c_int>() as libc::socklen_t,
        )
    };
    if rc != 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

fn peer_credentials(stream: &UnixStream) -> io::Result<(u32, i32)> {
    let mut euid: libc::uid_t = u32::MAX;
    let mut egid: libc::gid_t = u32::MAX;
    #[allow(unsafe_code)]
    // SAFETY: `getpeereid` writes into valid stack variables.
    let rc = unsafe { libc::getpeereid(stream.as_raw_fd(), &raw mut euid, &raw mut egid) };
    if rc != 0 {
        return Err(io::Error::last_os_error());
    }
    let mut pid: libc::pid_t = -1;
    let mut len = size_of::<libc::pid_t>() as libc::socklen_t;
    #[allow(unsafe_code)]
    // SAFETY: `getsockopt(SOL_LOCAL, LOCAL_PEERPID)` writes `pid_t` into `pid`.
    let rc = unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_LOCAL,
            libc::LOCAL_PEERPID,
            (&raw mut pid).cast::<libc::c_void>(),
            &raw mut len,
        )
    };
    if rc != 0 {
        return Err(io::Error::last_os_error());
    }
    if len != size_of::<libc::pid_t>() as libc::socklen_t {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "unexpected LOCAL_PEERPID payload length",
        ));
    }
    Ok((euid, pid))
}

fn peer_matches_child(peer_pid: i32, guest_pid: u32) -> bool {
    let Ok(pid_u32) = u32::try_from(peer_pid) else {
        return false;
    };
    if pid_u32 == 0 {
        return false;
    }
    if pid_u32 == guest_pid {
        return true;
    }
    #[allow(unsafe_code)]
    // SAFETY: POSIX `getpgid` has no memory-safety preconditions.
    let pgid = unsafe { libc::getpgid(peer_pid as libc::pid_t) };
    pgid > 0 && pgid as u32 == guest_pid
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
    disable_sigpipe(stream.as_raw_fd())
        .map_err(|why| format!("SO_NOSIGPIPE failed on child socket: {why}"))?;
    let (peer_uid, peer_pid) =
        peer_credentials(&stream).map_err(|why| format!("peer credential check failed: {why}"))?;
    if peer_uid != euid {
        return Err(format!("peer uid mismatch: peer {peer_uid} != host {euid}"));
    }
    if !peer_matches_child(peer_pid, guest_pid) || !guest_alive() {
        return Err(format!(
            "LOCAL_PEERPID {peer_pid} is not correlated to supervised child {guest_pid}"
        ));
    }
    Ok(stream)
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

fn poll_once(fd: RawFd, events: libc::c_short, timeout: Duration) -> io::Result<libc::c_short> {
    let mut pfd = libc::pollfd {
        fd,
        events,
        revents: 0,
    };
    let millis = i32::try_from(timeout.as_millis()).unwrap_or(i32::MAX);
    let millis = if timeout.is_zero() { 0 } else { millis.max(1) };
    #[allow(unsafe_code)]
    // SAFETY: `pfd` is a valid single-element `pollfd`.
    let rc = unsafe { libc::poll(&raw mut pfd, 1, millis) };
    if rc == 0 {
        Ok(0)
    } else if rc > 0 {
        Ok(pfd.revents)
    } else {
        let err = io::Error::last_os_error();
        if err.raw_os_error() == Some(libc::EINTR) {
            Ok(0)
        } else {
            Err(err)
        }
    }
}

/// Whether bytes, or the end of the peer, wait on `fd` within `timeout`; nothing is read.
pub(super) fn readable_within(fd: RawFd, timeout: Duration) -> io::Result<bool> {
    poll_once(fd, libc::POLLIN, timeout).map(|revents| revents != 0)
}

pub(super) fn read_stdout(
    fd: RawFd,
    stop_at_newline: bool,
    max_bytes: u64,
    deadline: Instant,
    is_revoked: impl Fn() -> bool,
) -> Result<Vec<u8>, IoError> {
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
        let revents = match poll_once(fd, libc::POLLIN, remaining.min(POLL_SLICE)) {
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
        if revents & (libc::POLLIN | libc::POLLHUP | libc::POLLERR) == 0 {
            continue;
        }
        let to_read = if stop_at_newline { 1 } else { chunk.len() };
        #[allow(unsafe_code)]
        // SAFETY: `chunk` holds at least `to_read` writable bytes.
        let rc = unsafe { libc::read(fd, chunk.as_mut_ptr().cast::<libc::c_void>(), to_read) };
        if rc == 0 {
            return check_revoked_result(Ok(out), &is_revoked);
        } else if rc > 0 {
            out.extend_from_slice(&chunk[..rc as usize]);
            if out.len() as u64 > hard_cap {
                return check_revoked_result(Err(IoError::TooLarge), &is_revoked);
            }
            if stop_at_newline && out.ends_with(b"\n") {
                return check_revoked_result(Ok(out), &is_revoked);
            }
        } else {
            let err = io::Error::last_os_error();
            if matches!(err.raw_os_error(), Some(libc::EINTR | libc::EAGAIN)) {
                continue;
            }
            return check_revoked_result(Err(IoError::Os(err)), &is_revoked);
        }
    }
}

fn close_unexpected_fds(msg: &libc::msghdr) {
    #[allow(unsafe_code)]
    // SAFETY: `msg` was just populated by `recvmsg` with a valid control buffer.
    unsafe {
        let mut cmsg = libc::CMSG_FIRSTHDR(msg);
        let hdr_len = libc::CMSG_LEN(0) as usize;
        while !cmsg.is_null() {
            let hdr = &*cmsg;
            if hdr.cmsg_level == libc::SOL_SOCKET
                && hdr.cmsg_type == libc::SCM_RIGHTS
                && (hdr.cmsg_len as usize) > hdr_len
            {
                let data_len = (hdr.cmsg_len as usize) - hdr_len;
                let count = data_len / size_of::<RawFd>();
                let data_ptr = libc::CMSG_DATA(cmsg);
                for i in 0..count {
                    let mut fd: RawFd = -1;
                    std::ptr::copy_nonoverlapping(
                        data_ptr.add(i * size_of::<RawFd>()),
                        (&raw mut fd).cast::<u8>(),
                        size_of::<RawFd>(),
                    );
                    if fd >= 0 {
                        let _ = libc::close(fd);
                    }
                }
            }
            cmsg = libc::CMSG_NXTHDR(msg, cmsg);
        }
    }
}

fn send_one_byte_with_fd(
    fd: RawFd,
    byte: u8,
    attach_fd: RawFd,
    deadline: Instant,
    is_revoked: &impl Fn() -> bool,
) -> Result<(), IoError> {
    let mut b = [byte];
    let mut iov = [libc::iovec {
        iov_base: b.as_mut_ptr().cast::<libc::c_void>(),
        iov_len: 1,
    }];
    let mut cbuf = [0u64; 8];
    #[allow(unsafe_code)]
    // SAFETY: `CMSG_SPACE` / `CMSG_LEN` compute Darwin control buffer sizes for one `RawFd`.
    let (space, cmsg_len) = unsafe {
        (
            libc::CMSG_SPACE(size_of::<RawFd>() as libc::c_uint) as usize,
            libc::CMSG_LEN(size_of::<RawFd>() as libc::c_uint) as libc::socklen_t,
        )
    };
    debug_assert!(space <= size_of_val(&cbuf));

    let msg = libc::msghdr {
        msg_name: std::ptr::null_mut(),
        msg_namelen: 0,
        msg_iov: iov.as_mut_ptr(),
        msg_iovlen: 1,
        msg_control: cbuf.as_mut_ptr().cast::<libc::c_void>(),
        msg_controllen: space as libc::socklen_t,
        msg_flags: 0,
    };

    #[allow(unsafe_code)]
    // SAFETY: `cbuf` is zeroed, aligned, and at least `CMSG_SPACE(sizeof(RawFd))` bytes long.
    unsafe {
        let cmsg = libc::CMSG_FIRSTHDR(&raw const msg);
        (*cmsg).cmsg_level = libc::SOL_SOCKET;
        (*cmsg).cmsg_type = libc::SCM_RIGHTS;
        (*cmsg).cmsg_len = cmsg_len;
        std::ptr::copy_nonoverlapping(
            (&raw const attach_fd).cast::<u8>(),
            libc::CMSG_DATA(cmsg),
            size_of::<RawFd>(),
        );
    }

    loop {
        if is_revoked() {
            return Err(IoError::Revoked);
        }
        let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
            return check_revoked_result(Err(IoError::Timeout), is_revoked);
        };
        let revents = match poll_once(fd, libc::POLLOUT, remaining.min(POLL_SLICE)) {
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
        #[allow(unsafe_code)]
        // SAFETY: `msg` points to live `iov` and `cbuf` for the duration of `sendmsg`.
        let rc = unsafe { libc::sendmsg(fd, &raw const msg, libc::MSG_DONTWAIT) };
        if rc == 0 {
            return check_revoked_result(Err(IoError::Eof), is_revoked);
        } else if rc > 0 {
            return check_revoked_result(Ok(()), is_revoked);
        } else {
            let err = io::Error::last_os_error();
            if matches!(err.raw_os_error(), Some(libc::EINTR | libc::EAGAIN)) {
                continue;
            }
            return check_revoked_result(Err(IoError::Os(err)), is_revoked);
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
        let revents = match poll_once(fd, libc::POLLOUT, remaining.min(POLL_SLICE)) {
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
        let mut iov = [libc::iovec {
            iov_base: slice.as_ptr().cast_mut().cast::<libc::c_void>(),
            iov_len: slice.len(),
        }];
        let msg = libc::msghdr {
            msg_name: std::ptr::null_mut(),
            msg_namelen: 0,
            msg_iov: iov.as_mut_ptr(),
            msg_iovlen: 1,
            msg_control: std::ptr::null_mut(),
            msg_controllen: 0,
            msg_flags: 0,
        };
        #[allow(unsafe_code)]
        // SAFETY: `msg` points to live `iov` covering `slice`.
        let rc = unsafe { libc::sendmsg(fd, &raw const msg, libc::MSG_DONTWAIT) };
        if rc == 0 {
            return check_revoked_result(Err(IoError::Eof), is_revoked);
        } else if rc > 0 {
            slice = &slice[rc as usize..];
        } else {
            let err = io::Error::last_os_error();
            if matches!(err.raw_os_error(), Some(libc::EINTR | libc::EAGAIN)) {
                continue;
            }
            return check_revoked_result(Err(IoError::Os(err)), is_revoked);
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
        let revents = match poll_once(fd, libc::POLLIN, remaining.min(POLL_SLICE)) {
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
        let mut iov = [libc::iovec {
            iov_base: buf[offset..].as_mut_ptr().cast::<libc::c_void>(),
            iov_len: buf.len() - offset,
        }];
        let mut msg = libc::msghdr {
            msg_name: std::ptr::null_mut(),
            msg_namelen: 0,
            msg_iov: iov.as_mut_ptr(),
            msg_iovlen: 1,
            msg_control: control_words.as_mut_ptr().cast::<libc::c_void>(),
            msg_controllen: size_of_val(&control_words) as libc::socklen_t,
            msg_flags: 0,
        };
        #[allow(unsafe_code)]
        // SAFETY: `msg` points to live writable `iov` and `control_words`.
        let rc = unsafe { libc::recvmsg(fd, &raw mut msg, libc::MSG_DONTWAIT) };
        if rc >= 0 {
            close_unexpected_fds(&msg);
            if is_revoked() {
                return Err(IoError::Revoked);
            }
            if (msg.msg_flags & libc::MSG_CTRUNC) != 0 {
                return check_revoked_result(Err(IoError::ControlTruncated), &is_revoked);
            }
            if rc == 0 {
                return check_revoked_result(Err(IoError::Eof), &is_revoked);
            }
            offset += rc as usize;
        } else {
            let err = io::Error::last_os_error();
            if matches!(err.raw_os_error(), Some(libc::EINTR | libc::EAGAIN)) {
                continue;
            }
            return check_revoked_result(Err(IoError::Os(err)), &is_revoked);
        }
    }
    check_revoked_result(Ok(()), &is_revoked)
}
