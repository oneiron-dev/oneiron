//! The program `recorded_worker.rs` starts as the device worker, compiled there by `rustc` alone: no module of the
//! crate. Its first argument is its script, one frame to say on each line and an empty line where it hears the host's
//! next one. It keeps what it heard in the file `heard` beside its socket: a frame's line, then its file's line.
#[path = "../worker_wire.rs"]
mod wire;

use std::fs::{self, File};
use std::io::Write;
use std::ops::Range;
use std::os::unix::net::UnixStream;
use std::path::Path;

fn hear(host: &mut UnixStream, heard: &mut File) -> Option<String> {
    let (frame, input) = wire::hear(host)?;
    let input = String::from_utf8(input).unwrap();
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
    let (_listener, mut host) = wire::accept(socket);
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
        wire::send(&mut host, &frame);
    }
    while hear(&mut host, &mut heard).is_some() {}
}
