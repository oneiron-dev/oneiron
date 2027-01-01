//! Two separate host-node processes, paired by hand. The caller chooses the only transport.

use super::PROGRAM;
use host_node::door::{ask, door_in};
use proofs_host::program::{fed, output, said, wait_for};
use proofs_host::{Machine, output_of};
use serde_json::{Value, json};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};

pub(crate) struct Side {
    pub machine: Machine,
    host: Option<Child>,
}

impl Drop for Side {
    fn drop(&mut self) {
        if let Some(mut host) = self.host.take() {
            if ask(&self.door(), "stop", &json!({})).is_err() {
                let _ = host.kill();
            }
            let _ = host.wait();
        }
    }
}

impl Side {
    pub fn empty() -> Self {
        Self {
            machine: Machine::new(),
            host: None,
        }
    }

    pub fn made(words: &[&str]) -> Self {
        let side = Self::empty();
        said(output_of(
            Command::new(PROGRAM)
                .arg("make")
                .arg(side.machine.data())
                .arg(side.machine.keys())
                .args(words),
        ));
        side
    }

    pub fn door(&self) -> PathBuf {
        door_in(&self.machine.keys())
    }

    pub fn command(&self, words: &[&str]) -> Command {
        let mut command = Command::new(PROGRAM);
        command.args(words).env("ONEIRON_DOOR", self.door());
        command
    }

    pub fn serve(&mut self, flags: &[&str]) {
        if let Some(mut host) = self.host.take() {
            ask(&self.door(), "stop", &json!({})).unwrap();
            assert!(host.wait().unwrap().success());
        }
        let child = Command::new(PROGRAM)
            .arg("run")
            .arg(self.machine.data())
            .arg(self.machine.keys())
            .args(flags)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        self.wait(child);
    }

    pub fn wait(&mut self, child: Child) {
        self.host = Some(child);
        wait_for("host door", || {
            assert!(
                self.host.as_mut().unwrap().try_wait().unwrap().is_none(),
                "host ended"
            );
            UnixStream::connect(self.door()).ok()
        });
    }

    pub fn status(&self) -> Value {
        ask(&self.door(), "status", &json!({})).unwrap()["result"].take()
    }

    pub fn call(&self, verb: &str, args: Value) -> Value {
        ask(&self.door(), "call", &json!({"verb":verb,"args":args})).unwrap()
    }

    pub fn offer(&self, first: &Value) -> Value {
        let answer = json!({"owner":first["first_person"],"class":"Yours"});
        self.call(
            "machine.show_link",
            json!({"reach":"Vault","answer":answer,"temporary":null}),
        )["result"]
            .take()
    }

    pub fn pair(&self, first: &Value, b: &Side) -> Value {
        let link = self.offer(first).to_string();
        let answer = said(fed(&mut b.command(&["pair", "answer"]), link.as_bytes()));
        let answer: Value = serde_json::from_str(&answer).unwrap();
        let redeem = json!({"verb":"machine.redeem","args_raw":answer["output_raw"]});
        let joined = output(ask(&self.door(), "call", &redeem).unwrap());
        assert_eq!(joined, answer["machine"]);
        joined
    }

    pub fn admit(&self, joined: &Value, b: &Side, first: &Value) {
        output(self.call(
            "machine.set_residence",
            json!({"machine": joined, "level":"FullCopy"}),
        ));
        wait_for("the vault on the joined machine", || {
            let there = b.status();
            (there["joined"] == true
                && there["vault"] == first["vault"]
                && there["machine"] == *joined)
                .then_some(())
        });
    }
}
