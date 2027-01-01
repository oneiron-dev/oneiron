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

type Responder = dyn Fn(&str, &Value) -> Option<Value> + Send + Sync;

struct Shared {
    over: AtomicBool,
    told: Mutex<Vec<(String, Value)>>,
    handler: Handler,
}

enum Handler {
    Rpc(Box<Responder>),
    Verbs {
        before: Box<Responder>,
        does: Box<Responder>,
    },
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
        Self::with_rpc(at, |_, _| None, does)
    }

    /// `before` runs once per request, including a batch. A reply here bypasses the usual
    /// challenge and verb dispatch, e.g. to serve vault status or heartbeats.
    pub fn with_rpc(
        at: &Path,
        before: impl Fn(&str, &Value) -> Option<Value> + Send + Sync + 'static,
        does: impl Fn(&str, &Value) -> Option<Value> + Send + Sync + 'static,
    ) -> TestDoor {
        Self::listen(
            at,
            Handler::Verbs {
                before: Box::new(before),
                does: Box::new(does),
            },
        )
    }

    /// Raw requests bypass challenge and batch dispatch. Returning `None` closes the stream.
    pub fn rpc(
        at: &Path,
        reply: impl Fn(&str, &Value) -> Option<Value> + Send + Sync + 'static,
    ) -> TestDoor {
        Self::listen(at, Handler::Rpc(Box::new(reply)))
    }

    fn listen(at: &Path, handler: Handler) -> TestDoor {
        let listener = UnixListener::bind(at).unwrap();
        let shared = Arc::new(Shared {
            over: AtomicBool::new(false),
            told: Mutex::default(),
            handler,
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

    /// All requests since the previous observation, in arrival order.
    pub fn heard(&self) -> Vec<(String, Value)> {
        std::mem::take(&mut *self.shared.told.lock().unwrap())
    }

    /// The calls of `verb` that it was told.
    pub fn told(&self, verb: &str) -> Vec<Value> {
        let told = self.shared.told.lock().unwrap();
        let of = told.iter().filter(|(told, _)| told == verb);
        of.map(|(_, call)| call.clone()).collect()
    }
}

impl Shared {
    fn one(&self, call: &Value, does: &Responder) -> Option<Value> {
        let verb = call["verb"].as_str().unwrap_or_default().to_owned();
        self.told.lock().unwrap().push((verb.clone(), call.clone()));
        does(&verb, call)
    }

    fn answer(&self, method: &str, params: &Value, does: &Responder) -> Option<Value> {
        let calls = params["calls"].as_array();
        match method {
            "call" => return self.one(params, does),
            "calls" => {
                let answers = calls?.iter().map(|call| self.one(call, does));
                let answers = answers.collect::<Option<Vec<Value>>>()?;
                return Some(json!({"result": {"answers": answers}}));
            }
            _ => does(method, params)?,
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
            let method = asked["method"].as_str().unwrap();
            let params = &asked["params"];
            let answer = match &self.handler {
                Handler::Rpc(reply) => {
                    self.told
                        .lock()
                        .unwrap()
                        .push((method.to_owned(), params.clone()));
                    let Some(value) = reply(method, params) else {
                        return;
                    };
                    Some(value)
                }
                Handler::Verbs { before, does } => {
                    before(method, params).or_else(|| self.answer(method, params, &**does))
                }
            };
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
