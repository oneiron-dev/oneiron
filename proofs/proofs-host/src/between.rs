//! A stand-in between a program and the door it asks: [`Between`] hands each request on to the real door, unless a
//! test answers a call itself (after a wait of its own, when it likes), and keeps what was asked.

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
        let _ = UnixStream::connect(&self.door);
        if let Some(listens) = self.listens.take() {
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
        let door = real.with_extension("between");
        let listener = UnixListener::bind(&door).expect("a socket beside the door");
        let (asked, ended) = (
            Arc::new(Mutex::new(vec![])),
            Arc::new(AtomicBool::new(false)),
        );
        let (keeps, stops, real, instead) = (
            asked.clone(),
            ended.clone(),
            real.to_path_buf(),
            Arc::new(instead),
        );
        let listens = thread::spawn(move || {
            for program in listener.incoming().flatten() {
                if stops.load(Ordering::SeqCst) {
                    return;
                }
                let (real, keeps, instead) = (real.clone(), keeps.clone(), instead.clone());
                thread::spawn(move || handed_on(program, &real, &keeps, &*instead));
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
    instead: &dyn Fn(&Value) -> Option<Value>,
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
    let mut door = UnixStream::connect(real).ok()?;
    door.write_all(line.as_bytes()).ok()?;
    line.clear();
    BufReader::new(door).read_line(&mut line).ok()?;
    let mut answer: Value = serde_json::from_str(&line).ok()?;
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
    writeln!(program, "{answer}").ok()
}
