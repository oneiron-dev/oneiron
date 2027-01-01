//! The native worker protocol shared by Linux and Darwin. The platform owns
//! credentials, polling syscalls and the layout of ancillary messages.

use super::{FRAME_HEADER_BYTES, platform};
use libc::{POLLERR, POLLHUP, POLLIN, POLLOUT};
use std::fs::{DirBuilder, Permissions};
use std::io;
use std::os::fd::RawFd;
use std::os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt, PermissionsExt};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub(super) fn create_private_run_dir(root: Option<&Path>) -> io::Result<PathBuf> {
    let base = match root {
        Some(path) => {
            std::fs::create_dir_all(path)?;
            std::fs::canonicalize(path)?
        }
        None => std::fs::canonicalize("/tmp")?,
    };
    let euid = platform::current_euid();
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

/// Verify the directory, socket ownership and inode stability before checking
/// peer credentials. A socket name alone cannot identify the connecting peer.
pub(super) fn connect(run_dir: &Path, socket_path: &Path, euid: u32) -> Result<UnixStream, String> {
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

pub(super) fn readable_within(fd: RawFd, timeout: Duration) -> io::Result<bool> {
    platform::poll_once(fd, POLLIN, timeout).map(|revents| revents != 0)
}

enum Operation {
    Stdout,
    Receive,
    Send,
}

/// Recheck revocation after every wait, including errors and a simultaneous
/// hangup. Interrupts and short transfers share the original deadline.
fn io_until<T>(
    fd: RawFd,
    operation: Operation,
    deadline: Instant,
    is_revoked: &impl Fn() -> bool,
    mut transfer: impl FnMut() -> io::Result<T>,
) -> Result<T, IoError> {
    const POLL_SLICE: Duration = Duration::from_millis(25);
    let events = match operation {
        Operation::Stdout | Operation::Receive => POLLIN,
        Operation::Send => POLLOUT,
    };
    loop {
        if is_revoked() {
            return Err(IoError::Revoked);
        }
        let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
            return check_revoked_result(Err(IoError::Timeout), is_revoked);
        };
        let poll = platform::poll_once(fd, events, remaining.min(POLL_SLICE));
        let ready = check_revoked_result(poll.map_err(IoError::Os), is_revoked)?;
        if ready == 0 {
            if Instant::now() >= deadline {
                return check_revoked_result(Err(IoError::Timeout), is_revoked);
            }
            continue;
        }
        if matches!(operation, Operation::Stdout) && ready & (POLLIN | POLLHUP | POLLERR) == 0 {
            continue;
        }
        match transfer() {
            Err(err)
                if matches!(
                    err.kind(),
                    io::ErrorKind::Interrupted | io::ErrorKind::WouldBlock
                ) =>
            {
                continue;
            }
            result => return check_revoked_result(result.map_err(IoError::Os), is_revoked),
        }
    }
}

pub(super) fn read_stdout(
    fd: RawFd,
    stop_at_newline: bool,
    max_bytes: u64,
    deadline: Instant,
    is_revoked: impl Fn() -> bool,
) -> Result<Vec<u8>, IoError> {
    // The caller checks the exact line budget after stripping CRLF.
    let hard_cap = max_bytes.saturating_add(2);
    let mut out = Vec::new();
    let mut chunk = [0u8; 4096];
    let to_read = if stop_at_newline { 1 } else { chunk.len() };
    loop {
        let n = io_until(fd, Operation::Stdout, deadline, &is_revoked, || {
            platform::read_chunk(fd, &mut chunk[..to_read])
        })?;
        out.extend_from_slice(&chunk[..n]);
        if out.len() as u64 > hard_cap {
            return check_revoked_result(Err(IoError::TooLarge), &is_revoked);
        }
        if n == 0 || (stop_at_newline && out.ends_with(b"\n")) {
            return check_revoked_result(Ok(out), &is_revoked);
        }
    }
}

pub(super) fn send_frame_io(
    fd: RawFd,
    header: &[u8; FRAME_HEADER_BYTES],
    payload: &[u8],
    region_fd: Option<&platform::SealedReadOnlyFd>,
    deadline: Instant,
    is_revoked: impl Fn() -> bool,
) -> Result<(), IoError> {
    let mut attach = region_fd.map(platform::SealedReadOnlyFd::as_raw_fd);
    for mut bytes in [header.as_slice(), payload] {
        while !bytes.is_empty() {
            // SCM_RIGHTS belongs on the first header byte only. A would-block
            // retry keeps the descriptor, a successful byte consumes it.
            let chunk = if attach.is_some() { &bytes[..1] } else { bytes };
            let n = io_until(fd, Operation::Send, deadline, &is_revoked, || {
                platform::send_chunk(fd, chunk, attach)
            })?;
            if n == 0 {
                return check_revoked_result(Err(IoError::Eof), &is_revoked);
            }
            attach = None;
            bytes = &bytes[n..];
        }
    }
    check_revoked_result(Ok(()), &is_revoked)
}

pub(super) struct Received {
    pub(super) bytes: usize,
    pub(super) control_truncated: bool,
}

pub(super) fn recv_exact_io(
    fd: RawFd,
    mut buf: &mut [u8],
    deadline: Instant,
    is_revoked: impl Fn() -> bool,
) -> Result<(), IoError> {
    let mut control = [0u64; 64];
    while !buf.is_empty() {
        let received = io_until(fd, Operation::Receive, deadline, &is_revoked, || {
            platform::recv_chunk(fd, buf, &mut control)
        })?;
        if received.control_truncated {
            return check_revoked_result(Err(IoError::ControlTruncated), &is_revoked);
        }
        if received.bytes == 0 {
            return check_revoked_result(Err(IoError::Eof), &is_revoked);
        }
        buf = &mut buf[received.bytes..];
    }
    check_revoked_result(Ok(()), &is_revoked)
}
