//! Codex, natively: `codex exec --model <m> --json --sandbox read-only|workspace-write --skip-git-repo-check
//! [resume <thread>] -` with the prompt on stdin and its JSONL events read as they come (`thread.started` is the
//! native thread, `item.completed` `agent_message` the text, `turn.completed` the usage, `turn.failed`/`error` a
//! failure), and `codex app-server` over JSON-RPC (`initialize`, `thread/start|resume`, `turn/start`,
//! `turn/interrupt`). A Shadow Clone (any read-only fork) always runs in the `read-only` sandbox: the driver refuses
//! to widen it.

use super::stdio_rpc::{RpcError, RpcHandler, StdioRpc};
use super::{
    Bridge, DriverError, HarnessDriver, ParkReceipt, ProbeReport, SessionRef, TurnEvent, TurnObserver, TurnOutcome,
    TurnRequest, WORD_NO_HARNESS, resolve_bin,
};
use crate::kagebunshin::HarnessKind;
use crate::kagebunshin::process::{RunSpec, run_group};
use serde_json::{Value, json};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CodexMode {
    Exec,
    AppServer,
}

pub struct CodexDriver {
    pub bin: String,
    pub mode: CodexMode,
    /// The sandbox for a fork that may write; a read-only fork always gets `read-only`.
    pub write_sandbox: String,
    pub grace: Duration,
    pub tick: Duration,
    pub turn_timeout: Duration,
    buffered: Vec<TurnEvent>,
}

impl CodexDriver {
    pub fn new(bin: &str) -> Self {
        Self {
            bin: bin.into(),
            mode: CodexMode::Exec,
            write_sandbox: "workspace-write".into(),
            grace: Duration::from_secs(8),
            tick: Duration::from_millis(100),
            turn_timeout: Duration::from_secs(6 * 3600),
            buffered: Vec::new(),
        }
    }

    pub fn sandbox(&self, req: &TurnRequest) -> &str {
        if req.read_only() {
            "read-only"
        } else {
            &self.write_sandbox
        }
    }

    pub fn exec_argv(&self, req: &TurnRequest, native_ref: Option<&str>) -> Vec<String> {
        let mut argv = vec![
            self.bin.clone(),
            "exec".into(),
            "--model".into(),
            req.tuple.model.clone(),
            "--json".into(),
            "--sandbox".into(),
            self.sandbox(req).into(),
            "--skip-git-repo-check".into(),
        ];
        if let Some(effort) = req.tuple.effort.reasoning_effort() {
            argv.extend(["-c".into(), format!("model_reasoning_effort=\"{effort}\"")]);
        }
        if let Some(thread) = native_ref {
            argv.extend(["resume".into(), thread.into()]);
        }
        argv.push("-".into());
        argv
    }

    fn exec_turn(&mut self, session: &SessionRef, req: &TurnRequest, obs: &mut dyn TurnObserver) -> TurnOutcome {
        let mut spec = RunSpec::new(self.exec_argv(req, session.native_ref.as_deref()));
        spec.cwd = Some(req.workdir.clone());
        spec.stdin = req.prompt.clone().into_bytes();
        spec.grace = self.grace;
        spec.tick = self.tick;
        spec.env = req.env.clone();
        spec.env.push(("ONEIRON_HARNESS".into(), self.kind().wire().into()));
        spec.env.push(("ONEIRON_MODEL".into(), req.tuple.model.clone()));
        let mut bridge = Bridge {
            obs,
            cancel: req.cancel.clone(),
            parse_line: parse_event,
            buffered: Vec::new(),
        };
        let exit = run_group(&spec, &mut bridge);
        self.buffered.append(&mut bridge.buffered);
        match exit {
            Ok(exit) if exit.cancelled => TurnOutcome::Cancelled,
            Ok(exit) => parse_codex(&exit.lines, &req.tuple.model, exit.code.unwrap_or(-1)),
            Err(e) => TurnOutcome::classified(format!("could not start {}: {e}", self.bin), None),
        }
    }

    fn app_server_turn(&mut self, req: &TurnRequest, obs: &mut dyn TurnObserver) -> TurnOutcome {
        let argv = vec![self.bin.clone(), "app-server".into()];
        let mut rpc = match StdioRpc::spawn(&argv, &req.workdir, &req.env, false) {
            Ok(rpc) => rpc,
            Err(e) => return TurnOutcome::failed(WORD_NO_HARNESS, format!("codex app-server: {e}")),
        };
        let started = TurnEvent::Started {
            pid: rpc.group.pid,
            pgid: rpc.group.pgid,
        };
        obs.event(started.clone());
        self.buffered.push(started);
        let out = self.app_server_exchange(&mut rpc, req, obs);
        rpc.close(self.grace);
        out
    }

    fn app_server_exchange(&mut self, rpc: &mut StdioRpc, req: &TurnRequest, obs: &mut dyn TurnObserver) -> TurnOutcome {
        let t = Duration::from_secs(60);
        let mut quiet = super::stdio_rpc::Quiet;
        let fail = |e: RpcError| TurnOutcome::classified(format!("codex app-server: {e}"), None);
        if let Err(e) = rpc.request(
            "initialize",
            json!({"clientInfo": {"name": "oneiron-kagebunshin", "version": env!("CARGO_PKG_VERSION")}}),
            t,
            self.grace,
            &mut quiet,
        ) {
            return fail(e);
        }
        let _ = rpc.notify("initialized", json!({}));
        let thread = match &req.native_ref {
            Some(id) => rpc.request("thread/resume", json!({"threadId": id}), t, self.grace, &mut quiet),
            None => rpc.request(
                "thread/start",
                json!({"model": req.tuple.model, "sandbox": self.sandbox(req), "cwd": req.workdir}),
                t,
                self.grace,
                &mut quiet,
            ),
        };
        let thread_id = match thread {
            Ok(v) => v
                .pointer("/thread/id")
                .or(v.get("threadId"))
                .and_then(Value::as_str)
                .or(req.native_ref.as_deref())
                .unwrap_or_default()
                .to_owned(),
            Err(e) => return fail(e),
        };
        let mut watch = AppWatch {
            obs,
            cancel: &req.cancel,
            thread: thread_id.clone(),
            turn: None,
            text: String::new(),
            done: None,
            events: Vec::new(),
        };
        let started = rpc.request(
            "turn/start",
            json!({"threadId": thread_id, "input": [{"type": "text", "text": req.prompt}],
                "effort": req.tuple.effort.reasoning_effort()}),
            self.turn_timeout,
            self.grace,
            &mut watch,
        );
        if let Ok(v) = &started {
            watch.turn = v.pointer("/turn/id").and_then(Value::as_str).map(str::to_owned);
        }
        // The turn's end comes as a notification: wait for it (or the stop) on the same stream.
        let waited = match started {
            Err(e) => Err(e),
            Ok(_) => loop {
                if watch.done.is_some() {
                    break Ok(());
                }
                if let Err(e) = rpc.drain(self.tick, &mut watch) {
                    break Err(e);
                }
                if watch.cancelled() {
                    if let Some((m, p)) = watch.cancel_message() {
                        let _ = rpc.notify(&m, p);
                    }
                    let _ = rpc.drain(self.grace.min(Duration::from_secs(1)), &mut watch);
                    break Err(RpcError::Cancelled);
                }
            },
        };
        self.buffered.extend(std::mem::take(&mut watch.events));
        match (waited, watch.done.take()) {
            (Err(RpcError::Cancelled), _) => TurnOutcome::Cancelled,
            (Err(e), _) => fail(e),
            (Ok(()), Some(Ok(usage))) if !watch.text.trim().is_empty() => TurnOutcome::Report {
                text: watch.text.trim().to_owned(),
                served_model: req.tuple.model.clone(),
                native_ref: Some(thread_id),
                usage,
            },
            (Ok(()), Some(Err(why))) => TurnOutcome::classified(why, None),
            (Ok(()), _) => TurnOutcome::classified("no agent message in the codex turn", None),
        }
    }
}

struct AppWatch<'a> {
    obs: &'a mut dyn TurnObserver,
    cancel: &'a crate::kagebunshin::process::CancelToken,
    thread: String,
    turn: Option<String>,
    text: String,
    done: Option<Result<Value, String>>,
    events: Vec<TurnEvent>,
}

impl RpcHandler for AppWatch<'_> {
    fn notification(&mut self, method: &str, params: &Value) {
        match method {
            "item/completed" => {
                let item = &params["item"];
                if matches!(item["type"].as_str(), Some("agentMessage" | "agent_message")) {
                    let text = item["text"].as_str().unwrap_or("").to_owned();
                    self.text = text.clone();
                    let e = TurnEvent::Text { text };
                    self.events.push(e.clone());
                    self.obs.event(e);
                }
            }
            "turn/completed" => {
                let turn = &params["turn"];
                self.done = Some(match turn["status"].as_str() {
                    Some("failed") => Err(turn
                        .pointer("/error/message")
                        .and_then(Value::as_str)
                        .unwrap_or("turn failed")
                        .to_owned()),
                    Some("interrupted") => Err("turn interrupted".into()),
                    _ => Ok(params.get("usage").cloned().unwrap_or(Value::Null)),
                });
            }
            "error" => self.done = Some(Err(params["message"].as_str().unwrap_or("error").into())),
            _ => {}
        }
    }
    fn tick(&mut self) {
        self.obs.tick();
    }
    fn cancelled(&self) -> bool {
        self.cancel.load(std::sync::atomic::Ordering::Acquire) || self.obs.cancelled()
    }
    fn cancel_message(&self) -> Option<(String, Value)> {
        Some((
            "turn/interrupt".into(),
            json!({"threadId": self.thread, "turnId": self.turn}),
        ))
    }
}

/// The events one `codex exec --json` line says.
pub fn parse_event(line: &str) -> Vec<TurnEvent> {
    let Ok(ev) = serde_json::from_str::<Value>(line.trim()) else {
        return vec![];
    };
    match ev["type"].as_str() {
        Some("thread.started") => ev["thread_id"]
            .as_str()
            .map(|id| TurnEvent::NativeRef { native_ref: id.into() })
            .into_iter()
            .collect(),
        Some("item.completed") => {
            let item = &ev["item"];
            let text = item["text"].as_str().unwrap_or("").to_owned();
            match item["type"].as_str() {
                Some("agent_message") => vec![TurnEvent::Text { text }],
                Some("reasoning") => vec![TurnEvent::Reasoning { text }],
                Some("command_execution") => vec![TurnEvent::ToolCall {
                    name: "command".into(),
                    args: item["command"].clone(),
                }],
                _ => vec![],
            }
        }
        Some("turn.completed") => vec![TurnEvent::Usage {
            usage: ev["usage"].clone(),
        }],
        _ => vec![],
    }
}

/// The end of a `codex exec --json` run: the last completed `agent_message`; `turn.failed`/`error` fail it.
pub fn parse_codex(lines: &[String], model: &str, exit: i32) -> TurnOutcome {
    let mut text = String::new();
    let mut failure = None;
    let mut thread = None;
    let mut usage = Value::Null;
    for line in lines {
        let Ok(ev) = serde_json::from_str::<Value>(line.trim()) else {
            continue;
        };
        match ev["type"].as_str() {
            Some("thread.started") => thread = ev["thread_id"].as_str().map(str::to_owned),
            Some("item.completed") if ev["item"]["type"] == "agent_message" => {
                text = ev["item"]["text"].as_str().unwrap_or("").trim().to_owned();
            }
            Some("turn.completed") => usage = ev["usage"].clone(),
            Some("turn.failed") => {
                failure = Some(ev.pointer("/error/message").and_then(Value::as_str).unwrap_or("turn failed").to_owned())
            }
            Some("error") => failure = Some(ev["message"].as_str().unwrap_or("error").to_owned()),
            _ => {}
        }
    }
    if let Some(why) = failure {
        return TurnOutcome::classified(why, None);
    }
    if exit != 0 || text.is_empty() {
        let shown = if text.is_empty() {
            "no agent_message in codex --json output".to_owned()
        } else {
            text
        };
        return TurnOutcome::classified(format!("{shown} (exit {exit})"), None);
    }
    TurnOutcome::Report {
        text,
        served_model: model.to_owned(),
        native_ref: thread,
        usage,
    }
}

impl HarnessDriver for CodexDriver {
    fn kind(&self) -> HarnessKind {
        HarnessKind::Codex
    }

    fn probe(&mut self) -> Result<ProbeReport, DriverError> {
        let found = resolve_bin(&self.bin);
        Ok(ProbeReport {
            harness: self.kind(),
            instance: self.bin.clone(),
            ready: found.is_some(),
            detail: found.map_or_else(|| "binary not found".into(), |p| p.display().to_string()),
        })
    }

    fn open_or_resume(&mut self, req: &TurnRequest) -> Result<SessionRef, DriverError> {
        if resolve_bin(&self.bin).is_none() {
            return Err(DriverError::new(WORD_NO_HARNESS, format!("{} is not installed", self.bin)));
        }
        if req.read_only() && self.sandbox(req) != "read-only" {
            return Err(DriverError::new("kagebunshin.read_only_widened", "a read-only fork got a writable sandbox"));
        }
        Ok(SessionRef {
            harness: self.kind(),
            instance: self.bin.clone(),
            native_ref: req.native_ref.clone(),
            resumed: req.native_ref.is_some(),
        })
    }

    fn submit_turn(&mut self, session: &SessionRef, req: &TurnRequest, obs: &mut dyn TurnObserver) -> TurnOutcome {
        match self.mode {
            CodexMode::Exec => self.exec_turn(session, req, obs),
            CodexMode::AppServer => self.app_server_turn(req, obs),
        }
    }

    fn stream_events(&mut self) -> Vec<TurnEvent> {
        std::mem::take(&mut self.buffered)
    }

    fn park(&mut self, session: &SessionRef) -> Result<ParkReceipt, DriverError> {
        Ok(ParkReceipt {
            native_ref: session.native_ref.clone(),
            released_process: false,
        })
    }

    fn cancel(&mut self, _run_id: &str) -> Result<bool, DriverError> {
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kagebunshin::drivers::claude_code::tests::script;
    use crate::kagebunshin::drivers::{Collect, run_turn};
    use crate::kagebunshin::process::cancel_token;
    use crate::kagebunshin::{Effort, ForkArchetype, ModelHarnessTuple};

    fn request(dir: &std::path::Path, archetype: ForkArchetype, native: Option<&str>) -> TurnRequest {
        TurnRequest {
            run_id: "run-codex".into(),
            archetype,
            tuple: ModelHarnessTuple::new("gpt-6.3-codex", HarnessKind::Codex, Effort::High),
            prompt: "review it".into(),
            workdir: dir.to_path_buf(),
            native_ref: native.map(str::to_owned),
            env: vec![],
            depth: 0,
            cancel: cancel_token(),
        }
    }

    #[test]
    fn exec_json_streams_items_and_a_shadow_clone_runs_read_only() {
        let dir = tempfile::tempdir().unwrap();
        let args = dir.path().join("args");
        let bin = script(
            dir.path(),
            "codex",
            &format!(
                r#"echo "$@" > {args}; cat > /dev/null
echo '{{"type":"thread.started","thread_id":"th-1"}}'
echo '{{"type":"item.completed","item":{{"id":"i0","type":"reasoning","text":"thinking"}}}}'
echo '{{"type":"item.completed","item":{{"id":"i1","type":"agent_message","text":"the review"}}}}'
echo '{{"type":"turn.completed","usage":{{"input_tokens":3}}}}'"#,
                args = args.display()
            ),
        );
        let mut driver = CodexDriver::new(&bin);
        let mut obs = Collect::default();
        let out = run_turn(&mut driver, &request(dir.path(), ForkArchetype::ShadowClone, Some("th-0")), &mut obs);
        assert!(matches!(out, TurnOutcome::Report { ref text, ref native_ref, .. }
            if text == "the review" && native_ref.as_deref() == Some("th-1")), "{out:?}");
        assert!(obs.events.contains(&TurnEvent::Reasoning { text: "thinking".into() }));
        let argv = std::fs::read_to_string(&args).unwrap();
        assert!(argv.contains("--sandbox read-only"), "{argv}");
        assert!(argv.contains("resume th-0 -"));
        let wood = request(dir.path(), ForkArchetype::WoodClone, None);
        assert!(driver.exec_argv(&wood, None).contains(&"workspace-write".to_string()));
        // A read-only fork can never be widened, whatever the driver's write sandbox says.
        driver.write_sandbox = "danger-full-access".into();
        let shadow = request(dir.path(), ForkArchetype::ShadowClone, None);
        assert!(driver.exec_argv(&shadow, None).contains(&"read-only".to_string()));
    }

    #[test]
    fn turn_failed_and_error_events_fail_with_words() {
        let failed = vec![r#"{"type":"turn.failed","error":{"message":"429 rate limit"}}"#.to_string()];
        assert!(parse_codex(&failed, "m", 1).is_rate_limited());
        let empty: Vec<String> = vec![r#"{"type":"turn.completed"}"#.into()];
        assert_eq!(parse_codex(&empty, "m", 0).word(), Some(super::super::WORD_TURN_FAILED));
    }

    #[test]
    fn the_app_server_speaks_json_rpc_and_interrupts_on_stop() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("rpc.log");
        let bin = script(
            dir.path(),
            "codex",
            &format!(
                r#"r() {{ read l; echo "$l" >> {log}; }}
r; echo '{{"id":1,"result":{{}}}}'
r
r; echo '{{"id":2,"result":{{"thread":{{"id":"th-9"}}}}}}'
r; echo '{{"id":3,"result":{{"turn":{{"id":"tu-1"}}}}}}'
echo '{{"method":"item/completed","params":{{"item":{{"type":"agentMessage","text":"done it"}}}}}}'
echo '{{"method":"turn/completed","params":{{"turn":{{"id":"tu-1","status":"completed"}}}}}}'
sleep 30"#,
                log = log.display()
            ),
        );
        let mut driver = CodexDriver::new(&bin);
        driver.mode = CodexMode::AppServer;
        driver.grace = Duration::from_millis(200);
        let out = run_turn(&mut driver, &request(dir.path(), ForkArchetype::Worker, None), &mut Collect::default());
        assert!(matches!(out, TurnOutcome::Report { ref text, ref native_ref, .. }
            if text == "done it" && native_ref.as_deref() == Some("th-9")), "{out:?}");
        let sent: Vec<Value> = std::fs::read_to_string(&log)
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        let methods: Vec<&str> = sent.iter().map(|m| m["method"].as_str().unwrap()).collect();
        assert_eq!(methods, ["initialize", "initialized", "thread/start", "turn/start"]);
        assert_eq!(sent[2]["params"]["sandbox"], "workspace-write");
    }
}
