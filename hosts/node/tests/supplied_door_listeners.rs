//! The door on Unix sockets the trusted host already bound and listens on, handed over by value
//! (`Host::serve_listeners`): each listener goes to the side whose configured path its own address
//! names, a set that is not exactly right is refused whole before anything is served, and the
//! supplier's entries are never bound, changed or removed. The door the host binds itself
//! (`Host::serve_with_seats`) is served and cleaned up as before. Every wait here is bounded.

use host_node::door::{ask_waiting, door_in};
use host_node::{Host, Opening};
use serde_json::{Value, json};
use std::io::{self, Write};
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

/// A listener on an abstract name: its address names no path.
#[cfg(target_os = "linux")]
fn unnamed() -> UnixListener {
    use std::os::linux::net::SocketAddrExt;
    let name = format!("supplied-door-listeners-{}", std::process::id());
    let address = std::os::unix::net::SocketAddr::from_abstract_name(name).expect("a name");
    UnixListener::bind_addr(&address).expect("a listener on an abstract name")
}
