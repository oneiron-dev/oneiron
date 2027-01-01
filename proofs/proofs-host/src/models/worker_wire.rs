//! Framing shared by the two standalone Linux device workers. They compile with rustc alone.
use std::fs::{self, File, Permissions};
use std::io::{Read, Seek, Write};
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};

// Linux 64-bit iovec and msghdr layouts.
#[repr(C)]
struct Buffer {
    data: *mut u8,
    len: usize,
}

#[repr(C)]
#[derive(Default)]
struct Rights {
    len: usize,
    level: i32,
    kind: i32,
    descriptor: i32,
}

#[repr(C)]
struct Message {
    name: *mut u8,
    name_len: u32,
    parts: *mut Buffer,
    parts_len: usize,
    control: *mut Rights,
    control_len: usize,
    flags: i32,
}

unsafe extern "C" {
    fn recvmsg(fd: i32, message: *mut Message, flags: i32) -> isize;
    fn fcntl(fd: i32, command: i32, ...) -> i32;
}

const F_GET_SEALS: i32 = 1034;
/// Sealed against more seals, shrinking, growing and writing.
const EVERY_SEAL: i32 = 15;

pub fn accept(socket: &str) -> (UnixListener, UnixStream) {
    assert!(
        cfg!(all(target_os = "linux", target_pointer_width = "64")),
        "worker requires the 64-bit Linux socket ABI"
    );
    let listener = UnixListener::bind(socket).unwrap();
    fs::set_permissions(socket, Permissions::from_mode(0o600)).unwrap();
    println!("ready");
    let (host, _) = listener.accept().unwrap();
    (listener, host)
}

pub fn send(host: &mut UnixStream, frame: &str) {
    host.write_all(&(frame.len() as u64).to_be_bytes()).unwrap();
    host.write_all(frame.as_bytes()).unwrap();
}

/// The host's next frame, and the bytes of the file that came with its first byte. None when the host is gone.
pub fn hear(host: &mut UnixStream) -> Option<(String, Vec<u8>)> {
    let (mut length, mut control) = ([0u8; 8], Rights::default());
    let mut part = Buffer {
        data: length.as_mut_ptr(),
        len: 1,
    };
    let mut message = Message {
        name: std::ptr::null_mut(),
        name_len: 0,
        parts: &mut part,
        parts_len: 1,
        control: &mut control,
        control_len: size_of_val(&control),
        flags: 0,
    };
    // SAFETY: every pointer names a live buffer of the length beside it.
    if unsafe { recvmsg(host.as_raw_fd(), &mut message, 0) } < 1 {
        return None;
    }
    let mut beside = Vec::new();
    if message.control_len > 0 {
        // The only ancillary message is SOL_SOCKET/SCM_RIGHTS with exactly one fd.
        const ONE_FD: usize = std::mem::offset_of!(Rights, descriptor) + size_of::<i32>();
        assert!(message.control_len >= ONE_FD);
        assert_eq!((control.len, control.level, control.kind), (ONE_FD, 1, 1));
        // SAFETY: recvmsg installed a new descriptor at the aligned control-data offset.
        // It belongs to this process, and this File is its sole owner.
        let mut file = unsafe { File::from_raw_fd(control.descriptor) };
        // SAFETY: the command reads the seals of an open file.
        let seals = unsafe { fcntl(file.as_raw_fd(), F_GET_SEALS) };
        assert_eq!(seals, EVERY_SEAL, "the file is sealed");
        assert!(file.write_all(b"x").is_err(), "the file is read only");
        file.rewind().unwrap();
        file.read_to_end(&mut beside).unwrap();
    }
    host.read_exact(&mut length[1..]).unwrap();
    let mut frame = vec![0; u64::from_be_bytes(length) as usize];
    host.read_exact(&mut frame).unwrap();
    Some((String::from_utf8(frame).unwrap(), beside))
}
