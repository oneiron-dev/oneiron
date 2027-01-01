//! Hosts with a controllable peer path, served over their real Unix doors.

use core_base::register::Refusal;
use host_node::{
    Host, Opening,
    door::{self, OwnKey},
    outside::{DoorPath, SharedPath},
};
use proofs_host::program::{output, read, text, wait_for};
use serde_json::{Value, json};
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;

pub fn open(mut opening: Opening, path: DoorPath) -> Result<Host, Refusal> {
    opening.ports.peer_fetch = Some(Arc::new(path.clone()));
    opening.path = SharedPath::new(path.clone());
    let mut host = Host::open(opening)?;
    host.hear_at_door(path.given());
    host.use_door_path(path);
    Ok(host)
}

pub struct Serving {
    pub door: PathBuf,
    worker: Option<thread::JoinHandle<Host>>,
}

impl Serving {
    pub fn new(mut host: Host, door: PathBuf, bound: Option<UnixListener>) -> Self {
        let path = door.clone();
        let worker = thread::spawn(move || {
            match bound {
                Some(listener) => host.serve_with_prebound_door(&path, listener, None),
                None => host.serve(&path),
            }
            .unwrap();
            host
        });
        Self {
            door,
            worker: Some(worker),
        }
    }

    pub fn status(&self) -> Value {
        wait_for("host status", || {
            door::ask(&self.door, "status", &json!({}))
                .ok()?
                .get("result")
                .cloned()
        })
    }

    pub fn install(&self, name: &str) {
        let linked = door::ask(&self.door, "linked", &json!({})).unwrap();
        let pack = linked["result"]["packs"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["name"] == name)
            .unwrap();
        self.send(json!({"verb":"pack.install", "args_raw":text(&pack["declaration_raw"])}));
    }

    #[track_caller]
    pub fn send(&self, mut params: Value) -> Value {
        params["call"] = door::fresh_name().into();
        let mut answer = door::ask(&self.door, "call", &params).unwrap();
        assert_eq!(answer["result"]["answer"], "done", "{answer}");
        answer["result"].take()
    }

    pub fn confirm(&self, mut params: Value) -> Value {
        params["call"] = door::fresh_name().into();
        let call = || door::ask(&self.door, "call", &params).unwrap();
        let mut answer = call();
        if answer["result"]["answer"] == "held" {
            let asks = output(
                door::ask(&self.door, "call", &json!({"verb":"checkin.open_asks"})).unwrap(),
            );
            let [ask] = asks.as_array().unwrap().as_slice() else {
                panic!("expected a single approval request: {asks}")
            };
            self.send(json!({"verb":"checkin.answer", "args":{
                "ask":ask["ask"], "effect":ask["effect"], "reply":"ApproveOnce", "proof":"ConfirmByHand"
            }}));
            answer = wait_for("approved call completes", || {
                let reply = call();
                (reply["result"]["answer"] != "held").then_some(reply)
            });
        }
        assert_eq!(answer["result"]["answer"], "done", "{answer}");
        answer["result"].take()
    }

    pub fn enrol(&self, folder: &Path, status: &Value) -> OwnKey {
        let key = OwnKey::make(folder).unwrap();
        let args = key.enrol_args(read(&status["vault"]), read(&status["first_person"]));
        self.confirm(json!({"verb":"people.enrol_key", "args":args}));
        key
    }

    pub fn stop(mut self) -> Host {
        door::ask(&self.door, "stop", &json!({})).unwrap();
        self.worker.take().unwrap().join().unwrap()
    }
}

impl Drop for Serving {
    fn drop(&mut self) {
        if self.worker.is_some() {
            let _ = door::ask(&self.door, "stop", &json!({}));
        }
    }
}

pub fn signed(path: &Path, key: &OwnKey, mut params: Value) -> Value {
    params["call"] = door::fresh_name().into();
    door::call_as(path, key, &params.to_string()).unwrap().0
}
