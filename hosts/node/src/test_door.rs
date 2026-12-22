//! The Owner's door as a test stands it in: a socket that gives each verb what the test says.

use core_base::{Id, Purpose};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{JoinHandle, sleep, spawn};
use std::time::Duration;

struct Shared {
    over: AtomicBool,
    told: Mutex<Vec<(String, Value)>>,
    does: Box<dyn Fn(&str, &Value) -> Option<Value> + Send + Sync>,
}

/// It answers while it stands; every line it holds is let go when it is dropped.
pub(crate) struct TestDoor {
    at: PathBuf,
    shared: Arc<Shared>,
    listens: Option<JoinHandle<()>>,
}

impl Drop for TestDoor {
    fn drop(&mut self) {
        self.shared.over.store(true, Ordering::SeqCst);
        // Where the test's folder went before its door, nobody can wake the listener.
        if UnixStream::connect(&self.at).is_ok() {
            let _ = self.listens.take().unwrap().join();
            let _ = std::fs::remove_file(&self.at);
        }
    }
}

impl TestDoor {
    /// A door at `at`: `does` is given each verb with the whole call, and each other method with its parameters; `None`
    /// is never answered.
    pub fn open(
        at: &Path,
        does: impl Fn(&str, &Value) -> Option<Value> + Send + Sync + 'static,
    ) -> TestDoor {
        let listener = UnixListener::bind(at).unwrap();
        let shared = Arc::new(Shared {
            over: AtomicBool::new(false),
            told: Mutex::default(),
            does: Box::new(does),
        });
        let door = shared.clone();
        let listens = spawn(move || {
            for stream in listener.incoming().map_while(Result::ok) {
                if door.over.load(Ordering::SeqCst) {
                    return;
                }
                let door = door.clone();
                spawn(move || door.serve(&stream));
            }
        });
        TestDoor {
            at: at.into(),
            shared,
            listens: Some(listens),
        }
    }

    /// The calls of `verb` that it was told.
    pub fn told(&self, verb: &str) -> Vec<Value> {
        let told = self.shared.told.lock().unwrap();
        let of = told.iter().filter(|(told, _)| told == verb);
        of.map(|(_, call)| call.clone()).collect()
    }
}

impl Shared {
    fn one(&self, call: &Value) -> Option<Value> {
        let verb = call["verb"].as_str().unwrap_or_default().to_owned();
        self.told.lock().unwrap().push((verb.clone(), call.clone()));
        (self.does)(&verb, call)
    }

    fn answer(&self, method: &str, params: &Value) -> Option<Value> {
        let calls = params["calls"].as_array();
        match method {
            "call" => return self.one(params),
            "calls" => {
                let answers = calls?.iter().map(|call| self.one(call));
                let answers = answers.collect::<Option<Vec<Value>>>()?;
                return Some(json!({"result": {"answers": answers}}));
            }
            _ => (self.does)(method, params)?,
        };
        let machine = Id::of(Purpose::new("test.door.machine"), &[b"door"]);
        let nonce = [7u8; 32];
        let one =
            json!({"challenge": {"vault": null, "machine": machine, "nonce": nonce, "at": 0}});
        Some(match calls {
            Some(names) => json!({"result": {"challenges": vec![one; names.len()]}}),
            None => json!({"result": one}),
        })
    }

    fn serve(&self, mut stream: &UnixStream) {
        for line in BufReader::new(stream).lines().map_while(Result::ok) {
            let asked: Value = serde_json::from_str(&line).unwrap();
            let answer = self.answer(asked["method"].as_str().unwrap(), &asked["params"]);
            let Some(mut answer) = answer else {
                while !self.over.load(Ordering::SeqCst) {
                    sleep(Duration::from_millis(5));
                }
                return;
            };
            answer["id"] = asked["id"].clone();
            answer["jsonrpc"] = json!("2.0");
            if writeln!(stream, "{answer}").is_err() {
                return;
            }
        }
    }
}
