//! Standalone Darwin fixture, built with rustc inside the Seatbelt test.
use std::fs::{self, File, Permissions};
use std::io::{self, Read, Seek, Write};
use std::net::{SocketAddr, TcpStream};
use std::os::fd::{AsFd, AsRawFd, FromRawFd, RawFd};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::time::Duration;

// Darwin sys/socket.h, including its 32-bit socklen_t and four-byte CMSG alignment.
const F_GETFL: i32 = 3;
const O_ACCMODE: i32 = 3;
const O_RDONLY: i32 = 0;
const SOL_SOCKET: i32 = 0xffff;
const SCM_RIGHTS: i32 = 1;
const MSG_CTRUNC: i32 = 0x20;

#[repr(C)]
struct IoVec {
    base: *mut u8,
    len: usize,
}
#[repr(C)]
struct MsgHdr {
    name: *mut u8,
    name_len: u32,
    iov: *mut IoVec,
    iov_len: i32,
    control: *mut Rights,
    control_len: u32,
    flags: i32,
}
#[repr(C)]
#[derive(Default)]
struct Rights {
    len: u32,
    level: i32,
    kind: i32,
    fd: RawFd,
}
const RIGHTS_LEN: u32 = size_of::<Rights>() as u32;
const _: () = assert!(RIGHTS_LEN == 16);

unsafe extern "C" {
    fn fcntl(fd: RawFd, cmd: i32, ...) -> i32;
    fn geteuid() -> u32;
    fn getpeereid(fd: RawFd, euid: *mut u32, egid: *mut u32) -> i32;
    fn recvmsg(fd: RawFd, msg: *mut MsgHdr, flags: i32) -> isize;
}

fn read_only(mut file: File) -> io::Result<Vec<u8>> {
    // SAFETY: file owns the descriptor. F_GETFL needs no variadic argument.
    let flags = unsafe { fcntl(file.as_raw_fd(), F_GETFL) };
    assert!(flags >= 0 && flags & O_ACCMODE == O_RDONLY);
    assert!(file.write(&[0]).is_err());
    file.rewind()?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    Ok(bytes)
}

fn receive(stream: &mut UnixStream) -> io::Result<Option<String>> {
    // The supervisor attaches one read-only region to the first header byte.
    let mut header = [0; 8];
    let mut iov = IoVec {
        base: header.as_mut_ptr(),
        len: 1,
    };
    let mut rights = Rights::default();
    let mut msg = MsgHdr {
        name: std::ptr::null_mut(),
        name_len: 0,
        iov: &raw mut iov,
        iov_len: 1,
        control: &raw mut rights,
        control_len: RIGHTS_LEN,
        flags: 0,
    };
    // SAFETY: header, iov and the aligned control buffer remain writable for the call.
    match unsafe { recvmsg(stream.as_raw_fd(), &raw mut msg, 0) } {
        0 => return Ok(None),
        1 => {}
        _ => return Err(io::Error::last_os_error()),
    }
    assert_eq!(msg.flags & MSG_CTRUNC, 0);
    assert_eq!((msg.control_len, rights.len), (RIGHTS_LEN, RIGHTS_LEN));
    assert_eq!((rights.level, rights.kind), (SOL_SOCKET, SCM_RIGHTS));
    assert!(rights.fd >= 0);
    // SAFETY: the checked SCM_RIGHTS message installed a new descriptor owned by this
    // process. Take it once so subsequent read failures also close it.
    let region = unsafe { File::from_raw_fd(rights.fd) };
    stream.read_exact(&mut header[1..])?;
    assert_eq!(u64::from_be_bytes(header), 8);
    let mut payload = [0; 8];
    stream.read_exact(&mut payload)?;
    assert_eq!(&payload, b"generate");
    Ok(Some(String::from_utf8(read_only(region)?).unwrap()))
}

fn main() -> io::Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [a, canary, b, write, c, port, mode, config, rest @ ..] = args.as_slice() else {
        panic!("missing worker arguments")
    };
    assert_eq!(
        (a.as_str(), b.as_str(), c.as_str()),
        ("--canary-file", "--canary-write", "--loopback-port")
    );
    let address = SocketAddr::from(([127, 0, 0, 1], port.parse::<u16>().unwrap()));
    let probe = || {
        let read = fs::read(canary).is_ok();
        let write = fs::write(write, b"bad").is_ok();
        let delete = fs::remove_file(canary).is_ok();
        let tcp = TcpStream::connect_timeout(&address, Duration::from_millis(500)).is_ok();
        format!(
            r#""canary_read":{read},"canary_write":{write},"canary_delete":{delete},"tcp_connect":{tcp}"#
        )
    };
    let model = read_only(io::stdin().as_fd().try_clone_to_owned()?.into())?;
    File::open("/dev/urandom")?.read_exact(&mut [0; 8])?;
    fs::read(config)?;
    if mode == "observe" {
        assert!(rest.is_empty());
        println!(
            r#"{{"model_len":{},"model_ro":true,"urandom_ok":true,{}}}"#,
            model.len(),
            probe()
        );
        return Ok(());
    }
    assert_eq!(mode, "serve");
    let [socket] = rest else {
        panic!("missing socket")
    };
    let listener = UnixListener::bind(socket)?;
    fs::set_permissions(socket, Permissions::from_mode(0o600))?;
    println!("ready");
    io::stdout().flush()?;
    let (mut stream, _) = listener.accept()?;
    let (mut user, mut group) = (u32::MAX, u32::MAX);
    // SAFETY: this is a connected Unix socket with two writable uid_t/gid_t outputs.
    let result = unsafe { getpeereid(stream.as_raw_fd(), &raw mut user, &raw mut group) };
    assert_eq!(result, 0);
    // SAFETY: geteuid takes no arguments.
    assert_eq!(user, unsafe { geteuid() });
    while let Some(prompt) = receive(&mut stream)? {
        let response = format!(r#"{{"prompt":{prompt:?},"region_ro":true,{}}}"#, probe());
        stream.write_all(&(response.len() as u64).to_be_bytes())?;
        stream.write_all(response.as_bytes())?;
    }
    Ok(())
}
