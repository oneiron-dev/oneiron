//! A stand-in between a program and the door it asks: [`Between`] hands each request on to the real door, unless a
//! test answers a call itself (after a wait of its own, when it likes), and keeps what was asked. Or the call lands and
//! the program hears nothing of it ([`Between::losing`]), or it never comes to the door ([`Between::stopping`]).
//! [`WsBetween`] stands before the WebSocket door.

use host_node::door::{door_in, ws_door_in};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::os::unix::fs::symlink;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread::{self, JoinHandle};

/// The door the program is told; dropping it ends the stand-in.
pub struct Between {
    pub door: PathBuf,
    asked: Arc<Mutex<Vec<Value>>>,
    ended: Arc<AtomicBool>,
    listens: Option<JoinHandle<()>>,
}

impl Drop for Between {
    fn drop(&mut self) {
        self.ended.store(true, Ordering::SeqCst);
        // A connection wakes the listener. A socket that went first, with the folder of the door beside it (a home let
        // go before its stand-in), wakes nobody: nothing can reach the listener any more, so it is not waited for.
        let woken = UnixStream::connect(&self.door).is_ok();
        if let Some(listens) = self.listens.take().filter(|_| woken) {
            let _ = listens.join();
        }
        let _ = std::fs::remove_file(&self.door);
    }
}

/// A silence that a test holds over the answers of a stand-in: while it holds, a call that waits on it
/// ([`Silence::waits`]) is not answered, and once it is let go each of them is.
#[derive(Clone, Default)]
pub struct Silence(Arc<(Mutex<bool>, Condvar)>);

impl Silence {
    /// From now on each call that waits on it waits.
    pub fn holds(&self) {
        *self.0.0.lock().unwrap_or_else(PoisonError::into_inner) = true;
    }

    /// Each call that waits goes on, and none waits any more.
    pub fn lets_go(&self) {
        *self.0.0.lock().unwrap_or_else(PoisonError::into_inner) = false;
        self.0.1.notify_all();
    }

    /// Waits for as long as it holds.
    pub fn waits(&self) {
        let (held, let_go) = &*self.0;
        let held = held.lock().unwrap_or_else(PoisonError::into_inner);
        let held = let_go.wait_while(held, |held| *held);
        drop(held.unwrap_or_else(PoisonError::into_inner));
    }
}

/// The door's answer to a call it does not serve now.
pub fn unavailable() -> Value {
    json!({"error": {"code": "gate.not_available_here", "message": "refused (gate.not_available_here): read unavailable", "data": {"word": "gate.not_available_here"}}})
}

impl Between {
    /// Before `real`, at a socket beside it. `instead` sees each call (its `verb` and `args`), one of several asked
    /// together too, and gives the answer the program hears in place of the door's.
    pub fn new(
        real: &Path,
        instead: impl Fn(&Value) -> Option<Value> + Send + Sync + 'static,
    ) -> Between {
        Between::hearing(real, move |request, mut answer| {
            if request["method"] == "call"
                && let Some(own) = instead(&request["params"])
            {
                answer = own;
            }
            if let Some(calls) = request["params"]["calls"].as_array() {
                for (n, call) in calls.iter().enumerate() {
                    if let Some(own) = instead(call) {
                        answer["result"]["answers"][n] = own;
                    }
                }
            }
            Some(answer)
        })
    }

    /// Before `real`, at a socket beside it, where every call lands at the door. `lost` sees each call (its `verb`,
    /// `call` and `args`) with the door's answer to it, and of one it names the program hears nothing: the path closes
    /// before an answer, as one that broke after its request had left.
    pub fn losing(
        real: &Path,
        lost: impl Fn(&Value, &Value) -> bool + Send + Sync + 'static,
    ) -> Between {
        Between::hearing(real, move |request, answer| {
            let gone = request["method"] == "call" && lost(&request["params"], &answer);
            (!gone).then_some(answer)
        })
    }

    /// Before `real`, at a socket beside it. `stopped` sees each call (its `verb`, `call` and `args`) before the door
    /// does, for as long as it likes, and one that it names never comes there: the program's path closes on it.
    pub fn stopping(
        real: &Path,
        stopped: impl Fn(&Value) -> bool + Send + Sync + 'static,
    ) -> Between {
        let lands =
            move |request: &Value| request["method"] != "call" || !stopped(&request["params"]);
        Between::landing(real, lands, |_, answer| Some(answer))
    }

    /// Before `real`, at a socket beside it. `before` sees each request before it reaches the door (and may block, or
    /// return `false` to drop it); `after` sees each request with the door's answer (and may block, alter it, or return
    /// `None` to drop it).
    pub fn gating(
        real: &Path,
        before: impl Fn(&Value) -> bool + Send + Sync + 'static,
        after: impl Fn(&Value, Value) -> Option<Value> + Send + Sync + 'static,
    ) -> Between {
        Between::landing(real, before, after)
    }

    /// Before `real`, at a socket beside it. `heard` sees each request whole with the door's answer to it, and gives
    /// what the program hears in its place; `None`: nothing.
    fn hearing(
        real: &Path,
        heard: impl Fn(&Value, Value) -> Option<Value> + Send + Sync + 'static,
    ) -> Between {
        Between::landing(real, |_| true, heard)
    }

    /// The same for the requests that `lands` lets come to the door; of any other the program hears nothing.
    fn landing(
        real: &Path,
        lands: impl Fn(&Value) -> bool + Send + Sync + 'static,
        heard: impl Fn(&Value, Value) -> Option<Value> + Send + Sync + 'static,
    ) -> Between {
        let door = real.with_extension("between");
        let listener = UnixListener::bind(&door).expect("a socket beside the door");
        let (asked, ended) = (
            Arc::new(Mutex::new(vec![])),
            Arc::new(AtomicBool::new(false)),
        );
        let (keeps, stops, real, way) = (
            asked.clone(),
            ended.clone(),
            real.to_path_buf(),
            Arc::new((lands, heard)),
        );
        let listens = thread::spawn(move || {
            for program in listener.incoming().flatten() {
                if stops.load(Ordering::SeqCst) {
                    return;
                }
                let (real, keeps, way) = (real.clone(), keeps.clone(), way.clone());
                thread::spawn(move || handed_on(program, &real, &keeps, &way.0, &way.1));
            }
        });
        Between {
            door,
            asked,
            ended,
            listens: Some(listens),
        }
    }

    /// Every request so far, whole.
    pub fn asked(&self) -> Vec<Value> {
        let asked = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
        asked.clone()
    }
}

fn handed_on(
    mut program: UnixStream,
    real: &Path,
    keeps: &Mutex<Vec<Value>>,
    lands: &dyn Fn(&Value) -> bool,
    heard: &dyn Fn(&Value, Value) -> Option<Value>,
) -> Option<()> {
    let mut line = String::new();
    BufReader::new(program.try_clone().ok()?)
        .read_line(&mut line)
        .ok()?;
    let request: Value = serde_json::from_str(&line).ok()?;
    keeps
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(request.clone());
    lands(&request).then_some(())?;
    let mut door = UnixStream::connect(real).ok()?;
    door.write_all(line.as_bytes()).ok()?;
    line.clear();
    BufReader::new(door).read_line(&mut line).ok()?;
    let answer: Value = serde_json::from_str(&line).ok()?;
    // Nothing heard: the program's path closes with no answer on it.
    let answer = heard(&request, answer)?;
    writeln!(program, "{answer}").ok()
}

/// A stand-in between a program and the WebSocket door, for a program that speaks first, as one that opens it sealed
/// does: every byte is handed on as it came, those the program sends once they are counted, until it is told to stand
/// still. The program finds it by itself, as it finds the host's own listener: its address stands beside
/// [`WsBetween::door`], which leads to the host's own door.
pub struct WsBetween {
    /// What the program is told as its door.
    pub door: PathBuf,
    came: Arc<AtomicUsize>,
    sent: Arc<AtomicUsize>,
    still: Arc<AtomicBool>,
}

impl WsBetween {
    /// Before the WebSocket door at the address `real` of the host whose own door is `own`, both found in the new
    /// folder `beside`.
    pub fn new(own: &Path, real: &str, beside: &Path) -> WsBetween {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a port of its own");
        let address = listener.local_addr().expect("its address").to_string();
        std::fs::create_dir(beside).expect("a folder of its own");
        std::fs::write(ws_door_in(beside), address).expect("its address is written");
        symlink(own, door_in(beside)).expect("the host's own door is found beside it");
        let (came, sent, still) = (Arc::default(), Arc::default(), Arc::default());
        let between = WsBetween {
            door: door_in(beside),
            came: Arc::clone(&came),
            sent: Arc::clone(&sent),
            still: Arc::clone(&still),
        };
        let real = real.to_string();
        thread::spawn(move || {
            for program in listener.incoming().flatten() {
                came.fetch_add(1, Ordering::SeqCst);
                let (real, sent, stands) = (real.clone(), sent.clone(), still.clone());
                thread::spawn(move || {
                    // The door takes a caller that it does not hear at once for a plain one: it is reached when the
                    // program's first bytes are here, and by the thread that hands them on.
                    let _ = program.peek(&mut [0]);
                    let door = TcpStream::connect(real).expect("the WebSocket door");
                    let [back, to] =
                        [&door, &program].map(|end| end.try_clone().expect("the end once more"));
                    let still = stands.clone();
                    thread::spawn(move || handed_over(back, to, &AtomicUsize::new(0), &still));
                    handed_over(program, door, &sent, &stands);
                });
            }
        });
        between
    }

    /// How many connections the program has opened.
    pub fn came(&self) -> usize {
        self.came.load(Ordering::SeqCst)
    }

    /// How many bytes the program has sent.
    pub fn sent(&self) -> usize {
        self.sent.load(Ordering::SeqCst)
    }

    /// From now on nothing comes through either way, and both ends stay open.
    pub fn stand_still(&self) {
        self.still.store(true, Ordering::SeqCst);
    }
}

/// Hands over what comes from one end, once it is counted, until an end is gone.
fn handed_over(mut from: TcpStream, mut to: TcpStream, counted: &AtomicUsize, still: &AtomicBool) {
    let mut bytes = [0; 4096];
    while let Ok(n @ 1..) = from.read(&mut bytes) {
        counted.fetch_add(n, Ordering::SeqCst);
        if !still.load(Ordering::SeqCst) && to.write_all(&bytes[..n]).is_err() {
            break;
        }
    }
    let _ = to.shutdown(Shutdown::Write);
}
