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
use std::os::unix::fs::symlink;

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
    state: std::sync::Arc<TcpLinkState>,
    acceptor: Option<std::thread::JoinHandle<()>>,
}

struct ActiveProxyConn {
    client: std::net::TcpStream,
    server: std::net::TcpStream,
    c2s: std::thread::JoinHandle<()>,
    s2c: std::thread::JoinHandle<()>,
}

struct TcpLinkState {
    open: std::sync::atomic::AtomicBool,
    stop: std::sync::atomic::AtomicBool,
    accepted: std::sync::atomic::AtomicUsize,
    captured: std::sync::Arc<std::sync::Mutex<Vec<u8>>>,
    active: std::sync::Mutex<Vec<ActiveProxyConn>>,
    closed_events: std::sync::Arc<(std::sync::Mutex<usize>, std::sync::Condvar)>,
}

impl TcpLink {
    /// Binds a loopback TCP listener forwarding connections to `target`.
    pub fn to(target: String) -> Self {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind loopback TcpLink");
        let addr = listener.local_addr().expect("TcpLink local_addr");
        let state = std::sync::Arc::new(TcpLinkState {
            open: std::sync::atomic::AtomicBool::new(true),
            stop: std::sync::atomic::AtomicBool::new(false),
            accepted: std::sync::atomic::AtomicUsize::new(0),
            captured: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
            active: std::sync::Mutex::new(Vec::new()),
            closed_events: std::sync::Arc::new((
                std::sync::Mutex::new(0),
                std::sync::Condvar::new(),
            )),
        });
        let state_bg = std::sync::Arc::clone(&state);
        let acceptor = std::thread::spawn(move || {
            while !state_bg.stop.load(std::sync::atomic::Ordering::SeqCst) {
                let Ok((client, _)) = listener.accept() else {
                    break;
                };
                if state_bg.stop.load(std::sync::atomic::Ordering::SeqCst) {
                    break;
                }
                if !state_bg.open.load(std::sync::atomic::Ordering::SeqCst) {
                    drop(client);
                    continue;
                }
                let Ok(server) = std::net::TcpStream::connect(&target) else {
                    drop(client);
                    continue;
                };
                let _ = client.set_nodelay(true);
                let _ = server.set_nodelay(true);
                let c_shutdown = client.try_clone().expect("clone proxy client");
                let s_shutdown = server.try_clone().expect("clone proxy server");
                let c_read = client.try_clone().expect("clone proxy client read");
                let s_write = server.try_clone().expect("clone proxy server write");
                let cap1 = std::sync::Arc::clone(&state_bg.captured);
                let cap2 = std::sync::Arc::clone(&state_bg.captured);
                let closed_ev = std::sync::Arc::clone(&state_bg.closed_events);
                let c2s = std::thread::spawn(move || {
                    forward_half(c_read, s_write, cap1);
                });
                let s2c = std::thread::spawn(move || {
                    forward_half(server, client, cap2);
                    let (lock, cvar) = &*closed_ev;
                    let mut count = lock.lock().unwrap();
                    *count += 1;
                    cvar.notify_all();
                });
                let rejected = {
                    let mut active = state_bg.active.lock().unwrap();
                    if !state_bg.open.load(std::sync::atomic::Ordering::SeqCst)
                        || state_bg.stop.load(std::sync::atomic::Ordering::SeqCst)
                    {
                        Some((c_shutdown, s_shutdown, c2s, s2c))
                    } else {
                        state_bg
                            .accepted
                            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                        active.push(ActiveProxyConn {
                            client: c_shutdown,
                            server: s_shutdown,
                            c2s,
                            s2c,
                        });
                        None
                    }
                };
                if let Some((c_shutdown, s_shutdown, c2s, s2c)) = rejected {
                    let _ = c_shutdown.shutdown(std::net::Shutdown::Both);
                    let _ = s_shutdown.shutdown(std::net::Shutdown::Both);
                    let _ = c2s.join();
                    let _ = s2c.join();
                }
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

    /// Number of TCP connections forwarded to `target` while open.
    pub fn accepted_count(&self) -> usize {
        self.state
            .accepted
            .load(std::sync::atomic::Ordering::SeqCst)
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
            self.state
                .open
                .store(false, std::sync::atomic::Ordering::SeqCst);
            std::mem::take(&mut *active)
        };
        for conn in conns {
            let _ = conn.client.shutdown(std::net::Shutdown::Both);
            let _ = conn.server.shutdown(std::net::Shutdown::Both);
            let _ = conn.c2s.join();
            let _ = conn.s2c.join();
        }
    }

    /// Allows new forwarded connections again.
    pub fn mend(&self) {
        self.state
            .open
            .store(true, std::sync::atomic::Ordering::SeqCst);
    }

    /// Blocks until at least `target_count` forwarded connections have closed cleanly.
    pub fn wait_for_closed_count(&self, target_count: usize) {
        let (lock, cvar) = &*self.state.closed_events;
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
        self.state
            .stop
            .store(true, std::sync::atomic::Ordering::SeqCst);
        self.state
            .open
            .store(false, std::sync::atomic::Ordering::SeqCst);
        let _ = std::net::TcpStream::connect(self.addr);
        if let Some(acceptor) = self.acceptor.take() {
            let _ = acceptor.join();
        }
        self.cut();
    }
}

fn forward_half(
    mut reader: std::net::TcpStream,
    mut writer: std::net::TcpStream,
    captured: std::sync::Arc<std::sync::Mutex<Vec<u8>>>,
) {
    use std::io::{Read, Write};
    let mut buf = [0u8; 4096];
    loop {
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                captured.lock().unwrap().extend_from_slice(&buf[..n]);
                if writer.write_all(&buf[..n]).is_err() {
                    break;
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
    let _ = writer.shutdown(std::net::Shutdown::Both);
    let _ = reader.shutdown(std::net::Shutdown::Both);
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
