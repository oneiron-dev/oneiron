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

pub(super) use super::super::macos::current_euid;
use super::super::macos::{
    ProcessHandle, SealedCopy, ended_unreaped, enter_child, find_guest as mac_find_guest,
    parent_fd_limit, read_sealed, sealed_copy, signal_group, wait_ended as mac_wait_ended,
};
use super::super::seatbelt::{DEFAULT_SANDBOX_EXEC, FenceProof, SeatbeltPolicy, render_profile};
use super::super::{ChildBudget, Fence, PinnedBuild};
use super::channel::Received;
pub(super) use super::channel::{
    IoError, create_private_run_dir, read_stdout, readable_within, recv_exact_io, send_frame_io,
};
use core_base::register::Refusal;
use std::ffi::OsStr;
use std::fs::{File, OpenOptions};
use std::io::{self, Seek, Write};
use std::os::fd::{AsRawFd, RawFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

/// Maximum Darwin `sockaddr_un.sun_path` byte length (excluding trailing NUL).
const MAX_UNIX_SOCKET_PATH_BYTES: usize = 103;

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
    let stream = super::channel::connect(run_dir, socket_path, euid)?;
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

pub(super) fn poll_once(
    fd: RawFd,
    events: libc::c_short,
    timeout: Duration,
) -> io::Result<libc::c_short> {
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

pub(super) fn read_chunk(fd: RawFd, buf: &mut [u8]) -> io::Result<usize> {
    #[allow(unsafe_code)]
    // SAFETY: The slice is writable for its entire length.
    let rc = unsafe { libc::read(fd, buf.as_mut_ptr().cast(), buf.len()) };
    if rc < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(rc as usize)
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

pub(super) fn send_chunk(fd: RawFd, bytes: &[u8], attach_fd: Option<RawFd>) -> io::Result<usize> {
    let mut iov = [libc::iovec {
        iov_base: bytes.as_ptr().cast_mut().cast(),
        iov_len: bytes.len(),
    }];
    let mut cbuf = [0u64; 8];
    let mut msg = libc::msghdr {
        msg_name: std::ptr::null_mut(),
        msg_namelen: 0,
        msg_iov: iov.as_mut_ptr(),
        msg_iovlen: 1,
        msg_control: std::ptr::null_mut(),
        msg_controllen: 0,
        msg_flags: 0,
    };
    if let Some(attach_fd) = attach_fd {
        #[allow(unsafe_code)]
        // SAFETY: `CMSG_SPACE` / `CMSG_LEN` compute Darwin control buffer sizes for one `RawFd`.
        let (space, cmsg_len) = unsafe {
            (
                libc::CMSG_SPACE(size_of::<RawFd>() as libc::c_uint) as usize,
                libc::CMSG_LEN(size_of::<RawFd>() as libc::c_uint) as libc::socklen_t,
            )
        };
        debug_assert!(space <= size_of_val(&cbuf));

        msg.msg_control = cbuf.as_mut_ptr().cast();
        msg.msg_controllen = space as libc::socklen_t;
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
    }
    #[allow(unsafe_code)]
    // SAFETY: `msg` points to the live input slice and optional aligned control buffer.
    let rc = unsafe { libc::sendmsg(fd, &raw const msg, libc::MSG_DONTWAIT) };
    if rc < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(rc as usize)
    }
}

pub(super) fn recv_chunk(
    fd: RawFd,
    buf: &mut [u8],
    control_words: &mut [u64; 64],
) -> io::Result<Received> {
    let mut iov = [libc::iovec {
        iov_base: buf.as_mut_ptr().cast::<libc::c_void>(),
        iov_len: buf.len(),
    }];
    let mut msg = libc::msghdr {
        msg_name: std::ptr::null_mut(),
        msg_namelen: 0,
        msg_iov: iov.as_mut_ptr(),
        msg_iovlen: 1,
        msg_control: control_words.as_mut_ptr().cast::<libc::c_void>(),
        msg_controllen: size_of_val(control_words) as libc::socklen_t,
        msg_flags: 0,
    };
    #[allow(unsafe_code)]
    // SAFETY: `msg` points to live writable `iov` and `control_words`.
    let rc = unsafe { libc::recvmsg(fd, &raw mut msg, libc::MSG_DONTWAIT) };

    if rc < 0 {
        return Err(io::Error::last_os_error());
    }
    close_unexpected_fds(&msg);
    Ok(Received {
        bytes: rc as usize,
        control_truncated: msg.msg_flags & libc::MSG_CTRUNC != 0,
    })
}
