//! The door on Unix sockets the trusted host already bound and listens on, handed over by value
//! (`Host::serve_listeners`): each listener goes to the side whose configured path its own address
//! names, a set that is not exactly right is refused whole before anything is served, and the
//! supplier's entries are never bound, changed or removed. The door the host binds itself
//! (`Host::serve_with_seats`) is served and cleaned up as before. Every wait here is bounded.

use host_node::door::{NOT_THE_OWNERS_SIDE, ask_waiting, door_in};
use host_node::{Host, Opening};
use serde_json::{Value, json};
use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// The bound of every wait of these tests.
const WAIT: Duration = Duration::from_secs(30);

/// A host's two folders in a temporary folder, and the paths of its door there.
struct Folders {
    dir: tempfile::TempDir,
}

impl Folders {
    fn new() -> Folders {
        Folders {
            dir: tempfile::tempdir().expect("a temporary folder"),
        }
    }
    fn data(&self) -> PathBuf {
        self.dir.path().join("vault")
    }
    fn keys(&self) -> PathBuf {
        self.dir.path().join("keys")
    }
    /// The Owner's side: `<keys>/door`.
    fn owner(&self) -> PathBuf {
        door_in(&self.keys())
    }
    /// The seats' side: `<vault>/seats-door`.
    fn seats(&self) -> PathBuf {
        self.data().join("seats-door")
    }
}

/// What the host's own thread runs on it.
type Job = Box<dyn FnOnce(&mut Host) -> io::Result<()> + Send>;

/// A host opened on a thread of its own, which runs the jobs it is handed one after the other and
/// tells how each ended. Dropped, it closes the host before its folders go.
struct HostThread {
    jobs: Option<mpsc::Sender<Job>>,
    ended: mpsc::Receiver<io::Result<()>>,
    closed: mpsc::Receiver<()>,
}

impl HostThread {
    fn open(f: &Folders) -> HostThread {
        let opening = (f.data(), f.keys());
        let (jobs, taken) = mpsc::channel::<Job>();
        let (tell, ended) = mpsc::channel();
        let (closing, closed) = mpsc::channel();
        std::thread::spawn(move || {
            let (data, keys) = opening;
            let opening = Opening::on_this_machine(data, keys);
            let opened = Host::open(Opening {
                first_person: "Ann".into(),
                ..opening
            });
            let mut host = opened.unwrap_or_else(|refusal| panic!("the vault opens: {refusal}"));
            let _ = tell.send(Ok(()));
            for job in taken {
                let _ = tell.send(job(&mut host));
            }
            host.close();
            let _ = closing.send(());
        });
        let host = HostThread {
            jobs: Some(jobs),
            ended,
            closed,
        };
        host.ended().expect("the host is open");
        host
    }

    /// Hands the host's thread `job`.
    fn run(&self, job: impl FnOnce(&mut Host) -> io::Result<()> + Send + 'static) {
        let jobs = self.jobs.as_ref().expect("the host's thread");
        jobs.send(Box::new(job))
            .expect("the host's thread takes the job");
    }

    /// How the job the host's thread was handed ended.
    fn ended(&self) -> io::Result<()> {
        self.ended
            .recv_timeout(WAIT)
            .expect("the host's thread answers within the wait")
    }
}

impl Drop for HostThread {
    fn drop(&mut self) {
        drop(self.jobs.take());
        if !std::thread::panicking() {
            assert!(
                self.closed.recv_timeout(WAIT).is_ok(),
                "the host closes within the wait"
            );
        }
    }
}

/// A listener the trusted host binds at `at`, its entry then at `mode`; an entry an earlier
/// listener left there is the supplier's own to take away first.
fn listen(at: &Path, mode: u32) -> UnixListener {
    if std::fs::symlink_metadata(at).is_ok() {
        std::fs::remove_file(at).expect("the supplier takes its stale entry away");
    }
    let listener = UnixListener::bind(at).unwrap_or_else(|e| panic!("{}: {e}", at.display()));
    std::fs::set_permissions(at, std::fs::Permissions::from_mode(mode)).expect("the mode");
    listener
}

/// What names the entry at `at` and what it allows: its device, inode, kind and mode, and the
/// time of its last change of state (a chmod or a rename moves it). `None`: no entry.
fn entry(at: &Path) -> Option<(u64, u64, u32, i64, i64)> {
    let found = std::fs::symlink_metadata(at).ok()?;
    Some((
        found.dev(),
        found.ino(),
        found.mode(),
        found.ctime(),
        found.ctime_nsec(),
    ))
}

/// One request on a connection of its own to `door`, and its answer.
fn ask(door: &Path, method: &str, params: Value) -> Value {
    let asked = ask_waiting(door, method, &params, WAIT);
    asked.unwrap_or_else(|e| panic!("{method} at {}: {e}", door.display()))
}

/// The status one side of the door answers.
fn status(door: &Path) -> Value {
    let answer = ask(door, "status", json!({}));
    assert!(
        answer["result"]["machine"].is_string(),
        "{}: {answer}",
        door.display()
    );
    answer["result"].clone()
}

/// A call of `people.read` that presents no caller: it asks to borrow this machine's key.
fn read_people() -> Value {
    json!({"verb": "people.read", "args": null})
}

/// The word of the refusal `answer` is.
fn word(answer: &Value) -> &str {
    let word = answer["error"]["data"]["word"].as_str();
    word.unwrap_or_else(|| panic!("a refusal with its word: {answer}"))
}

/// The Owner's stop, answered.
fn stop(owner: &Path) {
    let stopped = ask(owner, "stop", json!({}));
    assert_eq!(stopped["result"]["stopping"], true, "{stopped}");
}

/// A connection to `door` with a request written on it while nothing takes it from the queue.
fn queued(door: &Path, method: &str) -> UnixStream {
    let mut stream = UnixStream::connect(door).expect("a connection in the listener's queue");
    stream.set_read_timeout(Some(WAIT)).expect("a bounded read");
    let line = json!({"jsonrpc": "2.0", "id": "queued", "method": method, "params": {}});
    writeln!(stream, "{line}").expect("the request is written");
    stream
}

/// The answer to what was queued on `stream`; `None` when the connection ended unanswered.
fn answer_of(stream: UnixStream) -> Option<Value> {
    let mut line = String::new();
    match BufReader::new(stream).read_line(&mut line) {
        Ok(0) => None,
        Ok(_) => Some(serde_json::from_str(&line).expect("the answer is JSON")),
        Err(e) if e.kind() == io::ErrorKind::ConnectionReset => None,
        Err(e) => panic!("the queued request ends within the wait: {e}"),
    }
}

/// Waits until something answers at `door`.
fn served(door: &Path) {
    let start = Instant::now();
    while UnixStream::connect(door).is_err() {
        assert!(
            start.elapsed() < WAIT,
            "{} answers within the wait",
            door.display()
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Hands `listeners` over for `owner` and `seats` and holds the host to its refusal:
/// `InvalidInput`, and no entry at a path it names changed.
fn refused(
    host: &HostThread,
    case: &str,
    owner: &Path,
    seats: Option<&Path>,
    given: Vec<UnixListener>,
) {
    let named: Vec<&Path> = [Some(owner), seats].into_iter().flatten().collect();
    let before: Vec<_> = named.iter().map(|at| entry(at)).collect();
    let (owner, seats) = (owner.to_path_buf(), seats.map(Path::to_path_buf));
    host.run(move |host| host.serve_listeners(&owner, seats.as_deref(), given));
    let ended = host.ended();
    let kind = ended.as_ref().err().map(io::Error::kind);
    assert_eq!(kind, Some(io::ErrorKind::InvalidInput), "{case}: {ended:?}");
    let after: Vec<_> = named.iter().map(|at| entry(at)).collect();
    assert_eq!(after, before, "{case}: no entry changed");
}

/// Both sides bound by the trusted host at mode 0600, a request queued at each before the
/// hand-over, the seats' listener handed first: each goes to its side by its own path, the queued
/// requests are answered, the seats' side keeps its rules and the host keeps serving, and the
/// Owner's stop ends the serving with the supplier's entries as they were and the listeners let go.
#[test]
fn supplied_listeners_serve_each_side_by_its_own_path() {
    let f = Folders::new();
    let host = HostThread::open(&f);
    let (owner, seats) = (f.owner(), f.seats());
    let listeners = vec![listen(&seats, 0o600), listen(&owner, 0o600)];
    let before = [entry(&owner), entry(&seats)];
    let waiting = [queued(&owner, "status"), queued(&seats, "status")];
    let (at, seats_at) = (owner.clone(), seats.clone());
    host.run(move |host| host.serve_listeners(&at, Some(&seats_at), listeners));
    for queued in waiting {
        let answer = answer_of(queued).expect("the queued request is answered");
        assert!(answer["result"]["machine"].is_string(), "{answer}");
    }
    assert_eq!(
        status(&owner)["machine"],
        status(&seats)["machine"],
        "one host, two sides"
    );
    let commit = status(&seats)["commit"].clone();
    // The seats' side never lends this machine's key, takes units, pairs as the Owner or stops.
    let owners_alone = [
        ("call", read_people()),
        ("give", json!({})),
        ("answer_pairing", json!({})),
        ("stop", json!({})),
    ];
    for (method, params) in owners_alone {
        let answer = ask(&seats, method, params);
        assert_eq!(
            word(&answer),
            NOT_THE_OWNERS_SIDE,
            "{method} at the seats' side: {answer}"
        );
    }
    assert_eq!(status(&seats)["commit"], commit, "nothing reached the Gate");
    // The Owner's side lends this machine's key, and the host still serves both sides.
    let read = ask(&owner, "call", read_people());
    assert_eq!(read["result"]["answer"], "done", "{read}");
    status(&seats);
    stop(&owner);
    host.ended().expect("the serving ends well");
    assert_eq!(
        [entry(&owner), entry(&seats)],
        before,
        "the supplier's entries are as they were"
    );
    for at in [&owner, &seats] {
        let reached = UnixStream::connect(at);
        assert!(
            reached.is_err(),
            "the listener at {} was let go",
            at.display()
        );
    }
}

/// The Owner's side alone, with no seats' side: one listener for `<keys>/door` is enough, what was
/// queued and what comes later are answered, and the stop leaves the entry as it was.
#[test]
fn the_owners_side_alone_is_served() {
    let f = Folders::new();
    let host = HostThread::open(&f);
    let owner = f.owner();
    let listener = listen(&owner, 0o600);
    let before = entry(&owner);
    let waiting = queued(&owner, "status");
    let at = owner.clone();
    host.run(move |host| host.serve_listeners(&at, None, vec![listener]));
    let answer = answer_of(waiting).expect("the queued request is answered");
    assert!(answer["result"]["machine"].is_string(), "{answer}");
    let read = ask(&owner, "call", read_people());
    assert_eq!(read["result"]["answer"], "done", "{read}");
    assert_eq!(entry(&f.seats()), None, "no seats' side is made");
    stop(&owner);
    host.ended().expect("the serving ends well");
    assert_eq!(entry(&owner), before, "the supplier's entry is as it was");
}

/// A listener handed over in nonblocking mode is served like any other, connection after
/// connection, and a side nobody calls does not hold the Owner's stop up: its acceptor ends with
/// the serving and lets its listener go.
#[test]
fn a_nonblocking_listener_is_served_and_an_idle_side_ends_at_the_stop() {
    let f = Folders::new();
    let host = HostThread::open(&f);
    let (owner, seats) = (f.owner(), f.seats());
    let nonblocking = listen(&owner, 0o600);
    nonblocking
        .set_nonblocking(true)
        .expect("a nonblocking listener");
    let idle = listen(&seats, 0o600);
    let before = [entry(&owner), entry(&seats)];
    let waiting = queued(&owner, "status");
    let (at, seats_at) = (owner.clone(), seats.clone());
    host.run(move |host| host.serve_listeners(&at, Some(&seats_at), vec![idle, nonblocking]));
    assert!(
        answer_of(waiting).is_some(),
        "the queued request is answered"
    );
    for _ in 0..5 {
        status(&owner);
    }
    let read = ask(&owner, "call", read_people());
    assert_eq!(read["result"]["answer"], "done", "{read}");
    stop(&owner);
    host.ended().expect("the serving ends with an idle side");
    assert_eq!(
        [entry(&owner), entry(&seats)],
        before,
        "the supplier's entries are as they were"
    );
    for at in [&owner, &seats] {
        let reached = UnixStream::connect(at);
        assert!(
            reached.is_err(),
            "the listener at {} was let go",
            at.display()
        );
    }
}

/// Each set that is not exactly one listener at mode 0600 for each configured absolute path is
/// refused whole, before anything serves: missing, duplicate, foreign and extra listeners, a wrong
/// mode, a relative or shared path, a link or a file in place of the socket, a listener with no
/// path. No entry changes, a request queued at a refused listener is never answered, and the same
/// host then serves a right set.
#[test]
fn a_wrong_set_is_refused_whole_and_the_host_serves_a_right_one_after() {
    let f = Folders::new();
    let host = HostThread::open(&f);
    let (owner, seats) = (f.owner(), f.seats());
    let elsewhere = f.dir.path().join("elsewhere");
    std::fs::create_dir(&elsewhere).expect("another folder");
    let foreign = elsewhere.join("door");

    refused(&host, "no listener at all", &owner, None, Vec::new());
    let alone = listen(&owner, 0o600);
    let unanswered = queued(&owner, "status");
    refused(
        &host,
        "no listener for the seats' side",
        &owner,
        Some(&seats),
        vec![alone],
    );
    assert_eq!(answer_of(unanswered), None, "a refused set serves nothing");
    let twice = listen(&owner, 0o600);
    let again = twice.try_clone().expect("the same listener again");
    refused(
        &host,
        "two listeners at one path",
        &owner,
        None,
        vec![twice, again],
    );
    let stranger = listen(&foreign, 0o600);
    refused(
        &host,
        "a listener at another path",
        &owner,
        None,
        vec![stranger],
    );
    let beside = vec![listen(&owner, 0o600), listen(&foreign, 0o600)];
    refused(
        &host,
        "another path beside the right one",
        &owner,
        None,
        beside,
    );
    let extra = vec![listen(&seats, 0o600), listen(&owner, 0o600)];
    refused(
        &host,
        "a seats' listener with no seats' side",
        &owner,
        None,
        extra,
    );
    let open_mode = listen(&owner, 0o644);
    refused(
        &host,
        "the Owner's socket at mode 644",
        &owner,
        None,
        vec![open_mode],
    );
    let group_mode = vec![listen(&seats, 0o660), listen(&owner, 0o600)];
    refused(
        &host,
        "the seats' socket at mode 660",
        &owner,
        Some(&seats),
        group_mode,
    );
    let relative = Path::new("keys/door");
    refused(
        &host,
        "a relative path",
        relative,
        None,
        vec![listen(&owner, 0o600)],
    );
    let shared = vec![listen(&owner, 0o600)];
    refused(
        &host,
        "one path for both sides",
        &owner,
        Some(&owner),
        shared,
    );

    // A link stands where the seats' socket was bound, to that socket.
    let linked = vec![listen(&owner, 0o600), listen(&seats, 0o600)];
    let moved = f.dir.path().join("moved-seats");
    std::fs::rename(&seats, &moved).expect("the socket moves");
    std::os::unix::fs::symlink(&moved, &seats).expect("a link to it");
    refused(
        &host,
        "a link at the seats' path",
        &owner,
        Some(&seats),
        linked,
    );
    // A file stands where the Owner's socket was bound.
    let covered = listen(&owner, 0o600);
    std::fs::remove_file(&owner).expect("the socket's entry goes");
    std::fs::write(&owner, b"").expect("a file in its place");
    std::fs::set_permissions(&owner, std::fs::Permissions::from_mode(0o600)).expect("the mode");
    refused(
        &host,
        "a file at the Owner's path",
        &owner,
        None,
        vec![covered],
    );
    #[cfg(target_os = "linux")]
    refused(
        &host,
        "a listener with no path",
        &owner,
        None,
        vec![unnamed()],
    );

    // The host is as it was: it serves a right set, the request queued before it included.
    let right = vec![listen(&seats, 0o600), listen(&owner, 0o600)];
    let waiting = queued(&seats, "status");
    let (at, seats_at) = (owner.clone(), seats.clone());
    host.run(move |host| host.serve_listeners(&at, Some(&seats_at), right));
    assert!(
        answer_of(waiting).is_some(),
        "the queued request is answered"
    );
    assert_eq!(
        status(&owner)["machine"],
        status(&seats)["machine"],
        "one host, two sides"
    );
    stop(&owner);
    host.ended().expect("the serving ends well");
}

/// A listener on an abstract name: its address names no path.
#[cfg(target_os = "linux")]
fn unnamed() -> UnixListener {
    use std::os::linux::net::SocketAddrExt;
    let name = format!("supplied-door-listeners-{}", std::process::id());
    let address = std::os::unix::net::SocketAddr::from_abstract_name(name).expect("a name");
    UnixListener::bind_addr(&address).expect("a listener on an abstract name")
}

/// The door the host binds itself is served on both sides as before, and the stop removes the
/// sockets it bound.
#[test]
fn a_door_the_host_binds_itself_is_served_and_cleaned_up() {
    let f = Folders::new();
    let host = HostThread::open(&f);
    let (owner, seats) = (f.owner(), f.seats());
    let (at, seats_at) = (owner.clone(), seats.clone());
    host.run(move |host| host.serve_with_seats(&at, Some(&seats_at)));
    served(&owner);
    served(&seats);
    assert_eq!(
        status(&owner)["machine"],
        status(&seats)["machine"],
        "one host, two sides"
    );
    let lent = ask(&seats, "call", read_people());
    assert_eq!(word(&lent), NOT_THE_OWNERS_SIDE, "{lent}");
    stop(&owner);
    host.ended().expect("the serving ends well");
    assert_eq!(
        (entry(&owner), entry(&seats)),
        (None, None),
        "the sockets it bound are gone"
    );
}
