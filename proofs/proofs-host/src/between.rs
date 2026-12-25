//! A stand-in between a program and the door it asks: [`Between`] hands each request on to the real door, unless a
//! test answers a call itself (after a wait of its own, when it likes), and keeps what was asked. Or the call lands and
//! the program hears nothing of it ([`Between::losing`]), or it never comes to the door ([`Between::stopping`]).

use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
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
