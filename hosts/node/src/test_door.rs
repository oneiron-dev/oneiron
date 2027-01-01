//! A socket standing in for the owner's door.

use core_base::{Id, Purpose};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{JoinHandle, spawn};

type Reply = dyn Fn(&Shared, &str, &Value) -> Option<Value> + Send + Sync;

struct Shared {
    over: Mutex<bool>,
    closed: Condvar,
    told: Mutex<Vec<(String, Value)>>,
    reply: Box<Reply>,
}

pub(crate) struct TestDoor {
    at: PathBuf,
    shared: Arc<Shared>,
    listens: Option<JoinHandle<()>>,
}

impl Drop for TestDoor {
    fn drop(&mut self) {
        *self.shared.over.lock().unwrap() = true;
        self.shared.closed.notify_all();
        // Where the test's folder went before its door, nobody can wake the listener.
        if UnixStream::connect(&self.at).is_ok() {
            let _ = self.listens.take().unwrap().join();
            let _ = std::fs::remove_file(&self.at);
        }
    }
}

impl TestDoor {
    /// Returning `None` leaves a request unanswered until the door closes.
    pub fn open(
        at: &Path,
        does: impl Fn(&str, &Value) -> Option<Value> + Send + Sync + 'static,
    ) -> TestDoor {
        Self::with_rpc(at, |_, _| None, does)
    }

    /// `before` can answer the entire request, including a batch, before verb dispatch.
    pub fn with_rpc(
        at: &Path,
        before: impl Fn(&str, &Value) -> Option<Value> + Send + Sync + 'static,
        does: impl Fn(&str, &Value) -> Option<Value> + Send + Sync + 'static,
    ) -> TestDoor {
        Self::listen(at, move |door, method, params| {
            let answer = before(method, params).or_else(|| door.answer(method, params, &does));
            if answer.is_none() {
                let over = door.over.lock().unwrap();
                drop(door.closed.wait_while(over, |closed| !*closed).unwrap());
            }
            answer
        })
    }

    /// Raw requests bypass challenge and batch dispatch. Returning `None` closes the stream.
    pub fn rpc(
        at: &Path,
        reply: impl Fn(&str, &Value) -> Option<Value> + Send + Sync + 'static,
    ) -> TestDoor {
        Self::listen(at, move |door, method, params| {
            door.record(method, params);
            reply(method, params)
        })
    }

    fn listen(
        at: &Path,
        reply: impl Fn(&Shared, &str, &Value) -> Option<Value> + Send + Sync + 'static,
    ) -> TestDoor {
        let listener = UnixListener::bind(at).unwrap();
        let shared = Arc::new(Shared {
            over: Mutex::new(false),
            closed: Condvar::new(),
            told: Mutex::default(),
            reply: Box::new(reply),
        });
        let door = shared.clone();
        let listens = spawn(move || {
            for stream in listener.incoming().map_while(Result::ok) {
                if *door.over.lock().unwrap() {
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

    /// All requests since the previous observation, in arrival order.
    pub fn heard(&self) -> Vec<(String, Value)> {
        std::mem::take(&mut *self.shared.told.lock().unwrap())
    }

    pub fn told(&self, verb: &str) -> Vec<Value> {
        let told = self.shared.told.lock().unwrap();
        let of = told.iter().filter(|(told, _)| told == verb);
        of.map(|(_, call)| call.clone()).collect()
    }
}

impl Shared {
    fn record(&self, name: &str, params: &Value) {
        self.told
            .lock()
            .unwrap()
            .push((name.to_owned(), params.clone()));
    }

    fn answer(
        &self,
        method: &str,
        params: &Value,
        does: &impl Fn(&str, &Value) -> Option<Value>,
    ) -> Option<Value> {
        let one = |call: &Value| {
            let verb = call["verb"].as_str().unwrap_or_default();
            self.record(verb, call);
            does(verb, call)
        };
        let calls = params["calls"].as_array();
        match method {
            "call" => return one(params),
            "calls" => {
                let answers = calls?.iter().map(one).collect::<Option<Vec<_>>>()?;
                return Some(json!({"result": {"answers": answers}}));
            }
            _ => does(method, params)?,
        };
        let machine = Id::of(Purpose::new("test.door.machine"), &[b"door"]);
        let nonce = [7u8; 32];
        let challenge =
            json!({"challenge": {"vault": null, "machine": machine, "nonce": nonce, "at": 0}});
        Some(match calls {
            Some(names) => json!({"result": {"challenges": vec![challenge; names.len()]}}),
            None => json!({"result": challenge}),
        })
    }

    fn serve(&self, mut stream: &UnixStream) {
        for line in BufReader::new(stream).lines().map_while(Result::ok) {
            let asked: Value = serde_json::from_str(&line).unwrap();
            let method = asked["method"].as_str().unwrap();
            let Some(mut answer) = (self.reply)(self, method, &asked["params"]) else {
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
