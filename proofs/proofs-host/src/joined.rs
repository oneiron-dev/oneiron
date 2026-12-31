//! Two machines of one vault, each served by the program itself ([`Home`]): the first, where the vault was made, and a
//! second that joined it as an Owner joins a machine of his, at the level every joining machine starts with. The link
//! between them is cut and mended by the test:
//!
//! ```text
//! let pair = Joined::with(&["notes"]);
//! let mia = pair.member("mia");
//! pair.cut();
//! pair.second.by(&mia, "notes.create", note("observation", "Glaze", "The blue one runs.", &[]));
//! pair.mend();
//! ```

use crate::output_of;
use crate::program::{Home, Seat, fed, output, said, text, wait_for};
use host_node::door;
use serde_json::{Value, json};
use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::os::unix::fs::symlink;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

/// Where a machine finds the other one's door, in its own folder: a symlink while the link is up, nothing while it is
/// cut. The program goes there anew for every hand-over and every fetch.
const OTHER: &str = "other-machine";

pub struct Joined {
    /// The machine the vault was made on: its home.
    pub first: Home,
    /// The machine that joined.
    pub second: Home,
}

impl Joined {
    /// A vault with these packs installed and a second machine in it, the link between the two up.
    pub fn with(packs: &[&str]) -> Joined {
        let (first, second) = (Home::with(packs), Home::unmade(&[]));
        let mut make = second.program();
        make.arg("make").arg(second.machine.data());
        said(output_of(make.arg(second.machine.keys()).arg("--joining")));
        let mut pair = Joined { first, second };
        pair.mend();
        let home = pair.first.status["machine"].clone();
        finds(&mut pair.second, &home);
        pair.second.open();

        // The Owner shows a link at the first machine, the second answers it, and he takes the answer in at the first.
        let whole = json!({
            "reach": "Vault",
            "answer": {"owner": pair.first.first_person(), "class": "Yours"},
            "temporary": null,
        });
        let link = pair
            .first
            .owner_act(&Value::Null, "machine.show_link", whole);
        let mut answers = pair.second.program();
        let answer = fed(
            answers.args(["pair", "answer"]),
            link.to_string().as_bytes(),
        );
        let answer: Value = serde_json::from_str(&said(answer)).expect("the answer to the link");
        let redeem = json!({
            "verb": "machine.redeem", "args_raw": answer["output_raw"], "call": door::fresh_name(),
        });
        output(pair.first.ask("call", redeem));

        finds(&mut pair.first, &answer["machine"]);
        pair.first.restart();
        pair.second.status = wait_for("the second machine to join", || {
            let status = pair.second.ask("status", json!({}))["result"].take();
            (status["joined"] == true).then_some(status)
        });
        pair.second.place = pair.first.place.clone();
        pair
    }

    /// No byte passes between the two machines from now on.
    pub fn cut(&self) {
        for home in [&self.first, &self.second] {
            std::fs::remove_file(home.file(OTHER)).expect("the link was up");
        }
    }

    /// The link is up.
    pub fn mend(&self) {
        for (home, other) in [(&self.first, &self.second), (&self.second, &self.first)] {
            symlink(&other.door, home.file(OTHER)).expect("the link was cut");
        }
    }

    /// A person let in at the first machine, a member of the home's world with a key of their own, once the second
    /// machine answers them too.
    pub fn member(&self, label: &str) -> Seat {
        let person = self.first.person(label);
        self.first.member(&person);
        let place = &self.second.place;
        wait_for("the second machine to know them", || {
            let rooms = self
                .second
                .call_as(&person, place, "scope.read_rooms", Value::Null);
            (rooms["result"]["answer"] == "done").then_some(())
        });
        person
    }

    /// Waits until the second machine names to `who`, among what there is, the thing of this title, opened there or not.
    /// What the first machine wrote before it is there too.
    pub fn named(&self, who: &Seat, title: &str) {
        wait_for(title, || {
            let index = self.second.by(who, "replica.thin_index", json!({}));
            let items = index["items"].as_array().expect("a list of what there is");
            items
                .iter()
                .any(|item| item["title"] == title)
                .then_some(())
        });
    }
}

/// From its next start on, this machine's program finds the other machine's door by the link.
fn finds(home: &mut Home, other: &Value) {
    let path = format!("{}={}", text(other), home.file(OTHER).display());
    home.flags = vec!["--peer".into(), path];
}

/// Controllable loopback TCP proxy between two hosts' outside WebSocket doors: captures every raw
/// byte crossing in either direction, counts accepted TCP connections, and deterministically cuts
/// and mends the link with no sleeps.
pub struct TcpLink {
    addr: std::net::SocketAddr,
    state: Arc<TcpLinkState>,
    acceptor: Option<std::thread::JoinHandle<()>>,
}

struct ActiveProxyConn {
    sockets: Arc<ProxySockets>,
    worker: std::thread::JoinHandle<()>,
}

struct ProxySockets {
    client: TcpStream,
    server: OnceLock<TcpStream>,
}

struct TcpLinkState {
    open: AtomicBool,
    stop: AtomicBool,
    accepted: AtomicUsize,
    captured: Mutex<Vec<u8>>,
    active: Mutex<Vec<ActiveProxyConn>>,
    closed_events: (Mutex<usize>, std::sync::Condvar),
}

impl TcpLink {
    /// Binds a loopback TCP listener forwarding connections to `target`.
    pub fn to(target: String) -> Self {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind loopback TcpLink");
        let addr = listener.local_addr().expect("TcpLink local_addr");
        let state = Arc::new(TcpLinkState {
            open: AtomicBool::new(true),
            stop: AtomicBool::new(false),
            accepted: AtomicUsize::new(0),
            captured: Mutex::new(Vec::new()),
            active: Mutex::new(Vec::new()),
            closed_events: (Mutex::new(0), std::sync::Condvar::new()),
        });
        let state_bg = Arc::clone(&state);
        let acceptor = std::thread::spawn(move || {
            while !state_bg.stop.load(Ordering::SeqCst) {
                let Ok((client, _)) = listener.accept() else {
                    break;
                };
                let mut active = state_bg.active.lock().unwrap();
                if state_bg.stop.load(Ordering::SeqCst) {
                    break;
                }
                if !state_bg.open.load(Ordering::SeqCst) {
                    continue;
                }
                // Count and register even a dial that has not sent its first byte yet. A cut
                // must wake that reader too, without blocking the acceptor on a silent peer.
                state_bg.accepted.fetch_add(1, Ordering::SeqCst);
                let sockets = Arc::new(ProxySockets {
                    client,
                    server: OnceLock::new(),
                });
                let conn = Arc::clone(&sockets);
                let state = Arc::clone(&state_bg);
                let target = target.clone();
                let worker = std::thread::spawn(move || {
                    let _ = conn.forward(&target, &state);
                    conn.shutdown();
                    let (lock, cvar) = &state.closed_events;
                    *lock.lock().unwrap() += 1;
                    cvar.notify_all();
                });
                active.push(ActiveProxyConn { sockets, worker });
            }
        });
        Self {
            addr,
            state,
            acceptor: Some(acceptor),
        }
    }

    /// Loopback `ip:port` address to pass as `--peer <machine>=<addr>`.
    pub fn addr(&self) -> String {
        self.addr.to_string()
    }

    /// Number of client TCP connections accepted while open, including failed handshakes.
    pub fn accepted_count(&self) -> usize {
        self.state.accepted.load(Ordering::SeqCst)
    }

    /// Snapshot of every raw byte forwarded in either direction so far.
    pub fn captured_bytes(&self) -> Vec<u8> {
        self.state.captured.lock().unwrap().clone()
    }

    /// Deterministically cuts every active forwarded connection and refuses new ones until
    /// [`TcpLink::mend`].
    pub fn cut(&self) {
        let conns = {
            let mut active = self.state.active.lock().unwrap();
            self.state.open.store(false, Ordering::SeqCst);
            std::mem::take(&mut *active)
        };
        for conn in conns {
            conn.sockets.shutdown();
            let _ = conn.worker.join();
        }
    }

    /// Allows new forwarded connections again.
    pub fn mend(&self) {
        self.state.open.store(true, Ordering::SeqCst);
    }

    /// Blocks until at least `target_count` accepted connections have closed.
    pub fn wait_for_closed_count(&self, target_count: usize) {
        let (lock, cvar) = &self.state.closed_events;
        let deadline = std::time::Instant::now() + crate::program::PATIENCE;
        let mut count = lock.lock().unwrap();
        while *count < target_count {
            let remaining = deadline
                .checked_duration_since(std::time::Instant::now())
                .expect("timed out waiting for TcpLink connection to close");
            let (next, _) = cvar.wait_timeout(count, remaining).unwrap();
            count = next;
        }
    }
}

impl Drop for TcpLink {
    fn drop(&mut self) {
        self.state.stop.store(true, Ordering::SeqCst);
        self.state.open.store(false, Ordering::SeqCst);
        let _ = TcpStream::connect(self.addr);
        if let Some(acceptor) = self.acceptor.take() {
            let _ = acceptor.join();
        }
        self.cut();
    }
}

impl ProxySockets {
    fn shutdown(&self) {
        let _ = self.client.shutdown(Shutdown::Both);
        if let Some(server) = self.server.get() {
            let _ = server.shutdown(Shutdown::Both);
        }
    }

    fn forward(&self, target: &str, state: &TcpLinkState) -> io::Result<()> {
        let _ = self.client.set_nodelay(true);
        // The loopback door emits a plain challenge if it hears nothing. Have the client's
        // first bytes in hand and write them on this thread before starting the return path.
        let mut buf = [0; 4096];
        let first = read_chunk(&self.client, &mut buf, &state.captured)?;
        if first.is_empty() || !state.open.load(Ordering::SeqCst) {
            return Ok(());
        }
        let mut door = TcpStream::connect(target)?;
        door.write_all(first)?;
        let _ = door.set_nodelay(true);
        let server = self.server.get_or_init(|| door);
        if state.open.load(Ordering::SeqCst) {
            std::thread::scope(|scope| {
                scope.spawn(|| self.forward_half(server, &self.client, &state.captured));
                self.forward_half(&self.client, server, &state.captured);
            });
        }
        Ok(())
    }

    fn forward_half(&self, reader: &TcpStream, mut writer: &TcpStream, captured: &Mutex<Vec<u8>>) {
        let mut buf = [0; 4096];
        while let Ok(bytes) = read_chunk(reader, &mut buf, captured) {
            if bytes.is_empty() || writer.write_all(bytes).is_err() {
                break;
            }
        }
        self.shutdown();
    }
}

fn read_chunk<'a>(
    mut reader: &TcpStream,
    buf: &'a mut [u8],
    captured: &Mutex<Vec<u8>>,
) -> io::Result<&'a [u8]> {
    loop {
        match reader.read(buf) {
            Ok(n) => {
                captured.lock().unwrap().extend_from_slice(&buf[..n]);
                return Ok(&buf[..n]);
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
}

/// Two hosts of one vault linked over loopback TCP through the outside WebSocket door: ONLY
/// `second` is given `first`'s network address (`first` has no `--peer` flag), and `link` captures
/// raw wire bytes, counts dialled TCP connections, and cuts/mends the link deterministically.
pub struct NetworkJoined {
    pub first: Home,
    pub second: Home,
    pub link: TcpLink,
}

impl NetworkJoined {
    /// Starts `first` (with no `--peer` flag), pairs `second`, then starts `second` with ONLY
    /// `--peer <first>=<link.addr()>` so one single dialled TCP connection joins `second` and
    /// carries both directions.
    pub fn with(packs: &[&str]) -> Self {
        let first = Home::with(packs);
        let link = TcpLink::to(first.ws_door());
        let mut second = Home::unmade(&[]);
        let mut make = second.program();
        make.arg("make").arg(second.machine.data());
        said(output_of(make.arg(second.machine.keys()).arg("--joining")));
        // Open `second` without `--peer` first so pairing completes before the first dial; then
        // exactly one dialled TCP connection carries the whole join and bidirectional sync.
        second.open();

        let whole = json!({
            "reach": "Vault",
            "answer": {"owner": first.first_person(), "class": "Yours"},
            "temporary": null,
        });
        let offer = first.owner_act(&Value::Null, "machine.show_link", whole);
        let mut answers = second.program();
        let answer = fed(
            answers.args(["pair", "answer"]),
            offer.to_string().as_bytes(),
        );
        let answer: Value = serde_json::from_str(&said(answer)).expect("the answer to the link");
        let redeem = json!({
            "verb": "machine.redeem",
            "args_raw": answer["output_raw"],
            "call": door::fresh_name(),
        });
        output(first.ask("call", redeem));

        let first_id = text(&first.status["machine"]).to_owned();
        second.flags = vec!["--peer".into(), format!("{first_id}={}", link.addr())];
        second.restart();
        second.status = wait_for("the second machine to join over the outside door", || {
            let status = second.ask("status", json!({}))["result"].take();
            (status["joined"] == true && status["rooted"] == true).then_some(status)
        });
        second.place = first.place.clone();
        Self {
            first,
            second,
            link,
        }
    }

    /// Cuts the TCP connection deterministically and blocks reconnects until [`Self::mend`].
    pub fn cut(&self) {
        self.link.cut();
    }

    /// Allows the dialling side to reconnect on its next redial.
    pub fn mend(&self) {
        self.link.mend();
    }

    /// Enrols `label` as a member on `first` and waits until `second` knows them.
    pub fn member(&self, label: &str) -> Seat {
        let person = self.first.person(label);
        self.first.member(&person);
        let place = &self.second.place;
        wait_for("the second machine to know them", || {
            let rooms = self
                .second
                .call_as(&person, place, "scope.read_rooms", Value::Null);
            (rooms["result"]["answer"] == "done").then_some(())
        });
        person
    }
}
