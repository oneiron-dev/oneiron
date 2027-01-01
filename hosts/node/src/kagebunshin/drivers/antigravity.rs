//! Antigravity, natively, with no `neon_seat_turn.py`: a Rust account pool (each account a private `HOME` with its
//! own login; a rate-limited account cools down and the next one serves), the CLI print/resume mode
//! (`agy -p --model <m> --output-format json [--resume <ref>]`), and the Agent Client Protocol over stdio
//! (JSON-RPC 2.0: `initialize`, `session/new`, `session/load`, `session/resume`, `session/prompt`, `session/cancel`).
//!
//! Two Antigravity behaviours are handled explicitly. At start the agent may resume a session on its own before any
//! MCP server is attached: the driver listens for a quiesce window after `initialize` and cancels every session it
//! hears, so turns stay fenced, and only then opens or resumes its own session with its MCP servers. After a settle a
//! background command may still run: such a session is held (it would die with the process), apart from the idle
//! park, which releases only a session with nothing running.

use super::claude_code::{self, SETTINGS};
use super::stdio_rpc::{RpcError, RpcHandler, StdioRpc};
use super::{
    DriverError, HarnessDriver, ParkReceipt, ProbeReport, SessionRef, TurnEvent, TurnObserver, TurnOutcome,
    TurnRequest, WORD_NO_HARNESS, WORD_POLICY_STOP, WORD_RATE_LIMITED, WORD_REFUSED, classify_failure, resolve_bin,
};
use crate::kagebunshin::HarnessKind;
use crate::kagebunshin::persist;
use crate::kagebunshin::process::{RunSpec, run_group};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// One Antigravity login: a private home folder holding it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    pub name: String,
    pub home: PathBuf,
    #[serde(default)]
    pub cooling_until_ms: u64,
    #[serde(default)]
    pub served: u64,
    #[serde(default)]
    pub limited: u64,
}

/// The account pool: round robin over the accounts that are not cooling down, persisted atomically so a restart
/// keeps every cooldown.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountPool {
    pub accounts: Vec<Account>,
    #[serde(default)]
    pub cursor: usize,
    #[serde(default = "default_cooldown")]
    pub cooldown_ms: u64,
    #[serde(skip)]
    pub path: Option<PathBuf>,
}

fn default_cooldown() -> u64 {
    15 * 60_000
}

impl AccountPool {
    pub fn new(accounts: Vec<(String, PathBuf)>) -> Self {
        Self {
            accounts: accounts
                .into_iter()
                .map(|(name, home)| Account {
                    name,
                    home,
                    cooling_until_ms: 0,
                    served: 0,
                    limited: 0,
                })
                .collect(),
            cursor: 0,
            cooldown_ms: default_cooldown(),
            path: None,
        }
    }

    /// The pool kept at `path` (its accounts and cooldowns), or `fresh` when none is kept yet.
    pub fn load_or(path: &Path, fresh: Self) -> std::io::Result<Self> {
        let mut pool = persist::load_json::<Self>(path)?.unwrap_or(fresh);
        pool.path = Some(path.to_path_buf());
        Ok(pool)
    }

    fn save(&self) {
        if let Some(path) = &self.path {
            let _ = persist::save_json(path, self);
        }
    }

    /// The next account that is not cooling down at `now_ms`, in rotation.
    pub fn pick(&mut self, now_ms: u64) -> Option<usize> {
        let n = self.accounts.len();
        (0..n)
            .map(|k| (self.cursor + k) % n)
            .find(|&i| self.accounts[i].cooling_until_ms <= now_ms)
            .inspect(|&i| self.cursor = (i + 1) % n.max(1))
    }

    pub fn served(&mut self, i: usize) {
        self.accounts[i].served += 1;
        self.save();
    }

    pub fn limited(&mut self, i: usize, now_ms: u64) {
        self.accounts[i].cooling_until_ms = now_ms + self.cooldown_ms;
        self.accounts[i].limited += 1;
        self.save();
    }

    /// When the first account comes back, if every one is cooling.
    pub fn next_ready_ms(&self) -> Option<u64> {
        self.accounts.iter().map(|a| a.cooling_until_ms).min()
    }
}

/// How the driver speaks to Antigravity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Cli,
    Acp,
}

pub struct AntigravityDriver {
    pub mode: Mode,
    pub bin: String,
    /// The ACP entry point (after `bin`).
    pub acp_args: Vec<String>,
    pub pool: AccountPool,
    pub mcp_servers: Value,
    pub quiesce: Duration,
    pub turn_timeout: Duration,
    pub grace: Duration,
    pub tick: Duration,
    buffered: Vec<TurnEvent>,
    acp: Option<AcpSession>,
    /// The sessions the start-up quiesce cancelled (for the record).
    pub quiesced: Vec<String>,
}

struct AcpSession {
    rpc: StdioRpc,
    session_id: String,
    account: usize,
    running_tools: BTreeSet<String>,
}

impl AntigravityDriver {
    pub fn cli(bin: &str, pool: AccountPool) -> Self {
        Self::new(Mode::Cli, bin, pool)
    }

    pub fn acp(bin: &str, pool: AccountPool) -> Self {
        Self::new(Mode::Acp, bin, pool)
    }

    fn new(mode: Mode, bin: &str, pool: AccountPool) -> Self {
        Self {
            mode,
            bin: bin.into(),
            acp_args: vec!["--experimental-acp".into()],
            pool,
            mcp_servers: json!([]),
            quiesce: Duration::from_millis(500),
            turn_timeout: Duration::from_secs(6 * 3600),
            grace: Duration::from_secs(8),
            tick: Duration::from_millis(100),
            buffered: Vec::new(),
            acp: None,
            quiesced: Vec::new(),
        }
    }

    fn account_env(&self, i: usize, req: &TurnRequest) -> Vec<(String, String)> {
        let home = self.pool.accounts[i].home.display().to_string();
        let mut env = req.env.clone();
        env.extend([
            ("HOME".into(), home),
            ("ONEIRON_HARNESS".into(), self.kind().wire().into()),
            ("ONEIRON_MODEL".into(), req.tuple.model.clone()),
        ]);
        env
    }

    pub fn cli_argv(&self, req: &TurnRequest, native_ref: Option<&str>) -> Vec<String> {
        let mut argv = vec![
            self.bin.clone(),
            "-p".into(),
            "--model".into(),
            req.tuple.model.clone(),
            "--settings".into(),
            SETTINGS.into(),
            "--dangerously-skip-permissions".into(),
            "--output-format".into(),
            "json".into(),
        ];
        if let Some(native) = native_ref {
            argv.extend(["--resume".into(), native.into()]);
        }
        argv
    }

    /// One CLI turn, rotating through the pool on a rate limit.
    fn cli_turn(&mut self, session: &SessionRef, req: &TurnRequest, obs: &mut dyn TurnObserver) -> TurnOutcome {
        let mut last = None;
        while let Some(i) = self.pool.pick(now_ms()) {
            let mut spec = RunSpec::new(self.cli_argv(req, session.native_ref.as_deref()));
            spec.cwd = Some(req.workdir.clone());
            spec.stdin = req.prompt.clone().into_bytes();
            spec.grace = self.grace;
            spec.tick = self.tick;
            spec.env = self.account_env(i, req);
            let mut bridge = super::Bridge {
                obs: &mut *obs,
                cancel: req.cancel.clone(),
                parse_line: |_: &str| vec![],
                buffered: Vec::new(),
            };
            let exit = run_group(&spec, &mut bridge);
            self.buffered.append(&mut bridge.buffered);
            let out = match exit {
                Ok(exit) => claude_code::finish(&exit.lines, &req.tuple.model, exit.code, exit.cancelled, &exit.stderr_tail),
                Err(e) => return TurnOutcome::failed(WORD_NO_HARNESS, format!("could not start {}: {e}", self.bin)),
            };
            if out.is_rate_limited() {
                self.pool.limited(i, now_ms());
                last = Some(out);
                continue;
            }
            if matches!(out, TurnOutcome::Report { .. }) {
                self.pool.served(i);
            }
            return out;
        }
        last.unwrap_or_else(|| {
            TurnOutcome::failed(
                WORD_RATE_LIMITED,
                format!("every Antigravity account is cooling down; the first is back at {:?}", self.pool.next_ready_ms()),
            )
        })
    }

    /// Start an ACP agent on account `i`, quiesce its start-up auto-resume, then open or resume our session.
    fn acp_open(&mut self, i: usize, req: &TurnRequest) -> Result<AcpSession, RpcError> {
        let mut argv = vec![self.bin.clone()];
        argv.extend(self.acp_args.iter().cloned());
        let mut rpc = StdioRpc::spawn(&argv, &req.workdir, &self.account_env(i, req), true)
            .map_err(|e| RpcError::Io(e.to_string()))?;
        rpc.tick = self.tick.min(Duration::from_millis(50));
        let t = Duration::from_secs(60);
        let mut quiet = Collector::default();
        rpc.request(
            "initialize",
            json!({"protocolVersion": 1, "clientCapabilities": {
                "fs": {"readTextFile": true, "writeTextFile": !req.read_only()}, "terminal": !req.read_only()}}),
            t,
            self.grace,
            &mut quiet,
        )?;
        // Start-up auto-resume: whatever session speaks before we attached is cancelled and left to quiesce.
        rpc.drain(self.quiesce, &mut quiet)?;
        for sid in quiet.sessions.iter().cloned().collect::<Vec<_>>() {
            rpc.notify("session/cancel", json!({"sessionId": sid}))?;
            self.quiesced.push(sid);
        }
        let cwd = req.workdir.display().to_string();
        let session_id = match &req.native_ref {
            Some(sid) => {
                let params = json!({"sessionId": sid, "cwd": cwd, "mcpServers": self.mcp_servers});
                match rpc.request("session/resume", params.clone(), t, self.grace, &mut quiet) {
                    Ok(_) => sid.clone(),
                    Err(RpcError::Remote { .. }) => {
                        rpc.request("session/load", params, t, self.grace, &mut quiet)?;
                        sid.clone()
                    }
                    Err(e) => return Err(e),
                }
            }
            None => {
                let made = rpc.request(
                    "session/new",
                    json!({"cwd": cwd, "mcpServers": self.mcp_servers}),
                    t,
                    self.grace,
                    &mut quiet,
                )?;
                made["sessionId"].as_str().ok_or(RpcError::Closed)?.to_owned()
            }
        };
        Ok(AcpSession {
            rpc,
            session_id,
            account: i,
            running_tools: BTreeSet::new(),
        })
    }

    fn acp_turn(&mut self, req: &TurnRequest, obs: &mut dyn TurnObserver) -> TurnOutcome {
        let mut tried = BTreeSet::new();
        loop {
            if self.acp.is_none() {
                let Some(i) = self.pool.pick(now_ms()).filter(|i| !tried.contains(i)) else {
                    return TurnOutcome::failed(WORD_RATE_LIMITED, "every Antigravity account is cooling down");
                };
                tried.insert(i);
                match self.acp_open(i, req) {
                    Ok(s) => self.acp = Some(s),
                    Err(e) => return TurnOutcome::failed(WORD_NO_HARNESS, format!("antigravity acp: {e}")),
                }
            }
            let acp = self.acp.as_mut().expect("opened");
            let sid = acp.session_id.clone();
            let started = TurnEvent::Started {
                pid: acp.rpc.group.pid,
                pgid: acp.rpc.group.pgid,
            };
            self.buffered.push(started.clone());
            obs.event(started);
            obs.event(TurnEvent::NativeRef {
                native_ref: sid.clone(),
            });
            let mut watch = PromptWatch {
                obs: &mut *obs,
                cancel: &req.cancel,
                session: sid.clone(),
                text: String::new(),
                events: Vec::new(),
                running: std::mem::take(&mut acp.running_tools),
                read_only: req.read_only(),
            };
            let answer = acp.rpc.request(
                "session/prompt",
                json!({"sessionId": sid, "prompt": [{"type": "text", "text": req.prompt}]}),
                self.turn_timeout,
                self.grace,
                &mut watch,
            );
            let (text, events, running) = (watch.text, watch.events, watch.running);
            self.buffered.extend(events);
            acp.running_tools = running;
            let account = acp.account;
            match answer {
                Ok(result) => {
                    let stop = result["stopReason"].as_str().unwrap_or("end_turn");
                    return match stop {
                        "cancelled" => TurnOutcome::Cancelled,
                        "refusal" => TurnOutcome::failed(WORD_REFUSED, text),
                        "end_turn" | "max_tokens" | "max_turn_requests" if !text.trim().is_empty() => {
                            self.pool.served(account);
                            TurnOutcome::Report {
                                text: text.trim().to_owned(),
                                served_model: req.tuple.model.clone(),
                                native_ref: Some(sid),
                                usage: result.get("usage").cloned().unwrap_or(Value::Null),
                            }
                        }
                        other => TurnOutcome::failed(WORD_POLICY_STOP, format!("stopReason {other} with no text")),
                    };
                }
                Err(RpcError::Cancelled) => {
                    self.drop_acp();
                    return TurnOutcome::Cancelled;
                }
                Err(RpcError::Remote { message, .. }) if classify_failure(&message, None) == WORD_RATE_LIMITED => {
                    // This account is spent: cool it, and serve the turn from the next one (a fresh session there).
                    self.pool.limited(account, now_ms());
                    self.drop_acp();
                    continue;
                }
                Err(e) => {
                    let why = e.to_string();
                    self.drop_acp();
                    return TurnOutcome::classified(why, None);
                }
            }
        }
    }

    fn drop_acp(&mut self) {
        if let Some(acp) = self.acp.take() {
            acp.rpc.close(self.grace);
        }
    }

    /// Whether the live ACP session still runs a background task (it is held, not parked).
    pub fn background_task_running(&self) -> bool {
        self.acp.as_ref().is_some_and(|a| !a.running_tools.is_empty())
    }
}

/// Collects the sessions an agent speaks for during the start-up quiesce.
#[derive(Default)]
struct Collector {
    sessions: BTreeSet<String>,
}

impl RpcHandler for Collector {
    fn notification(&mut self, method: &str, params: &Value) {
        if method == "session/update"
            && let Some(sid) = params["sessionId"].as_str()
        {
            self.sessions.insert(sid.into());
        }
    }
}

struct PromptWatch<'a> {
    obs: &'a mut dyn TurnObserver,
    cancel: &'a crate::kagebunshin::process::CancelToken,
    session: String,
    text: String,
    events: Vec<TurnEvent>,
    running: BTreeSet<String>,
    read_only: bool,
}

impl PromptWatch<'_> {
    fn emit(&mut self, e: TurnEvent) {
        self.events.push(e.clone());
        self.obs.event(e);
    }
}

impl RpcHandler for PromptWatch<'_> {
    fn notification(&mut self, method: &str, params: &Value) {
        if method != "session/update" {
            return;
        }
        let update = &params["update"];
        match update["sessionUpdate"].as_str() {
            Some("agent_message_chunk") => {
                let chunk = update.pointer("/content/text").and_then(Value::as_str).unwrap_or("");
                self.text.push_str(chunk);
                self.emit(TurnEvent::Text { text: chunk.into() });
            }
            Some("agent_thought_chunk") => {
                let chunk = update.pointer("/content/text").and_then(Value::as_str).unwrap_or("");
                self.emit(TurnEvent::Reasoning { text: chunk.into() });
            }
            Some("tool_call") | Some("tool_call_update") => {
                let id = update["toolCallId"].as_str().unwrap_or("").to_owned();
                match update["status"].as_str() {
                    Some("pending" | "in_progress") => {
                        self.running.insert(id);
                    }
                    Some("completed" | "failed") => {
                        self.running.remove(&id);
                    }
                    _ => {}
                }
                if update["sessionUpdate"] == "tool_call" {
                    self.emit(TurnEvent::ToolCall {
                        name: update["title"].as_str().unwrap_or("").into(),
                        args: update.get("rawInput").cloned().unwrap_or(Value::Null),
                    });
                }
            }
            _ => {}
        }
    }

    /// A permission ask: allowed once, unless the fork is read-only, which rejects every ask to change anything.
    fn server_request(&mut self, method: &str, params: &Value) -> Value {
        if method != "session/request_permission" {
            return Value::Null;
        }
        let wanted = if self.read_only { "reject" } else { "allow" };
        let option = params["options"]
            .as_array()
            .and_then(|o| {
                o.iter()
                    .find(|opt| opt["kind"].as_str().is_some_and(|k| k.starts_with(wanted)))
            })
            .and_then(|opt| opt["optionId"].as_str());
        match option {
            Some(id) => json!({"outcome": {"outcome": "selected", "optionId": id}}),
            None => json!({"outcome": {"outcome": "cancelled"}}),
        }
    }

    fn tick(&mut self) {
        self.obs.tick();
    }

    fn cancelled(&self) -> bool {
        self.cancel.load(std::sync::atomic::Ordering::Acquire) || self.obs.cancelled()
    }

    fn cancel_message(&self) -> Option<(String, Value)> {
        Some(("session/cancel".into(), json!({"sessionId": self.session})))
    }
}

impl HarnessDriver for AntigravityDriver {
    fn kind(&self) -> HarnessKind {
        match self.mode {
            Mode::Cli => HarnessKind::AntigravityCli,
            Mode::Acp => HarnessKind::AntigravityAcp,
        }
    }

    fn probe(&mut self) -> Result<ProbeReport, DriverError> {
        let found = resolve_bin(&self.bin);
        let ready = self.pool.pick(now_ms()).is_some();
        Ok(ProbeReport {
            harness: self.kind(),
            instance: self.bin.clone(),
            ready: found.is_some() && ready,
            detail: format!(
                "{} accounts, {} ready, binary {}",
                self.pool.accounts.len(),
                self.pool.accounts.iter().filter(|a| a.cooling_until_ms <= now_ms()).count(),
                found.map_or_else(|| "not found".into(), |p| p.display().to_string())
            ),
        })
    }

    fn open_or_resume(&mut self, req: &TurnRequest) -> Result<SessionRef, DriverError> {
        if resolve_bin(&self.bin).is_none() {
            return Err(DriverError::new(WORD_NO_HARNESS, format!("{} is not installed", self.bin)));
        }
        if self.pool.accounts.is_empty() {
            return Err(DriverError::new(WORD_NO_HARNESS, "no Antigravity account is configured"));
        }
        // A live ACP session on another thread than the one asked is not resumed into: it is closed.
        if let Some(acp) = &self.acp
            && req.native_ref.as_deref().is_some_and(|r| r != acp.session_id)
        {
            self.drop_acp();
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
            Mode::Cli => self.cli_turn(session, req, obs),
            Mode::Acp => self.acp_turn(req, obs),
        }
    }

    fn stream_events(&mut self) -> Vec<TurnEvent> {
        std::mem::take(&mut self.buffered)
    }

    fn park(&mut self, session: &SessionRef) -> Result<ParkReceipt, DriverError> {
        if self.background_task_running() {
            // Held, not parked: the background task would die with the process.
            return Ok(ParkReceipt {
                native_ref: session.native_ref.clone(),
                released_process: false,
            });
        }
        let native_ref = self
            .acp
            .as_ref()
            .map(|a| a.session_id.clone())
            .or_else(|| session.native_ref.clone());
        let released = self.acp.is_some();
        self.drop_acp();
        Ok(ParkReceipt {
            native_ref,
            released_process: released,
        })
    }

    fn cancel(&mut self, _run_id: &str) -> Result<bool, DriverError> {
        let Some(acp) = self.acp.as_mut() else {
            return Ok(false);
        };
        let sid = acp.session_id.clone();
        acp.rpc
            .notify("session/cancel", json!({"sessionId": sid}))
            .map_err(|e| DriverError::new(WORD_NO_HARNESS, e.to_string()))?;
        Ok(true)
    }
}

impl Drop for AntigravityDriver {
    fn drop(&mut self) {
        self.drop_acp();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kagebunshin::drivers::claude_code::tests::script;
    use crate::kagebunshin::drivers::{Collect, run_turn};
    use crate::kagebunshin::process::cancel_token;
    use crate::kagebunshin::{Effort, ForkArchetype, ModelHarnessTuple};
    use std::sync::atomic::Ordering;

    fn request(dir: &Path, native: Option<&str>) -> TurnRequest {
        TurnRequest {
            run_id: "run-agy".into(),
            archetype: ForkArchetype::WoodClone,
            tuple: ModelHarnessTuple::new("gemini-4-neon-xhigh", HarnessKind::AntigravityAcp, Effort::XHigh),
            prompt: "do the thing".into(),
            workdir: dir.to_path_buf(),
            native_ref: native.map(str::to_owned),
            env: vec![],
            depth: 0,
            cancel: cancel_token(),
        }
    }

    fn pool(dir: &Path) -> AccountPool {
        let a = dir.join("home-a");
        let b = dir.join("home-b");
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        AccountPool::new(vec![("a".into(), a), ("b".into(), b)])
    }

    #[test]
    fn the_cli_pool_fails_over_from_a_limited_account_and_keeps_its_cooldown() {
        let dir = tempfile::tempdir().unwrap();
        let p = pool(dir.path());
        let bin = script(
            dir.path(),
            "agy",
            &format!(
                r#"cat > /dev/null
case "$HOME" in
  {a}) echo '{{"is_error":true,"result":"429 RESOURCE_EXHAUSTED: quota"}}'; exit 1;;
  *) echo '{{"result":"served by b","session_id":"agy-s1","modelUsage":{{"gemini-4-neon-xhigh":{{}}}}}}';;
esac"#,
                a = p.accounts[0].home.display()
            ),
        );
        let state = dir.path().join("pool.json");
        let pool = AccountPool::load_or(&state, p).unwrap();
        let mut driver = AntigravityDriver::cli(&bin, pool);
        let mut req = request(dir.path(), None);
        req.tuple.harness = HarnessKind::AntigravityCli;
        let out = run_turn(&mut driver, &req, &mut Collect::default());
        assert!(matches!(out, TurnOutcome::Report { ref text, .. } if text == "served by b"), "{out:?}");
        assert!(driver.pool.accounts[0].cooling_until_ms > now_ms());
        assert_eq!(driver.pool.accounts[1].served, 1);
        // The cooldown is kept on disk: a restarted driver skips the spent account.
        let mut reread = AccountPool::load_or(&state, AccountPool::default()).unwrap();
        assert_eq!(reread.pick(now_ms()), Some(1));
        assert_eq!(reread.pick(now_ms()), Some(1));
        reread.accounts[1].cooling_until_ms = u64::MAX;
        assert_eq!(reread.pick(now_ms()), None);
    }

    /// A stdio ACP responder (a real subprocess): `initialize`, an unsolicited start-up session that the driver
    /// cancels before it attaches, `session/resume`, a streamed `session/prompt`, then a second prompt cancelled
    /// mid-turn with `session/cancel`.
    #[test]
    fn acp_initialize_quiesce_resume_prompt_and_cancel() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("acp.log");
        let body = format!(
            r#"r() {{ read l; echo "$l" >> {log}; }}
r; echo '{{"jsonrpc":"2.0","id":1,"result":{{"protocolVersion":1,"agentCapabilities":{{"loadSession":true}}}}}}'
echo '{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"auto-1","update":{{"sessionUpdate":"agent_message_chunk","content":{{"type":"text","text":"resumed on my own"}}}}}}}}'
r
r; echo '{{"jsonrpc":"2.0","id":2,"result":{{}}}}'
r
echo '{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"s-7","update":{{"sessionUpdate":"agent_message_chunk","content":{{"type":"text","text":"hello "}}}}}}}}'
echo '{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"s-7","update":{{"sessionUpdate":"agent_message_chunk","content":{{"type":"text","text":"world"}}}}}}}}'
echo '{{"jsonrpc":"2.0","id":3,"result":{{"stopReason":"end_turn"}}}}'
r
echo '{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"s-7","update":{{"sessionUpdate":"agent_message_chunk","content":{{"type":"text","text":"working"}}}}}}}}'
r; echo '{{"jsonrpc":"2.0","id":4,"result":{{"stopReason":"cancelled"}}}}'
sleep 30"#,
            log = log.display()
        );
        let bin = script(dir.path(), "agy-acp", &body);
        let mut driver = AntigravityDriver::acp(&bin, pool(dir.path()));
        driver.acp_args = vec![];
        driver.quiesce = Duration::from_millis(300);
        let req = request(dir.path(), Some("s-7"));
        let mut obs = Collect::default();
        let out = run_turn(&mut driver, &req, &mut obs);
        assert!(matches!(out, TurnOutcome::Report { ref text, ref native_ref, .. }
            if text == "hello world" && native_ref.as_deref() == Some("s-7")), "{out:?}");
        assert_eq!(driver.quiesced, ["auto-1"]);
        // The second turn is stopped mid-turn: the driver sends session/cancel and the agent ends it.
        let req2 = request(dir.path(), Some("s-7"));
        struct StopOnText(crate::kagebunshin::process::CancelToken);
        impl TurnObserver for StopOnText {
            fn event(&mut self, e: TurnEvent) {
                if matches!(e, TurnEvent::Text { .. }) {
                    self.0.store(true, Ordering::Release);
                }
            }
        }
        let out = run_turn(&mut driver, &req2, &mut StopOnText(req2.cancel.clone()));
        assert_eq!(out, TurnOutcome::Cancelled);
        let receipt = driver.park(&SessionRef {
            harness: HarnessKind::AntigravityAcp,
            instance: bin.clone(),
            native_ref: Some("s-7".into()),
            resumed: true,
        });
        assert_eq!(receipt.unwrap().native_ref.as_deref(), Some("s-7"));
        let sent: Vec<Value> = std::fs::read_to_string(&log)
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        let methods: Vec<&str> = sent.iter().map(|m| m["method"].as_str().unwrap_or("")).collect();
        assert_eq!(
            methods,
            ["initialize", "session/cancel", "session/resume", "session/prompt", "session/prompt", "session/cancel"]
        );
        assert_eq!(sent[1]["params"]["sessionId"], "auto-1");
        assert_eq!(sent[2]["params"]["sessionId"], "s-7");
        assert_eq!(sent[3]["params"]["prompt"][0]["text"], "do the thing");
        assert_eq!(sent[5]["params"]["sessionId"], "s-7");
        assert!(sent.iter().all(|m| m["jsonrpc"] == "2.0"));
    }

    #[test]
    fn a_running_background_task_holds_the_session_and_read_only_rejects_permission() {
        let cancel = cancel_token();
        let mut obs = Collect::default();
        let mut w = PromptWatch {
            obs: &mut obs,
            cancel: &cancel,
            session: "s".into(),
            text: String::new(),
            events: vec![],
            running: BTreeSet::new(),
            read_only: true,
        };
        w.notification(
            "session/update",
            &json!({"update": {"sessionUpdate": "tool_call", "toolCallId": "t1", "status": "in_progress", "title": "npm run dev"}}),
        );
        assert!(w.running.contains("t1"));
        let asked = json!({"options": [{"optionId": "ok", "kind": "allow_once"}, {"optionId": "no", "kind": "reject_once"}]});
        assert_eq!(w.server_request("session/request_permission", &asked)["outcome"]["optionId"], "no");
        w.read_only = false;
        assert_eq!(w.server_request("session/request_permission", &asked)["outcome"]["optionId"], "ok");
        w.notification(
            "session/update",
            &json!({"update": {"sessionUpdate": "tool_call_update", "toolCallId": "t1", "status": "completed"}}),
        );
        assert!(w.running.is_empty());
    }
}
