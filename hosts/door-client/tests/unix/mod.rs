//! One real door line per connection. The transcript keeps original bytes
//! so callers can check field order and whitespace before parsing JSON.
use std::{
    io::{BufRead, BufReader, Write},
    os::unix::net::{UnixListener, UnixStream},
    path::Path,
    thread,
};

// Wake the listener even when the client panics.
struct Stop<'a>(&'a Path);

impl Drop for Stop<'_> {
    fn drop(&mut self) {
        let _ = UnixStream::connect(self.0);
    }
}

pub fn exchange<T>(
    send: impl FnOnce(&Path) -> T,
    mut reply: impl FnMut(&str) -> Option<String> + Send,
) -> (T, Vec<String>) {
    let tmp = tempfile::tempdir_in("/tmp").unwrap();
    let path = tmp.path().join("door");
    let listener = UnixListener::bind(&path).unwrap();
    thread::scope(|scope| {
        let server = scope.spawn(move || {
            let mut transcript = Vec::new();
            for socket in listener.incoming() {
                let mut socket = socket.unwrap();
                let mut line = String::new();
                if BufReader::new(&socket).read_line(&mut line).unwrap() == 0 {
                    break;
                }
                if let Some(answer) = reply(&line) {
                    writeln!(socket, "{}", answer.trim_end_matches('\n')).unwrap();
                }
                transcript.push(line);
            }
            transcript
        });
        let stop = Stop(&path);
        let outcome = send(&path);
        drop(stop);
        (outcome, server.join().unwrap())
    })
}
