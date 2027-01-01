//! Newline-delimited JSON-RPC 2.0 over a child's stdio, for the harnesses that speak it: Antigravity ACP
//! (`initialize`, `session/new|load|resume|prompt`, `session/cancel`) and `codex app-server`. The child is the leader
//! of a process group of its own; requests are numbered from 1 in order, notifications and the agent's own requests
//! (a permission ask) are handed to the caller's [`RpcHandler`], and a stop seen while a request waits is sent as the
//! harness's cancel notification before the group is ended.

use crate::kagebunshin::process::{GroupHandle, end_group};
use serde_json::{Value, json};
use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Clone, Debug, PartialEq)]
pub enum RpcError {
    Io(String),
    Timeout(String),
    Remote { code: i64, message: String, data: Value },
    Closed,
    Cancelled,
}

impl std::fmt::Display for RpcError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(e) => write!(f, "io: {e}"),
            Self::Timeout(m) => write!(f, "{m}: no answer in time"),
            Self::Remote { code, message, .. } => write!(f, "{code}: {message}"),
            Self::Closed => write!(f, "the harness closed its stdout"),
            Self::Cancelled => write!(f, "cancelled"),
        }
    }
}

/// What the caller does with what arrives while it waits.
pub trait RpcHandler {
    fn notification(&mut self, _method: &str, _params: &Value) {}
    /// The agent asks the client something (a permission); the answer's `result`.
    fn server_request(&mut self, _method: &str, _params: &Value) -> Value {
        Value::Null
    }
    fn tick(&mut self) {}
    fn cancelled(&self) -> bool {
        false
    }
    /// The notification that cancels the request in flight (ACP `session/cancel`, app-server `turn/interrupt`).
    fn cancel_message(&self) -> Option<(String, Value)> {
        None
    }
}

pub struct Quiet;
impl RpcHandler for Quiet {}

pub struct StdioRpc {
    child: Child,
    pub group: GroupHandle,
    stdin: ChildStdin,
    rx: Receiver<String>,
    next_id: u64,
    /// Whether requests carry `"jsonrpc":"2.0"` (ACP does; the app-server's lite framing does not need it).
    pub tagged: bool,
    pub tick: Duration,
    /// Every line sent, for the record.
    pub sent: Vec<Value>,
}

impl StdioRpc {
    pub fn spawn(argv: &[String], cwd: &Path, env: &[(String, String)], tagged: bool) -> io::Result<Self> {
        let (program, args) = argv
            .split_first()
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "empty command"))?;
        let mut child = crate::kagebunshin::process::spawn_retrying(
            Command::new(program)
                .args(args)
                .current_dir(cwd)
                .envs(env.iter().map(|(k, v)| (k, v)))
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .process_group(0),
        )?;
        let stdin = child.stdin.take().expect("piped stdin");
        let stdout = child.stdout.take().expect("piped stdout");
        let (send, rx) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if send.send(line).is_err() {
                    break;
                }
            }
        });
        let group = GroupHandle {
            pid: child.id(),
            pgid: child.id() as i32,
        };
        Ok(Self {
            child,
            group,
            stdin,
            rx,
            next_id: 1,
            tagged,
            tick: Duration::from_millis(50),
            sent: Vec::new(),
        })
    }

    fn write(&mut self, mut msg: Value) -> Result<(), RpcError> {
        if self.tagged {
            msg["jsonrpc"] = json!("2.0");
        }
        let mut line = msg.to_string();
        line.push('\n');
        self.stdin
            .write_all(line.as_bytes())
            .and_then(|()| self.stdin.flush())
            .map_err(|e| RpcError::Io(e.to_string()))?;
        self.sent.push(msg);
        Ok(())
    }

    pub fn notify(&mut self, method: &str, params: Value) -> Result<(), RpcError> {
        self.write(json!({"method": method, "params": params}))
    }

    /// Read what arrives for `window` and hand it to `handler` (the quiesce after start).
    pub fn drain(&mut self, window: Duration, handler: &mut dyn RpcHandler) -> Result<(), RpcError> {
        let began = Instant::now();
        while began.elapsed() < window {
            match self.rx.recv_timeout(window.saturating_sub(began.elapsed()).min(self.tick)) {
                Ok(line) => {
                    self.dispatch(&line, None, handler)?;
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Err(RpcError::Closed),
            }
        }
        Ok(())
    }

    /// One line: a notification or an agent request goes to the handler; a response to `waiting` is returned.
    fn dispatch(
        &mut self,
        line: &str,
        waiting: Option<u64>,
        handler: &mut dyn RpcHandler,
    ) -> Result<Option<Result<Value, RpcError>>, RpcError> {
        let Ok(msg) = serde_json::from_str::<Value>(line.trim()) else {
            return Ok(None);
        };
        let method = msg["method"].as_str();
        match (method, msg.get("id")) {
            (Some(method), Some(id)) => {
                let result = handler.server_request(method, &msg["params"]);
                self.write(json!({"id": id, "result": result}))?;
                Ok(None)
            }
            (Some(method), None) => {
                handler.notification(method, &msg["params"]);
                Ok(None)
            }
            (None, Some(id)) if Some(id.as_u64().unwrap_or(u64::MAX)) == waiting => {
                if let Some(error) = msg.get("error") {
                    return Ok(Some(Err(RpcError::Remote {
                        code: error["code"].as_i64().unwrap_or(0),
                        message: error["message"].as_str().unwrap_or("").into(),
                        data: error.get("data").cloned().unwrap_or(Value::Null),
                    })));
                }
                Ok(Some(Ok(msg.get("result").cloned().unwrap_or(Value::Null))))
            }
            _ => Ok(None),
        }
    }

    /// Ask `method` and wait for its answer, handing everything else to `handler`. A stop seen while waiting sends
    /// the handler's cancel notification once; the answer (ACP: `stopReason: "cancelled"`) still ends the wait, and
    /// `grace` after the stop the wait gives up with [`RpcError::Cancelled`].
    pub fn request(
        &mut self,
        method: &str,
        params: Value,
        timeout: Duration,
        grace: Duration,
        handler: &mut dyn RpcHandler,
    ) -> Result<Value, RpcError> {
        let id = self.next_id;
        self.next_id += 1;
        self.write(json!({"id": id, "method": method, "params": params}))?;
        let began = Instant::now();
        let mut last_tick = Instant::now();
        let mut stopped_at: Option<Instant> = None;
        loop {
            if began.elapsed() >= timeout {
                return Err(RpcError::Timeout(method.into()));
            }
            if stopped_at.is_none() && handler.cancelled() {
                stopped_at = Some(Instant::now());
                if let Some((cancel, params)) = handler.cancel_message() {
                    self.notify(&cancel, params)?;
                }
            }
            if stopped_at.is_some_and(|at| at.elapsed() >= grace) {
                return Err(RpcError::Cancelled);
            }
            match self.rx.recv_timeout(self.tick) {
                Ok(line) => {
                    if let Some(answer) = self.dispatch(&line, Some(id), handler)? {
                        return answer;
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Err(RpcError::Closed),
            }
            if last_tick.elapsed() >= self.tick {
                last_tick = Instant::now();
                handler.tick();
            }
        }
    }

    pub fn alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    /// End the harness and its whole group.
    pub fn close(mut self, grace: Duration) {
        drop(self.stdin);
        let began = Instant::now();
        while began.elapsed() < grace.min(Duration::from_millis(300)) {
            if let Ok(Some(_)) = self.child.try_wait() {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        end_group(&mut self.child, self.group.pgid, grace);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_notifications_agent_requests_and_remote_errors() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("log");
        let script = format!(
            r#"read l; echo "$l" >> {log}
echo '{{"jsonrpc":"2.0","method":"note","params":{{"n":1}}}}'
echo '{{"jsonrpc":"2.0","id":77,"method":"ask","params":{{}}}}'
read l; echo "$l" >> {log}
echo '{{"jsonrpc":"2.0","id":1,"result":{{"ok":true}}}}'
read l; echo "$l" >> {log}
echo '{{"jsonrpc":"2.0","id":2,"error":{{"code":429,"message":"quota"}}}}'
sleep 5"#,
            log = log.display()
        );
        let mut rpc = StdioRpc::spawn(&["sh".into(), "-c".into(), script], dir.path(), &[], true).unwrap();
        struct H(Vec<String>);
        impl RpcHandler for H {
            fn notification(&mut self, m: &str, _: &Value) {
                self.0.push(m.into());
            }
            fn server_request(&mut self, m: &str, _: &Value) -> Value {
                self.0.push(m.into());
                json!({"granted": true})
            }
        }
        let mut h = H(vec![]);
        let t = Duration::from_secs(5);
        assert_eq!(rpc.request("first", json!({}), t, t, &mut h).unwrap()["ok"], true);
        assert_eq!(h.0, ["note", "ask"]);
        let err = rpc.request("second", json!({}), t, t, &mut h).unwrap_err();
        assert!(matches!(err, RpcError::Remote { code: 429, .. }));
        let pgid = rpc.group.pgid;
        rpc.close(Duration::from_millis(100));
        assert!(crate::kagebunshin::process::group_gone(pgid));
        let lines = std::fs::read_to_string(&log).unwrap();
        let lines: Vec<Value> = lines.lines().map(|l| serde_json::from_str(l).unwrap()).collect();
        assert_eq!(lines[0]["method"], "first");
        assert_eq!(lines[0]["jsonrpc"], "2.0");
        assert_eq!(lines[1]["id"], 77);
        assert_eq!(lines[1]["result"]["granted"], true);
        assert_eq!(lines[2]["id"], 2);
    }
}
