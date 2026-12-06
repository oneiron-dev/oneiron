//! What stands at the door's path when a host starts: only a socket that no host answers is taken over.

use super::{Folders, PROGRAM, stop, text};
use proofs_host::output_of;
use std::os::unix::net::UnixListener;
use std::process::Command;

fn run(f: &Folders, extra: &[&str]) -> std::process::Output {
    output_of(Command::new(PROGRAM).arg("run").arg(f.data()).arg(f.keys()).args(extra))
}

/// An ordinary file at the door's path is no stale door: the host says what is in its way and the file stays.
#[test]
fn an_ordinary_file_at_the_doors_path_stays_and_the_host_says_so() {
    let f = Folders::new();
    assert!(f.make().status.success());
    std::fs::write(f.door(), b"the operator's own notes").expect("a file at the door's path");
    let refused = run(&f, &[]);
    assert_eq!(refused.status.code(), Some(1), "{}", text(&refused.stdout));
    let said = text(&refused.stderr);
    assert!(said.contains("host.door: an ordinary file is in the way of the door at") && said.contains(f.door().to_str().expect("a path in text")), "{said}");
    assert_eq!(std::fs::read(f.door()).expect("the file is still there"), b"the operator's own notes");
}

/// The same on the seats' side, and for a folder: nothing but a socket is ever removed.
#[test]
fn a_file_or_a_folder_at_the_seats_path_stays() {
    let f = Folders::new();
    assert!(f.make().status.success());
    let seats = f.seats();
    let at = seats.to_str().expect("a path in text");
    std::fs::write(&seats, b"kept").expect("a file at the seats' path");
    let refused = run(&f, &["--seats", at]);
    assert_eq!(refused.status.code(), Some(1), "{}", text(&refused.stdout));
    assert!(text(&refused.stderr).contains("an ordinary file is in the way of the door at"), "{}", text(&refused.stderr));
    assert_eq!(std::fs::read(&seats).expect("the file is still there"), b"kept");
    std::fs::remove_file(&seats).expect("the test's own file");
    std::fs::create_dir(&seats).expect("a folder at the seats' path");
    std::fs::write(seats.join("inside"), b"kept").expect("a file in it");
    let refused = run(&f, &["--seats", at]);
    assert_eq!(refused.status.code(), Some(1), "{}", text(&refused.stdout));
    assert!(text(&refused.stderr).contains("a folder is in the way of the door at"), "{}", text(&refused.stderr));
    assert_eq!(std::fs::read(seats.join("inside")).expect("the folder is still there"), b"kept");
}

/// A socket that no host answers is a stale door and is taken over; one a living host answers is refused and stays.
#[test]
fn a_stale_socket_is_taken_over_and_a_living_hosts_socket_is_not() {
    let f = Folders::new();
    assert!(f.make().status.success());
    let listening = UnixListener::bind(f.door()).expect("a socket somebody listens at");
    let refused = run(&f, &[]);
    assert_eq!(refused.status.code(), Some(1), "{}", text(&refused.stdout));
    assert!(text(&refused.stderr).contains("host.door: a host already serves the door"), "{}", text(&refused.stderr));
    assert!(f.door().exists(), "the living host's socket stays");
    drop(listening);
    assert!(f.door().exists(), "the socket nobody listens at any more is still there");
    let host = f.run();
    assert!(f.client(&["status"]).status.success(), "the new host answers at the door it took over");
    let ended = stop(&f, host);
    assert!(ended.status.success(), "{}", text(&ended.stderr));
    assert!(!f.door().exists(), "the socket is gone after the stop");
}
