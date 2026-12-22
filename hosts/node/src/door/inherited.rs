//! A trusted host passes copies of its listening Unix sockets across exec, to `run`, to
//! `host update --now` and to a `host update --offer` that may swap by itself. The addresses,
//! not descriptor numbers or order, name the sides.
//! Only the serving program inherits the updater's copies, never programs run by the vault.

use std::io;
use std::os::fd::{AsRawFd, FromRawFd, RawFd};
use std::os::unix::net::UnixListener;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};

/// The Owner can restart a supplied door with the same vault, directory and run options.
#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct Run {
    pub pid: u32,
    pub cwd: PathBuf,
    pub unit: bool,
    pub data: PathBuf,
    pub keys: PathBuf,
    pub seats: Option<PathBuf>,
    pub options: Vec<String>,
}

impl Run {
    pub fn check(&self, owner: &Path, listeners: &[UnixListener]) -> io::Result<()> {
        if super::door_in(&self.keys).as_os_str() != owner.as_os_str() {
            return Err(io::Error::other("the running engine names another door"));
        }
        let copies = listeners
            .iter()
            .map(UnixListener::try_clone)
            .collect::<io::Result<_>>()?;
        super::supplied(owner, self.seats.as_deref(), copies).map(drop)
    }
}

/// At entry, before opening the host (which can start other programs).
pub(crate) fn listeners() -> io::Result<Vec<UnixListener>> {
    #[cfg(target_os = "linux")]
    let descriptors = "/proc/self/fd";
    #[cfg(not(target_os = "linux"))]
    let descriptors = "/dev/fd";
    let mut listeners = Vec::new();
    for entry in std::fs::read_dir(descriptors)? {
        let Ok(fd) = entry?.file_name().to_string_lossy().parse::<RawFd>() else {
            continue;
        };
        if let Some(listener) = inherited(fd)? {
            listeners.push(listener);
        }
    }
    Ok(listeners)
}

fn inherited(fd: RawFd) -> io::Result<Option<UnixListener>> {
    let mut accepting: libc::c_int = 0;
    let mut len = size_of_val(&accepting) as libc::socklen_t;
    // SAFETY: sockaddr_storage is a plain C buffer for getsockname.
    let mut address: libc::sockaddr_storage = unsafe { std::mem::zeroed() };
    let mut size = size_of_val(&address) as libc::socklen_t;
    // SAFETY: these calls copy into the sized buffers above. A descriptor which isn't an
    // inherited listening socket (including one opened during this scan) is not ours.
    unsafe {
        if libc::fcntl(fd, libc::F_GETFD) != 0
            || libc::getsockopt(
                fd,
                libc::SOL_SOCKET,
                libc::SO_ACCEPTCONN,
                (&raw mut accepting).cast(),
                &mut len,
            ) != 0
            || accepting == 0
            || libc::getsockname(fd, (&raw mut address).cast(), &mut size) != 0
            || i32::from(address.ss_family) != libc::AF_UNIX
        {
            return Ok(None);
        }
        // Own only a new duplicate. Keep both copies out of subsequent execs.
        if libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) < 0 {
            return Err(io::Error::last_os_error());
        }
        let copy = libc::fcntl(fd, libc::F_DUPFD_CLOEXEC, 3);
        if copy < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Some(UnixListener::from_raw_fd(copy)))
    }
}

/// Hand the same set to another program, without changing inheritance in the parent.
pub fn spawn(mut command: Command, listeners: &[UnixListener]) -> io::Result<Child> {
    let fds: Vec<_> = listeners.iter().map(AsRawFd::as_raw_fd).collect();
    // SAFETY: the listeners are held through spawn. Only async-signal-safe fcntl runs
    // between fork and exec; no allocation or lock.
    unsafe {
        command.pre_exec(move || {
            for &fd in &fds {
                if libc::fcntl(fd, libc::F_SETFD, 0) < 0 {
                    return Err(io::Error::last_os_error());
                }
            }
            Ok(())
        });
    }
    command.spawn()
}
