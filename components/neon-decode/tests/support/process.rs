// SPDX-License-Identifier: Apache-2.0
//! Child lifetime shared by executable tests and the specimen supervisor.
use neon_decode::client::Client;
use serde_json::{json, Value};
use std::{
    fs,
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::Arc,
};
#[path = "private_dir.rs"]
mod private_dir;
pub use private_dir::Dir;

pub fn stdout(cmd: &mut Command) -> Vec<u8> {
    let out = cmd.output().unwrap();
    assert!(out.status.success(), "{cmd:?}: {}", String::from_utf8_lossy(&out.stderr));
    out.stdout
}

pub fn output(cmd: &mut Command) -> Value {
    serde_json::from_slice(&stdout(cmd)).unwrap()
}

impl Dir {
    pub fn socket(&self) -> PathBuf {
        self.0.join("s")
    }

    pub fn config(&self, value: &Value) -> PathBuf {
        let path = self.0.join("config.json");
        fs::write(&path, value.to_string()).unwrap();
        path
    }

    // A mistakenly accepted serve command would block wait_with_output indefinitely.
    pub fn reject_before_bind(&self, cmd: &mut Command, cfg: &Value) -> String {
        let mut child = cmd
            .arg(self.config(cfg))
            .arg(self.socket())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut line = String::new();
        BufReader::new(child.stdout.take().unwrap()).read_line(&mut line).unwrap();
        if !line.is_empty() {
            let _ = child.kill();
        }
        let out = child.wait_with_output().unwrap();
        assert!(
            !out.status.success() && line.is_empty() && !self.socket().exists(),
            "{cmd:?}: unexpected bind or ready"
        );
        String::from_utf8_lossy(&out.stderr).into_owned()
    }

    pub fn launch(self: &Arc<Self>, cmd: &mut Command, config: &Path) -> Worker {
        let socket = self.socket();
        let mut child = cmd.arg("serve").arg(config).arg(&socket).stdout(Stdio::piped()).spawn().unwrap();
        let mut ready = String::new();
        let client = BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut ready)
            .map_err(|e| e.to_string())
            .and_then(|_| match ready.trim() {
                "ready" => Client::connect(&socket),
                other => Err(format!("expected ready, got {other:?}")),
            })
            .unwrap_or_else(|e| {
                let _ = child.kill();
                let _ = child.wait();
                panic!("worker startup: {e}");
            });
        Worker { child, client, socket, dir: Arc::clone(self) }
    }
}

pub struct Worker {
    pub child: Child,
    pub client: Client,
    #[allow(dead_code)]
    pub socket: PathBuf,
    #[allow(dead_code)]
    pub dir: Arc<Dir>,
}

impl Drop for Worker {
    fn drop(&mut self) {
        let reply = self.client.ask("shutdown", json!({}), None);
        if reply.is_err() {
            let _ = self.child.kill();
        }
        let status = self.child.wait();
        if !std::thread::panicking() {
            reply.expect("worker did not acknowledge shutdown");
            assert!(status.unwrap().success());
        }
    }
}
