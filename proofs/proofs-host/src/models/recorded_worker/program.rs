//! The program `recorded_worker.rs` starts as the device worker, compiled there by `rustc` alone: no module of the
//! crate. Its first argument is its script, one frame to say on each line and an empty line where it hears the host's
//! next one. It keeps what it heard in the file `heard` beside its socket: a frame's line, then its file's line.
use std::fs::{self, File, Permissions};
use std::io::{Read, Seek, Write};
use std::ops::Range;
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;

#[repr(C)]
struct Message {
    name: *mut u8,
    name_len: u32,
    parts: *mut (*mut u8, usize),
    parts_len: usize,
    control: *mut u8,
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

/// Hears the host's next frame and keeps it, with the text of the file that came with its first byte. None when the
/// host is gone.
fn hear(host: &mut UnixStream, heard: &mut File) -> Option<String> {
    let (mut length, mut control) = ([0u8; 8], [0u64; 4]);
    let mut part = (length.as_mut_ptr(), 1);
    let mut message = Message {
        name: std::ptr::null_mut(),
        name_len: 0,
        parts: &mut part,
        parts_len: 1,
        control: control.as_mut_ptr().cast(),
        control_len: size_of_val(&control),
        flags: 0,
    };
    // SAFETY: every pointer names a live buffer of the length beside it.
    if unsafe { recvmsg(host.as_raw_fd(), &mut message, 0) } < 1 {
        return None;
    }
    let mut input = String::new();
    if message.control_len > 0 {
        // SAFETY: a control message of one descriptor, which nobody else owns.
        let mut file = unsafe { File::from_raw_fd(control[2] as i32) };
        // SAFETY: the command reads the seals of an open file.
        let seals = unsafe { fcntl(file.as_raw_fd(), F_GET_SEALS) };
        assert_eq!(seals, EVERY_SEAL, "the file is sealed");
        assert!(file.write_all(b"x").is_err(), "the file is read only");
        file.rewind().unwrap();
        file.read_to_string(&mut input).unwrap();
    }
    host.read_exact(&mut length[1..]).unwrap();
    let mut frame = vec![0; u64::from_be_bytes(length) as usize];
    host.read_exact(&mut frame).unwrap();
    let frame = String::from_utf8(frame).unwrap();
    heard
        .write_all(format!("{frame}\n{input}\n").as_bytes())
        .unwrap();
    Some(frame)
}

/// Where a frame's text has its request's number.
fn number(frame: &str) -> Range<usize> {
    let key = "\"request_id\":";
    let from = frame.find(key).unwrap() + key.len();
    let digits = frame[from..].bytes().take_while(u8::is_ascii_digit);
    from..from + digits.count()
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let [_, script, _, config, socket] = &args[..] else {
        panic!("a script, serve, a config and a socket");
    };
    let config = fs::read_to_string(config).unwrap();
    assert!(config.contains(r#""mode":"device""#), "a device's start");
    let listener = UnixListener::bind(socket).unwrap();
    fs::set_permissions(socket, Permissions::from_mode(0o600)).unwrap();
    println!("ready");
    let (mut host, _) = listener.accept().unwrap();
    let mut heard = File::create(Path::new(socket).with_file_name("heard")).unwrap();
    let mut asked = String::new();
    for line in script.lines() {
        if line.is_empty() {
            let Some(frame) = hear(&mut host, &mut heard) else {
                return;
            };
            asked = frame;
            continue;
        }
        // The recorded frame, under the number this host gave the request.
        let mut frame = line.to_string();
        frame.replace_range(number(line), &asked[number(&asked)]);
        host.write_all(&(frame.len() as u64).to_be_bytes()).unwrap();
        host.write_all(frame.as_bytes()).unwrap();
    }
    while hear(&mut host, &mut heard).is_some() {}
}
