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

fn unix_listener(fd: RawFd) -> io::Result<bool> {
    // SAFETY: sockaddr_storage is plain C storage that permits a zeroed value.
    let mut address: libc::sockaddr_storage = unsafe { std::mem::zeroed() };
    let mut size = size_of_val(&address) as libc::socklen_t;
    // SAFETY: size gives the capacity of the live, writable address buffer.
    let rc = unsafe { libc::getsockname(fd, (&raw mut address).cast(), &mut size) };
    if rc != 0 || i32::from(address.ss_family) != libc::AF_UNIX {
        return Ok(false);
    }

    let mut accepting: libc::c_int = 0;
    let mut len = size_of_val(&accepting) as libc::socklen_t;
    // SAFETY: SO_ACCEPTCONN writes an int; len gives the size of that live buffer.
    let rc = unsafe {
        libc::getsockopt(
            fd,
            libc::SOL_SOCKET,
            libc::SO_ACCEPTCONN,
            (&raw mut accepting).cast(),
            &mut len,
        )
    };
    #[cfg(target_os = "macos")]
    if rc != 0 && io::Error::last_os_error().raw_os_error() == Some(libc::ENOPROTOOPT) {
        return crate::outside::unix_listener(fd);
    }
    Ok(rc == 0 && accepting != 0)
}

fn inherited(fd: RawFd) -> io::Result<Option<UnixListener>> {
    // SAFETY: F_GETFD takes no third argument and does not take ownership.
    if unsafe { libc::fcntl(fd, libc::F_GETFD) } != 0 || !unix_listener(fd)? {
        return Ok(None);
    }
    // Own only a new duplicate. Keep both copies out of subsequent execs.
    // SAFETY: F_SETFD takes descriptor flags as an integer.
    if unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) } < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: F_DUPFD_CLOEXEC takes an integer lower bound, not a pointer.
    let copy = unsafe { libc::fcntl(fd, libc::F_DUPFD_CLOEXEC, 3) };
    if copy < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the successful duplicate is a fresh owned descriptor for the Unix listener.
    Ok(Some(unsafe { UnixListener::from_raw_fd(copy) }))
}

/// Hand the same set to another program, without changing inheritance in the parent.
pub fn spawn(mut command: Command, listeners: &[UnixListener]) -> io::Result<Child> {
    let fds: Vec<_> = listeners.iter().map(AsRawFd::as_raw_fd).collect();
    let inherit = move || {
        for &fd in &fds {
            // SAFETY: the listeners are held through spawn; F_SETFD takes integer flags.
            if unsafe { libc::fcntl(fd, libc::F_SETFD, 0) } < 0 {
                return Err(io::Error::last_os_error());
            }
        }
        Ok(())
    };
    // SAFETY: after fork the callback only walks the prepared array and calls fcntl.
    unsafe { command.pre_exec(inherit) };
    command.spawn()
}

#[test]
fn only_a_listening_unix_stream_can_serve_a_supplied_door() {
    use std::net::TcpListener;
    use std::os::unix::net::{UnixDatagram, UnixStream};

    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("door");
    let listener = UnixListener::bind(&path).unwrap();
    let client = UnixStream::connect(path).unwrap();
    let (accepted, _) = listener.accept().unwrap();
    let datagram = UnixDatagram::bind(folder.path().join("message")).unwrap();
    let tcp = TcpListener::bind(("127.0.0.1", 0)).unwrap();

    for (fd, expected) in [
        (listener.as_raw_fd(), true),
        (client.as_raw_fd(), false),
        (accepted.as_raw_fd(), false),
        (datagram.as_raw_fd(), false),
        (tcp.as_raw_fd(), false),
    ] {
        assert_eq!(unix_listener(fd).unwrap(), expected);
        #[cfg(target_os = "macos")]
        assert_eq!(crate::outside::unix_listener(fd).unwrap(), expected);
    }
}
