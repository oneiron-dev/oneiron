//! One TCP connect that a wake can end, on the systems whose `socket(2)` takes no flags, macOS
//! among them. Linux has its own in `named` and in `duplex`.

use super::left;
use std::io;
use std::net::{SocketAddr, TcpStream};
use std::os::fd::{AsRawFd, BorrowedFd, FromRawFd, OwnedFd};
use std::time::{Duration, Instant};

/// The longest single wait of a connect: `poll(2)` counts milliseconds in an `int`.
const ONE_WAIT: Duration = Duration::from_secs(3_600);

/// Connects to `address` before `until`. Whenever something comes on `wake`, or its far end is
/// closed, `stopped` says whether the connect is given up: it then ends at once, and its socket is
/// closed ([`io::ErrorKind::Interrupted`]).
pub(super) fn connect_one(
    address: SocketAddr,
    until: Instant,
    wake: BorrowedFd<'_>,
    stopped: impl Fn() -> bool,
) -> io::Result<TcpStream> {
    let socket = socket_for(address)?;
    if !start(&socket, address)? {
        wait(&socket, until, wake, stopped)?;
    }
    socket.set_nonblocking(false)?;
    Ok(socket)
}

/// A socket for a connect to `address` that does not wait, set as the standard library sets its own
/// here: no program this host starts keeps it, and a write to a far side that is gone is an error
/// and no signal.
#[allow(unsafe_code)] // opens one descriptor, owned at once, and sets two things on it
fn socket_for(address: SocketAddr) -> io::Result<TcpStream> {
    let family = match address {
        SocketAddr::V4(_) => libc::AF_INET,
        SocketAddr::V6(_) => libc::AF_INET6,
    };
    // SAFETY: `socket(2)` takes three numbers.
    let fd = unsafe { libc::socket(family, libc::SOCK_STREAM, 0) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the descriptor was just made, and nothing else owns it.
    let socket = unsafe { OwnedFd::from_raw_fd(fd) };
    let on: libc::c_int = 1;
    let (value, size) = ((&raw const on).cast(), size_of_val(&on) as libc::socklen_t);
    // SAFETY: the descriptor is open, and `on` lives across the call that reads it.
    let set = unsafe {
        libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) == 0
            && libc::setsockopt(fd, libc::SOL_SOCKET, libc::SO_NOSIGPIPE, value, size) == 0
    };
    if !set {
        return Err(io::Error::last_os_error());
    }
    let socket = TcpStream::from(socket);
    socket.set_nonblocking(true)?;
    Ok(socket)
}

/// Starts the connect: true when it is made already.
#[allow(unsafe_code)] // one call of the C library on an address this function holds
fn start(socket: &TcpStream, address: SocketAddr) -> io::Result<bool> {
    let fd = socket.as_raw_fd();
    let answer = match address {
        SocketAddr::V4(v4) => {
            let raw = libc::sockaddr_in {
                sin_len: size_of::<libc::sockaddr_in>() as u8,
                sin_family: libc::AF_INET as libc::sa_family_t,
                sin_port: v4.port().to_be(),
                sin_addr: libc::in_addr {
                    s_addr: u32::from_ne_bytes(v4.ip().octets()),
                },
                sin_zero: [0; 8],
            };
            let size = size_of_val(&raw) as libc::socklen_t;
            // SAFETY: `raw` is a whole `sockaddr_in` that lives across the call.
            unsafe { libc::connect(fd, (&raw const raw).cast(), size) }
        }
        SocketAddr::V6(v6) => {
            let raw = libc::sockaddr_in6 {
                sin6_len: size_of::<libc::sockaddr_in6>() as u8,
                sin6_family: libc::AF_INET6 as libc::sa_family_t,
                sin6_port: v6.port().to_be(),
                sin6_flowinfo: v6.flowinfo(),
                sin6_addr: libc::in6_addr {
                    s6_addr: v6.ip().octets(),
                },
                sin6_scope_id: v6.scope_id(),
            };
            let size = size_of_val(&raw) as libc::socklen_t;
            // SAFETY: `raw` is a whole `sockaddr_in6` that lives across the call.
            unsafe { libc::connect(fd, (&raw const raw).cast(), size) }
        }
    };
    if answer == 0 {
        return Ok(true);
    }
    let error = io::Error::last_os_error();
    match error.raw_os_error() {
        Some(libc::EINPROGRESS | libc::EINTR) => Ok(false),
        _ => Err(error),
    }
}

/// Waits until the started connect of `socket` is made. `Err`: it failed, `until` passed first, or
/// it was given up.
#[allow(unsafe_code)] // one call of the C library on an array this function holds
fn wait(
    socket: &TcpStream,
    until: Instant,
    wake: BorrowedFd<'_>,
    stopped: impl Fn() -> bool,
) -> io::Result<()> {
    let awaited = [
        (socket.as_raw_fd(), libc::POLLOUT),
        (wake.as_raw_fd(), libc::POLLIN),
    ];
    loop {
        let wait = left(until).ok_or(io::ErrorKind::TimedOut)?.min(ONE_WAIT);
        let wait = wait.as_millis() as libc::c_int + 1;
        let mut fds = awaited.map(|(fd, events)| libc::pollfd {
            fd,
            events,
            revents: 0,
        });
        // SAFETY: `fds` holds two initialized entries and lives across the call.
        if unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, wait) } < 0 {
            let error = io::Error::last_os_error();
            if error.kind() != io::ErrorKind::Interrupted {
                return Err(error);
            }
            continue;
        }
        let [ended, woken] = fds.map(|fd| fd.revents != 0);
        if woken && stopped() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        if ended {
            // It is made when it ended with no error and has a far side.
            return match socket.take_error()? {
                Some(error) => Err(error),
                None => socket.peer_addr().map(drop),
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::os::fd::AsFd;
    use std::os::unix::net::UnixStream;
    use std::sync::atomic::{AtomicBool, Ordering};

    /// A wake for something else is taken and the connect goes on; given up, it ends at once, long before its
    /// deadline. A socket nobody reads, filled up, stands in for a connect nobody answers: to
    /// `poll(2)` both are not yet ready to be written to.
    #[test]
    fn a_connect_ends_when_it_is_given_up_and_at_no_other_wake() {
        let (mut full, _unread) = UnixStream::pair().unwrap();
        full.set_nonblocking(true).unwrap();
        while full.write(&[0; 4096]).is_ok() {}
        let socket = TcpStream::from(OwnedFd::from(full));
        let (wake, mut waker) = io::pipe().unwrap();
        let (woken, given_up) = (AtomicBool::new(false), AtomicBool::new(false));
        let stopped = || {
            let _ = (&wake).read(&mut [0; 64]);
            woken.store(true, Ordering::SeqCst);
            given_up.load(Ordering::SeqCst)
        };
        let until = Instant::now() + Duration::from_secs(60);
        std::thread::scope(|threads| {
            let connecting = threads.spawn(|| wait(&socket, until, wake.as_fd(), stopped));
            waker.write_all(&[1]).unwrap();
            while !woken.load(Ordering::SeqCst) && !connecting.is_finished() {
                std::thread::yield_now();
            }
            assert!(!connecting.is_finished(), "another wake ends no connect");
            given_up.store(true, Ordering::SeqCst);
            waker.write_all(&[1]).unwrap();
            let end = connecting.join().unwrap().unwrap_err();
            assert_eq!(end.kind(), io::ErrorKind::Interrupted);
        });
        assert!(left(until) > Some(Duration::from_secs(30)), "at once");
    }
}
