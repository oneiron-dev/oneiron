//! The worker the native supervisor starts in `neon_channel.rs`, compiled there by `rustc` alone. The bytes of the
//! model it is given on its standard input say how it behaves.
use std::fs::{self, Permissions};
use std::io::{Read, Seek, Write};
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::time::Duration;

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

/// The length of the next frame and the file that came with its first byte; none at the end.
fn header(mut socket: &UnixStream) -> Option<(usize, Option<fs::File>)> {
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
    let read = unsafe { recvmsg(socket.as_raw_fd(), &mut message, 0) };
    // SAFETY: a control message of one descriptor, which nobody else owns.
    let file =
        (message.control_len > 0).then(|| unsafe { fs::File::from_raw_fd(control[2] as i32) });
    if read < 1 {
        return None;
    }
    socket.read_exact(&mut length[1..]).unwrap();
    Some((u64::from_be_bytes(length) as usize, file))
}

fn say(mut to: impl Write, bytes: &[u8]) {
    to.write_all(bytes).and_then(|()| to.flush()).unwrap();
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mut model = Vec::new();
    std::io::stdin().read_to_end(&mut model).unwrap();
    if args[1] == "observe" {
        // SAFETY: F_GETFD reads one flag, and fails for a number that is no open file.
        let open = (3..256).filter(|fd| unsafe { fcntl(*fd, 1) } >= 0).count();
        let seen = format!(
            "env {} files {} network {}",
            std::env::vars_os().count(),
            open,
            std::net::TcpStream::connect("1.1.1.1:53").is_ok()
        );
        let sum: u64 = model.iter().map(|b| u64::from(*b)).sum();
        println!(
            r#"{{"model":"{} bytes {sum}","tokenizer":"t","template":"none","runtime":"r","features":"{seen}","backend":"cpu","library_version":"1","kernel_sha256":"0"}}"#,
            model.len()
        );
        return;
    }
    let how = String::from_utf8_lossy(&model).into_owned();
    if how == "never ready" {
        say(std::io::stdout(), b"rea");
        std::thread::sleep(Duration::from_secs(30));
    }
    let listener = (how != "no socket").then(|| UnixListener::bind(&args[3]).unwrap());
    if listener.is_some() {
        let mode = if how == "open socket" { 0o644 } else { 0o600 };
        fs::set_permissions(&args[3], Permissions::from_mode(mode)).unwrap();
    }
    say(std::io::stdout(), b"ready\n");
    let Some(listener) = listener else {
        return std::thread::sleep(Duration::from_secs(30));
    };
    let (mut socket, _) = listener.accept().unwrap();
    if how == "long answer" {
        say(&socket, &4096u64.to_be_bytes());
        say(&socket, &[b'a'; 4096]);
    }
    if how != "echo" {
        std::thread::sleep(Duration::from_secs(30));
    }
    while let Some((length, file)) = header(&socket) {
        let mut said = vec![0; length];
        socket.read_exact(&mut said).unwrap();
        if let Some(mut file) = file {
            assert!(file.write_all(b"x").is_err(), "the region is read only");
            file.rewind().unwrap();
            said.push(b'+');
            let mut region = [0; 64];
            let read = file.read(&mut region).unwrap();
            said.extend(&region[..read]);
        }
        say(&socket, &(said.len() as u64).to_be_bytes());
        say(&socket, &said);
    }
}
